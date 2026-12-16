use std::collections::HashSet;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use crate::worker::{AchievementChange, WorkerApplyPayload, WorkerStatsPayload};

const CREATE_NO_WINDOW: u32 = 0x08000000;
pub const ACTIVITY_CLEAR_APPS: [u32; 3] = [635240, 635241, 635242];

fn worker_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("NextSAM");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn unique_tag(prefix: &str, app_id: u32) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{prefix}_{app_id}_{nanos}")
}

fn spawn_self(args: &[String]) -> Result<Child, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Executável não encontrado: {e}"))?;
    let dir = exe.parent().unwrap_or_else(|| std::path::Path::new("."));
    Command::new(&exe)
        .args(args)
        .current_dir(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Falha ao iniciar worker: {e}"))
}

pub struct FarmWorkerHandle {
    pub app_id: u32,
    pub pid: u32,
    child: Child,
    state_file: PathBuf,
}

impl FarmWorkerHandle {
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Cleanly signals the worker to release its Steam pipe (`ReleaseUser` + `ReleaseSteamPipe`),
    /// waiting briefly so Steam commits playtime & triggers card drops, then forces kill if needed.
    pub fn stop_gracefully(&mut self) {
        let stop_file = PathBuf::from(format!("{}.stop", self.state_file.display()));
        let _ = fs::write(&stop_file, "1");

        let deadline = Instant::now() + Duration::from_millis(1600);
        while Instant::now() < deadline {
            if !self.is_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        if self.is_running() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = fs::remove_file(&stop_file);
        let _ = fs::remove_file(&self.state_file);
    }
}

impl Drop for FarmWorkerHandle {
    fn drop(&mut self) {
        self.stop_gracefully();
    }
}

/// Spawns lightweight Rust farm workers (one per AppID, up to 32) and waits until each initializes.
pub async fn start_farm_workers(app_ids: &[u32]) -> Vec<FarmWorkerHandle> {
    let parent_pid = std::process::id();
    let temp = worker_temp_dir();

    struct Pending {
        app_id: u32,
        pid: u32,
        child: Child,
        state_file: PathBuf,
    }

    let mut pending = Vec::new();
    for &app_id in app_ids.iter().take(32) {
        let state_file = temp.join(format!("{}.state", unique_tag("farm", app_id)));
        let _ = fs::remove_file(&state_file);
        let args = vec![
            "--worker-farm".into(),
            app_id.to_string(),
            state_file.to_string_lossy().into_owned(),
            parent_pid.to_string(),
        ];
        if let Ok(child) = spawn_self(&args) {
            let pid = child.id();
            pending.push(Pending {
                app_id,
                pid,
                child,
                state_file,
            });
        }
    }

    let mut ready = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);

    while !pending.is_empty() && Instant::now() < deadline {
        let mut idx = pending.len();
        while idx > 0 {
            idx -= 1;
            let exited = matches!(pending[idx].child.try_wait(), Ok(Some(_)));
            if exited {
                let item = pending.remove(idx);
                let _ = fs::remove_file(&item.state_file);
                continue;
            }
            if let Ok(content) = fs::read_to_string(&pending[idx].state_file) {
                if content == "ready" {
                    let item = pending.remove(idx);
                    ready.push(FarmWorkerHandle {
                        app_id: item.app_id,
                        pid: item.pid,
                        child: item.child,
                        state_file: item.state_file,
                    });
                } else if content.starts_with("error:") {
                    let mut item = pending.remove(idx);
                    let _ = item.child.kill();
                    let _ = item.child.wait();
                    let _ = fs::remove_file(&item.state_file);
                }
            }
        }
        if !pending.is_empty() {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    }

    for mut leftover in pending {
        let _ = leftover.child.kill();
        let _ = leftover.child.wait();
        let _ = fs::remove_file(&leftover.state_file);
    }

    ready
}

pub fn collect_worker_pids(workers: &[FarmWorkerHandle]) -> HashSet<u32> {
    workers.iter().map(|w| w.pid).collect()
}

pub async fn fetch_achievements_worker(app_id: u32) -> WorkerStatsPayload {
    let out_file = worker_temp_dir().join(format!("{}.json", unique_tag("stats", app_id)));
    let args = vec![
        "--worker-stats".into(),
        app_id.to_string(),
        out_file.to_string_lossy().into_owned(),
    ];

    let Ok(mut child) = spawn_self(&args) else {
        return WorkerStatsPayload {
            ok: false,
            error: Some("Não foi possível abrir o worker de conquistas.".into()),
            app_id,
            achieved: 0,
            total: 0,
            achievements: Vec::new(),
        };
    };

    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    let _ = child.kill();

    let result = fs::read_to_string(&out_file)
        .ok()
        .and_then(|s| serde_json::from_str::<WorkerStatsPayload>(&s).ok())
        .unwrap_or(WorkerStatsPayload {
            ok: false,
            error: Some("A Steam não respondeu a tempo. Verifique se a Steam está aberta.".into()),
            app_id,
            achieved: 0,
            total: 0,
            achievements: Vec::new(),
        });
    let _ = fs::remove_file(&out_file);
    result
}

pub async fn apply_achievements_worker(
    app_id: u32,
    changes: Vec<AchievementChange>,
) -> WorkerApplyPayload {
    let temp = worker_temp_dir();
    let in_file = temp.join(format!("{}_in.json", unique_tag("apply", app_id)));
    let out_file = temp.join(format!("{}_out.json", unique_tag("apply", app_id)));

    if let Ok(json) = serde_json::to_string(&changes) {
        let _ = fs::write(&in_file, json);
    }

    let args = vec![
        "--worker-apply".into(),
        app_id.to_string(),
        in_file.to_string_lossy().into_owned(),
        out_file.to_string_lossy().into_owned(),
    ];

    let Ok(mut child) = spawn_self(&args) else {
        let _ = fs::remove_file(&in_file);
        return WorkerApplyPayload {
            ok: false,
            error: Some("Não foi possível iniciar o worker para aplicar conquistas.".into()),
            stored: 0,
            failed: Vec::new(),
        };
    };

    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    let _ = child.kill();

    let result = fs::read_to_string(&out_file)
        .ok()
        .and_then(|s| serde_json::from_str::<WorkerApplyPayload>(&s).ok())
        .unwrap_or(WorkerApplyPayload {
            ok: false,
            error: Some("A Steam não respondeu ao aplicar conquistas.".into()),
            stored: 0,
            failed: Vec::new(),
        });

    let _ = fs::remove_file(&in_file);
    let _ = fs::remove_file(&out_file);
    result
}

pub async fn clear_recent_activity_workers() -> usize {
    let mut children = Vec::new();
    for app_id in ACTIVITY_CLEAR_APPS {
        let args = vec!["--worker-clear".into(), app_id.to_string(), "4".into()];
        if let Ok(child) = spawn_self(&args) {
            children.push(child);
        }
    }

    let deadline = Instant::now() + Duration::from_secs(18);
    let mut successes = 0usize;

    while !children.is_empty() && Instant::now() < deadline {
        let mut i = children.len();
        while i > 0 {
            i -= 1;
            if let Ok(Some(status)) = children[i].try_wait() {
                if status.success() {
                    successes += 1;
                }
                children.remove(i);
            }
        }
        if !children.is_empty() {
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    }

    for mut c in children {
        let _ = c.kill();
    }

    successes
}

pub async fn fetch_global_rarity(app_id: u32) -> std::collections::HashMap<String, f64> {
    let mut map = std::collections::HashMap::new();
    let Ok(client) = crate::steam_auth::build_http_client() else {
        return map;
    };
    let url = format!(
        "https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/?gameid={app_id}"
    );
    let Ok(resp) = client.get(&url).send().await else {
        return map;
    };
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return map;
    };
    if let Some(arr) = json["achievementpercentages"]["achievements"].as_array() {
        for item in arr {
            let Some(name) = item["name"].as_str() else {
                continue;
            };
            let percent = item["percent"]
                .as_f64()
                .or_else(|| item["percent"].as_str().and_then(|s| s.parse::<f64>().ok()));
            if let Some(p) = percent {
                map.insert(name.to_lowercase(), p);
            }
        }
    }
    map
}

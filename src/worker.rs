use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

const PROCESS_SYNCHRONIZE: u32 = 0x0010_0000;

use crate::accounts::SteamAccountService;
use crate::steam_api::{AchievementItem, SteamClient};
use crate::steam_env::SteamEnvironment;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerStatsPayload {
    pub ok: bool,
    pub error: Option<String>,
    pub app_id: u32,
    pub achieved: usize,
    pub total: usize,
    pub achievements: Vec<AchievementItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementChange {
    pub id: String,
    pub achieved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerApplyPayload {
    pub ok: bool,
    pub error: Option<String>,
    pub stored: usize,
    pub failed: Vec<String>,
}

/// Checks if `NextSAM.exe` was invoked in headless CLI/worker mode.
/// Runs BEFORE initializing GUI, Tokio, or WebView2 so workers consume ~2-4 MB RAM and boot in <15ms.
pub fn try_run_cli_or_worker(args: &[String]) -> Option<i32> {
    if args.len() < 2 {
        return None;
    }

    match args[1].as_str() {
        "--switch" => {
            if args.len() < 3 {
                return Some(2);
            }
            let account_name = &args[2];
            let silent = args.iter().any(|a| a.eq_ignore_ascii_case("--silent"));
            let env = SteamEnvironment::detect();
            let svc = SteamAccountService::new(env.install_path);
            match svc.switch_account(account_name, silent) {
                Ok(()) => Some(0),
                Err(_) => Some(1),
            }
        }
        "--worker-stats" => {
            if args.len() < 4 {
                return Some(2);
            }
            let app_id: u32 = args[2].parse().unwrap_or(0);
            let out_path = &args[3];
            Some(run_stats_worker(app_id, out_path))
        }
        "--worker-apply" => {
            if args.len() < 5 {
                return Some(2);
            }
            let app_id: u32 = args[2].parse().unwrap_or(0);
            let in_path = &args[3];
            let out_path = &args[4];
            Some(run_apply_worker(app_id, in_path, out_path))
        }
        "--worker-farm" => {
            if args.len() < 5 {
                return Some(2);
            }
            let app_id: u32 = args[2].parse().unwrap_or(0);
            let state_path = &args[3];
            let parent_pid: u32 = args[4].parse().unwrap_or(0);
            Some(run_farm_worker(app_id, state_path, parent_pid))
        }
        "--worker-clear" => {
            if args.len() < 4 {
                return Some(2);
            }
            let app_id: u32 = args[2].parse().unwrap_or(0);
            let hold_secs: u64 = args[3].parse().unwrap_or(4);
            Some(run_clear_worker(app_id, hold_secs))
        }
        _ => None,
    }
}

fn run_stats_worker(app_id: u32, out_path: &str) -> i32 {
    let payload = match SteamClient::initialize(app_id) {
        Ok(client) => match client.request_and_wait_stats(10_000) {
            Ok(()) => {
                let achievements = client.get_achievements();
                let achieved = achievements.iter().filter(|a| a.achieved).count();
                let total = achievements.len();
                WorkerStatsPayload {
                    ok: true,
                    error: None,
                    app_id,
                    achieved,
                    total,
                    achievements,
                }
            }
            Err(e) => WorkerStatsPayload {
                ok: false,
                error: Some(e),
                app_id,
                achieved: 0,
                total: 0,
                achievements: Vec::new(),
            },
        },
        Err(e) => WorkerStatsPayload {
            ok: false,
            error: Some(e),
            app_id,
            achieved: 0,
            total: 0,
            achievements: Vec::new(),
        },
    };

    if let Ok(json) = serde_json::to_string(&payload) {
        let _ = fs::write(out_path, json);
    }
    if payload.ok { 0 } else { 1 }
}

fn run_apply_worker(app_id: u32, in_path: &str, out_path: &str) -> i32 {
    let changes: Vec<AchievementChange> = fs::read_to_string(in_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let payload = match SteamClient::initialize(app_id) {
        Ok(client) => {
            let _ = client.request_and_wait_stats(10_000);
            let mut stored = 0usize;
            let mut failed = Vec::new();
            for ch in &changes {
                if client.set_achievement(&ch.id, ch.achieved) {
                    stored += 1;
                } else {
                    failed.push(ch.id.clone());
                }
            }
            let store_ok = if stored > 0 {
                let ok = client.store_stats();
                // Pump callbacks briefly so Steam commits StoreStats before pipe closes
                for _ in 0..10 {
                    client.pump_callbacks(|_| {});
                    std::thread::sleep(Duration::from_millis(30));
                }
                ok
            } else {
                true
            };

            if !store_ok {
                WorkerApplyPayload {
                    ok: false,
                    error: Some("A Steam não conseguiu gravar as conquistas.".into()),
                    stored,
                    failed,
                }
            } else if !failed.is_empty() {
                WorkerApplyPayload {
                    ok: false,
                    error: Some("Algumas conquistas protegidas não puderam ser alteradas.".into()),
                    stored,
                    failed,
                }
            } else {
                WorkerApplyPayload {
                    ok: true,
                    error: None,
                    stored,
                    failed,
                }
            }
        }
        Err(e) => WorkerApplyPayload {
            ok: false,
            error: Some(e),
            stored: 0,
            failed: Vec::new(),
        },
    };

    if let Ok(json) = serde_json::to_string(&payload) {
        let _ = fs::write(out_path, json);
    }
    if payload.ok { 0 } else { 1 }
}

fn run_farm_worker(app_id: u32, state_path: &str, parent_pid: u32) -> i32 {
    let client = match SteamClient::initialize(app_id) {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::write(state_path, format!("error:{e}"));
            return 4;
        }
    };

    let _ = fs::write(state_path, "ready");
    let stop_file = format!("{state_path}.stop");
    let stop_path = Path::new(&stop_file);

    let parent_handle = if parent_pid > 0 {
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent_pid) }
    } else {
        std::ptr::null_mut()
    };

    let mut last_parent_check = Instant::now();

    loop {
        client.pump_callbacks(|_| {});

        // Graceful shutdown signal from parent -> triggers clean Steam ReleaseUser/ReleaseSteamPipe!
        if stop_path.exists() {
            let _ = fs::remove_file(stop_path);
            break;
        }

        if last_parent_check.elapsed() >= Duration::from_secs(2) {
            last_parent_check = Instant::now();
            if !parent_handle.is_null() {
                let wait = unsafe { WaitForSingleObject(parent_handle, 0) };
                if wait != WAIT_TIMEOUT {
                    break;
                }
            }
        }

        std::thread::sleep(Duration::from_millis(200));
    }

    if !parent_handle.is_null() {
        unsafe {
            CloseHandle(parent_handle);
        }
    }

    // Explicit drop releases Steam user & pipe cleanly so Steam commits playtime and triggers card drops!
    drop(client);
    0
}

fn run_clear_worker(app_id: u32, hold_secs: u64) -> i32 {
    // Safety guard: only the 3 hidden Steam apps that push recent activity off the profile
    if app_id != 635240 && app_id != 635241 && app_id != 635242 {
        return 66;
    }

    let Ok(client) = SteamClient::initialize(app_id) else {
        return 4;
    };

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(hold_secs.min(15)) {
        client.pump_callbacks(|_| {});
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(client);
    0
}

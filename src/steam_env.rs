use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

use crate::steam_api::SteamClient;
use crate::vdf::VdfValue;

pub const STEAM_ID_BASE: u64 = 76561197960265728;
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub app_id: u32,
    pub name: String,
    pub install_dir: String,
    pub full_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEntry {
    pub app_id: u32,
    pub name: String,
    pub playtime_minutes: i64,
    pub last_played: i64,
    pub installed: bool,
    pub cover_url: String,
    pub hero_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamEnvironment {
    pub install_path: Option<String>,
    pub user_id: u32,
    pub steam_id64: u64,
    pub persona_name: String,
    pub avatar_data_url: Option<String>,
    pub installed_apps: HashMap<u32, InstalledApp>,
}

impl SteamEnvironment {
    pub fn detect() -> Self {
        let install_path = detect_install_path();
        let user_id = read_active_user();
        let steam_id64 = if user_id > 0 { STEAM_ID_BASE + user_id as u64 } else { 0 };
        let persona_name = install_path
            .as_deref()
            .and_then(|p| read_persona_name(p, user_id))
            .unwrap_or_else(|| "Jogador".to_string());

        let avatar_data_url = install_path.as_deref().and_then(|p| {
            if steam_id64 == 0 {
                return None;
            }
            let avatar_path = Path::new(p)
                .join("config")
                .join("avatarcache")
                .join(format!("{steam_id64}.png"));
            load_image_as_data_url(&avatar_path)
        });

        let installed_apps = install_path
            .as_deref()
            .map(read_installed_apps)
            .unwrap_or_default();

        Self {
            install_path,
            user_id,
            steam_id64,
            persona_name,
            avatar_data_url,
            installed_apps,
        }
    }

    pub fn local_config_path(&self) -> Option<PathBuf> {
        let root = self.install_path.as_deref()?;
        if self.user_id == 0 {
            return None;
        }
        Some(
            Path::new(root)
                .join("userdata")
                .join(self.user_id.to_string())
                .join("config")
                .join("localconfig.vdf"),
        )
    }

    /// Loads the user's Steam library from localconfig.vdf + installed appmanifests,
    /// resolving game names via SteamClient (when connected) or installed manifests.
    pub fn load_library(&self, client: Option<&SteamClient>) -> Vec<GameEntry> {
        const EXCLUDED: &[u32] = &[
            0, 7, 228980, 250820, 1070560, 1391110, 1628350, 1826330, 635240, 635241, 635242,
        ];
        let excluded: HashSet<u32> = EXCLUDED.iter().copied().collect();
        let mut games: HashMap<u32, GameEntry> = HashMap::new();

        if let Some(local_cfg_path) = self.local_config_path() {
            if let Some(root) = VdfValue::load(&local_cfg_path) {
                let apps = root
                    .get("UserLocalConfigStore")
                    .and_then(|v| v.get("Software"))
                    .and_then(|v| v.get("Valve"))
                    .and_then(|v| v.get("Steam"))
                    .and_then(|v| v.get("apps"))
                    .and_then(|v| v.as_obj());

                if let Some(entries) = apps {
                    for (app_key, app_val) in entries {
                        let Ok(app_id) = app_key.parse::<u32>() else {
                            continue;
                        };
                        if excluded.contains(&app_id) {
                            continue;
                        }
                        let playtime = app_val.get_i64("Playtime").unwrap_or(0);
                        let last_played = app_val.get_i64("LastPlayed").unwrap_or(0);
                        if playtime <= 0 && last_played <= 0 {
                            continue;
                        }
                        if let Some(entry) = self.build_game_entry(
                            client,
                            app_id,
                            playtime,
                            last_played,
                            None,
                        ) {
                            games.insert(app_id, entry);
                        }
                    }
                }
            }
        }

        for app in self.installed_apps.values() {
            if excluded.contains(&app.app_id) || games.contains_key(&app.app_id) {
                continue;
            }
            if let Some(entry) = self.build_game_entry(
                client,
                app.app_id,
                0,
                0,
                Some(app.name.as_str()),
            ) {
                games.insert(app.app_id, entry);
            }
        }

        let mut list: Vec<GameEntry> = games.into_values().collect();
        list.sort_by(|a, b| {
            b.last_played
                .cmp(&a.last_played)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        list
    }

    fn build_game_entry(
        &self,
        client: Option<&SteamClient>,
        app_id: u32,
        playtime_minutes: i64,
        last_played: i64,
        fallback_name: Option<&str>,
    ) -> Option<GameEntry> {
        let mut name = client.and_then(|c| c.get_app_data(app_id, "name"));
        if name.is_none() {
            name = self
                .installed_apps
                .get(&app_id)
                .map(|a| a.name.clone())
                .or_else(|| fallback_name.map(|s| s.to_string()));
        }
        let name = name?;
        if name.is_empty() || is_tool_or_runtime(&name) {
            return None;
        }
        Some(GameEntry {
            app_id,
            name,
            playtime_minutes,
            last_played,
            installed: self.installed_apps.contains_key(&app_id),
            cover_url: format!(
                "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"
            ),
            hero_url: format!(
                "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_hero.jpg"
            ),
        })
    }

    /// Ultra-fast single-pass SafeMode check:
    /// Enumerates running process executable paths ONCE and checks against installed game directories
    /// of `watched_app_ids`, excluding NextSAM and all active farm worker PIDs.
    /// (Note: we intentionally do NOT check Steam's `RunningAppID` registry key because Steam
    /// sets `RunningAppID` for our own farm workers!)
    pub fn is_any_real_game_running(&self, watched_app_ids: &[u32], farm_pids: &HashSet<u32>) -> bool {
        // Collect installed directory prefixes for watched games
        let roots: Vec<String> = watched_app_ids
            .iter()
            .filter_map(|id| self.installed_apps.get(id))
            .filter_map(|app| app.full_path.as_ref())
            .map(|p| p.to_lowercase())
            .collect();

        if roots.is_empty() {
            return false;
        }

        let own_pid = std::process::id();
        let mut pids = vec![0u32; 2048];
        let mut bytes_returned = 0u32;
        unsafe {
            if EnumProcesses(
                pids.as_mut_ptr(),
                (pids.len() * std::mem::size_of::<u32>()) as u32,
                &mut bytes_returned,
            ) == 0
            {
                return false;
            }
        }
        let count = (bytes_returned as usize) / std::mem::size_of::<u32>();
        let mut name_buf = vec![0u16; 512];

        for &pid in &pids[..count] {
            if pid == 0 || pid == own_pid || farm_pids.contains(&pid) {
                continue;
            }
            unsafe {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if handle.is_null() {
                    continue;
                }
                let mut len = name_buf.len() as u32;
                let ok = QueryFullProcessImageNameW(handle, 0, name_buf.as_mut_ptr(), &mut len);
                CloseHandle(handle);
                if ok != 0 && len > 0 {
                    let path = String::from_utf16_lossy(&name_buf[..len as usize]).to_lowercase();
                    if roots.iter().any(|r| path.starts_with(r)) {
                        return true;
                    }
                }
            }
        }

        false
    }
}

/// Sets the running Steam desktop client's Friends persona status via official Steam protocol.
/// `status`: "online" | "invisible" | "away" | "offline" | "keep"
pub fn set_steam_persona_status(install_path: Option<&str>, status: &str) -> Result<(), String> {
    let uri = match status {
        "online" => "steam://friends/status/online",
        "invisible" => "steam://friends/status/invisible",
        "away" => "steam://friends/status/away",
        "offline" => "steam://friends/status/offline",
        "keep" | "" => return Ok(()),
        other => return Err(format!("Status desconhecido: {other}")),
    };

    // Calling steam.exe directly with the steam:// URI avoids spawning any browser/cmd window
    // and passes the command immediately to the running Steam instance.
    if let Some(dir) = install_path {
        let steam_exe = Path::new(dir).join("steam.exe");
        if steam_exe.exists() {
            Command::new(&steam_exe)
                .arg(uri)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("Falha ao alterar status da Steam: {e}"))?;
            return Ok(());
        }
    }

    // Fallback via cmd start if Steam path wasn't detected
    Command::new("cmd")
        .args(["/C", "start", "", uri])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Falha ao abrir protocolo Steam: {e}"))?;
    Ok(())
}

pub fn load_image_as_data_url(path: &Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let mime = if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else {
        "image/png"
    };
    Some(format!("data:{mime};base64,{b64}"))
}

fn detect_install_path() -> Option<String> {
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") {
        if let Ok(path) = key.get_value::<String, _>("SteamPath") {
            if !path.is_empty() {
                return Some(path.replace('/', "\\"));
            }
        }
    }
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\WOW6432Node\\Valve\\Steam") {
        if let Ok(path) = key.get_value::<String, _>("InstallPath") {
            if !path.is_empty() {
                return Some(path);
            }
        }
    }
    None
}

pub fn read_active_user() -> u32 {
    if let Ok(key) =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam\\ActiveProcess")
    {
        if let Ok(val) = key.get_value::<u32, _>("ActiveUser") {
            return val;
        }
    }
    0
}

fn read_persona_name(steam_path: &str, user_id: u32) -> Option<String> {
    let vdf = VdfValue::load(&Path::new(steam_path).join("config").join("loginusers.vdf"))?;
    let users = vdf.get("users")?.as_obj()?;

    if user_id > 0 {
        let target = (STEAM_ID_BASE + user_id as u64).to_string();
        for (id, node) in users {
            if id == &target {
                if let Some(name) = node.get_str("PersonaName") {
                    if !name.is_empty() {
                        return Some(name.to_string());
                    }
                }
            }
        }
    }

    for (_, node) in users {
        if node.get_bool("MostRecent") {
            if let Some(name) = node.get_str("PersonaName") {
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

fn read_installed_apps(steam_path: &str) -> HashMap<u32, InstalledApp> {
    let mut libraries = vec![steam_path.to_string()];

    let lib_vdf_path = Path::new(steam_path)
        .join("steamapps")
        .join("libraryfolders.vdf");
    if let Some(vdf) = VdfValue::load(&lib_vdf_path) {
        if let Some(entries) = vdf.get("libraryfolders").and_then(|v| v.as_obj()) {
            for (_, child) in entries {
                if let Some(p) = child.get_str("path") {
                    let clean = p.replace("\\\\", "\\");
                    if !clean.is_empty()
                        && !libraries.iter().any(|x| x.eq_ignore_ascii_case(&clean))
                    {
                        libraries.push(clean);
                    }
                }
            }
        }
    }

    let mut installed = HashMap::new();
    for lib in libraries {
        let steamapps = Path::new(&lib).join("steamapps");
        let Ok(read_dir) = fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let file_name = entry.file_name();
            let name_str = file_name.to_string_lossy();
            if !name_str.starts_with("appmanifest_") || !name_str.ends_with(".acf") {
                continue;
            }
            let Some(vdf) = VdfValue::load(&entry.path()) else {
                continue;
            };
            let Some(state) = vdf.get("AppState") else {
                continue;
            };
            let app_id_opt = state
                .get_str("appid")
                .and_then(|s| s.parse::<u32>().ok())
                .or_else(|| {
                    name_str
                        .strip_prefix("appmanifest_")
                        .and_then(|s| s.strip_suffix(".acf"))
                        .and_then(|s| s.parse::<u32>().ok())
                });
            let Some(app_id) = app_id_opt else {
                continue;
            };
            let app_name = state.get_str("name").unwrap_or("").to_string();
            let install_dir = state.get_str("installdir").unwrap_or("").to_string();
            let full_path = if install_dir.is_empty() {
                None
            } else {
                Some(
                    steamapps
                        .join("common")
                        .join(&install_dir)
                        .to_string_lossy()
                        .into_owned(),
                )
            };
            installed.insert(
                app_id,
                InstalledApp {
                    app_id,
                    name: app_name,
                    install_dir,
                    full_path,
                },
            );
        }
    }
    installed
}

fn is_tool_or_runtime(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with("steam ")
        || lower.contains("redistributable")
        || lower.contains("proton")
        || lower.contains("steamworks")
        || lower.contains("dedicated server")
        || lower == "steamvr"
}

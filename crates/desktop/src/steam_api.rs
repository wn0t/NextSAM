use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::time::{Duration, Instant};

use libloading::Library;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

pub const CALLBACK_USER_STATS_RECEIVED: i32 = 1101;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CallbackMessage {
    pub user: i32,
    pub id: i32,
    pub param_ptr: *mut u8,
    pub param_size: i32,
}

#[repr(C, packed)]
#[derive(Debug, Clone, Copy)]
pub struct UserStatsReceived {
    pub game_id: u64,
    pub result: i32,
    pub steam_id_user: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AchievementItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub hidden: bool,
    pub achieved: bool,
    pub unlock_time: u32,
    pub icon: String,
}

type FnCreateInterface = unsafe extern "C" fn(*const c_char, *mut c_int) -> *mut c_void;
type FnGetCallback = unsafe extern "C" fn(i32, *mut CallbackMessage, *mut i32) -> bool;
type FnFreeLastCallback = unsafe extern "C" fn(i32) -> bool;

// Helper to read a function pointer at slot `idx` of a C++ vtable.
#[inline]
unsafe fn vtable_fn(obj: *mut c_void, idx: usize) -> *const c_void {
    let vtable = *(obj as *const *const *const c_void);
    *vtable.add(idx)
}

pub struct SteamClient {
    _lib: Library,
    get_callback: FnGetCallback,
    free_last_callback: FnFreeLastCallback,
    client_ptr: *mut c_void,
    pipe: i32,
    user: i32,
    steam_user: *mut c_void,
    steam_user_stats: *mut c_void,
    steam_utils: *mut c_void,
    steam_apps001: *mut c_void,
    #[allow(dead_code)]
    steam_apps008: *mut c_void,
}

// ISteamClient018 vtable indices (matches NextSAM.API/Interfaces/ISteamClient018.cs)
const IDX_CLIENT_CREATE_PIPE: usize = 0;
const IDX_CLIENT_RELEASE_PIPE: usize = 1;
const IDX_CLIENT_CONNECT_GLOBAL_USER: usize = 2;
const IDX_CLIENT_RELEASE_USER: usize = 4;
const IDX_CLIENT_GET_USER: usize = 5;
const IDX_CLIENT_GET_UTILS: usize = 9;
const IDX_CLIENT_GET_USER_STATS: usize = 13;
const IDX_CLIENT_GET_APPS: usize = 15;

// ISteamUser012 vtable indices
#[allow(dead_code)]
const IDX_USER_LOGGED_ON: usize = 1;
const IDX_USER_GET_STEAM_ID: usize = 2;

// ISteamUtils005 vtable indices
const IDX_UTILS_GET_APP_ID: usize = 9;

// ISteamApps001 vtable indices
const IDX_APPS001_GET_APP_DATA: usize = 0;

// ISteamApps008 vtable indices
#[allow(dead_code)]
const IDX_APPS008_IS_SUBSCRIBED_APP: usize = 6;

// ISteamUserStats013 vtable indices
const IDX_STATS_SET_ACHIEVEMENT: usize = 6;
const IDX_STATS_CLEAR_ACHIEVEMENT: usize = 7;
const IDX_STATS_GET_ACHIEVEMENT_AND_UNLOCK_TIME: usize = 8;
const IDX_STATS_STORE_STATS: usize = 9;
const IDX_STATS_GET_DISPLAY_ATTR: usize = 11;
const IDX_STATS_GET_NUM_ACHIEVEMENTS: usize = 13;
const IDX_STATS_GET_ACHIEVEMENT_NAME: usize = 14;
const IDX_STATS_REQUEST_USER_STATS: usize = 15;
const IDX_STATS_RESET_ALL_STATS: usize = 20;

pub fn get_steam_install_path_for_dll() -> Option<String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok(key) = hklm.open_subkey("SOFTWARE\\WOW6432Node\\Valve\\Steam") {
        if let Ok(path) = key.get_value::<String, _>("InstallPath") {
            if !path.is_empty() {
                return Some(path);
            }
        }
    }
    if let Ok(key) = hklm.open_subkey("SOFTWARE\\Valve\\Steam") {
        if let Ok(path) = key.get_value::<String, _>("InstallPath") {
            if !path.is_empty() {
                return Some(path);
            }
        }
    }
    if let Ok(key) = RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Valve\\Steam")
    {
        if let Ok(path) = key.get_value::<String, _>("SteamPath") {
            if !path.is_empty() {
                return Some(path.replace('/', "\\"));
            }
        }
    }
    None
}

fn add_dll_search_dir(dir: &str) {
    use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;
    let wide: Vec<u16> = dir.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
}

impl SteamClient {
    /// Connects to the running Steam client via `steamclient64.dll`.
    /// Passing `app_id > 0` binds this process to that Steam AppID (for achievements, hour farm, or card farm).
    pub fn initialize(app_id: u32) -> Result<Self, String> {
        let steam_dir = get_steam_install_path_for_dll()
            .ok_or_else(|| "Pasta de instalação da Steam não encontrada.".to_string())?;

        if app_id > 0 {
            let id_str = app_id.to_string();
            std::env::set_var("SteamAppId", &id_str);
            std::env::set_var("SteamGameId", &id_str);
        }

        let dll_path = Path::new(&steam_dir).join("steamclient64.dll");
        if !dll_path.exists() {
            return Err(format!(
                "steamclient64.dll não encontrada em {}",
                dll_path.display()
            ));
        }

        add_dll_search_dir(&steam_dir);

        unsafe {
            let lib = Library::new(&dll_path)
                .map_err(|e| format!("Falha ao carregar steamclient64.dll: {e}"))?;

            let create_interface: FnCreateInterface = *lib
                .get::<FnCreateInterface>(b"CreateInterface\0")
                .map_err(|e| format!("CreateInterface ausente: {e}"))?;
            let get_callback: FnGetCallback = *lib
                .get::<FnGetCallback>(b"Steam_BGetCallback\0")
                .map_err(|e| format!("Steam_BGetCallback ausente: {e}"))?;
            let free_last_callback: FnFreeLastCallback = *lib
                .get::<FnFreeLastCallback>(b"Steam_FreeLastCallback\0")
                .map_err(|e| format!("Steam_FreeLastCallback ausente: {e}"))?;

            let ver = CString::new("SteamClient018").unwrap();
            let mut rc: c_int = 0;
            let client_ptr = create_interface(ver.as_ptr(), &mut rc);
            if client_ptr.is_null() {
                return Err("Falha ao criar interface SteamClient018.".into());
            }

            let f_create_pipe: unsafe extern "system" fn(*mut c_void) -> i32 =
                std::mem::transmute(vtable_fn(client_ptr, IDX_CLIENT_CREATE_PIPE));
            let pipe = f_create_pipe(client_ptr);
            if pipe == 0 {
                return Err("Steam não está aberta ou recusou a criação do pipe.".into());
            }

            let f_connect_user: unsafe extern "system" fn(*mut c_void, i32) -> i32 =
                std::mem::transmute(vtable_fn(client_ptr, IDX_CLIENT_CONNECT_GLOBAL_USER));
            let user = f_connect_user(client_ptr, pipe);
            if user == 0 {
                let f_rel_pipe: unsafe extern "system" fn(*mut c_void, i32) -> bool =
                    std::mem::transmute(vtable_fn(client_ptr, IDX_CLIENT_RELEASE_PIPE));
                f_rel_pipe(client_ptr, pipe);
                return Err("Não foi possível conectar ao usuário ativo da Steam.".into());
            }

            let f_get_utils: unsafe extern "system" fn(*mut c_void, i32, *const c_char) -> *mut c_void =
                std::mem::transmute(vtable_fn(client_ptr, IDX_CLIENT_GET_UTILS));
            let f_get_user: unsafe extern "system" fn(*mut c_void, i32, i32, *const c_char) -> *mut c_void =
                std::mem::transmute(vtable_fn(client_ptr, IDX_CLIENT_GET_USER));
            let f_get_stats: unsafe extern "system" fn(*mut c_void, i32, i32, *const c_char) -> *mut c_void =
                std::mem::transmute(vtable_fn(client_ptr, IDX_CLIENT_GET_USER_STATS));
            let f_get_apps: unsafe extern "system" fn(*mut c_void, i32, i32, *const c_char) -> *mut c_void =
                std::mem::transmute(vtable_fn(client_ptr, IDX_CLIENT_GET_APPS));

            let utils_ver = CString::new("SteamUtils005").unwrap();
            let steam_utils = f_get_utils(client_ptr, pipe, utils_ver.as_ptr());

            let user_ver = CString::new("SteamUser012").unwrap();
            let steam_user = f_get_user(client_ptr, user, pipe, user_ver.as_ptr());

            let stats_ver = CString::new("STEAMUSERSTATS_INTERFACE_VERSION013").unwrap();
            let steam_user_stats = f_get_stats(client_ptr, user, pipe, stats_ver.as_ptr());

            let apps1_ver = CString::new("STEAMAPPS_INTERFACE_VERSION001").unwrap();
            let steam_apps001 = f_get_apps(client_ptr, user, pipe, apps1_ver.as_ptr());

            let apps8_ver = CString::new("STEAMAPPS_INTERFACE_VERSION008").unwrap();
            let steam_apps008 = f_get_apps(client_ptr, user, pipe, apps8_ver.as_ptr());

            let client = Self {
                _lib: lib,
                get_callback,
                free_last_callback,
                client_ptr,
                pipe,
                user,
                steam_user,
                steam_user_stats,
                steam_utils,
                steam_apps001,
                steam_apps008,
            };

            if app_id > 0 {
                let bound = client.get_app_id();
                if bound != app_id {
                    return Err(format!(
                        "AppID divergente (esperado {app_id}, Steam retornou {bound}). Verifique se você possui o jogo."
                    ));
                }
            }

            Ok(client)
        }
    }

    pub fn get_app_id(&self) -> u32 {
        if self.steam_utils.is_null() {
            return 0;
        }
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(vtable_fn(self.steam_utils, IDX_UTILS_GET_APP_ID));
            f(self.steam_utils)
        }
    }

    #[allow(dead_code)]
    pub fn is_logged_on(&self) -> bool {
        if self.steam_user.is_null() {
            return false;
        }
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> bool =
                std::mem::transmute(vtable_fn(self.steam_user, IDX_USER_LOGGED_ON));
            f(self.steam_user)
        }
    }

    pub fn get_steam_id(&self) -> u64 {
        if self.steam_user.is_null() {
            return 0;
        }
        unsafe {
            // MSVC x64 returns non-POD CSteamID via hidden out-pointer in RDX.
            let f: unsafe extern "system" fn(*mut c_void, *mut u64) -> *mut u64 =
                std::mem::transmute(vtable_fn(self.steam_user, IDX_USER_GET_STEAM_ID));
            let mut steam_id: u64 = 0;
            f(self.steam_user, &mut steam_id);
            steam_id
        }
    }

    pub fn get_app_data(&self, app_id: u32, key: &str) -> Option<String> {
        if self.steam_apps001.is_null() {
            return None;
        }
        let c_key = CString::new(key).ok()?;
        let mut buf = vec![0u8; 1024];
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void, u32, *const c_char, *mut c_char, i32) -> i32 =
                std::mem::transmute(vtable_fn(self.steam_apps001, IDX_APPS001_GET_APP_DATA));
            let len = f(
                self.steam_apps001,
                app_id,
                c_key.as_ptr(),
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as i32,
            );
            if len <= 0 {
                return None;
            }
            let cstr = CStr::from_ptr(buf.as_ptr() as *const c_char);
            let s = cstr.to_string_lossy().trim().to_string();
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
    }

    #[allow(dead_code)]
    pub fn is_subscribed_app(&self, app_id: u32) -> bool {
        if self.steam_apps008.is_null() {
            return false;
        }
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void, u32) -> bool =
                std::mem::transmute(vtable_fn(self.steam_apps008, IDX_APPS008_IS_SUBSCRIBED_APP));
            f(self.steam_apps008, app_id)
        }
    }

    pub fn pump_callbacks<F>(&self, mut on_msg: F)
    where
        F: FnMut(&CallbackMessage),
    {
        unsafe {
            let mut msg = CallbackMessage {
                user: 0,
                id: 0,
                param_ptr: std::ptr::null_mut(),
                param_size: 0,
            };
            let mut call: i32 = 0;
            while (self.get_callback)(self.pipe, &mut msg, &mut call) {
                on_msg(&msg);
                (self.free_last_callback)(self.pipe);
            }
        }
    }

    pub fn request_and_wait_stats(&self, timeout_ms: u64) -> Result<(), String> {
        if self.steam_user_stats.is_null() {
            return Err("Interface ISteamUserStats indisponível.".into());
        }
        let steam_id = self.get_steam_id();
        unsafe {
            let f_req: unsafe extern "system" fn(*mut c_void, u64) -> u64 =
                std::mem::transmute(vtable_fn(self.steam_user_stats, IDX_STATS_REQUEST_USER_STATS));
            f_req(self.steam_user_stats, steam_id);
        }

        let start = Instant::now();
        let mut received = false;
        let mut result_code = 0i32;

        while start.elapsed() < Duration::from_millis(timeout_ms) {
            self.pump_callbacks(|msg| {
                if msg.id == CALLBACK_USER_STATS_RECEIVED && !msg.param_ptr.is_null() {
                    unsafe {
                        let data = std::ptr::read_unaligned(msg.param_ptr as *const UserStatsReceived);
                        result_code = data.result;
                        received = true;
                    }
                }
            });
            if received {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        // Allow Steam client caches to settle
        for _ in 0..8 {
            self.pump_callbacks(|_| {});
            std::thread::sleep(Duration::from_millis(15));
        }

        if received && result_code != 1 {
            return Err(format!("A Steam recusou as estatísticas deste jogo (código {result_code})."));
        }
        Ok(())
    }

    pub fn get_achievements(&self) -> Vec<AchievementItem> {
        if self.steam_user_stats.is_null() {
            return Vec::new();
        }
        unsafe {
            let f_num: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(vtable_fn(self.steam_user_stats, IDX_STATS_GET_NUM_ACHIEVEMENTS));
            let f_name: unsafe extern "system" fn(*mut c_void, u32) -> *const c_char =
                std::mem::transmute(vtable_fn(self.steam_user_stats, IDX_STATS_GET_ACHIEVEMENT_NAME));
            let f_get: unsafe extern "system" fn(*mut c_void, *const c_char, *mut bool, *mut u32) -> bool =
                std::mem::transmute(vtable_fn(self.steam_user_stats, IDX_STATS_GET_ACHIEVEMENT_AND_UNLOCK_TIME));
            let f_attr: unsafe extern "system" fn(*mut c_void, *const c_char, *const c_char) -> *const c_char =
                std::mem::transmute(vtable_fn(self.steam_user_stats, IDX_STATS_GET_DISPLAY_ATTR));

            let key_name = CString::new("name").unwrap();
            let key_desc = CString::new("desc").unwrap();
            let key_hidden = CString::new("hidden").unwrap();
            let key_icon = CString::new("icon").unwrap();

            let count = f_num(self.steam_user_stats);
            let mut items = Vec::with_capacity(count as usize);

            for i in 0..count {
                let raw_id = f_name(self.steam_user_stats, i);
                if raw_id.is_null() {
                    continue;
                }
                let id = CStr::from_ptr(raw_id).to_string_lossy().to_string();
                if id.is_empty() {
                    continue;
                }

                let mut achieved = false;
                let mut unlock_time = 0u32;
                if !f_get(self.steam_user_stats, raw_id, &mut achieved, &mut unlock_time) {
                    continue;
                }

                let read_attr = |k: &CString| -> String {
                    let p = f_attr(self.steam_user_stats, raw_id, k.as_ptr());
                    if p.is_null() {
                        String::new()
                    } else {
                        CStr::from_ptr(p).to_string_lossy().to_string()
                    }
                };

                let mut name = read_attr(&key_name);
                if name.is_empty() {
                    name = id.clone();
                }
                let desc = read_attr(&key_desc);
                let hidden = read_attr(&key_hidden) == "1";
                let icon = read_attr(&key_icon);

                items.push(AchievementItem {
                    id,
                    name,
                    description: desc,
                    hidden,
                    achieved,
                    unlock_time,
                    icon,
                });
            }

            items
        }
    }

    pub fn set_achievement(&self, id: &str, state: bool) -> bool {
        if self.steam_user_stats.is_null() {
            return false;
        }
        let Ok(c_id) = CString::new(id) else {
            return false;
        };
        unsafe {
            let idx = if state {
                IDX_STATS_SET_ACHIEVEMENT
            } else {
                IDX_STATS_CLEAR_ACHIEVEMENT
            };
            let f: unsafe extern "system" fn(*mut c_void, *const c_char) -> bool =
                std::mem::transmute(vtable_fn(self.steam_user_stats, idx));
            f(self.steam_user_stats, c_id.as_ptr())
        }
    }

    pub fn store_stats(&self) -> bool {
        if self.steam_user_stats.is_null() {
            return false;
        }
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> bool =
                std::mem::transmute(vtable_fn(self.steam_user_stats, IDX_STATS_STORE_STATS));
            f(self.steam_user_stats)
        }
    }

    #[allow(dead_code)]
    pub fn reset_all_stats(&self, achievements_too: bool) -> bool {
        if self.steam_user_stats.is_null() {
            return false;
        }
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void, bool) -> bool =
                std::mem::transmute(vtable_fn(self.steam_user_stats, IDX_STATS_RESET_ALL_STATS));
            f(self.steam_user_stats, achievements_too)
        }
    }
}

impl Drop for SteamClient {
    fn drop(&mut self) {
        if !self.client_ptr.is_null() && self.pipe > 0 {
            unsafe {
                if self.user > 0 {
                    let f_rel_user: unsafe extern "system" fn(*mut c_void, i32, i32) =
                        std::mem::transmute(vtable_fn(self.client_ptr, IDX_CLIENT_RELEASE_USER));
                    f_rel_user(self.client_ptr, self.pipe, self.user);
                    self.user = 0;
                }
                let f_rel_pipe: unsafe extern "system" fn(*mut c_void, i32) -> bool =
                    std::mem::transmute(vtable_fn(self.client_ptr, IDX_CLIENT_RELEASE_PIPE));
                f_rel_pipe(self.client_ptr, self.pipe);
                self.pipe = 0;
            }
        }
    }
}

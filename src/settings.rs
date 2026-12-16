use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_target_hours")]
    pub farm_target_hours: f64,
    #[serde(default = "default_daily_limit")]
    pub farm_daily_limit_hours: f64,
    #[serde(default = "default_true")]
    pub safe_mode: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_lang")]
    pub language: String,
    #[serde(default)]
    pub farm_usage_date: String,
    #[serde(default)]
    pub farm_usage_seconds: f64,
    /// "online" | "invisible" | "keep"
    #[serde(default = "default_farm_status")]
    pub farm_persona_status: String,
    /// Restore Steam status back to "online" when farming stops (when using "invisible")
    #[serde(default = "default_true")]
    pub restore_online_after_farm: bool,
    /// Card farming mode: "smart" | "solo" | "batch_under_2h"
    #[serde(default = "default_card_mode")]
    pub card_farm_mode: String,
    /// Playtime threshold in hours before switching from batch boost to solo drop mode
    #[serde(default = "default_card_threshold")]
    pub card_threshold_hours: f64,
    /// Minutes between drop checks / fast-drop pulses in solo mode
    #[serde(default = "default_card_check_minutes")]
    pub card_check_minutes: u64,
    /// Blacklisted AppIDs skipped by Card Farm
    #[serde(default)]
    pub card_blacklist: Vec<u32>,
}

fn default_target_hours() -> f64 { 2.0 }
fn default_daily_limit() -> f64 { 8.0 }
fn default_true() -> bool { true }
fn default_theme() -> String { "oled".to_string() }
fn default_lang() -> String { "pt-BR".to_string() }
fn default_farm_status() -> String { "invisible".to_string() }
fn default_card_mode() -> String { "smart".to_string() }
fn default_card_threshold() -> f64 { 2.0 }
fn default_card_check_minutes() -> u64 { 10 }

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            farm_target_hours: default_target_hours(),
            farm_daily_limit_hours: default_daily_limit(),
            safe_mode: true,
            theme: default_theme(),
            language: default_lang(),
            farm_usage_date: String::new(),
            farm_usage_seconds: 0.0,
            farm_persona_status: default_farm_status(),
            restore_online_after_farm: true,
            card_farm_mode: default_card_mode(),
            card_threshold_hours: default_card_threshold(),
            card_check_minutes: default_card_check_minutes(),
            card_blacklist: Vec::new(),
        }
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let dir = base.join("NextSAM");
    let _ = fs::create_dir_all(&dir);
    dir
}

#[allow(dead_code)]
pub fn cache_dir() -> PathBuf {
    let dir = data_dir().join("cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn icons_dir() -> PathBuf {
    let dir = data_dir().join("icons");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn auth_path() -> PathBuf {
    data_dir().join("steam_auth.dpapi")
}

pub fn load_settings() -> AppSettings {
    let path = settings_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(mut s) = serde_json::from_str::<AppSettings>(&text) {
            // Normalize legacy C# theme values
            if s.theme.eq_ignore_ascii_case("OledDark") {
                s.theme = "oled".into();
            } else if s.theme.eq_ignore_ascii_case("CleanLight") {
                s.theme = "light".into();
            }
            if s.language.is_empty() {
                s.language = "pt-BR".into();
            }
            return s;
        }
    }
    AppSettings::default()
}

pub fn save_settings(settings: &AppSettings) {
    let path = settings_path();
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(path, json);
    }
}

/// Encrypts bytes using Windows DPAPI (CurrentUser scope — only decryptable by this Windows user).
pub fn dpapi_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = CryptProtectData(
            &mut input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        );
        if ok == 0 {
            return Err("Falha ao criptografar credenciais via DPAPI.".into());
        }
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        LocalFree(output.pbData as *mut _);
        Ok(result)
    }
}

/// Decrypts bytes encrypted with `dpapi_encrypt`.
pub fn dpapi_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = CryptUnprotectData(
            &mut input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        );
        if ok == 0 {
            return Err("Falha ao descriptografar credenciais via DPAPI.".into());
        }
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        LocalFree(output.pbData as *mut _);
        Ok(result)
    }
}

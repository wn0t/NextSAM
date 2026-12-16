use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
use winreg::RegKey;

use crate::settings::icons_dir;
use crate::steam_env::{load_image_as_data_url, read_active_user, STEAM_ID_BASE};
use crate::vdf::VdfValue;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamAccount {
    pub steam_id64: String,
    pub account_name: String,
    pub persona_name: String,
    pub display_name: String,
    pub initials: String,
    pub most_recent: bool,
    pub is_active: bool,
    pub timestamp: i64,
    pub avatar_path: String,
    pub avatar_data_url: Option<String>,
}

pub struct SteamAccountService {
    steam_path: Option<String>,
}

impl SteamAccountService {
    pub fn new(steam_path: Option<String>) -> Self {
        Self { steam_path }
    }

    fn login_users_path(&self) -> Option<PathBuf> {
        Some(Path::new(self.steam_path.as_deref()?).join("config").join("loginusers.vdf"))
    }

    fn steam_exe_path(&self) -> Option<PathBuf> {
        Some(Path::new(self.steam_path.as_deref()?).join("steam.exe"))
    }

    pub fn read_accounts(&self) -> Vec<SteamAccount> {
        let Some(steam_path) = self.steam_path.as_deref() else {
            return Vec::new();
        };
        let Some(vdf_path) = self.login_users_path() else {
            return Vec::new();
        };
        let Some(root) = VdfValue::load(&vdf_path) else {
            return Vec::new();
        };
        let Some(users) = root.get("users").and_then(|v| v.as_obj()) else {
            return Vec::new();
        };

        let active_uid = read_active_user();
        let active_id64 = if active_uid > 0 {
            Some((STEAM_ID_BASE + active_uid as u64).to_string())
        } else {
            None
        };

        let mut accounts = Vec::new();
        for (id_str, node) in users {
            if id_str.parse::<u64>().is_err() {
                continue;
            }
            let account_name = node.get_str("AccountName").unwrap_or("").to_string();
            let persona_name = node.get_str("PersonaName").unwrap_or("").to_string();
            let display_name = if persona_name.trim().is_empty() {
                account_name.clone()
            } else {
                persona_name.clone()
            };
            let most_recent = node.get_bool("MostRecent");
            let timestamp = node.get_i64("Timestamp").unwrap_or(0);
            let avatar_path = Path::new(steam_path)
                .join("config")
                .join("avatarcache")
                .join(format!("{id_str}.png"));
            let avatar_data_url = load_image_as_data_url(&avatar_path);

            let is_active = active_id64
                .as_deref()
                .map(|aid| aid == id_str.as_str())
                .unwrap_or(false);

            accounts.push(SteamAccount {
                steam_id64: id_str.clone(),
                account_name,
                persona_name,
                initials: compute_initials(&display_name),
                display_name,
                most_recent,
                is_active,
                timestamp,
                avatar_path: avatar_path.to_string_lossy().into_owned(),
                avatar_data_url,
            });
        }

        if !accounts.iter().any(|a| a.is_active) {
            if let Some(mr) = accounts.iter_mut().find(|a| a.most_recent) {
                mr.is_active = true;
            }
        }

        accounts.sort_by(|a, b| {
            b.is_active
                .cmp(&a.is_active)
                .then_with(|| b.timestamp.cmp(&a.timestamp))
        });

        accounts
    }

    pub fn switch_account(&self, account_name: &str, silent: bool) -> Result<(), String> {
        if account_name.trim().is_empty() {
            return Err("Informe o nome da conta.".into());
        }
        let steam_path = self
            .steam_path
            .as_deref()
            .ok_or_else(|| "Instalação da Steam não encontrada.".to_string())?;
        let steam_exe = self
            .steam_exe_path()
            .filter(|p| p.exists())
            .ok_or_else(|| "steam.exe não encontrado.".to_string())?;

        let accounts = self.read_accounts();
        let target = accounts
            .iter()
            .find(|a| a.account_name.eq_ignore_ascii_case(account_name))
            .ok_or_else(|| format!("Conta \"{account_name}\" não encontrada no loginusers.vdf."))?;

        // 1. Close Steam cleanly
        let _ = Command::new(&steam_exe)
            .arg("-shutdown")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        std::thread::sleep(Duration::from_millis(1200));

        // Ensure steam.exe and steamwebhelper.exe are fully terminated
        for proc_name in ["steam.exe", "steamwebhelper.exe"] {
            let _ = Command::new("taskkill")
                .args(["/F", "/IM", proc_name])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
        std::thread::sleep(Duration::from_millis(600));

        // 2. Write Registry AutoLoginUser & RememberPassword
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey_with_flags("Software\\Valve\\Steam", KEY_WRITE)
            .map_err(|e| format!("Falha ao gravar no Registro do Windows: {e}"))?;
        key.set_value("AutoLoginUser", &target.account_name)
            .map_err(|e| format!("Falha ao definir AutoLoginUser: {e}"))?;
        key.set_value("RememberPassword", &1u32)
            .map_err(|e| format!("Falha ao definir RememberPassword: {e}"))?;

        // 3. Update MostRecent flag in loginusers.vdf
        let _ = self.mark_most_recent(&target.steam_id64);

        // 4. Relaunch Steam
        let mut cmd = Command::new(&steam_exe);
        cmd.current_dir(steam_path);
        if silent {
            cmd.arg("-silent");
        }
        cmd.spawn()
            .map_err(|e| format!("Falha ao reiniciar a Steam: {e}"))?;

        Ok(())
    }

    fn mark_most_recent(&self, target_id64: &str) -> Result<(), String> {
        let path = self
            .login_users_path()
            .ok_or_else(|| "loginusers.vdf ausente.".to_string())?;
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;

        let block_re = Regex::new(r#"(?s)("(\d{17})"\s*\{)(.*?)(\})"#).unwrap();
        let mr_re = Regex::new(r#"(?i)("MostRecent"\s*)"[01]""#).unwrap();

        let updated = block_re.replace_all(&text, |caps: &regex::Captures| {
            let prefix = &caps[1];
            let id = &caps[2];
            let body = &caps[3];
            let suffix = &caps[4];
            let val = if id == target_id64 { "1" } else { "0" };
            let new_body = mr_re.replace_all(body, format!("${{1}}\"{val}\""));
            format!("{prefix}{new_body}{suffix}")
        });

        fs::write(&path, updated.as_bytes()).map_err(|e| e.to_string())
    }
}

/// Converts a PNG avatar directly into a valid Windows Vista/10/11 `.ico` file
/// (PNG-encoded ICO frame: 6-byte ICONDIR + 16-byte ICONDIRENTRY + raw PNG bytes!).
pub fn create_ico_from_png(png_path: &Path, steam_id64: &str) -> Option<PathBuf> {
    if !png_path.exists() {
        return None;
    }
    let png_bytes = fs::read(png_path).ok()?;
    if png_bytes.len() < 24 || &png_bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }

    // Read PNG width/height from IHDR chunk (bytes 16..24, big-endian)
    let w = u32::from_be_bytes([png_bytes[16], png_bytes[17], png_bytes[18], png_bytes[19]]);
    let h = u32::from_be_bytes([png_bytes[20], png_bytes[21], png_bytes[22], png_bytes[23]]);
    let bw = if w >= 256 { 0u8 } else { w as u8 };
    let bh = if h >= 256 { 0u8 } else { h as u8 };

    let mut ico = Vec::with_capacity(22 + png_bytes.len());
    // ICONDIR (6 bytes)
    ico.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // Type = ICO
    ico.extend_from_slice(&1u16.to_le_bytes()); // Count = 1
    // ICONDIRENTRY (16 bytes)
    ico.push(bw);
    ico.push(bh);
    ico.push(0); // ColorCount
    ico.push(0); // Reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // Planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // BitCount
    ico.extend_from_slice(&(png_bytes.len() as u32).to_le_bytes()); // BytesInRes
    ico.extend_from_slice(&22u32.to_le_bytes()); // ImageOffset
    // Raw PNG payload
    ico.extend_from_slice(&png_bytes);

    let out_path = icons_dir().join(format!("{steam_id64}.ico"));
    fs::write(&out_path, &ico).ok()?;
    Some(out_path)
}

/// Creates a `.lnk` Desktop shortcut pointing to `NextSAM.exe --switch "<AccountName>"` with the account's avatar icon.
pub fn create_desktop_shortcut(account: &SteamAccount) -> Result<String, String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Não foi possível localizar o executável atual: {e}"))?;
    let exe_dir = exe_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_string_lossy()
        .into_owned();
    let exe_str = exe_path.to_string_lossy().into_owned();

    let desktop = std::env::var("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Desktop"))
        .map_err(|_| "Pasta Área de Trabalho não encontrada.".to_string())?;

    let safe_name: String = account
        .display_name
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let file_name = format!("Steam - {}.lnk", safe_name.trim());
    let shortcut_path = desktop.join(&file_name);

    let ico_path = create_ico_from_png(Path::new(&account.avatar_path), &account.steam_id64)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("{exe_str},0"));

    // Escape single quotes for PowerShell WScript.Shell COM call
    let esc = |s: &str| s.replace('\'', "''");
    let args = format!("--switch \"{}\"", account.account_name);
    let desc = format!("Entrar na Steam como {}", account.display_name);

    let ps_script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.Arguments = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.Description = '{}'; \
         $s.IconLocation = '{}'; \
         $s.Save()",
        esc(&shortcut_path.to_string_lossy()),
        esc(&exe_str),
        esc(&args),
        esc(&exe_dir),
        esc(&desc),
        esc(&ico_path)
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &ps_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Falha ao executar criação do atalho: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Não foi possível criar o atalho: {}", stderr.trim()));
    }

    Ok(file_name)
}

fn compute_initials(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "?".into();
    }
    let parts: Vec<&str> = trimmed
        .split(|c: char| c.is_whitespace() || matches!(c, '_' | '.' | '-'))
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 2 {
        let a = parts[0].chars().next().unwrap_or('?');
        let b = parts[1].chars().next().unwrap_or('?');
        format!("{a}{b}").to_uppercase()
    } else {
        trimmed.chars().take(2).collect::<String>().to_uppercase()
    }
}

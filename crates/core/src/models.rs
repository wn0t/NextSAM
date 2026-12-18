use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub const ACTIVITY_CLEAR_APPS: [u32; 3] = [635240, 635241, 635242];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_target_hours")]
    pub farm_target_hours: f64,
    #[serde(default = "default_daily_limit")]
    pub farm_daily_limit_hours: f64,
    /// When false, Hour Booster runs infinitely without session/daily limits.
    #[serde(default = "default_true")]
    pub safe_mode: bool,
    /// Independent toggle: automatically pause farm when playing a real game on PC and
    /// resume with safe backoff when the game closes — works even with Safe Mode OFF!
    #[serde(default = "default_true")]
    pub auto_pause_resume: bool,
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
    /// Persisted Hour Booster selection keyed by SteamID64 string (or "default")
    #[serde(default)]
    pub saved_hours_apps: HashMap<String, Vec<u32>>,
    /// Custom non-Steam game camouflage while idling
    #[serde(default)]
    pub custom_game_enabled: bool,
    #[serde(default)]
    pub custom_game_name: String,
    /// Lifetime accumulated hours farmed using NextSAM (checkpointed every 60s!)
    #[serde(default)]
    pub total_farmed_seconds: f64,
    #[serde(default)]
    pub total_farmed_by_account: HashMap<String, f64>,
    #[serde(default)]
    pub last_session_seconds: u64,
    #[serde(default)]
    pub last_session_games_count: usize,
    #[serde(default)]
    pub last_session_ended_at: i64,
    #[serde(default)]
    pub total_cards_dropped_lifetime: u32,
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
            auto_pause_resume: true,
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
            saved_hours_apps: HashMap::new(),
            custom_game_enabled: false,
            custom_game_name: String::new(),
            total_farmed_seconds: 0.0,
            total_farmed_by_account: HashMap::new(),
            last_session_seconds: 0,
            last_session_games_count: 0,
            last_session_ended_at: 0,
            total_cards_dropped_lifetime: 0,
        }
    }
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

impl GameEntry {
    pub fn from_basic(app_id: u32, name: String, playtime_minutes: i64, last_played: i64, installed: bool) -> Self {
        Self {
            app_id,
            name,
            playtime_minutes,
            last_played,
            installed,
            cover_url: format!(
                "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"
            ),
            hero_url: format!(
                "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_hero.jpg"
            ),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FarmLogEntry {
    pub time: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoursFarmSnapshot {
    pub active: bool,
    pub elapsed_secs: u64,
    pub active_app_ids: Vec<u32>,
    pub selected_count: usize,
    pub active_count: usize,
    pub daily_used_secs: f64,
    pub persona_status: String,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub pause_reason: Option<String>,
    #[serde(default)]
    pub sleep_timer_remaining_secs: Option<u64>,
    #[serde(default)]
    pub infinite_mode: bool,
    #[serde(default)]
    pub custom_game_name: Option<String>,
    #[serde(default)]
    pub total_farmed_secs: f64,
    #[serde(default)]
    pub reconnect_count: u32,
    #[serde(default)]
    pub network_type: String,
    #[serde(default)]
    pub last_heartbeat_ago_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardFarmSnapshot {
    pub active: bool,
    pub phase: String,
    pub active_app_ids: Vec<u32>,
    pub active_game_names: Vec<String>,
    pub elapsed_secs: u64,
    pub next_check_in_secs: u64,
    pub cards_dropped_session: u32,
    pub total_cards_remaining: u32,
    pub games_remaining: usize,
    pub persona_status: String,
    pub logs: Vec<FarmLogEntry>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub pause_reason: Option<String>,
    #[serde(default)]
    pub sleep_timer_remaining_secs: Option<u64>,
    #[serde(default)]
    pub reconnect_count: u32,
    #[serde(default)]
    pub network_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamWebSession {
    pub steam_id64: u64,
    pub account_name: String,
    #[serde(default)]
    pub persona_name: String,
    pub session_id: String,
    pub steam_login_secure: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub avatar_hash: String,
    #[serde(default)]
    pub avatar_url: String,
}

impl SteamWebSession {
    pub fn cookie_header(&self) -> String {
        format!(
            "sessionid={}; steamLoginSecure={}; Steam_Language=english; timezoneOffset=0,0",
            self.session_id, self.steam_login_secure
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CmAchievementItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub achieved: bool,
    pub hidden: bool,
    pub icon: String,
    pub permission: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CmAchievementChange {
    pub id: String,
    pub achieved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamProfileSummary {
    pub persona_name: String,
    pub avatar_url: String,
}

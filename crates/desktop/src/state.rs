use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Local;
use nextsam_core::card_farm::{check_single_game_drops, scan_all_badge_drops, BadgeDropGame};
use nextsam_core::models::{
    AppSettings, CardFarmSnapshot, FarmLogEntry, GameEntry, HoursFarmSnapshot, SteamWebSession,
};
use nextsam_core::steam_auth::{
    begin_credentials_auth, begin_qr_auth, login_with_cookies, poll_auth_session,
    submit_steam_guard_code,
};
use nextsam_core::steam_cm::{CmEvent, SteamCmSession};
use tokio::sync::{mpsc, watch};

use crate::accounts::{create_desktop_shortcut, SteamAccount, SteamAccountService};
use crate::farm_manager::{
    apply_achievements_worker, clear_recent_activity_workers, collect_worker_pids,
    fetch_achievements_worker, fetch_global_rarity, start_farm_workers, FarmWorkerHandle,
};
use crate::settings::{
    clear_saved_session, load_saved_session, load_settings, save_session, save_settings,
    save_settings_checked,
};
use crate::steam_api::SteamClient;
use crate::steam_env::{set_steam_persona_status, SteamEnvironment};
use crate::worker::AchievementChange;

pub type EventSink = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

struct RunningHoursFarm {
    stop_tx: watch::Sender<bool>,
}

struct RunningCardFarm {
    stop_tx: watch::Sender<bool>,
    check_now_tx: watch::Sender<u64>,
}

pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub env: Mutex<SteamEnvironment>,
    pub steam_connected: Mutex<bool>,
    pub steam_error: Mutex<Option<String>>,
    pub library: Mutex<Vec<GameEntry>>,
    pub web_session: Mutex<Option<SteamWebSession>>,
    pub badge_games: Mutex<Vec<BadgeDropGame>>,
    pub card_logs: Mutex<Vec<FarmLogEntry>>,
    pub hours_snapshot: Mutex<HoursFarmSnapshot>,
    pub card_snapshot: Mutex<CardFarmSnapshot>,
    hours_handle: Mutex<Option<RunningHoursFarm>>,
    card_handle: Mutex<Option<RunningCardFarm>>,
    sleep_deadline: Mutex<Option<Instant>>,
    pub sink: Mutex<Option<EventSink>>,
}

impl AppState {
    pub fn new() -> Arc<Self> {
        let mut settings = load_settings();
        ensure_usage_day(&mut settings);
        let env = SteamEnvironment::detect();
        let web_session = load_saved_session();
        let persona = settings.farm_persona_status.clone();
        let daily_used = settings.farm_usage_seconds;
        let total_farmed = settings.total_farmed_seconds;
        let infinite = !settings.safe_mode;

        Arc::new(Self {
            settings: Mutex::new(settings),
            env: Mutex::new(env),
            steam_connected: Mutex::new(false),
            steam_error: Mutex::new(None),
            library: Mutex::new(Vec::new()),
            web_session: Mutex::new(web_session),
            badge_games: Mutex::new(Vec::new()),
            card_logs: Mutex::new(Vec::new()),
            hours_snapshot: Mutex::new(HoursFarmSnapshot {
                active: false,
                elapsed_secs: 0,
                active_app_ids: Vec::new(),
                selected_count: 0,
                active_count: 0,
                daily_used_secs: daily_used,
                persona_status: persona.clone(),
                paused: false,
                pause_reason: None,
                sleep_timer_remaining_secs: None,
                infinite_mode: infinite,
                custom_game_name: None,
                total_farmed_secs: total_farmed,
                reconnect_count: 0,
                network_type: "Desktop".into(),
                last_heartbeat_ago_secs: 0,
            }),
            card_snapshot: Mutex::new(CardFarmSnapshot {
                active: false,
                phase: "idle".into(),
                active_app_ids: Vec::new(),
                active_game_names: Vec::new(),
                elapsed_secs: 0,
                next_check_in_secs: 0,
                cards_dropped_session: 0,
                total_cards_remaining: 0,
                games_remaining: 0,
                persona_status: persona,
                logs: Vec::new(),
                paused: false,
                pause_reason: None,
                sleep_timer_remaining_secs: None,
                reconnect_count: 0,
                network_type: "Desktop".into(),
            }),
            hours_handle: Mutex::new(None),
            card_handle: Mutex::new(None),
            sleep_deadline: Mutex::new(None),
            sink: Mutex::new(None),
        })
    }

    fn sleep_remaining_secs(&self) -> Option<u64> {
        let dl = (*self.sleep_deadline.lock().unwrap())?;
        Some(dl.saturating_duration_since(Instant::now()).as_secs())
    }

    fn sleep_expired(&self) -> bool {
        if let Some(dl) = *self.sleep_deadline.lock().unwrap() {
            Instant::now() >= dl
        } else {
            false
        }
    }

    fn current_account_key(&self) -> String {
        let sid = self.env.lock().unwrap().steam_id64;
        if sid > 0 {
            sid.to_string()
        } else if let Some(s) = self.web_session.lock().unwrap().as_ref() {
            s.steam_id64.to_string()
        } else {
            "default".to_string()
        }
    }

    pub fn set_sink(&self, sink: EventSink) {
        *self.sink.lock().unwrap() = Some(sink);
    }

    pub fn emit(&self, event: &str, payload: serde_json::Value) {
        if let Some(sink) = self.sink.lock().unwrap().as_ref() {
            sink(event, payload);
        }
    }

    pub fn push_card_log(&self, level: &str, message: impl Into<String>) {
        let entry = FarmLogEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message: message.into(),
        };
        let mut logs = self.card_logs.lock().unwrap();
        logs.push(entry);
        if logs.len() > 60 {
            let drain = logs.len() - 60;
            logs.drain(0..drain);
        }
        let cloned = logs.clone();
        drop(logs);

        let mut snap = self.card_snapshot.lock().unwrap();
        snap.logs = cloned;
        let out = snap.clone();
        drop(snap);
        self.emit("cardFarmUpdate", serde_json::to_value(out).unwrap_or_default());
    }

    pub fn stop_all_farms(&self) {
        self.stop_hours_farm();
        self.stop_card_farm();
    }

    pub fn stop_hours_farm(&self) {
        if let Some(h) = self.hours_handle.lock().unwrap().take() {
            let _ = h.stop_tx.send(true);
        }
    }

    pub fn stop_card_farm(&self) {
        if let Some(h) = self.card_handle.lock().unwrap().take() {
            let _ = h.stop_tx.send(true);
        }
    }

    pub fn trigger_card_check_now(&self) {
        if let Some(h) = self.card_handle.lock().unwrap().as_ref() {
            let next = *h.check_now_tx.borrow() + 1;
            let _ = h.check_now_tx.send(next);
        }
    }

    /// Bootstraps environment, Steam connection, library, accounts, settings & auth state.
    pub async fn sync_all(self: &Arc<Self>) -> serde_json::Value {
        let state = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let env = SteamEnvironment::detect();
            let (connected, err_msg, games) = match SteamClient::initialize(0) {
                Ok(client) => {
                    let games = env.load_library(Some(&client));
                    (true, None, games)
                }
                Err(e) => {
                    let games = env.load_library(None);
                    (false, Some(e), games)
                }
            };

            let svc = SteamAccountService::new(env.install_path.clone());
            let accounts = svc.read_accounts();

            *state.env.lock().unwrap() = env.clone();
            *state.steam_connected.lock().unwrap() = connected;
            *state.steam_error.lock().unwrap() = err_msg.clone();
            *state.library.lock().unwrap() = games.clone();

            let mut settings = state.settings.lock().unwrap().clone();
            ensure_usage_day(&mut settings);
            *state.settings.lock().unwrap() = settings.clone();

            let web_auth = state.web_session.lock().unwrap().as_ref().map(|s| {
                serde_json::json!({
                    "authenticated": true,
                    "steamId64": s.steam_id64.to_string(),
                    "accountName": s.account_name,
                })
            }).unwrap_or_else(|| serde_json::json!({ "authenticated": false }));

            let badge_games = state.badge_games.lock().unwrap().clone();
            let hours_snap = state.hours_snapshot.lock().unwrap().clone();
            let card_snap = state.card_snapshot.lock().unwrap().clone();

            let account_key = state.current_account_key();
            serde_json::json!({
                "platform": "desktop",
                "connected": connected,
                "connectionError": err_msg,
                "accountKey": account_key,
                "env": env,
                "games": games,
                "accounts": accounts,
                "settings": settings,
                "webAuth": web_auth,
                "badgeGames": badge_games,
                "hoursFarm": hours_snap,
                "cardFarm": card_snap,
            })
        })
        .await
        .unwrap_or_else(|e| serde_json::json!({ "error": e.to_string() }))
    }

    pub async fn handle_rpc(self: Arc<Self>, method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
        match method {
            "init" | "sync" => {
                if method == "sync" {
                    self.stop_all_farms();
                }
                Ok(self.sync_all().await)
            }

            "saveSettings" => {
                let incoming: AppSettings = serde_json::from_value(params)
                    .map_err(|e| format!("Configurações inválidas: {e}"))?;
                let mut cur = self.settings.lock().unwrap();
                cur.farm_target_hours = incoming.farm_target_hours.clamp(0.1, 24.0);
                cur.farm_daily_limit_hours = incoming.farm_daily_limit_hours.clamp(0.5, 24.0);
                cur.safe_mode = incoming.safe_mode;
                cur.auto_pause_resume = incoming.auto_pause_resume;
                cur.theme = if incoming.theme == "light" { "light".into() } else { "oled".into() };
                cur.language = if incoming.language == "en-US" { "en-US".into() } else { "pt-BR".into() };
                cur.farm_persona_status = incoming.farm_persona_status;
                cur.restore_online_after_farm = incoming.restore_online_after_farm;
                cur.card_farm_mode = incoming.card_farm_mode;
                cur.card_threshold_hours = incoming.card_threshold_hours.clamp(0.5, 5.0);
                cur.card_check_minutes = incoming.card_check_minutes.clamp(3, 30);
                cur.custom_game_enabled = incoming.custom_game_enabled;
                cur.custom_game_name = incoming.custom_game_name;
                ensure_usage_day(&mut cur);
                save_settings_checked(&cur)?;
                Ok(serde_json::to_value(cur.clone()).unwrap_or_default())
            }

            "setPersonaStatus" => {
                let status = params["status"].as_str().unwrap_or("online").to_string();
                let install = self.env.lock().unwrap().install_path.clone();
                set_steam_persona_status(install.as_deref(), &status)?;
                Ok(serde_json::json!({ "ok": true, "status": status }))
            }

            "getAchievements" => {
                let app_id = params["appId"].as_u64().ok_or("appId ausente")? as u32;
                self.stop_hours_farm();
                self.stop_card_farm();
                let (stats, rarity) = tokio::join!(
                    fetch_achievements_worker(app_id),
                    fetch_global_rarity(app_id)
                );
                Ok(serde_json::json!({
                    "ok": stats.ok,
                    "error": stats.error,
                    "appId": stats.app_id,
                    "achieved": stats.achieved,
                    "total": stats.total,
                    "achievements": stats.achievements,
                    "rarity": rarity,
                }))
            }

            "applyAchievements" => {
                let app_id = params["appId"].as_u64().ok_or("appId ausente")? as u32;
                let changes: Vec<AchievementChange> =
                    serde_json::from_value(params["changes"].clone())
                        .map_err(|e| format!("Alterações inválidas: {e}"))?;
                self.stop_hours_farm();
                self.stop_card_farm();
                let res = apply_achievements_worker(app_id, changes).await;
                Ok(serde_json::to_value(res).unwrap_or_default())
            }

            "clearActivity" => {
                self.stop_hours_farm();
                self.stop_card_farm();
                let successes = clear_recent_activity_workers().await;
                Ok(serde_json::json!({ "successes": successes, "total": 3 }))
            }

            "getAccounts" => {
                let install = self.env.lock().unwrap().install_path.clone();
                let accounts = tokio::task::spawn_blocking(move || {
                    SteamAccountService::new(install).read_accounts()
                })
                .await
                .unwrap_or_default();
                Ok(serde_json::to_value(accounts).unwrap_or_default())
            }

            "switchAccount" => {
                let account_name = params["accountName"]
                    .as_str()
                    .ok_or("accountName ausente")?
                    .to_string();
                let silent = params["silent"].as_bool().unwrap_or(false);
                self.stop_all_farms();
                let install = self.env.lock().unwrap().install_path.clone();
                tokio::task::spawn_blocking(move || {
                    SteamAccountService::new(install).switch_account(&account_name, silent)
                })
                .await
                .map_err(|e| e.to_string())??;
                Ok(serde_json::json!({ "ok": true }))
            }

            "createShortcut" => {
                let account: SteamAccount = serde_json::from_value(params["account"].clone())
                    .map_err(|e| format!("Conta inválida: {e}"))?;
                let file_name = tokio::task::spawn_blocking(move || create_desktop_shortcut(&account))
                    .await
                    .map_err(|e| e.to_string())??;
                Ok(serde_json::json!({ "ok": true, "fileName": file_name }))
            }

            // ===================== HOURS FARM =====================
            "saveHoursSelection" => {
                let app_ids: Vec<u32> = serde_json::from_value::<Vec<u32>>(params["appIds"].clone())
                    .unwrap_or_default()
                    .into_iter()
                    .take(32)
                    .collect();
                let key = self.current_account_key();
                let mut s = self.settings.lock().unwrap();
                s.saved_hours_apps.insert(key.clone(), app_ids.clone());
                save_settings_checked(&s)?;
                Ok(serde_json::json!({
                    "ok": true,
                    "accountKey": key,
                    "appIds": app_ids,
                    "savedHoursApps": s.saved_hours_apps,
                }))
            }

            "setSleepTimer" => {
                let minutes = params["minutes"].as_u64().unwrap_or(0);
                if minutes == 0 {
                    *self.sleep_deadline.lock().unwrap() = None;
                } else {
                    let secs = (minutes.min(1440)) * 60;
                    *self.sleep_deadline.lock().unwrap() =
                        Some(Instant::now() + Duration::from_secs(secs));
                }
                let rem = self.sleep_remaining_secs();
                {
                    let mut hs = self.hours_snapshot.lock().unwrap();
                    hs.sleep_timer_remaining_secs = rem;
                    let out = hs.clone();
                    drop(hs);
                    self.emit("hoursFarmUpdate", serde_json::to_value(out).unwrap_or_default());
                }
                {
                    let mut cs = self.card_snapshot.lock().unwrap();
                    cs.sleep_timer_remaining_secs = rem;
                    let out = cs.clone();
                    drop(cs);
                    self.emit("cardFarmUpdate", serde_json::to_value(out).unwrap_or_default());
                }
                Ok(serde_json::json!({ "ok": true, "remainingSecs": rem }))
            }

            "startHoursFarm" => {
                let app_ids: Vec<u32> = serde_json::from_value(params["appIds"].clone())
                    .unwrap_or_default();
                let persona_override = params["personaStatus"].as_str().map(|s| s.to_string());
                let custom_enabled = params["customGameEnabled"].as_bool();
                let custom_name = params["customGameName"].as_str().map(|s| s.to_string());
                self.start_hours_farm(app_ids, persona_override, custom_enabled, custom_name).await
            }

            "stopHoursFarm" => {
                *self.sleep_deadline.lock().unwrap() = None;
                self.stop_hours_farm();
                Ok(serde_json::json!({ "ok": true }))
            }

            "resetFarmStats" => {
                let mut s = self.settings.lock().unwrap();
                s.total_farmed_seconds = 0.0;
                s.total_farmed_by_account.clear();
                s.last_session_seconds = 0;
                s.last_session_games_count = 0;
                s.last_session_ended_at = 0;
                save_settings(&s);
                let mut hs = self.hours_snapshot.lock().unwrap();
                hs.total_farmed_secs = 0.0;
                Ok(serde_json::to_value(s.clone()).unwrap_or_default())
            }

            // ===================== STEAM WEB AUTH (QR + CREDENTIALS + COOKIES) =====================
            "beginQrAuth" => {
                let qr = begin_qr_auth("NextSAM (Windows)").await?;
                Ok(serde_json::to_value(qr).unwrap_or_default())
            }

            "beginCredentialsAuth" => {
                let user = params["username"].as_str().unwrap_or("");
                let pass = params["password"].as_str().unwrap_or("");
                let res = begin_credentials_auth(user, pass, "NextSAM (Windows)").await?;
                Ok(serde_json::to_value(res).unwrap_or_default())
            }

            "submitSteamGuard" => {
                let cid = params["clientId"].as_str().ok_or("clientId ausente")?;
                let sid = params["steamId64"].as_str().ok_or("steamId64 ausente")?;
                let code = params["code"].as_str().unwrap_or("");
                let ctype = params["codeType"].as_str().unwrap_or("device_code");
                submit_steam_guard_code(cid, sid, code, ctype).await?;
                Ok(serde_json::json!({ "ok": true }))
            }

            "pollQrAuth" | "pollAuth" => {
                let cid = params["clientId"].as_str().ok_or("clientId ausente")?;
                let rid = params["requestId"].as_str().ok_or("requestId ausente")?;
                let res = poll_auth_session(cid, rid).await?;
                if let Some(ref sess) = res.session {
                    save_session(sess)?;
                    *self.web_session.lock().unwrap() = Some(sess.clone());
                }
                Ok(serde_json::json!({
                    "status": res.status,
                    "newClientId": res.new_client_id,
                    "newChallengeUrl": res.new_challenge_url,
                    "newQrSvg": res.new_qr_svg,
                    "steamId64": res.session.as_ref().map(|s| s.steam_id64.to_string()),
                    "accountName": res.session.as_ref().map(|s| s.account_name.clone()),
                    "error": res.error,
                }))
            }

            "loginWithCookies" => {
                let sls = params["steamLoginSecure"].as_str().unwrap_or("");
                let sid = params["sessionId"].as_str().unwrap_or("");
                let session = login_with_cookies(sls, sid).await?;
                save_session(&session)?;
                *self.web_session.lock().unwrap() = Some(session.clone());
                Ok(serde_json::json!({
                    "ok": true,
                    "steamId64": session.steam_id64.to_string(),
                    "accountName": session.account_name,
                }))
            }

            "logoutWebAuth" => {
                self.stop_card_farm();
                clear_saved_session();
                *self.web_session.lock().unwrap() = None;
                self.badge_games.lock().unwrap().clear();
                Ok(serde_json::json!({ "ok": true }))
            }

            // ===================== CARD FARMING =====================
            "scanCardDrops" => {
                let session = self
                    .web_session
                    .lock()
                    .unwrap()
                    .clone()
                    .ok_or_else(|| "Faça login com QR Code ou cookies da Steam primeiro.".to_string())?;
                let scan = scan_all_badge_drops(&session).await?;
                *self.badge_games.lock().unwrap() = scan.games.clone();
                {
                    let mut snap = self.card_snapshot.lock().unwrap();
                    snap.total_cards_remaining = scan.total_cards_remaining;
                    snap.games_remaining = scan.games.len();
                }
                Ok(serde_json::to_value(scan).unwrap_or_default())
            }

            "startCardFarm" => {
                let only_app_id = params["onlyAppId"].as_u64().map(|v| v as u32);
                let persona_override = params["personaStatus"].as_str().map(|s| s.to_string());
                self.start_card_farm(only_app_id, persona_override).await
            }

            "stopCardFarm" => {
                self.stop_card_farm();
                Ok(serde_json::json!({ "ok": true }))
            }

            "checkCardsNow" => {
                self.trigger_card_check_now();
                Ok(serde_json::json!({ "ok": true }))
            }

            "toggleCardBlacklist" => {
                let app_id = params["appId"].as_u64().ok_or("appId ausente")? as u32;
                let mut settings = self.settings.lock().unwrap();
                if let Some(pos) = settings.card_blacklist.iter().position(|&id| id == app_id) {
                    settings.card_blacklist.remove(pos);
                } else {
                    settings.card_blacklist.push(app_id);
                }
                save_settings(&settings);
                Ok(serde_json::json!({ "blacklist": settings.card_blacklist }))
            }

            _ => Err(format!("Método desconhecido: {method}")),
        }
    }

    async fn start_hours_farm(
        self: &Arc<Self>,
        app_ids: Vec<u32>,
        persona_override: Option<String>,
        custom_enabled_override: Option<bool>,
        custom_name_override: Option<String>,
    ) -> Result<serde_json::Value, String> {
        self.stop_all_farms();

        let account_key = self.current_account_key();
        let target_ids: Vec<u32> = app_ids.into_iter().take(32).collect();

        let (settings, env) = {
            let mut s = self.settings.lock().unwrap();
            ensure_usage_day(&mut s);
            if let Some(ref p) = persona_override {
                s.farm_persona_status = p.clone();
            }
            if let Some(en) = custom_enabled_override {
                s.custom_game_enabled = en;
            }
            if let Some(ref nm) = custom_name_override {
                s.custom_game_name = nm.trim().to_string();
            }
            if !target_ids.is_empty() {
                s.saved_hours_apps.insert(account_key, target_ids.clone());
            }
            save_settings(&s);
            (s.clone(), self.env.lock().unwrap().clone())
        };

        let active_custom_name = if settings.custom_game_enabled && !settings.custom_game_name.trim().is_empty() {
            Some(settings.custom_game_name.trim().to_string())
        } else {
            None
        };

        if target_ids.is_empty() && active_custom_name.is_none() {
            return Err("Selecione pelo menos um jogo ou ative um Nome de Jogo Customizado.".into());
        }

        // Item 2: Only enforce daily/session limits when Safe Mode is ENABLED!
        if settings.safe_mode {
            let remaining_daily = settings.farm_daily_limit_hours * 3600.0 - settings.farm_usage_seconds;
            if remaining_daily <= 0.0 {
                return Err("Limite diário do Modo Seguro atingido. Desative o Modo Seguro para farm infinito.".into());
            }
        }

        if settings.auto_pause_resume && !target_ids.is_empty() && env.is_any_real_game_running(&target_ids, &HashSet::new()) {
            return Err("Auto-Pause ativo: feche o jogo aberto antes de iniciar o farm.".into());
        }

        // Apply Online / Invisible status BEFORE spawning game workers!
        let desired_status = settings.farm_persona_status.clone();
        if desired_status == "invisible" || desired_status == "online" {
            let _ = set_steam_persona_status(env.install_path.as_deref(), &desired_status);
            tokio::time::sleep(Duration::from_millis(900)).await;
        }

        // Item 4: Optional Non-Steam Custom Game via Steam3 CM WebSocket (if web session has refresh_token)
        let mut custom_cm: Option<Arc<SteamCmSession>> = None;
        if let Some(ref cname) = active_custom_name {
            let sess_opt = self.web_session.lock().unwrap().clone();
            if let Some(sess) = sess_opt {
                if !sess.refresh_token.is_empty() {
                    let (ev_tx, _ev_rx) = mpsc::unbounded_channel::<CmEvent>();
                    if let Ok((cm, _, _)) = SteamCmSession::connect_and_logon(
                        &sess.account_name,
                        &sess.refresh_token,
                        ev_tx,
                    )
                    .await
                    {
                        if desired_status == "invisible" || desired_status == "online" {
                            let _ = cm.set_persona_state(&desired_status);
                        }
                        let _ = cm.play_games_with_custom(&[], Some(cname));
                        custom_cm = Some(cm);
                    }
                }
            }
            if custom_cm.is_none() && target_ids.is_empty() {
                return Err("Para usar Nome de Jogo Customizado no PC, faça login na aba Cartas (QR Code ou Steam Guard) primeiro.".into());
            }
        }

        let workers = if !target_ids.is_empty() {
            start_farm_workers(&target_ids).await
        } else {
            Vec::new()
        };
        if workers.is_empty() && custom_cm.is_none() {
            return Err("Não foi possível iniciar o farm. Verifique se a Steam está aberta e conectada.".into());
        }

        let active_ids: Vec<u32> = workers.iter().map(|w| w.app_id).collect();
        let selected_count = target_ids.len().max(if custom_cm.is_some() { 1 } else { 0 });
        let active_count = active_ids.len().max(if custom_cm.is_some() { 1 } else { 0 });

        let (stop_tx, mut stop_rx) = watch::channel(false);
        *self.hours_handle.lock().unwrap() = Some(RunningHoursFarm { stop_tx });

        let state = Arc::clone(self);
        let saved_target_ids = target_ids.clone();
        let saved_custom_name = active_custom_name.clone();
        let acc_key_for_stats = self.current_account_key();
        tokio::spawn(async move {
            let mut workers = workers;
            let mut active_secs = 0u64;
            let mut flushed_secs = 0u64;
            let mut last_game_check = Instant::now();
            let mut paused_by_game = false;
            let mut game_closed_since: Option<Instant> = None;
            let stop_reason: String;

            loop {
                if !paused_by_game {
                    workers.retain_mut(|w| w.is_running());
                }
                let cur_ids: Vec<u32> = workers.iter().map(|w| w.app_id).collect();
                let cur_settings = state.settings.lock().unwrap().clone();
                let infinite_mode = !cur_settings.safe_mode;

                let unflushed = active_secs.saturating_sub(flushed_secs) as f64;
                let daily_used = cur_settings.farm_usage_seconds + unflushed;
                let total_farmed_live = cur_settings.total_farmed_seconds + unflushed;
                let sleep_rem = state.sleep_remaining_secs();

                // Periodic 60s checkpoint so farmed hours are never lost even on sudden shutdown
                if active_secs >= flushed_secs + 60 {
                    let delta = (active_secs - flushed_secs) as f64;
                    flushed_secs = active_secs;
                    let mut s = state.settings.lock().unwrap();
                    ensure_usage_day(&mut s);
                    s.farm_usage_seconds += delta;
                    s.total_farmed_seconds += delta;
                    *s.total_farmed_by_account.entry(acc_key_for_stats.clone()).or_insert(0.0) += delta;
                    s.last_session_seconds = active_secs;
                    s.last_session_games_count = selected_count;
                    s.last_session_ended_at = Local::now().timestamp();
                    save_settings(&s);
                }

                let pause_reason = if paused_by_game {
                    if let Some(since) = game_closed_since {
                        let wait_left = 12u64.saturating_sub(since.elapsed().as_secs());
                        Some(format!("Jogo fechado — retomando em {wait_left}s..."))
                    } else {
                        Some("Pausado automaticamente enquanto você joga no PC".into())
                    }
                } else {
                    None
                };

                let snap = HoursFarmSnapshot {
                    active: true,
                    elapsed_secs: active_secs,
                    active_app_ids: if paused_by_game { Vec::new() } else { cur_ids.clone() },
                    selected_count,
                    active_count: if paused_by_game {
                        0
                    } else {
                        cur_ids.len().max(if custom_cm.is_some() { 1 } else { 0 })
                    },
                    daily_used_secs: daily_used,
                    persona_status: desired_status.clone(),
                    paused: paused_by_game,
                    pause_reason,
                    sleep_timer_remaining_secs: sleep_rem,
                    infinite_mode,
                    custom_game_name: if custom_cm.is_some() {
                        saved_custom_name.clone()
                    } else {
                        None
                    },
                    total_farmed_secs: total_farmed_live,
                    reconnect_count: 0,
                    network_type: "Desktop".into(),
                    last_heartbeat_ago_secs: 0,
                };
                *state.hours_snapshot.lock().unwrap() = snap.clone();
                state.emit("hoursFarmUpdate", serde_json::to_value(snap).unwrap_or_default());

                if !paused_by_game && workers.is_empty() && custom_cm.is_none() {
                    stop_reason = "Todas as sessões de farm foram encerradas.".into();
                    break;
                }

                // Item 8: Sleep Timer works even with Safe Mode OFF!
                if state.sleep_expired() {
                    *state.sleep_deadline.lock().unwrap() = None;
                    stop_reason = "Sleep Timer concluído! Farm encerrado automaticamente.".into();
                    break;
                }

                // Item 2: Session & daily limits ONLY apply when Safe Mode is ON!
                if cur_settings.safe_mode {
                    if cur_settings.farm_target_hours > 0.0
                        && active_secs as f64 >= cur_settings.farm_target_hours * 3600.0
                    {
                        stop_reason = "Meta da sessão atingida! Farm encerrado.".into();
                        break;
                    }
                    if cur_settings.farm_usage_seconds + active_secs as f64
                        >= cur_settings.farm_daily_limit_hours * 3600.0
                    {
                        stop_reason = "Limite diário de farm atingido! Farm encerrado.".into();
                        break;
                    }
                }

                // Item 3: Independent Auto-Pause & Auto-Resume monitor (works even with Safe Mode OFF!)
                if cur_settings.auto_pause_resume && !saved_target_ids.is_empty() && last_game_check.elapsed() >= Duration::from_secs(5) {
                    last_game_check = Instant::now();
                    let pids = collect_worker_pids(&workers);
                    let env_clone = state.env.lock().unwrap().clone();
                    let ids_clone = saved_target_ids.clone();
                    let running = tokio::task::spawn_blocking(move || {
                        env_clone.is_any_real_game_running(&ids_clone, &pids)
                    })
                    .await
                    .unwrap_or(false);

                    if running && !paused_by_game {
                        paused_by_game = true;
                        game_closed_since = None;
                        for mut w in workers.drain(..) {
                            w.stop_gracefully();
                        }
                        if let Some(ref cm) = custom_cm {
                            let _ = cm.play_games(&[]);
                        }
                        state.emit(
                            "toast",
                            serde_json::json!({ "message": "Jogo detectado no PC — farm pausado (retomará ao fechar)." }),
                        );
                    } else if !running && paused_by_game {
                        let since = *game_closed_since.get_or_insert_with(Instant::now);
                        if since.elapsed() >= Duration::from_secs(12) {
                            let restarted = start_farm_workers(&saved_target_ids).await;
                            if !restarted.is_empty() {
                                workers = restarted;
                                if let (Some(ref cm), Some(ref cname)) = (&custom_cm, &saved_custom_name) {
                                    let _ = cm.play_games_with_custom(&[], Some(cname));
                                }
                                paused_by_game = false;
                                game_closed_since = None;
                                state.emit(
                                    "toast",
                                    serde_json::json!({ "message": "Jogo fechado — Hour Booster retomado automaticamente!" }),
                                );
                            }
                        }
                    } else if running && paused_by_game {
                        game_closed_since = None;
                    }
                }

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {
                        if !paused_by_game {
                            active_secs += 1;
                        }
                    }
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            stop_reason = "Farm de horas interrompido.".into();
                            break;
                        }
                    }
                }
            }

            // Stop all workers & optional custom CM cleanly
            for mut w in workers {
                w.stop_gracefully();
            }
            if let Some(cm) = custom_cm {
                cm.disconnect().await;
            }
            *state.sleep_deadline.lock().unwrap() = None;

            // Persist remaining unflushed daily + lifetime usage
            let remaining_delta = active_secs.saturating_sub(flushed_secs) as f64;
            let (restore_online, install_path, final_daily, final_total, final_inf) = {
                let mut s = state.settings.lock().unwrap();
                ensure_usage_day(&mut s);
                s.farm_usage_seconds += remaining_delta;
                s.total_farmed_seconds += remaining_delta;
                *s.total_farmed_by_account.entry(acc_key_for_stats.clone()).or_insert(0.0) += remaining_delta;
                if active_secs > 0 {
                    s.last_session_seconds = active_secs;
                    s.last_session_games_count = selected_count;
                    s.last_session_ended_at = Local::now().timestamp();
                }
                save_settings(&s);
                let install = state.env.lock().unwrap().install_path.clone();
                (
                    s.restore_online_after_farm && desired_status == "invisible",
                    install,
                    s.farm_usage_seconds,
                    s.total_farmed_seconds,
                    !s.safe_mode,
                )
            };

            if restore_online {
                let _ = set_steam_persona_status(install_path.as_deref(), "online");
            }

            let final_snap = HoursFarmSnapshot {
                active: false,
                elapsed_secs: 0,
                active_app_ids: Vec::new(),
                selected_count,
                active_count: 0,
                daily_used_secs: final_daily,
                persona_status: desired_status,
                paused: false,
                pause_reason: None,
                sleep_timer_remaining_secs: None,
                infinite_mode: final_inf,
                custom_game_name: None,
                total_farmed_secs: final_total,
                reconnect_count: 0,
                network_type: "Desktop".into(),
                last_heartbeat_ago_secs: 0,
            };
            *state.hours_snapshot.lock().unwrap() = final_snap.clone();
            state.hours_handle.lock().unwrap().take();
            state.emit("hoursFarmUpdate", serde_json::to_value(final_snap).unwrap_or_default());
            state.emit("toast", serde_json::json!({ "message": stop_reason }));
        });

        Ok(serde_json::json!({
            "ok": true,
            "started": active_count,
            "requested": selected_count,
        }))
    }

    async fn start_card_farm(
        self: &Arc<Self>,
        only_app_id: Option<u32>,
        persona_override: Option<String>,
    ) -> Result<serde_json::Value, String> {
        self.stop_all_farms();

        let session = self
            .web_session
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "Faça login na Steam (QR Code ou cookies) para iniciar o farm de cartas.".to_string())?;

        let (settings, env) = {
            let mut s = self.settings.lock().unwrap();
            if let Some(ref p) = persona_override {
                s.farm_persona_status = p.clone();
                save_settings(&s);
            }
            (s.clone(), self.env.lock().unwrap().clone())
        };

        // Ensure we have an up-to-date list of games with remaining drops
        let mut initial_games = self.badge_games.lock().unwrap().clone();
        if initial_games.is_empty() {
            let scan = scan_all_badge_drops(&session).await?;
            initial_games = scan.games;
            *self.badge_games.lock().unwrap() = initial_games.clone();
        }

        let eligible_count = initial_games
            .iter()
            .filter(|g| g.drops_remaining > 0)
            .filter(|g| !settings.card_blacklist.contains(&g.app_id))
            .filter(|g| only_app_id.map(|id| id == g.app_id).unwrap_or(true))
            .count();

        if eligible_count == 0 {
            return Err("Nenhum jogo elegível com cartas restantes para farmar.".into());
        }

        let desired_status = settings.farm_persona_status.clone();
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let (check_now_tx, mut check_now_rx) = watch::channel(0u64);
        *self.card_handle.lock().unwrap() = Some(RunningCardFarm {
            stop_tx,
            check_now_tx,
        });

        let state = Arc::clone(self);
        tokio::spawn(async move {
            let started = Instant::now();
            let mut cards_dropped_session = 0u32;

            // Apply Online / Invisible status BEFORE launching any farm workers!
            if desired_status == "invisible" || desired_status == "online" {
                let label = if desired_status == "invisible" { "Invisível" } else { "Online" };
                state.push_card_log("info", format!("Definindo status da Steam para {label}..."));
                let _ = set_steam_persona_status(env.install_path.as_deref(), &desired_status);
                tokio::time::sleep(Duration::from_millis(900)).await;
            }

            let stop_reason: String;

            'outer: loop {
                if *stop_rx.borrow() {
                    stop_reason = "Farm de cartas interrompido pelo usuário.".into();
                    break;
                }

                let cur_settings = state.settings.lock().unwrap().clone();
                let blacklist: HashSet<u32> = cur_settings.card_blacklist.iter().copied().collect();
                let threshold = cur_settings.card_threshold_hours.max(0.5);
                let check_secs = cur_settings.card_check_minutes.clamp(3, 30) * 60;

                let queue: Vec<BadgeDropGame> = state
                    .badge_games
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|g| g.drops_remaining > 0 && !blacklist.contains(&g.app_id))
                    .filter(|g| only_app_id.map(|id| id == g.app_id).unwrap_or(true))
                    .cloned()
                    .collect();

                if queue.is_empty() {
                    stop_reason = format!(
                        "Todas as cartas elegíveis foram farmadas! (+{cards_dropped_session} nesta sessão)"
                    );
                    state.push_card_log("success", stop_reason.clone());
                    break;
                }

                // Decide phase: Smart Auto vs Solo vs Batch <2h
                let under_threshold: Vec<BadgeDropGame> = queue
                    .iter()
                    .filter(|g| g.playtime_hours < threshold)
                    .cloned()
                    .collect();
                let ready_solo: Vec<BadgeDropGame> = queue
                    .iter()
                    .filter(|g| g.playtime_hours >= threshold)
                    .cloned()
                    .collect();

                let (phase, batch_games): (&str, Vec<BadgeDropGame>) = match cur_settings.card_farm_mode.as_str() {
                    "solo" => {
                        let pick = ready_solo
                            .first()
                            .or_else(|| queue.first())
                            .cloned()
                            .unwrap();
                        ("solo_drop", vec![pick])
                    }
                    "batch_under_2h" => {
                        if under_threshold.is_empty() {
                            stop_reason = format!(
                                "Todos os jogos já passaram de {threshold:.1}h! Mude para Auto Inteligente ou Solo para dropar cartas."
                            );
                            state.push_card_log("success", stop_reason.clone());
                            break;
                        }
                        ("warming_batch", under_threshold.into_iter().take(32).collect())
                    }
                    _ => {
                        // SMART AUTO:
                        // If >= 2 games are under threshold AND we want to warm them together first,
                        // OR if no game has reached threshold yet, warm up to 32 games in parallel!
                        // Once games are >= threshold, farm 1 at a time (SOLO) for maximum drop rate!
                        if !ready_solo.is_empty() {
                            ("solo_drop", vec![ready_solo[0].clone()])
                        } else if under_threshold.len() > 1 {
                            ("warming_batch", under_threshold.into_iter().take(32).collect())
                        } else {
                            ("solo_drop", vec![queue[0].clone()])
                        }
                    }
                };

                let target_ids: Vec<u32> = batch_games.iter().map(|g| g.app_id).collect();
                let target_names: Vec<String> = batch_games.iter().map(|g| g.name.clone()).collect();

                // SafeMode pre-check
                if cur_settings.safe_mode {
                    let env_clone = state.env.lock().unwrap().clone();
                    let ids_clone = target_ids.clone();
                    let running = tokio::task::spawn_blocking(move || {
                        env_clone.is_any_real_game_running(&ids_clone, &HashSet::new())
                    })
                    .await
                    .unwrap_or(false);
                    if running {
                        stop_reason = "Modo seguro: você abriu um dos jogos. Farm de cartas pausado.".into();
                        state.push_card_log("warn", stop_reason.clone());
                        break;
                    }
                }

                if phase == "warming_batch" {
                    state.push_card_log(
                        "info",
                        format!(
                            "Aquecendo {} jogos (< {:.1}h) simultaneamente para liberar drops...",
                            batch_games.len(),
                            threshold
                        ),
                    );
                } else {
                    let g = &batch_games[0];
                    state.push_card_log(
                        "info",
                        format!(
                            "Farmando solo: {} ({} carta(s) restante(s) • {:.1}h jogadas)",
                            g.name, g.drops_remaining, g.playtime_hours
                        ),
                    );
                }

                let mut workers: Vec<FarmWorkerHandle> = start_farm_workers(&target_ids).await;
                if workers.is_empty() {
                    stop_reason = "Não foi possível abrir sessão na Steam. Verifique se o cliente Steam está aberto.".into();
                    state.push_card_log("error", stop_reason.clone());
                    break;
                }

                let cycle_start = Instant::now();
                let mut last_safe_check = Instant::now();
                let mut check_now_requested = false;

                // Active idling cycle
                while cycle_start.elapsed().as_secs() < check_secs {
                    workers.retain_mut(|w| w.is_running());
                    if workers.is_empty() {
                        state.push_card_log("warn", "Sessão Steam fechou inesperadamente. Revalidando...");
                        break;
                    }

                    let elapsed = started.elapsed().as_secs();
                    let rem_check = check_secs.saturating_sub(cycle_start.elapsed().as_secs());
                    let (total_cards, games_rem) = {
                        let bg = state.badge_games.lock().unwrap();
                        let t: u32 = bg.iter().map(|g| g.drops_remaining).sum();
                        let c = bg.iter().filter(|g| g.drops_remaining > 0).count();
                        (t, c)
                    };

                    let snap = CardFarmSnapshot {
                        active: true,
                        phase: phase.into(),
                        active_app_ids: workers.iter().map(|w| w.app_id).collect(),
                        active_game_names: target_names.clone(),
                        elapsed_secs: elapsed,
                        next_check_in_secs: rem_check,
                        cards_dropped_session,
                        total_cards_remaining: total_cards,
                        games_remaining: games_rem,
                        persona_status: desired_status.clone(),
                        logs: state.card_logs.lock().unwrap().clone(),
                        paused: false,
                        pause_reason: None,
                        sleep_timer_remaining_secs: state.sleep_remaining_secs(),
                        reconnect_count: 0,
                        network_type: "Desktop".into(),
                    };
                    *state.card_snapshot.lock().unwrap() = snap.clone();
                    state.emit("cardFarmUpdate", serde_json::to_value(snap).unwrap_or_default());

                    if state.sleep_expired() {
                        *state.sleep_deadline.lock().unwrap() = None;
                        for mut w in workers {
                            w.stop_gracefully();
                        }
                        stop_reason = "Sleep Timer concluído! Farm de cartas encerrado.".into();
                        state.push_card_log("info", stop_reason.clone());
                        break 'outer;
                    }

                    // Independent Auto-Pause check every 5s
                    if cur_settings.auto_pause_resume && last_safe_check.elapsed() >= Duration::from_secs(5) {
                        last_safe_check = Instant::now();
                        let pids = collect_worker_pids(&workers);
                        let env_clone = state.env.lock().unwrap().clone();
                        let ids_clone: Vec<u32> = workers.iter().map(|w| w.app_id).collect();
                        let running = tokio::task::spawn_blocking(move || {
                            env_clone.is_any_real_game_running(&ids_clone, &pids)
                        })
                        .await
                        .unwrap_or(false);
                        if running {
                            for mut w in workers {
                                w.stop_gracefully();
                            }
                            stop_reason = "Modo seguro: farm de cartas pausado porque você iniciou um jogo.".into();
                            state.push_card_log("warn", stop_reason.clone());
                            break 'outer;
                        }
                    }

                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() {
                                for mut w in workers {
                                    w.stop_gracefully();
                                }
                                stop_reason = "Farm de cartas interrompido.".into();
                                state.push_card_log("info", stop_reason.clone());
                                break 'outer;
                            }
                        }
                        _ = check_now_rx.changed() => {
                            check_now_requested = true;
                            break;
                        }
                    }
                }

                // =============================================================
                // DROP TRIGGER PULSE: Cleanly close workers (`ReleaseUser` + `ReleaseSteamPipe`),
                // wait 4 seconds for Steam to commit playtime and flush pending card drops,
                // then inspect exact remaining drops!
                // =============================================================
                for mut w in workers {
                    w.stop_gracefully();
                }

                if *stop_rx.borrow() {
                    stop_reason = "Farm de cartas interrompido.".into();
                    break 'outer;
                }

                {
                    let mut snap = state.card_snapshot.lock().unwrap();
                    snap.phase = "checking".into();
                    snap.next_check_in_secs = 0;
                    let out = snap.clone();
                    drop(snap);
                    state.emit("cardFarmUpdate", serde_json::to_value(out).unwrap_or_default());
                }

                state.push_card_log(
                    "info",
                    if check_now_requested {
                        "Verificação manual solicitada: encerrando sessão e checando drops na Steam..."
                    } else {
                        "Pulso de drop: encerrando sessão limpa para a Steam processar cartas..."
                    },
                );

                // Wait 4s for Steam servers to flush drop & playtime
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(4)) => {}
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            stop_reason = "Farm de cartas interrompido.".into();
                            break 'outer;
                        }
                    }
                }

                if phase == "solo_drop" && batch_games.len() == 1 {
                    let g = &batch_games[0];
                    match check_single_game_drops(&session, g.app_id).await {
                        Ok((new_drops, new_hours)) => {
                            let dropped = g.drops_remaining.saturating_sub(new_drops);
                            if dropped > 0 {
                                cards_dropped_session += dropped;
                                let msg = format!(
                                    "+{dropped} carta(s) dropada(s) em {}! (restam {new_drops})",
                                    g.name
                                );
                                state.push_card_log("success", msg.clone());
                                state.emit("toast", serde_json::json!({ "message": msg }));
                            } else {
                                state.push_card_log(
                                    "info",
                                    format!(
                                        "{}: ainda restam {} carta(s) ({:.1}h). Retomando farm...",
                                        g.name, new_drops, new_hours.max(g.playtime_hours)
                                    ),
                                );
                            }

                            // Update cached badge list
                            let updated_list = {
                                let mut list = state.badge_games.lock().unwrap();
                                if let Some(entry) = list.iter_mut().find(|x| x.app_id == g.app_id) {
                                    entry.drops_remaining = new_drops;
                                    if new_hours > entry.playtime_hours {
                                        entry.playtime_hours = new_hours;
                                    }
                                }
                                list.retain(|x| x.drops_remaining > 0);
                                list.clone()
                            };
                            state.emit("badgeGamesUpdate", serde_json::to_value(updated_list).unwrap_or_default());
                        }
                        Err(e) if e.contains("SESSION_EXPIRED") => {
                            stop_reason = "Sessão Web da Steam expirou. Faça login novamente pelo QR Code.".into();
                            state.push_card_log("error", stop_reason.clone());
                            break 'outer;
                        }
                        Err(e) => {
                            state.push_card_log("warn", format!("Erro temporário ao checar drops: {e}. Tentando novamente..."));
                        }
                    }
                } else {
                    // Batch warming phase: rescan all badges to see updated playtime & any drops
                    let prev_map: HashMap<u32, u32> = state
                        .badge_games
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|g| (g.app_id, g.drops_remaining))
                        .collect();

                    match scan_all_badge_drops(&session).await {
                        Ok(scan) => {
                            let new_map: HashMap<u32, u32> =
                                scan.games.iter().map(|g| (g.app_id, g.drops_remaining)).collect();
                            let mut batch_dropped = 0u32;
                            for (app_id, old_d) in prev_map {
                                let new_d = new_map.get(&app_id).copied().unwrap_or(0);
                                batch_dropped += old_d.saturating_sub(new_d);
                            }
                            if batch_dropped > 0 {
                                cards_dropped_session += batch_dropped;
                                let msg = format!("+{batch_dropped} carta(s) dropada(s) durante o aquecimento!");
                                state.push_card_log("success", msg.clone());
                                state.emit("toast", serde_json::json!({ "message": msg }));
                            }
                            *state.badge_games.lock().unwrap() = scan.games.clone();
                            state.emit("badgeGamesUpdate", serde_json::to_value(scan.games).unwrap_or_default());
                        }
                        Err(e) if e.contains("SESSION_EXPIRED") => {
                            stop_reason = "Sessão Web da Steam expirou. Faça login novamente.".into();
                            state.push_card_log("error", stop_reason.clone());
                            break 'outer;
                        }
                        Err(e) => {
                            state.push_card_log("warn", format!("Erro ao reescanear insígnias: {e}"));
                        }
                    }
                }
            }

            // Restore Steam Online status if configured
            let (restore_online, install_path) = {
                let s = state.settings.lock().unwrap();
                let install = state.env.lock().unwrap().install_path.clone();
                (s.restore_online_after_farm && desired_status == "invisible", install)
            };
            if restore_online {
                let _ = set_steam_persona_status(install_path.as_deref(), "online");
                state.push_card_log("info", "Status da Steam restaurado para Online.");
            }

            let (total_cards, games_rem) = {
                let bg = state.badge_games.lock().unwrap();
                let t: u32 = bg.iter().map(|g| g.drops_remaining).sum();
                let c = bg.iter().filter(|g| g.drops_remaining > 0).count();
                (t, c)
            };

            let final_snap = CardFarmSnapshot {
                active: false,
                phase: "idle".into(),
                active_app_ids: Vec::new(),
                active_game_names: Vec::new(),
                elapsed_secs: 0,
                next_check_in_secs: 0,
                cards_dropped_session,
                total_cards_remaining: total_cards,
                games_remaining: games_rem,
                persona_status: desired_status,
                logs: state.card_logs.lock().unwrap().clone(),
                paused: false,
                pause_reason: None,
                sleep_timer_remaining_secs: None,
                reconnect_count: 0,
                network_type: "Desktop".into(),
            };
            *state.card_snapshot.lock().unwrap() = final_snap.clone();
            state.card_handle.lock().unwrap().take();
            state.emit("cardFarmUpdate", serde_json::to_value(final_snap).unwrap_or_default());
            state.emit("toast", serde_json::json!({ "message": stop_reason }));
        });

        Ok(serde_json::json!({ "ok": true, "eligible": eligible_count }))
    }
}

fn ensure_usage_day(settings: &mut AppSettings) {
    let today = Local::now().format("%Y-%m-%d").to_string();
    if settings.farm_usage_date != today {
        settings.farm_usage_date = today;
        settings.farm_usage_seconds = 0.0;
    }
}

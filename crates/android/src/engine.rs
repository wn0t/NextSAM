use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Local;
use nextsam_core::card_farm::{check_single_game_drops, scan_all_badge_drops, BadgeDropGame};
use nextsam_core::models::{
    AppSettings, CardFarmSnapshot, FarmLogEntry, GameEntry, HoursFarmSnapshot, SteamWebSession,
    ACTIVITY_CLEAR_APPS,
};
use nextsam_core::steam_auth::{
    begin_credentials_auth, begin_qr_auth, login_with_cookies, poll_auth_session,
    refresh_web_cookies, submit_steam_guard_code,
};
use nextsam_core::steam_cm::{CmEvent, SteamCmSession};
use tokio::sync::{mpsc, watch};

pub type EventSink = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

struct RunningTask {
    stop_tx: watch::Sender<bool>,
}

struct RunningCardTask {
    stop_tx: watch::Sender<bool>,
    check_now_tx: watch::Sender<u64>,
}

pub struct AndroidEngine {
    data_dir: PathBuf,
    settings: Mutex<AppSettings>,
    cm_session: Mutex<Option<Arc<SteamCmSession>>>,
    web_session: Mutex<Option<SteamWebSession>>,
    cm_connected: Mutex<bool>,
    cm_blocked: Mutex<bool>,
    persona_name: Mutex<String>,
    library: Mutex<Vec<GameEntry>>,
    badge_games: Mutex<Vec<BadgeDropGame>>,
    card_logs: Mutex<Vec<FarmLogEntry>>,
    hours_snapshot: Mutex<HoursFarmSnapshot>,
    card_snapshot: Mutex<CardFarmSnapshot>,
    hours_task: Mutex<Option<RunningTask>>,
    card_task: Mutex<Option<RunningCardTask>>,
    sink: EventSink,
}

impl AndroidEngine {
    pub fn new(data_dir: PathBuf, sink: EventSink) -> Arc<Self> {
        let _ = fs::create_dir_all(&data_dir);
        let mut settings = load_settings(&data_dir);
        ensure_usage_day(&mut settings);
        let persona = settings.farm_persona_status.clone();
        let daily_used = settings.farm_usage_seconds;

        Arc::new(Self {
            data_dir,
            settings: Mutex::new(settings),
            cm_session: Mutex::new(None),
            web_session: Mutex::new(None),
            cm_connected: Mutex::new(false),
            cm_blocked: Mutex::new(false),
            persona_name: Mutex::new("Jogador".into()),
            library: Mutex::new(Vec::new()),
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
            }),
            hours_task: Mutex::new(None),
            card_task: Mutex::new(None),
            sink,
        })
    }

    fn emit(&self, event: &str, payload: serde_json::Value) {
        (self.sink)(event, payload);
    }

    fn emit_notification(&self, active: bool, title: &str, detail: &str) {
        self.emit(
            "notificationUpdate",
            serde_json::json!({
                "active": active,
                "title": title,
                "detail": detail,
            }),
        );
    }

    fn push_card_log(&self, level: &str, message: impl Into<String>) {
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
        if let Some(t) = self.hours_task.lock().unwrap().take() {
            let _ = t.stop_tx.send(true);
        }
        if let Some(t) = self.card_task.lock().unwrap().take() {
            let _ = t.stop_tx.send(true);
        }
        if let Some(cm) = self.cm_session.lock().unwrap().as_ref() {
            let _ = cm.play_games(&[]);
        }
        self.emit_notification(false, "NextSAM", "Farm encerrado");
    }

    fn build_snapshot(&self) -> serde_json::Value {
        let connected = *self.cm_connected.lock().unwrap();
        let settings = self.settings.lock().unwrap().clone();
        let games = self.library.lock().unwrap().clone();
        let badge_games = self.badge_games.lock().unwrap().clone();
        let hours_snap = self.hours_snapshot.lock().unwrap().clone();
        let card_snap = self.card_snapshot.lock().unwrap().clone();
        let persona = self.persona_name.lock().unwrap().clone();
        let web = self.web_session.lock().unwrap().clone();

        let web_auth = match web {
            Some(ref s) => serde_json::json!({
                "authenticated": true,
                "steamId64": s.steam_id64.to_string(),
                "accountName": s.account_name,
                "personaName": if s.persona_name.is_empty() { persona.clone() } else { s.persona_name.clone() },
            }),
            None => serde_json::json!({ "authenticated": false }),
        };

        serde_json::json!({
            "platform": "android",
            "connected": connected,
            "connectionError": if connected { serde_json::Value::Null } else { serde_json::json!("Conecte uma conta Steam para farmar no celular.") },
            "env": {
                "installPath": serde_json::Value::Null,
                "userId": 0,
                "steamId64": web.as_ref().map(|s| s.steam_id64).unwrap_or(0),
                "personaName": persona,
                "avatarDataUrl": serde_json::Value::Null,
            },
            "games": games,
            "accounts": [],
            "settings": settings,
            "webAuth": web_auth,
            "badgeGames": badge_games,
            "hoursFarm": hours_snap,
            "cardFarm": card_snap,
        })
    }

    async fn connect_cm_with_session(
        self: &Arc<Self>,
        mut session: SteamWebSession,
    ) -> Result<serde_json::Value, String> {
        self.stop_all_farms();
        let old_cm = self.cm_session.lock().unwrap().take();
        if let Some(old) = old_cm {
            old.disconnect().await;
        }
        *self.cm_connected.lock().unwrap() = false;
        *self.cm_blocked.lock().unwrap() = false;

        // Refresh web cookies from refresh_token if available
        if !session.refresh_token.is_empty() {
            if let Ok(refreshed) = refresh_web_cookies(&session).await {
                session = refreshed;
            }
        }

        // Connect to Steam3 CM WebSocket if we have a refresh_token
        if !session.refresh_token.is_empty() {
            let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<CmEvent>();
            let (cm, steam_id, persona) =
                SteamCmSession::connect_and_logon(&session.account_name, &session.refresh_token, ev_tx)
                    .await?;

            if steam_id > 0 {
                session.steam_id64 = steam_id;
            }
            if !persona.is_empty() {
                session.persona_name = persona.clone();
                *self.persona_name.lock().unwrap() = persona;
            } else {
                *self.persona_name.lock().unwrap() = session.account_name.clone();
            }

            // Apply saved initial persona status
            let desired = self.settings.lock().unwrap().farm_persona_status.clone();
            if desired == "invisible" || desired == "online" {
                let _ = cm.set_persona_state(&desired);
            }

            // Load owned games directly via CM (no API key needed!)
            if let Ok(games) = cm.get_owned_games().await {
                *self.library.lock().unwrap() = games;
            }

            *self.cm_session.lock().unwrap() = Some(Arc::clone(&cm));
            *self.cm_connected.lock().unwrap() = true;

            // Spawn CM event listener (handles SafeMode when playing on PC/Deck & disconnects)
            let state = Arc::clone(self);
            tokio::spawn(async move {
                while let Some(ev) = ev_rx.recv().await {
                    match ev {
                        CmEvent::AccountInfo { persona_name } => {
                            *state.persona_name.lock().unwrap() = persona_name;
                        }
                        CmEvent::PlayingSessionState { blocked, app_id } => {
                            *state.cm_blocked.lock().unwrap() = blocked;
                            if blocked {
                                state.push_card_log(
                                    "warn",
                                    format!("Outro dispositivo iniciou um jogo (App {app_id}). Pausando farm..."),
                                );
                                if let Some(c) = state.cm_session.lock().unwrap().as_ref() {
                                    let _ = c.play_games(&[]);
                                }
                                state.emit(
                                    "toast",
                                    serde_json::json!({ "message": "Jogo detectado em outro dispositivo — farm pausado!" }),
                                );
                            } else {
                                state.push_card_log("info", "Outro dispositivo parou de jogar. Farm liberado!");
                            }
                        }
                        CmEvent::LoggedOff { eresult } => {
                            if eresult == 6 {
                                *state.cm_blocked.lock().unwrap() = true;
                                state.push_card_log(
                                    "warn",
                                    "Sessão ocupada em outro PC (LoggedInElsewhere). Farm pausado.",
                                );
                            }
                            *state.cm_connected.lock().unwrap() = false;
                            state.emit("cmStateChanged", serde_json::json!({ "connected": false }));
                        }
                        CmEvent::Disconnected { reason } => {
                            *state.cm_connected.lock().unwrap() = false;
                            state.push_card_log("warn", format!("CM desconectado: {reason}"));
                            state.emit("cmStateChanged", serde_json::json!({ "connected": false }));
                            break;
                        }
                        _ => {}
                    }
                }
            });
        } else {
            *self.persona_name.lock().unwrap() = session.account_name.clone();
        }

        *self.web_session.lock().unwrap() = Some(session.clone());

        // Emit session back to Kotlin so AccountVault saves/updates it encrypted in Keystore!
        self.emit("vaultSaveAccount", serde_json::to_value(&session).unwrap_or_default());

        Ok(self.build_snapshot())
    }

    pub async fn handle_rpc(
        self: Arc<Self>,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        match method {
            "init" | "sync" => {
                if method == "sync" {
                    let cm_opt = self.cm_session.lock().unwrap().clone();
                    if let Some(cm) = cm_opt {
                        if let Ok(games) = cm.get_owned_games().await {
                            *self.library.lock().unwrap() = games;
                        }
                    }
                }
                Ok(self.build_snapshot())
            }

            "connectVaultAccount" | "switchAccount" => {
                let session: SteamWebSession = serde_json::from_value(params["session"].clone())
                    .map_err(|e| format!("Sessão inválida no cofre: {e}"))?;
                self.connect_cm_with_session(session).await
            }

            "saveSettings" => {
                let mut s: AppSettings = serde_json::from_value(params)
                    .map_err(|e| format!("Configurações inválidas: {e}"))?;
                ensure_usage_day(&mut s);
                save_settings(&self.data_dir, &s);
                *self.settings.lock().unwrap() = s.clone();
                Ok(serde_json::to_value(s).unwrap_or_default())
            }

            "setPersonaStatus" => {
                let status = params["status"].as_str().unwrap_or("online").to_string();
                let cm = self
                    .cm_session
                    .lock()
                    .unwrap()
                    .clone()
                    .ok_or_else(|| "Conecte uma conta Steam primeiro.".to_string())?;
                cm.set_persona_state(&status)?;
                Ok(serde_json::json!({ "ok": true, "status": status }))
            }

            // ===================== AUTH (CREDENTIALS + GUARD / QR / COOKIES) =====================
            "beginCredentialsAuth" => {
                let user = params["username"].as_str().unwrap_or("");
                let pass = params["password"].as_str().unwrap_or("");
                let res = begin_credentials_auth(user, pass, "NextSAM (Android)").await?;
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

            "beginQrAuth" => {
                let qr = begin_qr_auth("NextSAM (Android)").await?;
                Ok(serde_json::to_value(qr).unwrap_or_default())
            }

            "pollQrAuth" | "pollAuth" => {
                let cid = params["clientId"].as_str().ok_or("clientId ausente")?;
                let rid = params["requestId"].as_str().ok_or("requestId ausente")?;
                let res = poll_auth_session(cid, rid).await?;
                if let Some(sess) = res.session {
                    let steam_id = sess.steam_id64.to_string();
                    let acc_name = sess.account_name.clone();
                    let snapshot = self.connect_cm_with_session(sess).await?;
                    return Ok(serde_json::json!({
                        "status": "authenticated",
                        "steamId64": steam_id,
                        "accountName": acc_name,
                        "snapshot": snapshot,
                    }));
                }
                Ok(serde_json::json!({
                    "status": res.status,
                    "newClientId": res.new_client_id,
                    "newChallengeUrl": res.new_challenge_url,
                    "newQrSvg": res.new_qr_svg,
                    "error": res.error,
                }))
            }

            "loginWithCookies" => {
                let sls = params["steamLoginSecure"].as_str().unwrap_or("");
                let sid = params["sessionId"].as_str().unwrap_or("");
                let sess = login_with_cookies(sls, sid).await?;
                let steam_id = sess.steam_id64.to_string();
                let acc_name = sess.account_name.clone();
                let snapshot = self.connect_cm_with_session(sess).await?;
                Ok(serde_json::json!({
                    "ok": true,
                    "steamId64": steam_id,
                    "accountName": acc_name,
                    "snapshot": snapshot,
                }))
            }

            "logoutWebAuth" => {
                self.stop_all_farms();
                let old_cm = self.cm_session.lock().unwrap().take();
                if let Some(cm) = old_cm {
                    cm.disconnect().await;
                }
                *self.cm_connected.lock().unwrap() = false;
                *self.web_session.lock().unwrap() = None;
                self.library.lock().unwrap().clear();
                self.badge_games.lock().unwrap().clear();
                Ok(serde_json::json!({ "ok": true }))
            }

            // ===================== CLEAR RECENT ACTIVITY =====================
            "clearActivity" => {
                self.stop_all_farms();
                let cm = self
                    .cm_session
                    .lock()
                    .unwrap()
                    .clone()
                    .ok_or_else(|| "Conecte uma conta Steam primeiro.".to_string())?;
                cm.play_games(&ACTIVITY_CLEAR_APPS)?;
                tokio::time::sleep(Duration::from_secs(4)).await;
                let _ = cm.play_games(&[]);
                Ok(serde_json::json!({ "successes": 3, "total": 3 }))
            }

            // ===================== HOURS BOOSTER (UP TO 32 GAMES VIA CM) =====================
            "startHoursFarm" => {
                let app_ids: Vec<u32> = serde_json::from_value(params["appIds"].clone())
                    .map_err(|_| "Lista de jogos inválida.".to_string())?;
                if app_ids.is_empty() {
                    return Err("Selecione pelo menos um jogo.".into());
                }
                let persona_override = params["personaStatus"].as_str().map(|s| s.to_string());
                self.start_hours_farm(app_ids, persona_override).await
            }

            "stopHoursFarm" => {
                if let Some(t) = self.hours_task.lock().unwrap().take() {
                    let _ = t.stop_tx.send(true);
                }
                Ok(serde_json::json!({ "ok": true }))
            }

            // ===================== CARD FARMING =====================
            "scanCardDrops" => {
                let mut sess = self
                    .web_session
                    .lock()
                    .unwrap()
                    .clone()
                    .ok_or_else(|| "Faça login na Steam primeiro.".to_string())?;
                let scan = match scan_all_badge_drops(&sess).await {
                    Ok(s) => s,
                    Err(e) if e.contains("SESSION_EXPIRED") && !sess.refresh_token.is_empty() => {
                        sess = refresh_web_cookies(&sess).await?;
                        *self.web_session.lock().unwrap() = Some(sess.clone());
                        scan_all_badge_drops(&sess).await?
                    }
                    Err(e) => return Err(e),
                };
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
                if let Some(t) = self.card_task.lock().unwrap().take() {
                    let _ = t.stop_tx.send(true);
                }
                Ok(serde_json::json!({ "ok": true }))
            }

            "checkCardsNow" => {
                if let Some(t) = self.card_task.lock().unwrap().as_ref() {
                    let next = *t.check_now_tx.borrow() + 1;
                    let _ = t.check_now_tx.send(next);
                }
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
                save_settings(&self.data_dir, &settings);
                Ok(serde_json::json!({ "blacklist": settings.card_blacklist }))
            }

            _ => Err(format!("Método indisponível no Android: {method}")),
        }
    }

    async fn start_hours_farm(
        self: &Arc<Self>,
        app_ids: Vec<u32>,
        persona_override: Option<String>,
    ) -> Result<serde_json::Value, String> {
        self.stop_all_farms();
        let cm = self
            .cm_session
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "Conecte uma conta Steam primeiro (via Login ou QR Code).".to_string())?;

        let settings = {
            let mut s = self.settings.lock().unwrap();
            ensure_usage_day(&mut s);
            if let Some(ref p) = persona_override {
                s.farm_persona_status = p.clone();
                save_settings(&self.data_dir, &s);
            }
            s.clone()
        };

        let target_ids: Vec<u32> = app_ids.into_iter().take(32).collect();
        let desired_status = settings.farm_persona_status.clone();
        if desired_status == "invisible" || desired_status == "online" {
            let _ = cm.set_persona_state(&desired_status);
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
        cm.play_games(&target_ids)?;

        let (stop_tx, mut stop_rx) = watch::channel(false);
        *self.hours_task.lock().unwrap() = Some(RunningTask { stop_tx });

        let state = Arc::clone(self);
        let req_count = target_ids.len();
        tokio::spawn(async move {
            let started = Instant::now();
            let stop_reason: String;

            loop {
                let elapsed = started.elapsed().as_secs();
                let blocked = *state.cm_blocked.lock().unwrap();
                let daily_used = state.settings.lock().unwrap().farm_usage_seconds + elapsed as f64;

                let snap = HoursFarmSnapshot {
                    active: true,
                    elapsed_secs: elapsed,
                    active_app_ids: if blocked { Vec::new() } else { target_ids.clone() },
                    selected_count: req_count,
                    active_count: if blocked { 0 } else { req_count },
                    daily_used_secs: daily_used,
                    persona_status: desired_status.clone(),
                };
                *state.hours_snapshot.lock().unwrap() = snap.clone();
                state.emit("hoursFarmUpdate", serde_json::to_value(snap).unwrap_or_default());

                if elapsed % 5 == 0 {
                    let h = elapsed / 3600;
                    let m = (elapsed % 3600) / 60;
                    state.emit_notification(
                        true,
                        &format!("Farm de Horas ({req_count} jogos)"),
                        &format!("{h:02}h {m:02}m • {}", if blocked { "Pausado (outro PC)" } else { &desired_status }),
                    );
                }

                let cur_s = state.settings.lock().unwrap().clone();
                if cur_s.farm_target_hours > 0.0 && elapsed as f64 >= cur_s.farm_target_hours * 3600.0 {
                    stop_reason = "Meta da sessão atingida! Farm encerrado.".into();
                    break;
                }
                if cur_s.farm_usage_seconds + elapsed as f64 >= cur_s.farm_daily_limit_hours * 3600.0 {
                    stop_reason = "Limite diário atingido! Farm encerrado.".into();
                    break;
                }
                if !*state.cm_connected.lock().unwrap() {
                    stop_reason = "Conexão Steam CM encerrada.".into();
                    break;
                }

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            stop_reason = "Farm de horas interrompido.".into();
                            break;
                        }
                    }
                }
            }

            let _ = cm.play_games(&[]);
            let elapsed_total = started.elapsed().as_secs_f64();
            let (restore, final_daily) = {
                let mut s = state.settings.lock().unwrap();
                ensure_usage_day(&mut s);
                s.farm_usage_seconds += elapsed_total;
                save_settings(&state.data_dir, &s);
                (s.restore_online_after_farm && desired_status == "invisible", s.farm_usage_seconds)
            };
            if restore {
                let _ = cm.set_persona_state("online");
            }

            let final_snap = HoursFarmSnapshot {
                active: false,
                elapsed_secs: 0,
                active_app_ids: Vec::new(),
                selected_count: req_count,
                active_count: 0,
                daily_used_secs: final_daily,
                persona_status: desired_status,
            };
            *state.hours_snapshot.lock().unwrap() = final_snap.clone();
            state.hours_task.lock().unwrap().take();
            state.emit("hoursFarmUpdate", serde_json::to_value(final_snap).unwrap_or_default());
            state.emit_notification(false, "NextSAM", &stop_reason);
            state.emit("toast", serde_json::json!({ "message": stop_reason }));
        });

        Ok(serde_json::json!({ "ok": true, "started": req_count, "requested": req_count }))
    }

    async fn start_card_farm(
        self: &Arc<Self>,
        only_app_id: Option<u32>,
        persona_override: Option<String>,
    ) -> Result<serde_json::Value, String> {
        self.stop_all_farms();
        let cm = self
            .cm_session
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "Conecte uma conta Steam (Login + Steam Guard ou QR Code) para farmar cartas no Android.".to_string())?;
        let session = self
            .web_session
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "Sessão Web da Steam indisponível.".to_string())?;

        let settings = {
            let mut s = self.settings.lock().unwrap();
            if let Some(ref p) = persona_override {
                s.farm_persona_status = p.clone();
                save_settings(&self.data_dir, &s);
            }
            s.clone()
        };

        let mut initial_games = self.badge_games.lock().unwrap().clone();
        if initial_games.is_empty() {
            let scan = scan_all_badge_drops(&session).await?;
            initial_games = scan.games;
            *self.badge_games.lock().unwrap() = initial_games.clone();
        }

        let eligible_count = initial_games
            .iter()
            .filter(|g| g.drops_remaining > 0 && !settings.card_blacklist.contains(&g.app_id))
            .filter(|g| only_app_id.map(|id| id == g.app_id).unwrap_or(true))
            .count();

        if eligible_count == 0 {
            return Err("Nenhum jogo elegível com cartas restantes.".into());
        }

        let desired_status = settings.farm_persona_status.clone();
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let (check_now_tx, mut check_now_rx) = watch::channel(0u64);
        *self.card_task.lock().unwrap() = Some(RunningCardTask { stop_tx, check_now_tx });

        let state = Arc::clone(self);
        tokio::spawn(async move {
            let started = Instant::now();
            let mut cards_dropped_session = 0u32;

            if desired_status == "invisible" || desired_status == "online" {
                state.push_card_log("info", format!("Definindo status da Steam para {desired_status}..."));
                let _ = cm.set_persona_state(&desired_status);
                tokio::time::sleep(Duration::from_millis(600)).await;
            }

            let stop_reason: String;

            'outer: loop {
                if *stop_rx.borrow() {
                    stop_reason = "Farm de cartas interrompido.".into();
                    break;
                }

                // Wait while another PC/Deck is playing
                if *state.cm_blocked.lock().unwrap() {
                    state.emit_notification(true, "NextSAM — Pausado", "Outro PC está jogando na conta...");
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(10)) => continue,
                        _ = stop_rx.changed() => {
                            stop_reason = "Farm de cartas interrompido.".into();
                            break 'outer;
                        }
                    }
                }

                let cur_s = state.settings.lock().unwrap().clone();
                let blacklist: HashSet<u32> = cur_s.card_blacklist.iter().copied().collect();
                let threshold = cur_s.card_threshold_hours.max(0.5);
                let check_secs = cur_s.card_check_minutes.clamp(3, 30) * 60;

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
                    stop_reason = format!("Todas as cartas foram coletadas! (+{cards_dropped_session} na sessão)");
                    state.push_card_log("success", stop_reason.clone());
                    break;
                }

                let under: Vec<BadgeDropGame> = queue.iter().filter(|g| g.playtime_hours < threshold).cloned().collect();
                let ready: Vec<BadgeDropGame> = queue.iter().filter(|g| g.playtime_hours >= threshold).cloned().collect();

                let (phase, batch): (&str, Vec<BadgeDropGame>) = match cur_s.card_farm_mode.as_str() {
                    "solo" => ("solo_drop", vec![ready.first().or_else(|| queue.first()).cloned().unwrap()]),
                    "batch_under_2h" => {
                        if under.is_empty() {
                            stop_reason = format!("Todos os jogos passaram de {threshold:.1}h!");
                            break;
                        }
                        ("warming_batch", under.into_iter().take(32).collect())
                    }
                    _ => {
                        if !ready.is_empty() {
                            ("solo_drop", vec![ready[0].clone()])
                        } else if under.len() > 1 {
                            ("warming_batch", under.into_iter().take(32).collect())
                        } else {
                            ("solo_drop", vec![queue[0].clone()])
                        }
                    }
                };

                let target_ids: Vec<u32> = batch.iter().map(|g| g.app_id).collect();
                let target_names: Vec<String> = batch.iter().map(|g| g.name.clone()).collect();

                if cm.play_games(&target_ids).is_err() {
                    stop_reason = "Conexão Steam CM perdida.".into();
                    state.push_card_log("error", stop_reason.clone());
                    break;
                }

                if phase == "warming_batch" {
                    state.push_card_log("info", format!("Aquecendo {} jogos (< {:.1}h) via CM...", batch.len(), threshold));
                } else {
                    let g = &batch[0];
                    state.push_card_log("info", format!("Farmando solo: {} ({} cartas • {:.1}h)", g.name, g.drops_remaining, g.playtime_hours));
                }

                let cycle_start = Instant::now();
                while cycle_start.elapsed().as_secs() < check_secs {
                    if *state.cm_blocked.lock().unwrap() {
                        break;
                    }
                    let elapsed = started.elapsed().as_secs();
                    let rem = check_secs.saturating_sub(cycle_start.elapsed().as_secs());
                    let (total_cards, games_rem) = {
                        let bg = state.badge_games.lock().unwrap();
                        (bg.iter().map(|g| g.drops_remaining).sum(), bg.iter().filter(|g| g.drops_remaining > 0).count())
                    };

                    let snap = CardFarmSnapshot {
                        active: true,
                        phase: phase.into(),
                        active_app_ids: target_ids.clone(),
                        active_game_names: target_names.clone(),
                        elapsed_secs: elapsed,
                        next_check_in_secs: rem,
                        cards_dropped_session,
                        total_cards_remaining: total_cards,
                        games_remaining: games_rem,
                        persona_status: desired_status.clone(),
                        logs: state.card_logs.lock().unwrap().clone(),
                    };
                    *state.card_snapshot.lock().unwrap() = snap.clone();
                    state.emit("cardFarmUpdate", serde_json::to_value(snap).unwrap_or_default());

                    if elapsed % 5 == 0 {
                        let title = if phase == "warming_batch" {
                            format!("Aquecendo {} jogos", batch.len())
                        } else {
                            batch[0].name.clone()
                        };
                        state.emit_notification(
                            true,
                            &title,
                            &format!("{total_cards} cartas restantes • +{cards_dropped_session} dropadas"),
                        );
                    }

                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() {
                                let _ = cm.play_games(&[]);
                                stop_reason = "Farm de cartas interrompido.".into();
                                break 'outer;
                            }
                        }
                        _ = check_now_rx.changed() => break,
                    }
                }

                // Clean drop trigger pulse
                let _ = cm.play_games(&[]);
                if *stop_rx.borrow() {
                    stop_reason = "Farm de cartas interrompido.".into();
                    break 'outer;
                }

                state.push_card_log("info", "Pulso de drop: verificando novas cartas na Steam...");
                tokio::time::sleep(Duration::from_secs(4)).await;

                let active_sess = state.web_session.lock().unwrap().clone().unwrap_or_else(|| session.clone());
                if phase == "solo_drop" && batch.len() == 1 {
                    let g = &batch[0];
                    if let Ok((new_drops, new_hours)) = check_single_game_drops(&active_sess, g.app_id).await {
                        let dropped = g.drops_remaining.saturating_sub(new_drops);
                        if dropped > 0 {
                            cards_dropped_session += dropped;
                            let msg = format!("+{dropped} carta(s) dropada(s) em {}!", g.name);
                            state.push_card_log("success", msg.clone());
                            state.emit("toast", serde_json::json!({ "message": msg }));
                        }
                        let updated = {
                            let mut list = state.badge_games.lock().unwrap();
                            if let Some(e) = list.iter_mut().find(|x| x.app_id == g.app_id) {
                                e.drops_remaining = new_drops;
                                if new_hours > e.playtime_hours {
                                    e.playtime_hours = new_hours;
                                }
                            }
                            list.retain(|x| x.drops_remaining > 0);
                            list.clone()
                        };
                        state.emit("badgeGamesUpdate", serde_json::to_value(updated).unwrap_or_default());
                    }
                } else {
                    let prev: HashMap<u32, u32> = state.badge_games.lock().unwrap().iter().map(|g| (g.app_id, g.drops_remaining)).collect();
                    if let Ok(scan) = scan_all_badge_drops(&active_sess).await {
                        let next_map: HashMap<u32, u32> = scan.games.iter().map(|g| (g.app_id, g.drops_remaining)).collect();
                        let mut got = 0u32;
                        for (id, old_d) in prev {
                            got += old_d.saturating_sub(next_map.get(&id).copied().unwrap_or(0));
                        }
                        if got > 0 {
                            cards_dropped_session += got;
                            state.push_card_log("success", format!("+{got} carta(s) dropada(s) no aquecimento!"));
                        }
                        *state.badge_games.lock().unwrap() = scan.games.clone();
                        state.emit("badgeGamesUpdate", serde_json::to_value(scan.games).unwrap_or_default());
                    }
                }
            }

            let _ = cm.play_games(&[]);
            if state.settings.lock().unwrap().restore_online_after_farm && desired_status == "invisible" {
                let _ = cm.set_persona_state("online");
            }
            let (total_cards, games_rem) = {
                let bg = state.badge_games.lock().unwrap();
                (bg.iter().map(|g| g.drops_remaining).sum(), bg.iter().filter(|g| g.drops_remaining > 0).count())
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
            };
            *state.card_snapshot.lock().unwrap() = final_snap.clone();
            state.card_task.lock().unwrap().take();
            state.emit("cardFarmUpdate", serde_json::to_value(final_snap).unwrap_or_default());
            state.emit_notification(false, "NextSAM", &stop_reason);
            state.emit("toast", serde_json::json!({ "message": stop_reason }));
        });

        Ok(serde_json::json!({ "ok": true, "eligible": eligible_count }))
    }
}

fn load_settings(dir: &PathBuf) -> AppSettings {
    fs::read_to_string(dir.join("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_settings(dir: &PathBuf, s: &AppSettings) {
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let _ = fs::write(dir.join("settings.json"), json);
    }
}

fn ensure_usage_day(settings: &mut AppSettings) {
    let today = Local::now().format("%Y-%m-%d").to_string();
    if settings.farm_usage_date != today {
        settings.farm_usage_date = today;
        settings.farm_usage_seconds = 0.0;
    }
}

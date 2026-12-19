use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Local;
use nextsam_core::card_farm::{check_single_game_drops, scan_all_badge_drops, BadgeDropGame};
use nextsam_core::models::{
    AppSettings, CardFarmSnapshot, CmAchievementChange, FarmLogEntry, GameEntry, HoursFarmSnapshot,
    SteamWebSession, ACTIVITY_CLEAR_APPS,
};
use nextsam_core::steam_auth::{
    begin_credentials_auth, begin_qr_auth, fetch_global_rarity, fetch_or_load_avatar_data_url,
    fetch_profile_summary, generate_session_id, load_cached_avatar_data_url, login_with_cookies,
    poll_auth_session, refresh_web_cookies, submit_steam_guard_code,
};
use nextsam_core::steam_cm::{CmEvent, SteamCmSession};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedFarmIntent {
    kind: String, // "hours" | "cards"
    app_ids: Vec<u32>,
    custom_game_enabled: bool,
    custom_game_name: String,
    only_app_id: Option<u32>,
    persona_status: String,
}

pub type EventSink = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

struct RunningTask {
    stop_tx: watch::Sender<bool>,
}

struct RunningCardTask {
    stop_tx: watch::Sender<bool>,
    check_now_tx: watch::Sender<u64>,
}

#[derive(Clone)]
struct PendingAuthState {
    kind: String, // "qr" | "creds"
    client_id: String,
    request_id: String,
    steam_id64: String,
    code_type: String,
    qr_svg: Option<String>,
    challenge_url: Option<String>,
    stop_tx: watch::Sender<bool>,
}

pub struct AndroidEngine {
    rt: tokio::runtime::Handle,
    data_dir: PathBuf,
    settings: Mutex<AppSettings>,
    cm_session: Mutex<Option<Arc<SteamCmSession>>>,
    cm_generation: AtomicU64,
    web_session: Mutex<Option<SteamWebSession>>,
    cm_connected: Mutex<bool>,
    cm_blocked: Mutex<bool>,
    /// Timestamp when the other PC/device stopped playing (for safe resume backoff)
    unblocked_since: Mutex<Option<Instant>>,
    intentional_logout: AtomicBool,
    reconnecting: AtomicBool,
    reconnect_count: AtomicU32,
    has_internet: AtomicBool,
    last_net_handle: Mutex<i64>,
    network_type: Mutex<String>,
    net_gen_tx: watch::Sender<u64>,
    persona_name: Mutex<String>,
    avatar_data_url: Mutex<Option<String>>,
    library: Mutex<Vec<GameEntry>>,
    badge_games: Mutex<Vec<BadgeDropGame>>,
    card_logs: Mutex<Vec<FarmLogEntry>>,
    hours_snapshot: Mutex<HoursFarmSnapshot>,
    card_snapshot: Mutex<CardFarmSnapshot>,
    hours_task: Mutex<Option<RunningTask>>,
    card_task: Mutex<Option<RunningCardTask>>,
    pending_auth: Mutex<Option<PendingAuthState>>,
    farm_paused: AtomicBool,
    pause_tx: watch::Sender<bool>,
    active_farm_apps: Mutex<Vec<u32>>,
    active_custom_game: Mutex<Option<String>>,
    sleep_deadline: Mutex<Option<Instant>>,
    last_notif_meta: Mutex<(String, String)>,
    sink: EventSink,
}

impl AndroidEngine {
    pub fn new(rt: tokio::runtime::Handle, data_dir: PathBuf, sink: EventSink) -> Arc<Self> {
        let _ = fs::create_dir_all(&data_dir);
        let mut settings = load_settings(&data_dir);
        ensure_usage_day(&mut settings);
        let persona = settings.farm_persona_status.clone();
        let daily_used = settings.farm_usage_seconds;
        let total_farmed = settings.total_farmed_seconds;
        let infinite = !settings.safe_mode;
        let (pause_tx, _) = watch::channel(false);
        let (net_gen_tx, _) = watch::channel(0u64);

        Arc::new(Self {
            rt,
            data_dir,
            settings: Mutex::new(settings),
            cm_session: Mutex::new(None),
            cm_generation: AtomicU64::new(0),
            web_session: Mutex::new(None),
            cm_connected: Mutex::new(false),
            cm_blocked: Mutex::new(false),
            unblocked_since: Mutex::new(None),
            intentional_logout: AtomicBool::new(false),
            reconnecting: AtomicBool::new(false),
            reconnect_count: AtomicU32::new(0),
            has_internet: AtomicBool::new(true),
            last_net_handle: Mutex::new(0),
            network_type: Mutex::new("Online".into()),
            net_gen_tx,
            persona_name: Mutex::new("Jogador".into()),
            avatar_data_url: Mutex::new(None),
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
                paused: false,
                pause_reason: None,
                sleep_timer_remaining_secs: None,
                infinite_mode: infinite,
                custom_game_name: None,
                total_farmed_secs: total_farmed,
                reconnect_count: 0,
                network_type: "Online".into(),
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
                network_type: "Online".into(),
            }),
            hours_task: Mutex::new(None),
            card_task: Mutex::new(None),
            pending_auth: Mutex::new(None),
            farm_paused: AtomicBool::new(false),
            pause_tx,
            active_farm_apps: Mutex::new(Vec::new()),
            active_custom_game: Mutex::new(None),
            sleep_deadline: Mutex::new(None),
            last_notif_meta: Mutex::new(("NextSAM".into(), "Farm ativo".into())),
            sink,
        })
    }

    fn emit(&self, event: &str, payload: serde_json::Value) {
        (self.sink)(event, payload);
    }

    fn format_sleep_suffix(&self) -> String {
        if let Some(secs) = self.sleep_remaining_secs() {
            let h = secs / 3600;
            let m = (secs % 3600) / 60;
            let s = secs % 60;
            if h > 0 {
                format!(" • Timer {h:02}h{m:02}m")
            } else {
                format!(" • Timer {m:02}m{s:02}s")
            }
        } else {
            String::new()
        }
    }

    fn emit_notification(&self, active: bool, paused: bool, title: &str, detail: &str) {
        let full_detail = if active && !paused {
            let suffix = self.format_sleep_suffix();
            let composed = format!("{detail}{suffix}");
            *self.last_notif_meta.lock().unwrap() = (title.to_string(), detail.to_string());
            composed
        } else {
            detail.to_string()
        };
        self.emit(
            "notificationUpdate",
            serde_json::json!({
                "active": active,
                "paused": paused,
                "title": title,
                "detail": full_detail,
            }),
        );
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
        if let Some(s) = self.web_session.lock().unwrap().as_ref() {
            if s.steam_id64 > 0 {
                return s.steam_id64.to_string();
            }
        }
        "default".to_string()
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

    fn cancel_pending_auth(&self) {
        if let Some(p) = self.pending_auth.lock().unwrap().take() {
            let _ = p.stop_tx.send(true);
        }
    }

    fn has_active_farm(&self) -> bool {
        self.hours_task.lock().unwrap().is_some() || self.card_task.lock().unwrap().is_some()
    }

    fn save_farm_intent(&self, intent: &PersistedFarmIntent) {
        if let Ok(json) = serde_json::to_string(intent) {
            let _ = fs::write(self.data_dir.join("active_farm_state.json"), json);
        }
    }

    fn clear_farm_intent(&self) {
        let _ = fs::remove_file(self.data_dir.join("active_farm_state.json"));
    }

    fn load_farm_intent(&self) -> Option<PersistedFarmIntent> {
        fs::read_to_string(self.data_dir.join("active_farm_state.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    /// Called by `NextSamService` when Android restarts the sticky service after an OS kill.
    /// Automatically restores CM connection and resumes the exact farm that was running!
    pub async fn restore_farm_if_needed(self: &Arc<Self>, session_json: &str) {
        if self.has_active_farm() {
            return;
        }
        let Some(intent) = self.load_farm_intent() else {
            return;
        };
        let Ok(session) = serde_json::from_str::<SteamWebSession>(session_json) else {
            return;
        };
        if session.refresh_token.is_empty() {
            return;
        }
        self.intentional_logout.store(false, Ordering::SeqCst);
        if self.establish_cm_link(session, true).await.is_err() {
            self.spawn_reconnect_loop();
            return;
        }
        if intent.kind == "cards" {
            let _ = self
                .start_card_farm(intent.only_app_id, Some(intent.persona_status))
                .await;
        } else {
            let _ = self
                .start_hours_farm(
                    intent.app_ids,
                    Some(intent.persona_status),
                    Some(intent.custom_game_enabled),
                    Some(intent.custom_game_name),
                )
                .await;
        }
    }

    /// Called by Android's global `ConnectivityManager.registerDefaultNetworkCallback` whenever
    /// Wi-Fi <-> 4G/5G switches, internet drops, or internet returns.
    /// Uses a monotonic `net_gen_tx` watch channel so there are ZERO lost wakeups and any
    /// stuck connect attempt on a dead interface is aborted and restarted immediately.
    pub fn on_network_changed(
        self: &Arc<Self>,
        transport: &str,
        has_internet: bool,
        net_handle: i64,
    ) {
        let prev_online = self.has_internet.swap(has_internet, Ordering::SeqCst);
        let handle_changed = {
            let mut h = self.last_net_handle.lock().unwrap();
            let changed = net_handle != 0 && *h != 0 && *h != net_handle;
            if net_handle != 0 {
                *h = net_handle;
            }
            changed
        };

        let label = if !has_internet {
            "Sem rede".to_string()
        } else if !transport.is_empty() {
            transport.to_string()
        } else {
            "Online".to_string()
        };
        *self.network_type.lock().unwrap() = label.clone();

        // Bump network generation so any parked sleep OR stuck connect wakes/cancels immediately
        let next_gen = self.net_gen_tx.borrow().wrapping_add(1);
        let _ = self.net_gen_tx.send(next_gen);

        if self.intentional_logout.load(Ordering::SeqCst) {
            return;
        }

        if !has_internet {
            let connected = *self.cm_connected.lock().unwrap();
            self.emit(
                "cmStateChanged",
                serde_json::json!({
                    "connected": connected,
                    "networkType": label,
                    "reconnectCount": self.reconnect_count.load(Ordering::Relaxed),
                }),
            );
            return;
        }

        let is_conn = *self.cm_connected.lock().unwrap();
        if !is_conn {
            if self.web_session.lock().unwrap().is_some() {
                self.spawn_reconnect_loop();
            }
            return;
        }

        // Socket claims to be connected, but Wi-Fi <-> 4G/5G handoff (or resuming from offline)
        // often leaves TCP sockets half-open! Send an immediate Ping + Heartbeat and verify
        // that `last_rx_epoch` genuinely advances within 3.5 seconds.
        let cm_opt = self.cm_session.lock().unwrap().clone();
        if let Some(cm) = cm_opt {
            if !handle_changed && prev_online && cm.secs_since_last_rx() < 12 && cm.is_alive() {
                // Same network handle & recently received traffic — just send a light ping
                cm.send_probe_ping();
                return;
            }
            let my_gen = self.cm_generation.load(Ordering::SeqCst);
            let rx_before = cm.last_rx_epoch();
            cm.send_probe_ping();
            let state = Arc::clone(self);
            self.rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(3500)).await;
                if state.intentional_logout.load(Ordering::SeqCst)
                    || state.cm_generation.load(Ordering::SeqCst) != my_gen
                {
                    return;
                }
                if cm.last_rx_epoch() <= rx_before || !cm.is_alive() {
                    // Dead half-open socket after network switch! Tear down & reconnect immediately!
                    *state.cm_connected.lock().unwrap() = false;
                    cm.disconnect().await;
                    state.emit(
                        "cmStateChanged",
                        serde_json::json!({
                            "connected": false,
                            "networkType": "Reconectando...",
                            "reconnectCount": state.reconnect_count.load(Ordering::Relaxed),
                        }),
                    );
                    state.push_card_log(
                        "warn",
                        format!("Troca de rede detectada ({label}). Reconectando na nova rota..."),
                    );
                    state.spawn_reconnect_loop();
                }
            });
        }
    }

    /// Reconnects to Steam3 CM forever until connected or explicitly logged out.
    /// - Parks cleanly while offline (no battery drain) and wakes INSTANTLY when Android reports internet.
    /// - Aborts stuck connect attempts mid-flight if the network interface changes (e.g. Wi-Fi -> 5G).
    /// - Re-applies persona status, re-sends active farm AppIDs/custom game, and reloads library if empty.
    fn spawn_reconnect_loop(self: &Arc<Self>) {
        if self.reconnecting.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = Arc::clone(self);
        self.rt.spawn(async move {
            let mut net_rx = state.net_gen_tx.subscribe();
            let mut delay_secs = 1u64;

            while !state.intentional_logout.load(Ordering::SeqCst) {
                if *state.cm_connected.lock().unwrap() {
                    let alive = state
                        .cm_session
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|c| c.is_alive())
                        .unwrap_or(false);
                    if alive {
                        break;
                    }
                    *state.cm_connected.lock().unwrap() = false;
                }

                let sess_opt = state.web_session.lock().unwrap().clone();
                let Some(sess) = sess_opt else { break };
                if sess.refresh_token.is_empty() {
                    break;
                }

                // If Android reports no active default network, park quietly until network returns
                // (with a 15s fallback check just in case a callback was missed).
                if !state.has_internet.load(Ordering::SeqCst) {
                    if state.has_active_farm() {
                        state.emit_notification(
                            true,
                            true,
                            "NextSAM — Sem internet",
                            "Aguardando Wi-Fi ou 4G/5G para reconectar...",
                        );
                    }
                    let _ = tokio::select! {
                        _ = net_rx.changed() => {},
                        _ = tokio::time::sleep(Duration::from_secs(15)) => {},
                    };
                    delay_secs = 1;
                    continue;
                }

                if state.has_active_farm() {
                    let net = state.network_type.lock().unwrap().clone();
                    state.emit_notification(
                        true,
                        true,
                        "NextSAM — Reconectando...",
                        &format!("{net} • tentando conectar ({delay_secs}s)"),
                    );
                }

                // Wait backoff delay, waking immediately if a fresh network interface arrives
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(delay_secs)) => {}
                    _ = net_rx.changed() => {
                        delay_secs = 1;
                        tokio::time::sleep(Duration::from_millis(450)).await;
                    }
                }

                if state.intentional_logout.load(Ordering::SeqCst) {
                    break;
                }

                // Mark current watch value as seen before starting connect so we detect mid-flight handoffs
                let _ = *net_rx.borrow_and_update();
                let was_library_empty = state.library.lock().unwrap().is_empty();

                // Run establish_cm_link cancellably: if network switches mid-flight, abort & retry immediately!
                enum AttemptOutcome {
                    Ok,
                    Err,
                    NetChanged,
                }
                let outcome = tokio::select! {
                    res = state.establish_cm_link(sess, true) => {
                        match res {
                            Ok(_) => AttemptOutcome::Ok,
                            Err(_) => AttemptOutcome::Err,
                        }
                    }
                    _ = net_rx.changed() => AttemptOutcome::NetChanged,
                };

                match outcome {
                    AttemptOutcome::Ok => {
                        let count = state.reconnect_count.fetch_add(1, Ordering::Relaxed) + 1;
                        let net = state.network_type.lock().unwrap().clone();

                        // Restore active games & custom name seamlessly if farm was running!
                        let apps = state.active_farm_apps.lock().unwrap().clone();
                        let custom = state.active_custom_game.lock().unwrap().clone();
                        let paused = state.farm_paused.load(Ordering::SeqCst);
                        let blocked = *state.cm_blocked.lock().unwrap();
                        if state.has_active_farm() && !paused && !blocked {
                            if let Some(cm) = state.cm_session.lock().unwrap().clone() {
                                let desired = state.settings.lock().unwrap().farm_persona_status.clone();
                                if desired == "invisible" || desired == "online" {
                                    let _ = cm.set_persona_state(&desired);
                                }
                                let _ = cm.play_games_with_custom(&apps, custom.as_deref());
                            }
                            let (title, detail) = state.last_notif_meta.lock().unwrap().clone();
                            state.emit_notification(true, false, &title, &detail);
                        }

                        {
                            let mut hs = state.hours_snapshot.lock().unwrap();
                            hs.reconnect_count = count;
                            hs.network_type = net.clone();
                        }

                        state.push_card_log(
                            "success",
                            format!("Conexão Steam CM restaurada automaticamente ({net} • #{count})!"),
                        );
                        state.emit(
                            "cmStateChanged",
                            serde_json::json!({
                                "connected": true,
                                "networkType": net,
                                "reconnectCount": count,
                            }),
                        );
                        if was_library_empty {
                            state.emit("snapshotUpdated", state.build_snapshot());
                        }
                        break;
                    }
                    AttemptOutcome::NetChanged => {
                        delay_secs = 1;
                        tokio::time::sleep(Duration::from_millis(400)).await;
                    }
                    AttemptOutcome::Err => {
                        delay_secs = (delay_secs * 2).min(25);
                    }
                }
            }
            state.reconnecting.store(false, Ordering::SeqCst);
        });
    }

    /// Pauses or resumes the active farm directly from the Android notification or UI.
    pub fn set_farm_paused(&self, paused: bool) {
        if !self.has_active_farm() {
            return;
        }
        self.farm_paused.store(paused, Ordering::SeqCst);
        let _ = self.pause_tx.send(paused);

        let (base_title, base_detail) = self.last_notif_meta.lock().unwrap().clone();
        if paused {
            if let Some(cm) = self.cm_session.lock().unwrap().as_ref() {
                let _ = cm.play_games(&[]);
            }
            self.push_card_log("warn", "Farm pausado. Toque em Continuar na notificação para retomar.");
            self.emit_notification(
                true,
                true,
                &format!("{base_title} (Pausado)"),
                "Toque em Continuar para retomar o farm",
            );
            self.emit("toast", serde_json::json!({ "message": "Farm pausado." }));
        } else {
            let apps = self.active_farm_apps.lock().unwrap().clone();
            let custom = self.active_custom_game.lock().unwrap().clone();
            let blocked = *self.cm_blocked.lock().unwrap();
            if (!apps.is_empty() || custom.is_some()) && !blocked {
                if let Some(cm) = self.cm_session.lock().unwrap().as_ref() {
                    let _ = cm.play_games_with_custom(&apps, custom.as_deref());
                }
            }
            self.push_card_log("info", "Farm retomado!");
            self.emit_notification(true, false, &base_title, &base_detail);
            self.emit("toast", serde_json::json!({ "message": "Farm retomado!" }));
        }
    }

    pub fn stop_all_farms(&self) {
        self.clear_farm_intent();
        self.farm_paused.store(false, Ordering::SeqCst);
        let _ = self.pause_tx.send(false);
        self.active_farm_apps.lock().unwrap().clear();
        *self.active_custom_game.lock().unwrap() = None;
        *self.sleep_deadline.lock().unwrap() = None;
        if let Some(t) = self.hours_task.lock().unwrap().take() {
            let _ = t.stop_tx.send(true);
        }
        if let Some(t) = self.card_task.lock().unwrap().take() {
            let _ = t.stop_tx.send(true);
        }
        if let Some(cm) = self.cm_session.lock().unwrap().as_ref() {
            let _ = cm.play_games(&[]);
        }
        self.emit_notification(false, false, "NextSAM", "Farm encerrado");
    }

    async fn refresh_session_web_cookies(&self, session: &mut SteamWebSession) -> bool {
        if session.refresh_token.is_empty() {
            return !session.steam_login_secure.is_empty();
        }

        let cm_opt = self.cm_session.lock().unwrap().clone();
        if let Some(cm) = cm_opt {
            if let Ok((access_token, maybe_new_refresh)) =
                cm.generate_access_token_for_app(&session.refresh_token, true).await
            {
                if session.steam_id64 == 0 {
                    session.steam_id64 = cm.steam_id();
                }
                session.session_id = generate_session_id();
                session.steam_login_secure = format!("{}%7C%7C{access_token}", session.steam_id64);
                if let Some(new_ref) = maybe_new_refresh {
                    if !new_ref.is_empty() {
                        session.refresh_token = new_ref;
                    }
                }
                *self.web_session.lock().unwrap() = Some(session.clone());
                self.emit("vaultSaveAccount", serde_json::to_value(&*session).unwrap_or_default());
                return true;
            }
        }

        if let Ok(refreshed) = refresh_web_cookies(session).await {
            if !refreshed.steam_login_secure.is_empty() {
                *session = refreshed;
                *self.web_session.lock().unwrap() = Some(session.clone());
                self.emit("vaultSaveAccount", serde_json::to_value(&*session).unwrap_or_default());
                return true;
            }
        }

        !session.steam_login_secure.is_empty()
    }

    /// Fetches & caches profile persona name + avatar on disk (`data_dir/avatars/<sid>.jpg`),
    /// falling back gracefully to cached image when offline.
    async fn refresh_profile_and_avatar(self: &Arc<Self>, steam_id64: u64) {
        if steam_id64 == 0 {
            return;
        }
        // Load cached avatar immediately for instant offline display
        if let Some(cached) = load_cached_avatar_data_url(&self.data_dir, steam_id64) {
            *self.avatar_data_url.lock().unwrap() = Some(cached);
        }

        let sess_opt = self.web_session.lock().unwrap().clone();
        let mut target_url = sess_opt
            .as_ref()
            .filter(|s| !s.avatar_url.is_empty())
            .map(|s| s.avatar_url.clone())
            .or_else(|| {
                sess_opt
                    .as_ref()
                    .filter(|s| !s.avatar_hash.is_empty())
                    .map(|s| format!("https://avatars.steamstatic.com/{}_full.jpg", s.avatar_hash))
            });

        if let Some(summary) = fetch_profile_summary(steam_id64, sess_opt.as_ref()).await {
            if !summary.persona_name.is_empty() {
                *self.persona_name.lock().unwrap() = summary.persona_name.clone();
                if let Some(ref mut ws) = *self.web_session.lock().unwrap() {
                    ws.persona_name = summary.persona_name;
                }
            }
            if !summary.avatar_url.is_empty() {
                target_url = Some(summary.avatar_url.clone());
                if let Some(ref mut ws) = *self.web_session.lock().unwrap() {
                    ws.avatar_url = summary.avatar_url;
                }
            }
        }

        if let Some(data_url) =
            fetch_or_load_avatar_data_url(&self.data_dir, steam_id64, target_url.as_deref()).await
        {
            *self.avatar_data_url.lock().unwrap() = Some(data_url.clone());
            let pname = self.persona_name.lock().unwrap().clone();
            if let Some(ws) = self.web_session.lock().unwrap().clone() {
                self.emit("vaultSaveAccount", serde_json::to_value(&ws).unwrap_or_default());
            }
            self.emit(
                "profileUpdated",
                serde_json::json!({
                    "steamId64": steam_id64.to_string(),
                    "personaName": pname,
                    "avatarDataUrl": data_url,
                }),
            );
        }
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
        let paused = self.farm_paused.load(Ordering::SeqCst);
        let sid_u64 = web.as_ref().map(|s| s.steam_id64).unwrap_or(0);
        let avatar_data_url = self
            .avatar_data_url
            .lock()
            .unwrap()
            .clone()
            .or_else(|| load_cached_avatar_data_url(&self.data_dir, sid_u64));

        let web_auth = match web {
            Some(ref s) => serde_json::json!({
                "authenticated": true,
                "steamId64": s.steam_id64.to_string(),
                "accountName": s.account_name,
                "personaName": if s.persona_name.is_empty() { persona.clone() } else { s.persona_name.clone() },
            }),
            None => serde_json::json!({ "authenticated": false }),
        };

        let pending_auth = self.pending_auth.lock().unwrap().as_ref().map(|p| {
            serde_json::json!({
                "kind": p.kind,
                "clientId": p.client_id,
                "requestId": p.request_id,
                "steamId64": p.steam_id64,
                "codeType": p.code_type,
                "qrSvg": p.qr_svg,
                "challengeUrl": p.challenge_url,
            })
        });

        let account_key = self.current_account_key();
        serde_json::json!({
            "platform": "android",
            "connected": connected,
            "farmPaused": paused,
            "pendingAuth": pending_auth,
            "accountKey": account_key,
            "connectionError": if connected { serde_json::Value::Null } else { serde_json::json!("Conecte uma conta Steam para farmar no celular.") },
            "env": {
                "installPath": serde_json::Value::Null,
                "userId": 0,
                "steamId64": sid_u64.to_string(),
                "personaName": persona,
                "avatarDataUrl": avatar_data_url,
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
        session: SteamWebSession,
    ) -> Result<serde_json::Value, String> {
        self.cancel_pending_auth();
        self.stop_all_farms();
        self.intentional_logout.store(false, Ordering::SeqCst);
        // Seed session & cached profile immediately so offline launch STILL auto-reconnects when internet returns!
        if !session.persona_name.is_empty() {
            *self.persona_name.lock().unwrap() = session.persona_name.clone();
        } else if !session.account_name.is_empty() {
            *self.persona_name.lock().unwrap() = session.account_name.clone();
        }
        if session.steam_id64 > 0 {
            if let Some(cached) = load_cached_avatar_data_url(&self.data_dir, session.steam_id64) {
                *self.avatar_data_url.lock().unwrap() = Some(cached);
            }
        }
        *self.web_session.lock().unwrap() = Some(session.clone());

        if let Err(err) = self.establish_cm_link(session, false).await {
            self.spawn_reconnect_loop();
            return Err(err);
        }
        Ok(self.build_snapshot())
    }

    async fn establish_cm_link(
        self: &Arc<Self>,
        mut session: SteamWebSession,
        is_reconnect: bool,
    ) -> Result<(), String> {
        let my_gen = self.cm_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let old_cm = self.cm_session.lock().unwrap().take();
        if let Some(old) = old_cm {
            old.disconnect().await;
        }
        *self.cm_connected.lock().unwrap() = false;
        if !is_reconnect {
            *self.cm_blocked.lock().unwrap() = false;
            *self.unblocked_since.lock().unwrap() = None;
        }

        if !session.refresh_token.is_empty() {
            let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<CmEvent>();
            let (cm, steam_id, persona) =
                SteamCmSession::connect_and_logon(&session.account_name, &session.refresh_token, ev_tx)
                    .await?;

            // If another newer connect superseded us while awaiting logon, drop this socket cleanly
            if self.cm_generation.load(Ordering::SeqCst) != my_gen {
                cm.disconnect().await;
                return Err("Conexão CM substituída por nova tentativa.".into());
            }

            if steam_id > 0 {
                session.steam_id64 = steam_id;
            }
            if !persona.is_empty() {
                session.persona_name = persona.clone();
                *self.persona_name.lock().unwrap() = persona;
            } else if !session.persona_name.is_empty() {
                *self.persona_name.lock().unwrap() = session.persona_name.clone();
            } else {
                *self.persona_name.lock().unwrap() = session.account_name.clone();
            }

            // Derive a genuine web-scoped `access_token` directly from the authenticated CM!
            match cm.generate_access_token_for_app(&session.refresh_token, true).await {
                Ok((web_access, maybe_new_refresh)) => {
                    session.session_id = generate_session_id();
                    session.steam_login_secure =
                        format!("{}%7C%7C{web_access}", session.steam_id64);
                    if let Some(new_ref) = maybe_new_refresh {
                        if !new_ref.is_empty() {
                            session.refresh_token = new_ref;
                        }
                    }
                }
                Err(_) => {
                    if let Ok(refreshed) = refresh_web_cookies(&session).await {
                        if !refreshed.steam_login_secure.is_empty() {
                            session = refreshed;
                        }
                    }
                }
            }

            let desired = self.settings.lock().unwrap().farm_persona_status.clone();
            if desired == "invisible" || desired == "online" {
                let _ = cm.set_persona_state(&desired);
            }

            if !is_reconnect || self.library.lock().unwrap().is_empty() {
                if let Ok(games) = cm.get_owned_games().await {
                    *self.library.lock().unwrap() = games;
                }
            }

            *self.cm_session.lock().unwrap() = Some(Arc::clone(&cm));
            *self.cm_connected.lock().unwrap() = true;

            // Spawn CM event listener guarded by `my_gen` so a stale replaced CM can NEVER clobber a new one!
            let state = Arc::clone(self);
            tokio::spawn(async move {
                while let Some(ev) = ev_rx.recv().await {
                    if state.cm_generation.load(Ordering::SeqCst) != my_gen {
                        break;
                    }
                    match ev {
                        CmEvent::AccountInfo { persona_name } => {
                            if !persona_name.is_empty() {
                                *state.persona_name.lock().unwrap() = persona_name.clone();
                                if let Some(ref mut ws) = *state.web_session.lock().unwrap() {
                                    ws.persona_name = persona_name;
                                }
                            }
                        }
                        CmEvent::PersonaState { persona_name, avatar_hash } => {
                            let sid = state.web_session.lock().unwrap().as_ref().map(|s| s.steam_id64).unwrap_or(0);
                            if !persona_name.is_empty() {
                                *state.persona_name.lock().unwrap() = persona_name.clone();
                                if let Some(ref mut ws) = *state.web_session.lock().unwrap() {
                                    ws.persona_name = persona_name;
                                }
                            }
                            if !avatar_hash.is_empty() && sid > 0 {
                                let url = format!("https://avatars.steamstatic.com/{avatar_hash}_full.jpg");
                                if let Some(ref mut ws) = *state.web_session.lock().unwrap() {
                                    ws.avatar_hash = avatar_hash;
                                    ws.avatar_url = url;
                                }
                                let st = Arc::clone(&state);
                                tokio::spawn(async move {
                                    st.refresh_profile_and_avatar(sid).await;
                                });
                            }
                        }
                        CmEvent::PlayingSessionState { blocked, app_id } => {
                            let auto_pr = state.settings.lock().unwrap().auto_pause_resume;
                            if !auto_pr {
                                // Independent toggle OFF: ignore external play sessions
                                continue;
                            }
                            if blocked {
                                *state.cm_blocked.lock().unwrap() = true;
                                *state.unblocked_since.lock().unwrap() = None;
                                state.push_card_log(
                                    "warn",
                                    format!("Jogo detectado em outro dispositivo (App {app_id}). Auto-Pause ativado..."),
                                );
                                if let Some(c) = state.cm_session.lock().unwrap().as_ref() {
                                    let _ = c.play_games(&[]);
                                }
                                if state.has_active_farm() {
                                    state.emit_notification(
                                        true,
                                        true,
                                        "NextSAM — Auto-Pause",
                                        "Jogando no PC • retomará ao fechar o jogo",
                                    );
                                }
                                state.emit(
                                    "toast",
                                    serde_json::json!({ "message": "Jogo detectado no PC — farm pausado (retomará ao fechar)." }),
                                );
                            } else {
                                // Mark unblocked timestamp so the farm loop resumes after a safe 25s backoff!
                                *state.unblocked_since.lock().unwrap() = Some(Instant::now());
                                state.push_card_log(
                                    "info",
                                    "Outro dispositivo parou de jogar. Retomando automaticamente em 25s...",
                                );
                            }
                        }
                        CmEvent::LoggedOff { eresult } => {
                            let auto_pr = state.settings.lock().unwrap().auto_pause_resume;
                            if eresult == 6 && auto_pr {
                                *state.cm_blocked.lock().unwrap() = true;
                                *state.unblocked_since.lock().unwrap() = Some(Instant::now());
                                state.push_card_log(
                                    "warn",
                                    "Sessão ocupada em outro PC (LoggedInElsewhere). Auto-Pause & reconexão...",
                                );
                            }
                            *state.cm_connected.lock().unwrap() = false;
                            state.emit("cmStateChanged", serde_json::json!({ "connected": false }));
                            if !state.intentional_logout.load(Ordering::SeqCst) && eresult != 43 {
                                state.spawn_reconnect_loop();
                            }
                        }
                        CmEvent::Disconnected { reason } => {
                            *state.cm_connected.lock().unwrap() = false;
                            state.push_card_log("warn", format!("CM desconectado: {reason}. Reconectando..."));
                            state.emit("cmStateChanged", serde_json::json!({ "connected": false }));
                            if !state.intentional_logout.load(Ordering::SeqCst) {
                                state.spawn_reconnect_loop();
                            }
                            break;
                        }
                        _ => {}
                    }
                }
            });
        } else {
            *self.persona_name.lock().unwrap() = session.account_name.clone();
        }

        let sid_for_avatar = session.steam_id64;
        *self.web_session.lock().unwrap() = Some(session.clone());
        self.emit("vaultSaveAccount", serde_json::to_value(&session).unwrap_or_default());

        // Async profile summary + avatar disk cache update (non-blocking)
        if !is_reconnect && sid_for_avatar > 0 {
            let st = Arc::clone(self);
            tokio::spawn(async move {
                st.refresh_profile_and_avatar(sid_for_avatar).await;
            });
        }

        Ok(())
    }

    fn spawn_background_auth_poller(
        self: &Arc<Self>,
        kind: &str,
        client_id: String,
        request_id: String,
        steam_id64: String,
        code_type: String,
        qr_svg: Option<String>,
        challenge_url: Option<String>,
        interval_secs: f64,
    ) {
        self.cancel_pending_auth();
        let (stop_tx, mut stop_rx) = watch::channel(false);
        *self.pending_auth.lock().unwrap() = Some(PendingAuthState {
            kind: kind.to_string(),
            client_id: client_id.clone(),
            request_id: request_id.clone(),
            steam_id64,
            code_type,
            qr_svg,
            challenge_url,
            stop_tx,
        });

        let state = Arc::clone(self);
        let poll_interval = Duration::from_millis((interval_secs.clamp(2.5, 6.0) * 1000.0) as u64);
        tokio::spawn(async move {
            let started = Instant::now();
            let mut cur_cid = client_id;
            let cur_rid = request_id;

            while started.elapsed() < Duration::from_secs(240) {
                tokio::select! {
                    _ = tokio::time::sleep(poll_interval) => {}
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            return;
                        }
                    }
                }

                if *stop_rx.borrow() {
                    return;
                }

                match poll_auth_session(&cur_cid, &cur_rid).await {
                    Ok(res) => {
                        if let Some(sess) = res.session {
                            match state.connect_cm_with_session(sess).await {
                                Ok(snapshot) => {
                                    state.emit(
                                        "authCompleted",
                                        serde_json::json!({ "snapshot": snapshot }),
                                    );
                                }
                                Err(err) => {
                                    state.cancel_pending_auth();
                                    state.emit("toast", serde_json::json!({ "message": err }));
                                }
                            }
                            return;
                        }
                        if res.status == "updated" {
                            if let Some(new_cid) = res.new_client_id {
                                cur_cid = new_cid.clone();
                                if let Some(ref mut p) = *state.pending_auth.lock().unwrap() {
                                    p.client_id = new_cid;
                                    p.qr_svg = res.new_qr_svg.clone();
                                    p.challenge_url = res.new_challenge_url.clone();
                                }
                            }
                            if let Some(svg) = res.new_qr_svg {
                                state.emit(
                                    "qrUpdated",
                                    serde_json::json!({
                                        "clientId": cur_cid,
                                        "qrSvg": svg,
                                    }),
                                );
                            }
                        } else if res.status == "expired" {
                            state.cancel_pending_auth();
                            state.emit(
                                "authExpired",
                                serde_json::json!({
                                    "error": res.error.unwrap_or_else(|| "Sessão de login expirou.".into())
                                }),
                            );
                            return;
                        }
                    }
                    Err(_) => {}
                }
            }
            state.cancel_pending_auth();
        });
    }

    async fn ensure_cm_connected(self: &Arc<Self>) -> Result<Arc<SteamCmSession>, String> {
        if *self.cm_connected.lock().unwrap() {
            if let Some(cm) = self.cm_session.lock().unwrap().clone() {
                return Ok(cm);
            }
        }
        let saved = self.web_session.lock().unwrap().clone();
        if let Some(sess) = saved {
            if !sess.refresh_token.is_empty() {
                self.establish_cm_link(sess, true).await?;
                if let Some(cm) = self.cm_session.lock().unwrap().clone() {
                    return Ok(cm);
                }
            }
        }
        Err("Conecte uma conta Steam primeiro (via Login ou QR Code).".to_string())
    }

    pub async fn handle_rpc(
        self: Arc<Self>,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        match method {
            "init" | "sync" => {
                if method == "sync" {
                    if let Ok(cm) = self.ensure_cm_connected().await {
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
                let auto_mode = params["auto"].as_bool().unwrap_or(false);
                match self.connect_cm_with_session(session).await {
                    Ok(snap) => Ok(snap),
                    Err(_) if auto_mode => {
                        // Offline on app launch: return snapshot with saved account seeded while reconnect loop runs!
                        Ok(self.build_snapshot())
                    }
                    Err(e) => Err(e),
                }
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
                save_settings_checked(&self.data_dir, &cur)?;
                Ok(serde_json::to_value(cur.clone()).unwrap_or_default())
            }

            "saveHoursSelection" => {
                let app_ids: Vec<u32> = serde_json::from_value::<Vec<u32>>(params["appIds"].clone())
                    .unwrap_or_default()
                    .into_iter()
                    .take(32)
                    .collect();
                let key = self.current_account_key();
                let mut s = self.settings.lock().unwrap();
                s.saved_hours_apps.insert(key.clone(), app_ids.clone());
                save_settings_checked(&self.data_dir, &s)?;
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
                if self.has_active_farm() && !self.farm_paused.load(Ordering::SeqCst) {
                    let (t, d) = self.last_notif_meta.lock().unwrap().clone();
                    self.emit_notification(true, false, &t, &d);
                }
                Ok(serde_json::json!({ "ok": true, "remainingSecs": rem }))
            }

            "setPersonaStatus" => {
                let status = params["status"].as_str().unwrap_or("online").to_string();
                let cm = self.ensure_cm_connected().await?;
                cm.set_persona_state(&status)?;
                Ok(serde_json::json!({ "ok": true, "status": status }))
            }

            "pauseFarm" => {
                self.set_farm_paused(true);
                Ok(serde_json::json!({ "ok": true, "paused": true }))
            }

            "resumeFarm" => {
                self.set_farm_paused(false);
                Ok(serde_json::json!({ "ok": true, "paused": false }))
            }

            // ===================== ACHIEVEMENTS (SAM VIA STEAM3 CM!) =====================
            "getAchievements" => {
                let app_id = params["appId"].as_u64().ok_or("appId ausente")? as u32;
                let cm = self.ensure_cm_connected().await?;
                let (stats_res, rarity) =
                    tokio::join!(cm.get_user_stats(app_id), fetch_global_rarity(app_id));
                let stats = stats_res?;
                let achieved = stats.achievements.iter().filter(|a| a.achieved).count();
                let total = stats.achievements.len();
                Ok(serde_json::json!({
                    "ok": true,
                    "appId": app_id,
                    "achieved": achieved,
                    "total": total,
                    "achievements": stats.achievements,
                    "rarity": rarity,
                }))
            }

            "applyAchievements" => {
                let app_id = params["appId"].as_u64().ok_or("appId ausente")? as u32;
                let changes: Vec<CmAchievementChange> =
                    serde_json::from_value(params["changes"].clone())
                        .map_err(|_| "Alterações de conquistas inválidas.".to_string())?;
                let cm = self.ensure_cm_connected().await?;
                let resume_apps = self.active_farm_apps.lock().unwrap().clone();
                let resume_custom = self.active_custom_game.lock().unwrap().clone();
                let out = cm
                    .store_user_stats(app_id, &changes, &resume_apps, resume_custom.as_deref())
                    .await?;
                let warning = if !out.protected_skipped.is_empty() {
                    Some(format!(
                        "{} conquista(s) protegida(s) pelo servidor do jogo (GS) não podem ser alteradas.",
                        out.protected_skipped.len()
                    ))
                } else {
                    None
                };
                Ok(serde_json::json!({
                    "ok": out.stored > 0 || out.failed.is_empty(),
                    "stored": out.stored,
                    "failed": out.failed,
                    "error": warning,
                }))
            }

            // ===================== AUTH (CREDENTIALS + GUARD / QR / COOKIES) =====================
            "beginCredentialsAuth" => {
                let user = params["username"].as_str().unwrap_or("");
                let pass = params["password"].as_str().unwrap_or("");
                let res = begin_credentials_auth(user, pass, "NextSAM (Android)").await?;
                let code_type = if res.confirmations.iter().any(|c| c == "email_code")
                    && !res.confirmations.iter().any(|c| c == "device_code")
                {
                    "email_code".to_string()
                } else {
                    "device_code".to_string()
                };
                self.spawn_background_auth_poller(
                    "creds",
                    res.client_id.clone(),
                    res.request_id.clone(),
                    res.steam_id64.clone(),
                    code_type,
                    None,
                    None,
                    res.interval_secs,
                );
                Ok(serde_json::to_value(res).unwrap_or_default())
            }

            "submitSteamGuard" => {
                let pending = self.pending_auth.lock().unwrap().clone();
                let cid = params["clientId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .or_else(|| pending.as_ref().map(|p| p.client_id.clone()))
                    .ok_or("Sessão de login expirou. Clique em Entrar novamente.")?;
                let sid = params["steamId64"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .or_else(|| pending.as_ref().map(|p| p.steam_id64.clone()))
                    .ok_or("steamId64 ausente. Clique em Entrar novamente.")?;
                let rid = params["requestId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .or_else(|| pending.as_ref().map(|p| p.request_id.clone()))
                    .unwrap_or_default();
                let code = params["code"].as_str().unwrap_or("");
                let ctype = params["codeType"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or_else(|| pending.as_ref().map(|p| p.code_type.as_str()))
                    .unwrap_or("device_code");

                submit_steam_guard_code(&cid, &sid, code, ctype).await?;

                if !rid.is_empty() {
                    for attempt in 0..3 {
                        if attempt > 0 {
                            tokio::time::sleep(Duration::from_millis(800)).await;
                        }
                        if *self.cm_connected.lock().unwrap() {
                            return Ok(serde_json::json!({
                                "ok": true,
                                "status": "authenticated",
                                "snapshot": self.build_snapshot(),
                            }));
                        }
                        if let Ok(poll) = poll_auth_session(&cid, &rid).await {
                            if let Some(sess) = poll.session {
                                let steam_id = sess.steam_id64.to_string();
                                let acc_name = sess.account_name.clone();
                                let snapshot = self.connect_cm_with_session(sess).await?;
                                return Ok(serde_json::json!({
                                    "ok": true,
                                    "status": "authenticated",
                                    "steamId64": steam_id,
                                    "accountName": acc_name,
                                    "snapshot": snapshot,
                                }));
                            }
                        }
                    }
                }
                Ok(serde_json::json!({ "ok": true, "status": "pending" }))
            }

            "beginQrAuth" => {
                let qr = begin_qr_auth("NextSAM (Android)").await?;
                self.spawn_background_auth_poller(
                    "qr",
                    qr.client_id.clone(),
                    qr.request_id.clone(),
                    String::new(),
                    String::new(),
                    Some(qr.qr_svg.clone()),
                    Some(qr.challenge_url.clone()),
                    qr.interval_secs,
                );
                Ok(serde_json::to_value(qr).unwrap_or_default())
            }

            "pollQrAuth" | "pollAuth" => {
                if *self.cm_connected.lock().unwrap() && self.web_session.lock().unwrap().is_some() {
                    let snap = self.build_snapshot();
                    let sid = snap["webAuth"]["steamId64"].as_str().unwrap_or("").to_string();
                    let acc = snap["webAuth"]["accountName"].as_str().unwrap_or("").to_string();
                    return Ok(serde_json::json!({
                        "status": "authenticated",
                        "steamId64": sid,
                        "accountName": acc,
                        "snapshot": snap,
                    }));
                }

                let pending = self.pending_auth.lock().unwrap().clone();
                let cid = params["clientId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .or_else(|| pending.as_ref().map(|p| p.client_id.clone()))
                    .ok_or("clientId ausente")?;
                let rid = params["requestId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .or_else(|| pending.as_ref().map(|p| p.request_id.clone()))
                    .ok_or("requestId ausente")?;

                let res = poll_auth_session(&cid, &rid).await?;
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
                self.intentional_logout.store(true, Ordering::SeqCst);
                self.cancel_pending_auth();
                self.stop_all_farms();
                let old_cm = self.cm_session.lock().unwrap().take();
                if let Some(cm) = old_cm {
                    cm.disconnect().await;
                }
                *self.cm_connected.lock().unwrap() = false;
                *self.web_session.lock().unwrap() = None;
                *self.avatar_data_url.lock().unwrap() = None;
                self.library.lock().unwrap().clear();
                self.badge_games.lock().unwrap().clear();
                Ok(serde_json::json!({ "ok": true }))
            }

            // ===================== CLEAR RECENT ACTIVITY =====================
            "clearActivity" => {
                self.stop_all_farms();
                let cm = self.ensure_cm_connected().await?;
                cm.play_games(&ACTIVITY_CLEAR_APPS)?;
                tokio::time::sleep(Duration::from_secs(4)).await;
                let _ = cm.play_games(&[]);
                Ok(serde_json::json!({ "successes": 3, "total": 3 }))
            }

            // ===================== HOURS BOOSTER (UP TO 32 GAMES + CUSTOM NON-STEAM) =====================
            "startHoursFarm" => {
                let app_ids: Vec<u32> = serde_json::from_value(params["appIds"].clone())
                    .unwrap_or_default();
                let persona_override = params["personaStatus"].as_str().map(|s| s.to_string());
                let custom_enabled = params["customGameEnabled"].as_bool();
                let custom_name = params["customGameName"].as_str().map(|s| s.to_string());
                self.start_hours_farm(app_ids, persona_override, custom_enabled, custom_name).await
            }

            "stopHoursFarm" => {
                self.stop_all_farms();
                Ok(serde_json::json!({ "ok": true }))
            }

            "resetFarmStats" => {
                let mut s = self.settings.lock().unwrap();
                s.total_farmed_seconds = 0.0;
                s.total_farmed_by_account.clear();
                s.last_session_seconds = 0;
                s.last_session_games_count = 0;
                s.last_session_ended_at = 0;
                save_settings(&self.data_dir, &s);
                let mut hs = self.hours_snapshot.lock().unwrap();
                hs.total_farmed_secs = 0.0;
                Ok(serde_json::to_value(s.clone()).unwrap_or_default())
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
                        self.refresh_session_web_cookies(&mut sess).await;
                        scan_all_badge_drops(&sess).await.map_err(|err| {
                            if *self.cm_connected.lock().unwrap() {
                                format!("Não foi possível ler insígnias web agora ({err}). Tente novamente em alguns segundos.")
                            } else {
                                err
                            }
                        })?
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
                self.stop_all_farms();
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
        custom_enabled_override: Option<bool>,
        custom_name_override: Option<String>,
    ) -> Result<serde_json::Value, String> {
        self.stop_all_farms();
        let cm = self.ensure_cm_connected().await?;

        let account_key = self.current_account_key();
        let target_ids: Vec<u32> = app_ids.into_iter().take(32).collect();

        let settings = {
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
            save_settings(&self.data_dir, &s);
            s.clone()
        };

        let active_custom = if settings.custom_game_enabled && !settings.custom_game_name.trim().is_empty() {
            Some(settings.custom_game_name.trim().to_string())
        } else {
            None
        };

        if target_ids.is_empty() && active_custom.is_none() {
            return Err("Selecione pelo menos um jogo ou ative um Nome Customizado.".into());
        }

        // Item 2: Enforce daily limit ONLY when Safe Mode is ON
        if settings.safe_mode {
            let remaining_daily = settings.farm_daily_limit_hours * 3600.0 - settings.farm_usage_seconds;
            if remaining_daily <= 0.0 {
                return Err("Limite diário do Modo Seguro atingido. Desative o Modo Seguro para farm infinito.".into());
            }
        }

        let desired_status = settings.farm_persona_status.clone();
        if desired_status == "invisible" || desired_status == "online" {
            let _ = cm.set_persona_state(&desired_status);
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
        cm.play_games_with_custom(&target_ids, active_custom.as_deref())?;

        self.save_farm_intent(&PersistedFarmIntent {
            kind: "hours".into(),
            app_ids: target_ids.clone(),
            custom_game_enabled: active_custom.is_some(),
            custom_game_name: active_custom.clone().unwrap_or_default(),
            only_app_id: None,
            persona_status: desired_status.clone(),
        });

        *self.active_farm_apps.lock().unwrap() = target_ids.clone();
        *self.active_custom_game.lock().unwrap() = active_custom.clone();
        self.farm_paused.store(false, Ordering::SeqCst);
        let _ = self.pause_tx.send(false);

        let (stop_tx, mut stop_rx) = watch::channel(false);
        let mut pause_rx = self.pause_tx.subscribe();
        *self.hours_task.lock().unwrap() = Some(RunningTask { stop_tx });

        let req_count = target_ids.len().max(if active_custom.is_some() { 1 } else { 0 });
        let status_label = if desired_status == "invisible" { "Invisível" } else { "Online" };
        let notif_title = if let Some(ref cn) = active_custom {
            if target_ids.is_empty() {
                format!("Jogando: {cn}")
            } else {
                format!("{cn} (+{} jogos)", target_ids.len())
            }
        } else {
            format!("Farm de Horas ({req_count} jogos)")
        };

        self.emit_notification(true, false, &notif_title, &format!("00h 00m • {status_label}"));

        let state = Arc::clone(self);
        let saved_custom = active_custom.clone();
        let acc_key_for_stats = self.current_account_key();
        tokio::spawn(async move {
            let mut active_secs = 0u64;
            let mut flushed_secs = 0u64;
            let mut last_keepalive_secs = 0u64;
            let stop_reason: String;

            loop {
                let manual_paused = state.farm_paused.load(Ordering::SeqCst);
                let cur_s = state.settings.lock().unwrap().clone();
                let auto_pr = cur_s.auto_pause_resume;
                let mut blocked = auto_pr && *state.cm_blocked.lock().unwrap();

                // Active liveness check against SteamCmSession dead-peer watchdog
                let (cm_alive, hb_ago) = {
                    let guard = state.cm_session.lock().unwrap();
                    match guard.as_ref() {
                        Some(c) => (c.is_alive(), c.secs_since_last_rx()),
                        None => (false, 999),
                    }
                };
                if !cm_alive && *state.cm_connected.lock().unwrap() {
                    *state.cm_connected.lock().unwrap() = false;
                }
                let is_connected = *state.cm_connected.lock().unwrap() && cm_alive;

                // Item 3: Independent Auto-Resume with safe 25s backoff after external game closes
                let mut pause_reason: Option<String> = None;
                if manual_paused {
                    pause_reason = Some("Pausado manualmente".into());
                } else if blocked {
                    let unb_opt = *state.unblocked_since.lock().unwrap();
                    if let Some(since) = unb_opt {
                        let elapsed_unb = since.elapsed().as_secs();
                        if elapsed_unb >= 25 {
                            *state.cm_blocked.lock().unwrap() = false;
                            *state.unblocked_since.lock().unwrap() = None;
                            blocked = false;
                            if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                                let _ = cur_cm.play_games_with_custom(&target_ids, saved_custom.as_deref());
                            }
                            state.emit(
                                "toast",
                                serde_json::json!({ "message": "Jogo no PC fechado — Hour Booster retomado!" }),
                            );
                        } else {
                            pause_reason = Some(format!("Jogo fechado — retomando em {}s...", 25 - elapsed_unb));
                        }
                    } else {
                        pause_reason = Some("Auto-Pause: jogando em outro dispositivo".into());
                    }
                } else if !is_connected {
                    pause_reason = Some("Reconectando automaticamente à Steam...".into());
                }

                let paused_any = manual_paused || blocked || !is_connected;

                // Periodic 15-minute soft refresh of CMsgClientGamesPlayed to guarantee 24/7 persistence
                if !paused_any && active_secs >= last_keepalive_secs + 900 {
                    last_keepalive_secs = active_secs;
                    if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                        let _ = cur_cm.play_games_with_custom(&target_ids, saved_custom.as_deref());
                    }
                }

                // Periodic 30s disk checkpoint so 24h+ sessions NEVER lose farmed hours!
                let mut cur_s_fresh = cur_s;
                if active_secs >= flushed_secs + 30 {
                    let delta = (active_secs - flushed_secs) as f64;
                    flushed_secs = active_secs;
                    let mut s = state.settings.lock().unwrap();
                    ensure_usage_day(&mut s);
                    s.farm_usage_seconds += delta;
                    s.total_farmed_seconds += delta;
                    *s.total_farmed_by_account.entry(acc_key_for_stats.clone()).or_insert(0.0) += delta;
                    s.last_session_seconds = active_secs;
                    s.last_session_games_count = req_count;
                    s.last_session_ended_at = Local::now().timestamp();
                    save_settings(&state.data_dir, &s);
                    cur_s_fresh = s.clone();
                }

                let unflushed = active_secs.saturating_sub(flushed_secs) as f64;
                let daily_used = cur_s_fresh.farm_usage_seconds + unflushed;
                let total_farmed_live = cur_s_fresh.total_farmed_seconds + unflushed;
                let sleep_rem = state.sleep_remaining_secs();
                let rec_count = state.reconnect_count.load(Ordering::Relaxed);
                let net_type = if is_connected {
                    state.network_type.lock().unwrap().clone()
                } else {
                    "Reconectando...".into()
                };

                let snap = HoursFarmSnapshot {
                    active: true,
                    elapsed_secs: active_secs,
                    active_app_ids: if paused_any { Vec::new() } else { target_ids.clone() },
                    selected_count: req_count,
                    active_count: if paused_any { 0 } else { req_count },
                    daily_used_secs: daily_used,
                    persona_status: desired_status.clone(),
                    paused: paused_any,
                    pause_reason,
                    sleep_timer_remaining_secs: sleep_rem,
                    infinite_mode: !cur_s_fresh.safe_mode,
                    custom_game_name: saved_custom.clone(),
                    total_farmed_secs: total_farmed_live,
                    reconnect_count: rec_count,
                    network_type: net_type.clone(),
                    last_heartbeat_ago_secs: hb_ago,
                };
                *state.hours_snapshot.lock().unwrap() = snap.clone();
                state.emit("hoursFarmUpdate", serde_json::to_value(snap).unwrap_or_default());

                if !paused_any && active_secs % 5 == 0 {
                    let h = active_secs / 3600;
                    let m = (active_secs % 3600) / 60;
                    let mode_tag = if !cur_s_fresh.safe_mode { "∞" } else { status_label };
                    let rec_suffix = if rec_count > 0 {
                        format!(" • {rec_count}x rec")
                    } else {
                        String::new()
                    };
                    state.emit_notification(
                        true,
                        false,
                        &notif_title,
                        &format!("{h:02}h {m:02}m • {mode_tag} • {net_type}{rec_suffix}"),
                    );
                }

                // Item 8: Sleep Timer stops farm even when Safe Mode is OFF!
                if state.sleep_expired() {
                    *state.sleep_deadline.lock().unwrap() = None;
                    stop_reason = "Sleep Timer concluído! Farm encerrado automaticamente.".into();
                    break;
                }

                // Item 2: Session & daily limits ONLY enforced when Safe Mode is ON!
                if cur_s_fresh.safe_mode {
                    if cur_s_fresh.farm_target_hours > 0.0 && active_secs as f64 >= cur_s_fresh.farm_target_hours * 3600.0 {
                        stop_reason = "Meta da sessão atingida! Farm encerrado.".into();
                        break;
                    }
                    if daily_used >= cur_s_fresh.farm_daily_limit_hours * 3600.0 {
                        stop_reason = "Limite diário atingido! Farm encerrado.".into();
                        break;
                    }
                }

                // Item 7: If CM disconnected on network switch or dead socket, reconnect loop restores it!
                if !is_connected && !state.intentional_logout.load(Ordering::SeqCst) {
                    state.spawn_reconnect_loop();
                }

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {
                        if !paused_any {
                            active_secs += 1;
                        }
                    }
                    _ = pause_rx.changed() => {}
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            stop_reason = "Farm de horas interrompido.".into();
                            break;
                        }
                    }
                }
            }

            if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                let _ = cur_cm.play_games(&[]);
            }
            state.clear_farm_intent();
            state.active_farm_apps.lock().unwrap().clear();
            *state.active_custom_game.lock().unwrap() = None;
            state.farm_paused.store(false, Ordering::SeqCst);
            *state.sleep_deadline.lock().unwrap() = None;

            let remaining_delta = active_secs.saturating_sub(flushed_secs) as f64;
            let (restore, final_daily, final_total, final_inf) = {
                let mut s = state.settings.lock().unwrap();
                ensure_usage_day(&mut s);
                s.farm_usage_seconds += remaining_delta;
                s.total_farmed_seconds += remaining_delta;
                *s.total_farmed_by_account.entry(acc_key_for_stats.clone()).or_insert(0.0) += remaining_delta;
                if active_secs > 0 {
                    s.last_session_seconds = active_secs;
                    s.last_session_games_count = req_count;
                    s.last_session_ended_at = Local::now().timestamp();
                }
                save_settings(&state.data_dir, &s);
                (
                    s.restore_online_after_farm && desired_status == "invisible",
                    s.farm_usage_seconds,
                    s.total_farmed_seconds,
                    !s.safe_mode,
                )
            };
            if restore {
                if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                    let _ = cur_cm.set_persona_state("online");
                }
            }

            let final_snap = HoursFarmSnapshot {
                active: false,
                elapsed_secs: 0,
                active_app_ids: Vec::new(),
                selected_count: req_count,
                active_count: 0,
                daily_used_secs: final_daily,
                persona_status: desired_status,
                paused: false,
                pause_reason: None,
                sleep_timer_remaining_secs: None,
                infinite_mode: final_inf,
                custom_game_name: None,
                total_farmed_secs: final_total,
                reconnect_count: state.reconnect_count.load(Ordering::Relaxed),
                network_type: state.network_type.lock().unwrap().clone(),
                last_heartbeat_ago_secs: 0,
            };
            *state.hours_snapshot.lock().unwrap() = final_snap.clone();
            state.hours_task.lock().unwrap().take();
            state.emit("hoursFarmUpdate", serde_json::to_value(final_snap).unwrap_or_default());
            state.emit_notification(false, false, "NextSAM", &stop_reason);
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
        let cm = self.ensure_cm_connected().await?;
        let mut session = self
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
            let scan = match scan_all_badge_drops(&session).await {
                Ok(s) => s,
                Err(e) if e.contains("SESSION_EXPIRED") && !session.refresh_token.is_empty() => {
                    self.refresh_session_web_cookies(&mut session).await;
                    scan_all_badge_drops(&session).await?
                }
                Err(e) => return Err(e),
            };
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
        self.farm_paused.store(false, Ordering::SeqCst);
        let _ = self.pause_tx.send(false);
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let (check_now_tx, mut check_now_rx) = watch::channel(0u64);
        let mut pause_rx = self.pause_tx.subscribe();
        *self.card_task.lock().unwrap() = Some(RunningCardTask { stop_tx, check_now_tx });

        self.save_farm_intent(&PersistedFarmIntent {
            kind: "cards".into(),
            app_ids: Vec::new(),
            custom_game_enabled: false,
            custom_game_name: String::new(),
            only_app_id,
            persona_status: desired_status.clone(),
        });

        let total_initial_cards: u32 = initial_games.iter().map(|g| g.drops_remaining).sum();
        self.emit_notification(
            true,
            false,
            "Farm de Cartas iniciado",
            &format!("{total_initial_cards} cartas restantes • {eligible_count} jogo(s)"),
        );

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
                if state.sleep_expired() {
                    *state.sleep_deadline.lock().unwrap() = None;
                    stop_reason = "Sleep Timer concluído! Farm de cartas encerrado.".into();
                    break;
                }

                // Wait while user paused via notification
                while state.farm_paused.load(Ordering::SeqCst) {
                    tokio::select! {
                        _ = pause_rx.changed() => {}
                        _ = stop_rx.changed() => {
                            stop_reason = "Farm de cartas interrompido.".into();
                            break 'outer;
                        }
                    }
                }

                // Wait while reconnecting after Wi-Fi/4G switch
                if !*state.cm_connected.lock().unwrap() {
                    state.spawn_reconnect_loop();
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(3)) => continue,
                        _ = stop_rx.changed() => {
                            stop_reason = "Farm de cartas interrompido.".into();
                            break 'outer;
                        }
                    }
                }

                // Wait while another PC/Deck is playing (only if auto_pause_resume is ON)
                if state.settings.lock().unwrap().auto_pause_resume && *state.cm_blocked.lock().unwrap() {
                    let ready_to_resume = state
                        .unblocked_since
                        .lock()
                        .unwrap()
                        .map(|s| s.elapsed() >= Duration::from_secs(25))
                        .unwrap_or(false);
                    if ready_to_resume {
                        *state.cm_blocked.lock().unwrap() = false;
                        *state.unblocked_since.lock().unwrap() = None;
                    } else {
                        state.emit_notification(true, true, "NextSAM — Auto-Pause", "Jogando no PC • retomará ao fechar");
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(5)) => continue,
                            _ = stop_rx.changed() => {
                                stop_reason = "Farm de cartas interrompido.".into();
                                break 'outer;
                            }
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
                *state.active_farm_apps.lock().unwrap() = target_ids.clone();

                let cur_cm_opt = state.cm_session.lock().unwrap().clone();
                if let Some(ref cur_cm) = cur_cm_opt {
                    if cur_cm.play_games(&target_ids).is_err() {
                        state.spawn_reconnect_loop();
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        continue;
                    }
                } else {
                    state.spawn_reconnect_loop();
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                }

                if phase == "warming_batch" {
                    state.push_card_log("info", format!("Aquecendo {} jogos (< {:.1}h) via CM...", batch.len(), threshold));
                } else {
                    let g = &batch[0];
                    state.push_card_log("info", format!("Farmando solo: {} ({} cartas • {:.1}h)", g.name, g.drops_remaining, g.playtime_hours));
                }

                let notif_title = if phase == "warming_batch" {
                    format!("Aquecendo {} jogos", batch.len())
                } else {
                    batch[0].name.clone()
                };
                let (init_total, _) = {
                    let bg = state.badge_games.lock().unwrap();
                    (bg.iter().map(|g| g.drops_remaining).sum::<u32>(), bg.len())
                };
                state.emit_notification(
                    true,
                    false,
                    &notif_title,
                    &format!("{init_total} cartas restantes • +{cards_dropped_session} dropadas"),
                );

                let mut cycle_secs_active = 0u64;
                while cycle_secs_active < check_secs {
                    if state.sleep_expired() {
                        *state.sleep_deadline.lock().unwrap() = None;
                        if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                            let _ = cur_cm.play_games(&[]);
                        }
                        stop_reason = "Sleep Timer concluído! Farm de cartas encerrado.".into();
                        break 'outer;
                    }
                    let auto_pr = state.settings.lock().unwrap().auto_pause_resume;
                    if auto_pr && *state.cm_blocked.lock().unwrap() {
                        break;
                    }
                    let paused = state.farm_paused.load(Ordering::SeqCst) || !*state.cm_connected.lock().unwrap();
                    let elapsed = started.elapsed().as_secs();
                    let rem = check_secs.saturating_sub(cycle_secs_active);
                    let (total_cards, games_rem) = {
                        let bg = state.badge_games.lock().unwrap();
                        (bg.iter().map(|g| g.drops_remaining).sum(), bg.iter().filter(|g| g.drops_remaining > 0).count())
                    };

                    let snap = CardFarmSnapshot {
                        active: true,
                        phase: if paused { "paused".into() } else { phase.into() },
                        active_app_ids: if paused { Vec::new() } else { target_ids.clone() },
                        active_game_names: target_names.clone(),
                        elapsed_secs: elapsed,
                        next_check_in_secs: rem,
                        cards_dropped_session,
                        total_cards_remaining: total_cards,
                        games_remaining: games_rem,
                        persona_status: desired_status.clone(),
                        logs: state.card_logs.lock().unwrap().clone(),
                        paused,
                        pause_reason: if paused { Some("Pausado / Reconectando".into()) } else { None },
                        sleep_timer_remaining_secs: state.sleep_remaining_secs(),
                        reconnect_count: state.reconnect_count.load(Ordering::Relaxed),
                        network_type: state.network_type.lock().unwrap().clone(),
                    };
                    *state.card_snapshot.lock().unwrap() = snap.clone();
                    state.emit("cardFarmUpdate", serde_json::to_value(snap).unwrap_or_default());

                    if !paused && cycle_secs_active > 0 && cycle_secs_active % 10 == 0 {
                        state.emit_notification(
                            true,
                            false,
                            &notif_title,
                            &format!("{total_cards} cartas restantes • +{cards_dropped_session} dropadas"),
                        );
                    }

                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {
                            if !paused {
                                cycle_secs_active += 1;
                            }
                        }
                        _ = pause_rx.changed() => {}
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() {
                                if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                                    let _ = cur_cm.play_games(&[]);
                                }
                                stop_reason = "Farm de cartas interrompido.".into();
                                break 'outer;
                            }
                        }
                        _ = check_now_rx.changed() => break,
                    }
                }

                // Clean drop trigger pulse
                if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                    let _ = cur_cm.play_games(&[]);
                }
                if *stop_rx.borrow() {
                    stop_reason = "Farm de cartas interrompido.".into();
                    break 'outer;
                }

                state.push_card_log("info", "Pulso de drop: verificando novas cartas na Steam...");
                tokio::time::sleep(Duration::from_secs(4)).await;

                let mut active_sess = state.web_session.lock().unwrap().clone().unwrap_or_else(|| session.clone());
                if phase == "solo_drop" && batch.len() == 1 {
                    let g = &batch[0];
                    let res = match check_single_game_drops(&active_sess, g.app_id).await {
                        Ok(r) => Ok(r),
                        Err(e) if e.contains("SESSION_EXPIRED") => {
                            state.refresh_session_web_cookies(&mut active_sess).await;
                            check_single_game_drops(&active_sess, g.app_id).await
                        }
                        Err(e) => Err(e),
                    };
                    if let Ok((new_drops, new_hours)) = res {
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
                    let res = match scan_all_badge_drops(&active_sess).await {
                        Ok(r) => Ok(r),
                        Err(e) if e.contains("SESSION_EXPIRED") => {
                            state.refresh_session_web_cookies(&mut active_sess).await;
                            scan_all_badge_drops(&active_sess).await
                        }
                        Err(e) => Err(e),
                    };
                    if let Ok(scan) = res {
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

            if let Some(cur_cm) = state.cm_session.lock().unwrap().clone() {
                let _ = cur_cm.play_games(&[]);
                if state.settings.lock().unwrap().restore_online_after_farm && desired_status == "invisible" {
                    let _ = cur_cm.set_persona_state("online");
                }
            }
            state.clear_farm_intent();
            state.active_farm_apps.lock().unwrap().clear();
            state.farm_paused.store(false, Ordering::SeqCst);
            *state.sleep_deadline.lock().unwrap() = None;
            if cards_dropped_session > 0 {
                let mut s = state.settings.lock().unwrap();
                s.total_cards_dropped_lifetime += cards_dropped_session;
                save_settings(&state.data_dir, &s);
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
                paused: false,
                pause_reason: None,
                sleep_timer_remaining_secs: None,
                reconnect_count: state.reconnect_count.load(Ordering::Relaxed),
                network_type: state.network_type.lock().unwrap().clone(),
            };
            *state.card_snapshot.lock().unwrap() = final_snap.clone();
            state.card_task.lock().unwrap().take();
            state.emit("cardFarmUpdate", serde_json::to_value(final_snap).unwrap_or_default());
            state.emit_notification(false, false, "NextSAM", &stop_reason);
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
    let _ = save_settings_checked(dir, s);
}

fn save_settings_checked(dir: &PathBuf, s: &AppSettings) -> Result<(), String> {
    let _ = fs::create_dir_all(dir);
    let path = dir.join("settings.json");
    let json = serde_json::to_string_pretty(s)
        .map_err(|e| format!("Falha ao serializar preferências: {e}"))?;
    let tmp = dir.join("settings.json.tmp");
    if fs::write(&tmp, &json).is_ok() {
        if fs::rename(&tmp, &path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp);
    }
    fs::write(&path, &json).map_err(|e| format!("Falha ao salvar preferências: {e}"))
}

fn ensure_usage_day(settings: &mut AppSettings) {
    let today = Local::now().format("%Y-%m-%d").to_string();
    if settings.farm_usage_date != today {
        settings.farm_usage_date = today;
        settings.farm_usage_seconds = 0.0;
    }
}

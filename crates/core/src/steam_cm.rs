use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio_tungstenite::tungstenite::Message;

use crate::binary_vdf::{parse_achievements_schema, SchemaAchievement};
use crate::models::{CmAchievementChange, CmAchievementItem, GameEntry};
use crate::pb::{self, PbField, PbReader};
use crate::steam_auth::ensure_rustls_provider;

const PROTO_MASK: u32 = 0x8000_0000;
const EMSG_MULTI: u32 = 1;
const EMSG_SERVICE_METHOD_RESPONSE: u32 = 147;
const EMSG_SERVICE_METHOD_CALL_FROM_CLIENT: u32 = 151;
const EMSG_CLIENT_HEARTBEAT: u32 = 703;
const EMSG_CLIENT_LOGOFF: u32 = 706;
const EMSG_CLIENT_CHANGE_STATUS: u32 = 716;
const EMSG_CLIENT_GAMES_PLAYED: u32 = 742;
const EMSG_CLIENT_LOGON_RESPONSE: u32 = 751;
const EMSG_CLIENT_LOGGED_OFF: u32 = 757;
const EMSG_CLIENT_PERSONA_STATE: u32 = 766;
const EMSG_CLIENT_ACCOUNT_INFO: u32 = 768;
const EMSG_CLIENT_GET_USER_STATS: u32 = 818;
const EMSG_CLIENT_GET_USER_STATS_RESPONSE: u32 = 819;
const EMSG_CLIENT_STORE_USER_STATS_RESPONSE: u32 = 821;
const EMSG_CLIENT_STORE_USER_STATS2: u32 = 5466;
const EMSG_CLIENT_LOGON: u32 = 5514;
const EMSG_CLIENT_PLAYING_SESSION_STATE: u32 = 9600;

/// Public SteamID template (Universe=Public(1), Type=Individual(1), Instance=Desktop(1), AccountId=0)
const ANON_INDIVIDUAL_STEAM_ID: u64 = 0x0110_0001_0000_0000;

#[derive(Debug, Clone)]
pub enum CmEvent {
    LoggedOn { steam_id: u64, eresult: i32 },
    AccountInfo { persona_name: String },
    PersonaState { persona_name: String, avatar_hash: String },
    PlayingSessionState { blocked: bool, app_id: u32 },
    LoggedOff { eresult: i32 },
    Disconnected { reason: String },
}

#[derive(Debug, Clone)]
pub struct CmUserStatsSnapshot {
    pub app_id: u32,
    pub crc_stats: u32,
    pub raw_stats: HashMap<u32, u32>,
    pub schema: Vec<SchemaAchievement>,
    pub achievements: Vec<CmAchievementItem>,
}

#[derive(Debug, Clone)]
pub struct CmStoreStatsOutcome {
    pub stored: usize,
    pub failed: Vec<String>,
    pub protected_skipped: Vec<String>,
}

pub fn persona_state_code(status: &str) -> u32 {
    match status {
        "offline" => 0,
        "online" => 1,
        "away" => 3,
        "invisible" => 7,
        _ => 1,
    }
}

const FALLBACK_CM_SERVERS: &[&str] = &[
    "ext1-gru1.steamserver.net:27019",
    "ext1-iad1.steamserver.net:27019",
    "ext2-iad1.steamserver.net:27019",
    "ext1-fra1.steamserver.net:27019",
    "ext1-lhr1.steamserver.net:27019",
];

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Discovers live Steam3 CM WebSocket endpoints from Valve's directory API (fast 5s timeout),
/// appending known official fallback endpoints if the directory call flakes on mobile switchover.
/// Rotates the candidate list across calls so reconnects don't hammer the same unreachable PoP.
pub async fn discover_cm_servers() -> Result<Vec<String>, String> {
    ensure_rustls_provider();
    let mut endpoints = Vec::new();
    if let Ok(client) = reqwest::Client::builder()
        .user_agent(crate::steam_auth::BROWSER_UA)
        .timeout(Duration::from_secs(5))
        .connect_timeout(Duration::from_secs(4))
        .build()
    {
        let url = "https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid=0&cmtype=websockets&maxcount=20";
        if let Ok(resp) = client.get(url).send().await {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(arr) = json["response"]["serverlist"].as_array() {
                    for item in arr {
                        if let Some(ep) = item["endpoint"].as_str() {
                            if !ep.is_empty() {
                                endpoints.push(ep.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    for &fb in FALLBACK_CM_SERVERS {
        if !endpoints.iter().any(|e| e == fb) {
            endpoints.push(fb.to_string());
        }
    }
    if endpoints.is_empty() {
        return Err("Nenhum servidor CM WebSocket retornado pela Steam.".into());
    }
    // Mild rotation across the top endpoints so retries try fresh Valve edge PoPs
    let top_n = endpoints.len().min(6);
    if top_n > 1 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        endpoints[..top_n].rotate_left(nanos % top_n);
    }
    Ok(endpoints)
}

fn build_proto_packet(
    emsg: u32,
    steam_id: u64,
    session_id: i32,
    job_id_source: Option<u64>,
    target_job_name: Option<&str>,
    body: &[u8],
) -> Vec<u8> {
    let mut hdr = Vec::with_capacity(48);
    if steam_id != 0 {
        pb::write_fixed64(&mut hdr, 1, steam_id);
    }
    if session_id != 0 {
        pb::write_int32(&mut hdr, 2, session_id);
    }
    if let Some(jid) = job_id_source {
        pb::write_fixed64(&mut hdr, 10, jid);
    }
    if let Some(name) = target_job_name {
        pb::write_string(&mut hdr, 12, name);
    }

    let mut out = Vec::with_capacity(8 + hdr.len() + body.len());
    out.extend_from_slice(&(emsg | PROTO_MASK).to_le_bytes());
    out.extend_from_slice(&(hdr.len() as u32).to_le_bytes());
    out.extend_from_slice(&hdr);
    out.extend_from_slice(body);
    out
}

#[derive(Debug, Default)]
struct ParsedHeader {
    steam_id: u64,
    session_id: i32,
    job_id_target: u64,
    eresult: i32,
}

fn parse_proto_packet(data: &[u8]) -> Option<(u32, ParsedHeader, &[u8])> {
    if data.len() < 8 {
        return None;
    }
    let raw_emsg = u32::from_le_bytes(data[0..4].try_into().ok()?);
    if (raw_emsg & PROTO_MASK) == 0 {
        return None;
    }
    let emsg = raw_emsg & !PROTO_MASK;
    let hdr_len = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
    if 8 + hdr_len > data.len() {
        return None;
    }
    let hdr_bytes = &data[8..8 + hdr_len];
    let body = &data[8 + hdr_len..];

    let mut hdr = ParsedHeader::default();
    let mut r = PbReader::new(hdr_bytes);
    while let Some((f, v)) = r.next_field() {
        match (f, v) {
            (1, PbField::Fixed64(v)) => hdr.steam_id = v,
            (2, PbField::Varint(v)) => hdr.session_id = v as i32,
            (11, PbField::Fixed64(v)) => hdr.job_id_target = v,
            (13, PbField::Varint(v)) => hdr.eresult = v as i32,
            _ => {}
        }
    }
    Some((emsg, hdr, body))
}

fn unpack_multi(body: &[u8]) -> Vec<Vec<u8>> {
    let mut size_unzipped = 0u32;
    let mut payload: &[u8] = &[];
    let mut r = PbReader::new(body);
    while let Some((f, v)) = r.next_field() {
        match (f, v) {
            (1, PbField::Varint(sz)) => size_unzipped = sz as u32,
            (2, PbField::Bytes(b)) => payload = b,
            _ => {}
        }
    }

    let raw_buf: Vec<u8> = if size_unzipped > 0 {
        let mut decoder = GzDecoder::new(payload);
        let mut out = Vec::with_capacity(size_unzipped as usize);
        if decoder.read_to_end(&mut out).is_err() {
            return Vec::new();
        }
        out
    } else {
        payload.to_vec()
    };

    let mut packets = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= raw_buf.len() {
        let len = u32::from_le_bytes(raw_buf[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + len > raw_buf.len() {
            break;
        }
        packets.push(raw_buf[pos..pos + len].to_vec());
        pos += len;
    }
    packets
}

/// Standard IEEE 802.3 CRC32 (matches Valve's Non-Steam shortcut GameID calculation).
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Computes a Valve 64-bit `GameID` for a Non-Steam shortcut game (`app_type = 2 = SHORTCUT`,
/// `mod_id = CRC32(name) | 0x80000000`), identical to SteamKit2 / JavaSteam / IdleDaddy.
pub fn compute_non_steam_game_id(custom_name: &str) -> u64 {
    let mod_id = crc32_ieee(custom_name.as_bytes()) | 0x8000_0000;
    ((mod_id as u64) << 32) | (2u64 << 24)
}

/// Encodes `CMsgClientGamesPlayed` protobuf body, supporting both real AppIDs and an optional
/// custom Non-Steam game camouflage (`game_extra_info` on field 7).
/// When both are empty, sends a single entry with `game_id = 0` so Steam cleanly stops playing.
fn encode_games_played_body(app_ids: &[u32], custom_game_name: Option<&str>) -> Vec<u8> {
    let mut body = Vec::new();
    let custom = custom_game_name.map(str::trim).filter(|s| !s.is_empty());

    if app_ids.is_empty() && custom.is_none() {
        let mut game_played = Vec::new();
        pb::write_fixed64(&mut game_played, 2, 0);
        pb::write_bytes(&mut body, 1, &game_played);
        return body;
    }

    let mut slots_left = 32usize;
    if let Some(name) = custom {
        let mut game_played = Vec::new();
        pb::write_fixed64(&mut game_played, 2, compute_non_steam_game_id(name));
        pb::write_string(&mut game_played, 7, name); // field 7 = game_extra_info
        pb::write_bytes(&mut body, 1, &game_played);
        slots_left = slots_left.saturating_sub(1);
    }

    for &app_id in app_ids.iter().take(slots_left) {
        let mut game_played = Vec::new();
        pb::write_fixed64(&mut game_played, 2, app_id as u64); // field 2 = game_id (fixed64)
        pb::write_bytes(&mut body, 1, &game_played);
    }
    body
}

enum OutboundFrame {
    Binary(Vec<u8>),
    Ping,
    Pong(Vec<u8>),
}

/// Live Steam3 CM WebSocket session handle (used on Android and optionally on Desktop
/// for custom non-Steam games, idling up to 32 games, achievements via CM, and persona info).
pub struct SteamCmSession {
    tx: mpsc::UnboundedSender<OutboundFrame>,
    steam_id: Arc<AtomicU64>,
    session_id: Arc<std::sync::atomic::AtomicI32>,
    job_seq: Arc<AtomicU64>,
    last_rx_epoch: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
    pending_jobs: Arc<Mutex<HashMap<u64, oneshot::Sender<(i32, Vec<u8>)>>>>,
    pending_get_stats: Arc<Mutex<HashMap<u64, oneshot::Sender<Vec<u8>>>>>,
    pending_store_stats: Arc<Mutex<HashMap<u64, oneshot::Sender<Vec<u8>>>>>,
    shutdown_tx: Mutex<Option<oneshot::Sender<()>>>,
    closed_tx: tokio::sync::watch::Sender<bool>,
}

impl SteamCmSession {
    /// Connects to Steam3 CM WebSocket and logs on using `account_name` + `refresh_token`.
    pub async fn connect_and_logon(
        account_name: &str,
        refresh_token: &str,
        event_tx: mpsc::UnboundedSender<CmEvent>,
    ) -> Result<(Arc<Self>, u64, String), String> {
        ensure_rustls_provider();
        let servers = discover_cm_servers().await?;

        let mut ws_stream = None;
        let mut last_err = String::new();
        for ep in servers.iter().take(5) {
            let url = format!("wss://{ep}/cmsocket/");
            match tokio::time::timeout(
                Duration::from_secs(6),
                tokio_tungstenite::connect_async(&url),
            )
            .await
            {
                Ok(Ok((stream, _))) => {
                    ws_stream = Some(stream);
                    break;
                }
                Ok(Err(e)) => last_err = e.to_string(),
                Err(_) => last_err = "Timeout ao conectar no servidor CM.".into(),
            }
        }

        let stream = ws_stream
            .ok_or_else(|| format!("Não foi possível conectar aos servidores Steam CM: {last_err}"))?;

        let (mut ws_write, mut ws_read) = stream.split();
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<OutboundFrame>();
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let (closed_tx, mut closed_rx) = tokio::sync::watch::channel(false);

        let steam_id_atom = Arc::new(AtomicU64::new(ANON_INDIVIDUAL_STEAM_ID));
        let session_id_atom = Arc::new(std::sync::atomic::AtomicI32::new(0));
        let job_seq = Arc::new(AtomicU64::new(100));
        let last_rx_epoch = Arc::new(AtomicU64::new(now_epoch_secs()));
        let alive_atom = Arc::new(AtomicBool::new(true));
        let pending_jobs: Arc<Mutex<HashMap<u64, oneshot::Sender<(i32, Vec<u8>)>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let pending_get_stats: Arc<Mutex<HashMap<u64, oneshot::Sender<Vec<u8>>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let pending_store_stats: Arc<Mutex<HashMap<u64, oneshot::Sender<Vec<u8>>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let (logon_tx, logon_rx) = oneshot::channel::<Result<(u64, i32, u64), String>>();
        let logon_slot = Arc::new(Mutex::new(Some(logon_tx)));
        let persona_slot = Arc::new(Mutex::new(String::new()));

        // Writer + Heartbeat + Dead-Peer Watchdog task (kills zombie half-open NAT sockets after 55s!)
        let hb_steam_id = Arc::clone(&steam_id_atom);
        let hb_session_id = Arc::clone(&session_id_atom);
        let hb_last_rx = Arc::clone(&last_rx_epoch);
        let hb_alive = Arc::clone(&alive_atom);
        let hb_events = event_tx.clone();
        let hb_closed_tx = closed_tx.clone();
        let writer_handle = tokio::spawn(async move {
            let mut hb_interval = tokio::time::interval(Duration::from_secs(20));
            hb_interval.tick().await;
            let mut err_reason: Option<String> = None;
            loop {
                tokio::select! {
                    Some(frame) = out_rx.recv() => {
                        let msg = match frame {
                            OutboundFrame::Binary(pkt) => Message::Binary(pkt.into()),
                            OutboundFrame::Ping => Message::Ping(Vec::new().into()),
                            OutboundFrame::Pong(data) => Message::Pong(data.into()),
                        };
                        if let Err(e) = ws_write.send(msg).await {
                            err_reason = Some(format!("Erro ao enviar frame CM: {e}"));
                            break;
                        }
                    }
                    _ = hb_interval.tick() => {
                        let age = now_epoch_secs().saturating_sub(hb_last_rx.load(Ordering::Relaxed));
                        if age >= 55 {
                            // Zombie half-open TCP socket (mobile NAT/Doze): tear down so reconnect loop recovers!
                            let _ = ws_write.close().await;
                            err_reason = Some(format!("Conexão CM sem resposta há {age}s (watchdog)"));
                            break;
                        }
                        let sid = hb_steam_id.load(Ordering::Relaxed);
                        let sess = hb_session_id.load(Ordering::Relaxed);
                        if sess != 0 {
                            let hb = build_proto_packet(EMSG_CLIENT_HEARTBEAT, sid, sess, None, None, &[]);
                            if let Err(e) = ws_write.send(Message::Binary(hb.into())).await {
                                err_reason = Some(format!("Erro ao enviar heartbeat CM: {e}"));
                                break;
                            }
                        }
                        // Also send WebSocket Ping so server responds with Pong even if no CM messages arrive!
                        if let Err(e) = ws_write.send(Message::Ping(Vec::new().into())).await {
                            err_reason = Some(format!("Erro ao enviar ping WebSocket: {e}"));
                            break;
                        }
                    }
                    _ = &mut shutdown_rx => {
                        let sid = hb_steam_id.load(Ordering::Relaxed);
                        let sess = hb_session_id.load(Ordering::Relaxed);
                        if sess != 0 {
                            let logoff = build_proto_packet(EMSG_CLIENT_LOGOFF, sid, sess, None, None, &[]);
                            let _ = ws_write.send(Message::Binary(logoff.into())).await;
                        }
                        let _ = ws_write.close().await;
                        hb_alive.store(false, Ordering::SeqCst);
                        let _ = hb_closed_tx.send(true);
                        break;
                    }
                }
            }
            if let Some(reason) = err_reason {
                let _ = hb_closed_tx.send(true);
                if hb_alive.swap(false, Ordering::SeqCst) {
                    let _ = hb_events.send(CmEvent::Disconnected { reason });
                }
            }
        });

        // Reader task (hard 65s read timeout + immediate cancel via closed_rx so it NEVER hangs!)
        let r_steam_id = Arc::clone(&steam_id_atom);
        let r_session_id = Arc::clone(&session_id_atom);
        let r_last_rx = Arc::clone(&last_rx_epoch);
        let r_alive = Arc::clone(&alive_atom);
        let r_out_tx = out_tx.clone();
        let r_jobs = Arc::clone(&pending_jobs);
        let r_get_stats = Arc::clone(&pending_get_stats);
        let r_store_stats = Arc::clone(&pending_store_stats);
        let r_logon = Arc::clone(&logon_slot);
        let r_persona = Arc::clone(&persona_slot);
        let r_events = event_tx.clone();

        tokio::spawn(async move {
            let mut disconnect_reason = "Conexão encerrada".to_string();
            loop {
                let next_res = tokio::select! {
                    res = tokio::time::timeout(Duration::from_secs(65), ws_read.next()) => res,
                    _ = closed_rx.changed() => {
                        if *closed_rx.borrow() {
                            break;
                        }
                        continue;
                    }
                };
                let msg_opt = match next_res {
                    Ok(opt) => opt,
                    Err(_) => {
                        disconnect_reason = "Timeout de leitura WebSocket (65s sem pacotes)".into();
                        break;
                    }
                };
                let Some(msg_res) = msg_opt else { break };
                let msg = match msg_res {
                    Ok(m) => m,
                    Err(e) => {
                        disconnect_reason = format!("Erro WebSocket: {e}");
                        break;
                    }
                };
                // Any valid frame from Steam server proves the TCP/TLS link is genuinely alive!
                r_last_rx.store(now_epoch_secs(), Ordering::Relaxed);
                let bytes = match msg {
                    Message::Binary(b) => b.to_vec(),
                    Message::Ping(p) => {
                        let _ = r_out_tx.send(OutboundFrame::Pong(p.to_vec()));
                        continue;
                    }
                    Message::Pong(_) => continue,
                    Message::Close(_) => break,
                    _ => continue,
                };

                let mut queue = vec![bytes];
                while let Some(pkt) = queue.pop() {
                    let Some((emsg, hdr, body)) = parse_proto_packet(&pkt) else { continue };
                    if hdr.steam_id > 0 && hdr.steam_id != ANON_INDIVIDUAL_STEAM_ID {
                        r_steam_id.store(hdr.steam_id, Ordering::Relaxed);
                    }
                    if hdr.session_id != 0 {
                        r_session_id.store(hdr.session_id, Ordering::Relaxed);
                    }

                    match emsg {
                        EMSG_MULTI => {
                            let mut inner = unpack_multi(body);
                            inner.reverse();
                            queue.extend(inner);
                        }
                        EMSG_CLIENT_LOGON_RESPONSE => {
                            let mut eresult = 2i32;
                            let mut hb_secs = 30u64;
                            let mut pr = PbReader::new(body);
                            while let Some((f, v)) = pr.next_field() {
                                match (f, v) {
                                    (1, PbField::Varint(e)) => eresult = e as i32,
                                    (2, PbField::Varint(s)) => hb_secs = s.max(15),
                                    _ => {}
                                }
                            }
                            let sid = r_steam_id.load(Ordering::Relaxed);
                            if let Some(tx) = r_logon.lock().await.take() {
                                let _ = tx.send(Ok((sid, eresult, hb_secs)));
                            }
                            let _ = r_events.send(CmEvent::LoggedOn {
                                steam_id: sid,
                                eresult,
                            });
                        }
                        EMSG_CLIENT_ACCOUNT_INFO => {
                            let mut pr = PbReader::new(body);
                            while let Some((f, v)) = pr.next_field() {
                                if f == 1 {
                                    if let PbField::Bytes(b) = v {
                                        let name = String::from_utf8_lossy(b).into_owned();
                                        *r_persona.lock().await = name.clone();
                                        let _ = r_events.send(CmEvent::AccountInfo { persona_name: name });
                                    }
                                }
                            }
                        }
                        EMSG_CLIENT_PERSONA_STATE => {
                            // CMsgClientPersonaState { repeated Friend friends = 2; }
                            let my_sid = r_steam_id.load(Ordering::Relaxed);
                            let mut pr = PbReader::new(body);
                            while let Some((f, v)) = pr.next_field() {
                                if f == 2 {
                                    if let PbField::Bytes(fb) = v {
                                        let mut friend_id = 0u64;
                                        let mut pname = String::new();
                                        let mut ahash = String::new();
                                        let mut fr = PbReader::new(fb);
                                        while let Some((ff, fv)) = fr.next_field() {
                                            match (ff, fv) {
                                                (1, PbField::Fixed64(id)) => friend_id = id,
                                                (4, PbField::Bytes(nb)) => {
                                                    pname = String::from_utf8_lossy(nb).into_owned();
                                                }
                                                (6, PbField::Bytes(hb)) if hb.len() == 20 => {
                                                    let mut hex = String::with_capacity(40);
                                                    for byte in hb {
                                                        hex.push_str(&format!("{byte:02x}"));
                                                    }
                                                    if hex.chars().any(|c| c != '0') {
                                                        ahash = hex;
                                                    }
                                                }
                                                _ => {}
                                            }
                                        }
                                        if my_sid > 0 && friend_id == my_sid && (!pname.is_empty() || !ahash.is_empty()) {
                                            if !pname.is_empty() {
                                                *r_persona.lock().await = pname.clone();
                                            }
                                            let _ = r_events.send(CmEvent::PersonaState {
                                                persona_name: pname,
                                                avatar_hash: ahash,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        EMSG_CLIENT_GET_USER_STATS_RESPONSE => {
                            let mut game_id = 0u64;
                            let mut pr = PbReader::new(body);
                            while let Some((f, v)) = pr.next_field() {
                                if f == 1 {
                                    if let PbField::Fixed64(gid) = v {
                                        game_id = gid;
                                        break;
                                    }
                                }
                            }
                            let mut map = r_get_stats.lock().await;
                            if let Some(tx) = map.remove(&game_id) {
                                let _ = tx.send(body.to_vec());
                            } else if let Some(tx) = map.remove(&hdr.job_id_target) {
                                let _ = tx.send(body.to_vec());
                            }
                        }
                        EMSG_CLIENT_STORE_USER_STATS_RESPONSE => {
                            let mut game_id = 0u64;
                            let mut pr = PbReader::new(body);
                            while let Some((f, v)) = pr.next_field() {
                                if f == 1 {
                                    if let PbField::Fixed64(gid) = v {
                                        game_id = gid;
                                        break;
                                    }
                                }
                            }
                            let mut map = r_store_stats.lock().await;
                            if let Some(tx) = map.remove(&game_id) {
                                let _ = tx.send(body.to_vec());
                            } else if let Some(tx) = map.remove(&hdr.job_id_target) {
                                let _ = tx.send(body.to_vec());
                            }
                        }
                        EMSG_CLIENT_PLAYING_SESSION_STATE => {
                            let mut blocked = false;
                            let mut app_id = 0u32;
                            let mut pr = PbReader::new(body);
                            while let Some((f, v)) = pr.next_field() {
                                match (f, v) {
                                    (1, PbField::Varint(b)) => blocked = b != 0,
                                    (2, PbField::Varint(id)) => app_id = id as u32,
                                    _ => {}
                                }
                            }
                            let _ = r_events.send(CmEvent::PlayingSessionState { blocked, app_id });
                        }
                        EMSG_CLIENT_LOGGED_OFF => {
                            let mut eresult = 0i32;
                            let mut pr = PbReader::new(body);
                            while let Some((f, v)) = pr.next_field() {
                                if f == 1 {
                                    if let PbField::Varint(e) = v {
                                        eresult = e as i32;
                                    }
                                }
                            }
                            let _ = r_events.send(CmEvent::LoggedOff { eresult });
                        }
                        EMSG_SERVICE_METHOD_RESPONSE => {
                            if hdr.job_id_target != 0 {
                                if let Some(tx) = r_jobs.lock().await.remove(&hdr.job_id_target) {
                                    let _ = tx.send((hdr.eresult, body.to_vec()));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }

            if let Some(tx) = r_logon.lock().await.take() {
                let _ = tx.send(Err(disconnect_reason.clone()));
            }
            writer_handle.abort();
            if r_alive.swap(false, Ordering::SeqCst) {
                let _ = r_events.send(CmEvent::Disconnected {
                    reason: disconnect_reason,
                });
            }
        });

        // Send CMsgClientLogon (EMsg 5514)
        let login_id: u32 = rand::random();
        let mut logon_body = Vec::new();
        pb::write_uint64(&mut logon_body, 1, 65580); // protocol_version
        pb::write_uint64(&mut logon_body, 3, 0); // cell_id
        pb::write_uint64(&mut logon_body, 6, 1771); // client_package_version
        pb::write_string(&mut logon_body, 7, "english"); // client_language
        pb::write_int32(&mut logon_body, 8, -500); // client_os_type (Android)
        pb::write_bool(&mut logon_body, 10, true); // should_remember_password
        pb::write_uint64(&mut logon_body, 22, login_id as u64); // login_id
        pb::write_string(&mut logon_body, 50, account_name); // account_name
        pb::write_string(&mut logon_body, 108, refresh_token); // access_token = JWT refresh_token

        let pkt = build_proto_packet(
            EMSG_CLIENT_LOGON,
            ANON_INDIVIDUAL_STEAM_ID,
            0,
            None,
            None,
            &logon_body,
        );
        out_tx
            .send(OutboundFrame::Binary(pkt))
            .map_err(|_| "Canal CM fechado antes do logon.".to_string())?;

        let (steam_id, eresult, _hb) = tokio::time::timeout(Duration::from_secs(15), logon_rx)
            .await
            .map_err(|_| "Timeout aguardando resposta de logon da Steam.".to_string())?
            .map_err(|_| "Conexão CM encerrada durante o logon.".to_string())??;

        if eresult != 1 {
            let _ = shutdown_tx.send(());
            return Err(match eresult {
                5 => "Sessão expirada ou credenciais inválidas (EResult=5). Faça login novamente.".into(),
                84 => "Rate limit temporário na Steam (EResult=84). Aguarde alguns minutos.".into(),
                _ => format!("Steam recusou logon CM (EResult={eresult})."),
            });
        }

        // Wait briefly for AccountInfo packet (persona_name)
        tokio::time::sleep(Duration::from_millis(250)).await;
        let persona = persona_slot.lock().await.clone();

        let handle = Arc::new(Self {
            tx: out_tx,
            steam_id: steam_id_atom,
            session_id: session_id_atom,
            job_seq,
            last_rx_epoch,
            alive: alive_atom,
            pending_jobs,
            pending_get_stats,
            pending_store_stats,
            shutdown_tx: Mutex::new(Some(shutdown_tx)),
            closed_tx,
        });

        Ok((handle, steam_id, persona))
    }

    pub fn steam_id(&self) -> u64 {
        self.steam_id.load(Ordering::Relaxed)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed) && self.secs_since_last_rx() < 65
    }

    pub fn last_rx_epoch(&self) -> u64 {
        self.last_rx_epoch.load(Ordering::Relaxed)
    }

    pub fn secs_since_last_rx(&self) -> u64 {
        now_epoch_secs().saturating_sub(self.last_rx_epoch.load(Ordering::Relaxed))
    }

    /// Sends an immediate WebSocket Ping + Steam Heartbeat to actively verify socket liveness
    /// right after a Wi-Fi <-> 4G/5G network switch.
    pub fn send_probe_ping(&self) {
        let _ = self.tx.send(OutboundFrame::Ping);
        let sess = self.session_id.load(Ordering::Relaxed);
        if sess != 0 {
            let hb = build_proto_packet(
                EMSG_CLIENT_HEARTBEAT,
                self.steam_id.load(Ordering::Relaxed),
                sess,
                None,
                None,
                &[],
            );
            let _ = self.tx.send(OutboundFrame::Binary(hb));
        }
    }

    /// Simulates playing up to 32 Steam games simultaneously via `CMsgClientGamesPlayed` (EMsg 742).
    /// Passing an empty slice `&[]` sends `game_id = 0` to cleanly stop all idling sessions.
    pub fn play_games(&self, app_ids: &[u32]) -> Result<(), String> {
        self.play_games_with_custom(app_ids, None)
    }

    /// Same as `play_games`, optionally prepending a Non-Steam custom game camouflage entry
    /// (`game_extra_info` on field 7) so Steam displays the chosen title on your profile.
    pub fn play_games_with_custom(
        &self,
        app_ids: &[u32],
        custom_game_name: Option<&str>,
    ) -> Result<(), String> {
        let body = encode_games_played_body(app_ids, custom_game_name);

        let pkt = build_proto_packet(
            EMSG_CLIENT_GAMES_PLAYED,
            self.steam_id.load(Ordering::Relaxed),
            self.session_id.load(Ordering::Relaxed),
            None,
            None,
            &body,
        );
        self.tx
            .send(OutboundFrame::Binary(pkt))
            .map_err(|_| "Conexão CM desconectada.".to_string())
    }

    /// Sets persona status (`"online"`, `"invisible"`, `"away"`, `"offline"`).
    pub fn set_persona_state(&self, status: &str) -> Result<(), String> {
        if status == "keep" || status.is_empty() {
            return Ok(());
        }
        let code = persona_state_code(status);
        let mut body = Vec::new();
        pb::write_uint64(&mut body, 1, code as u64); // persona_state
        pb::write_bool(&mut body, 5, true); // persona_set_by_user

        let pkt = build_proto_packet(
            EMSG_CLIENT_CHANGE_STATUS,
            self.steam_id.load(Ordering::Relaxed),
            self.session_id.load(Ordering::Relaxed),
            None,
            None,
            &body,
        );
        self.tx
            .send(OutboundFrame::Binary(pkt))
            .map_err(|_| "Conexão CM desconectada.".to_string())
    }

    /// Calls `Player.GetOwnedGames#1` over the authenticated CM connection (no Web API key needed!).
    pub async fn get_owned_games(&self) -> Result<Vec<GameEntry>, String> {
        let steam_id = self.steam_id();
        let mut body = Vec::new();
        pb::write_uint64(&mut body, 1, steam_id); // steamid
        pb::write_bool(&mut body, 2, true); // include_appinfo
        pb::write_bool(&mut body, 3, true); // include_played_free_games
        pb::write_bool(&mut body, 5, true); // include_free_sub

        let job_id = self.job_seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending_jobs.lock().await.insert(job_id, tx);

        let pkt = build_proto_packet(
            EMSG_SERVICE_METHOD_CALL_FROM_CLIENT,
            steam_id,
            self.session_id.load(Ordering::Relaxed),
            Some(job_id),
            Some("Player.GetOwnedGames#1"),
            &body,
        );
        self.tx
            .send(OutboundFrame::Binary(pkt))
            .map_err(|_| "Conexão CM desconectada.".to_string())?;

        let (_eresult, resp_bytes) = tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| "Timeout ao carregar biblioteca da Steam.".to_string())?
            .map_err(|_| "Conexão CM fechada ao carregar biblioteca.".to_string())?;

        let mut games = Vec::new();
        let mut r = PbReader::new(&resp_bytes);
        while let Some((f, v)) = r.next_field() {
            if f == 2 {
                if let PbField::Bytes(gbytes) = v {
                    let mut app_id = 0u32;
                    let mut name = String::new();
                    let mut playtime = 0i64;
                    let mut last_played = 0i64;
                    let mut gr = PbReader::new(gbytes);
                    while let Some((gf, gv)) = gr.next_field() {
                        match (gf, gv) {
                            (1, PbField::Varint(id)) => app_id = id as u32,
                            (2, PbField::Bytes(nb)) => name = String::from_utf8_lossy(nb).into_owned(),
                            (4, PbField::Varint(pt)) => playtime = pt as i64,
                            (10, PbField::Varint(lp)) => last_played = lp as i64,
                            _ => {}
                        }
                    }
                    if app_id > 0 && !name.is_empty() {
                        games.push(GameEntry::from_basic(app_id, name, playtime, last_played, false));
                    }
                }
            }
        }

        games.sort_by(|a, b| {
            b.last_played
                .cmp(&a.last_played)
                .then_with(|| b.playtime_minutes.cmp(&a.playtime_minutes))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(games)
    }

    /// Calls `Authentication.GenerateAccessTokenForApp#1` over the authenticated Steam3 CM
    /// connection — this is the official way SteamClient / IdleDaddy derives a valid
    /// web-scoped JWT `access_token` for `steamcommunity.com` (`steamLoginSecure`) from a
    /// `SteamClient` `refresh_token`.
    pub async fn generate_access_token_for_app(
        &self,
        refresh_token: &str,
        allow_renewal: bool,
    ) -> Result<(String, Option<String>), String> {
        let steam_id = self.steam_id();
        if steam_id == 0 || refresh_token.is_empty() {
            return Err("Sessão CM ou refresh_token ausente.".into());
        }

        let mut body = Vec::new();
        pb::write_string(&mut body, 1, refresh_token);
        pb::write_fixed64(&mut body, 2, steam_id);
        pb::write_uint64(&mut body, 3, if allow_renewal { 1 } else { 0 });

        let job_id = self.job_seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending_jobs.lock().await.insert(job_id, tx);

        let pkt = build_proto_packet(
            EMSG_SERVICE_METHOD_CALL_FROM_CLIENT,
            steam_id,
            self.session_id.load(Ordering::Relaxed),
            Some(job_id),
            Some("Authentication.GenerateAccessTokenForApp#1"),
            &body,
        );
        self.tx
            .send(OutboundFrame::Binary(pkt))
            .map_err(|_| "Conexão CM desconectada.".to_string())?;

        let (eresult, resp_bytes) = tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| "Timeout ao gerar token Web via Steam CM.".to_string())?
            .map_err(|_| "Conexão CM fechada ao gerar token Web.".to_string())?;

        if eresult != 0 && eresult != 1 {
            return Err(format!(
                "Steam CM recusou GenerateAccessTokenForApp (EResult={eresult})."
            ));
        }

        let mut access_token = String::new();
        let mut new_refresh = String::new();
        let mut r = PbReader::new(&resp_bytes);
        while let Some((f, v)) = r.next_field() {
            match (f, v) {
                (1, PbField::Bytes(b)) => access_token = String::from_utf8_lossy(b).into_owned(),
                (2, PbField::Bytes(b)) => new_refresh = String::from_utf8_lossy(b).into_owned(),
                _ => {}
            }
        }

        if access_token.is_empty() {
            return Err("Steam CM não retornou access_token Web.".into());
        }

        Ok((
            access_token,
            if new_refresh.is_empty() {
                None
            } else {
                Some(new_refresh)
            },
        ))
    }

    /// Queries user stats & binary VDF achievement schema directly from Steam3 CM
    /// (`EMsg::ClientGetUserStats` 818 -> `EMsg::ClientGetUserStatsResponse` 819).
    pub async fn get_user_stats(&self, app_id: u32) -> Result<CmUserStatsSnapshot, String> {
        let steam_id = self.steam_id();
        if steam_id == 0 {
            return Err("Sessão Steam CM não autenticada.".into());
        }
        let game_id = app_id as u64;
        let mut body = Vec::new();
        pb::write_fixed64(&mut body, 1, game_id); // game_id
        pb::write_uint64(&mut body, 2, 0); // crc_stats = 0 (request full schema + stats)
        pb::write_int32(&mut body, 3, -1); // schema_local_version = -1 (force schema download)
        pb::write_fixed64(&mut body, 4, steam_id); // steam_id_for_user

        let job_id = self.job_seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending_get_stats.lock().await.insert(game_id, tx);

        let pkt = build_proto_packet(
            EMSG_CLIENT_GET_USER_STATS,
            steam_id,
            self.session_id.load(Ordering::Relaxed),
            Some(job_id),
            None,
            &body,
        );
        if self.tx.send(OutboundFrame::Binary(pkt)).is_err() {
            self.pending_get_stats.lock().await.remove(&game_id);
            return Err("Conexão CM desconectada.".into());
        }

        let resp_bytes = match tokio::time::timeout(Duration::from_secs(15), rx).await {
            Ok(Ok(b)) => b,
            Ok(Err(_)) => return Err("Conexão CM encerrada ao buscar conquistas.".into()),
            Err(_) => {
                self.pending_get_stats.lock().await.remove(&game_id);
                return Err("Timeout aguardando conquistas da Steam.".into());
            }
        };

        let mut eresult = 2i32;
        let mut crc_stats = 0u32;
        let mut schema_bytes: Vec<u8> = Vec::new();
        let mut raw_stats: HashMap<u32, u32> = HashMap::new();
        let mut ach_blocks: HashMap<u32, Vec<u32>> = HashMap::new();

        let mut r = PbReader::new(&resp_bytes);
        while let Some((f, v)) = r.next_field() {
            match (f, v) {
                (2, PbField::Varint(e)) => eresult = e as i32,
                (3, PbField::Varint(c)) => crc_stats = c as u32,
                (4, PbField::Bytes(b)) => schema_bytes = b.to_vec(),
                (5, PbField::Bytes(sb)) => {
                    let mut sid = 0u32;
                    let mut sval = 0u32;
                    let mut sr = PbReader::new(sb);
                    while let Some((sf, sv)) = sr.next_field() {
                        match (sf, sv) {
                            (1, PbField::Varint(id)) => sid = id as u32,
                            (2, PbField::Varint(val)) => sval = val as u32,
                            _ => {}
                        }
                    }
                    raw_stats.insert(sid, sval);
                }
                (6, PbField::Bytes(ab)) => {
                    let mut aid = 0u32;
                    let mut times = Vec::new();
                    let mut ar = PbReader::new(ab);
                    while let Some((af, av)) = ar.next_field() {
                        match (af, av) {
                            (1, PbField::Varint(id)) => aid = id as u32,
                            (2, PbField::Fixed32(t)) => times.push(t),
                            (2, PbField::Bytes(packed)) => {
                                for chunk in packed.chunks_exact(4) {
                                    times.push(u32::from_le_bytes(chunk.try_into().unwrap()));
                                }
                            }
                            _ => {}
                        }
                    }
                    ach_blocks.insert(aid, times);
                }
                _ => {}
            }
        }

        if eresult != 1 {
            return Err(match eresult {
                2 => "Este jogo não possui conquistas ou stats na Steam.".into(),
                15 => "Acesso negado às conquistas deste jogo (verifique se você possui o jogo).".into(),
                _ => format!("Steam retornou EResult={eresult} ao buscar conquistas."),
            });
        }

        let schema = parse_achievements_schema(&schema_bytes);
        let achievements: Vec<CmAchievementItem> = schema
            .iter()
            .map(|a| {
                let bit_set = raw_stats
                    .get(&a.stat_id)
                    .map(|&mask| a.bit < 32 && ((mask >> a.bit) & 1) != 0)
                    .unwrap_or(false);
                let block_set = ach_blocks
                    .get(&a.stat_id)
                    .and_then(|ts| ts.get(a.bit as usize))
                    .map(|&t| t > 0)
                    .unwrap_or(false);
                CmAchievementItem {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    description: a.description.clone(),
                    achieved: bit_set || block_set,
                    hidden: a.hidden,
                    icon: if bit_set || block_set {
                        a.icon.clone()
                    } else if !a.icon_gray.is_empty() {
                        a.icon_gray.clone()
                    } else {
                        a.icon.clone()
                    },
                    permission: a.permission,
                }
            })
            .collect();

        Ok(CmUserStatsSnapshot {
            app_id,
            crc_stats,
            raw_stats,
            schema,
            achievements,
        })
    }

    /// Unlocks/locks achievements directly via Steam3 CM (`EMsg::ClientStoreUserStats2` 5466 ->
    /// `EMsg::ClientStoreUserStatsResponse` 821). Briefly registers the AppID in `ClientGamesPlayed`
    /// as required by Valve's CM validation, then restores previous playing state.
    pub async fn store_user_stats(
        &self,
        app_id: u32,
        changes: &[CmAchievementChange],
        resume_apps: &[u32],
        resume_custom: Option<&str>,
    ) -> Result<CmStoreStatsOutcome, String> {
        let steam_id = self.steam_id();
        if steam_id == 0 {
            return Err("Sessão Steam CM não autenticada.".into());
        }

        let snap = self.get_user_stats(app_id).await?;
        let mut by_id: HashMap<&str, &SchemaAchievement> = HashMap::new();
        for item in &snap.schema {
            by_id.insert(item.id.as_str(), item);
        }

        let mut updated_masks: HashMap<u32, u32> = HashMap::new();
        let mut touched_stat_ids: HashMap<u32, Vec<String>> = HashMap::new();
        let mut failed = Vec::new();
        let mut protected_skipped = Vec::new();

        for ch in changes {
            let Some(def) = by_id.get(ch.id.as_str()) else {
                failed.push(ch.id.clone());
                continue;
            };
            // Valve permission bit 2 = GS (Game Server protected — client cannot write)
            if (def.permission & 2) != 0 {
                protected_skipped.push(ch.id.clone());
                failed.push(ch.id.clone());
                continue;
            }
            if def.bit >= 32 {
                failed.push(ch.id.clone());
                continue;
            }
            let mask = updated_masks
                .entry(def.stat_id)
                .or_insert_with(|| snap.raw_stats.get(&def.stat_id).copied().unwrap_or(0));
            if ch.achieved {
                *mask |= 1u32 << def.bit;
            } else {
                *mask &= !(1u32 << def.bit);
            }
            touched_stat_ids
                .entry(def.stat_id)
                .or_default()
                .push(ch.id.clone());
        }

        if updated_masks.is_empty() {
            return Ok(CmStoreStatsOutcome {
                stored: 0,
                failed,
                protected_skipped,
            });
        }

        // Valve CM requires an active playing session for the target AppID to commit stats
        let mut temp_apps = vec![app_id];
        for &id in resume_apps {
            if id != app_id && temp_apps.len() < 32 {
                temp_apps.push(id);
            }
        }
        let _ = self.play_games_with_custom(&temp_apps, resume_custom);
        tokio::time::sleep(Duration::from_millis(450)).await;

        let game_id = app_id as u64;
        let mut body = Vec::new();
        pb::write_fixed64(&mut body, 1, game_id); // game_id
        pb::write_fixed64(&mut body, 2, steam_id); // settor_steam_id
        pb::write_fixed64(&mut body, 3, steam_id); // settee_steam_id
        pb::write_uint64(&mut body, 4, snap.crc_stats as u64); // crc_stats
        pb::write_bool(&mut body, 5, false); // explicit_reset
        for (&stat_id, &stat_val) in &updated_masks {
            let mut st = Vec::new();
            pb::write_uint64(&mut st, 1, stat_id as u64);
            pb::write_uint64(&mut st, 2, stat_val as u64);
            pb::write_bytes(&mut body, 6, &st);
        }

        let job_id = self.job_seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending_store_stats.lock().await.insert(game_id, tx);

        let pkt = build_proto_packet(
            EMSG_CLIENT_STORE_USER_STATS2,
            steam_id,
            self.session_id.load(Ordering::Relaxed),
            Some(job_id),
            None,
            &body,
        );
        let send_res = self.tx.send(OutboundFrame::Binary(pkt));
        let resp = if send_res.is_ok() {
            tokio::time::timeout(Duration::from_secs(15), rx).await
        } else {
            self.pending_store_stats.lock().await.remove(&game_id);
            let _ = self.play_games_with_custom(resume_apps, resume_custom);
            return Err("Conexão CM desconectada ao salvar conquistas.".into());
        };

        // Restore previous playing state cleanly
        let _ = self.play_games_with_custom(resume_apps, resume_custom);

        let resp_bytes = match resp {
            Ok(Ok(b)) => b,
            Ok(Err(_)) => return Err("Conexão CM fechada ao salvar conquistas.".into()),
            Err(_) => {
                self.pending_store_stats.lock().await.remove(&game_id);
                return Err("Timeout aguardando confirmação da Steam.".into());
            }
        };

        let mut eresult = 2i32;
        let mut failed_stat_ids = Vec::new();
        let mut r = PbReader::new(&resp_bytes);
        while let Some((f, v)) = r.next_field() {
            match (f, v) {
                (2, PbField::Varint(e)) => eresult = e as i32,
                (4, PbField::Bytes(fb)) => {
                    let mut fr = PbReader::new(fb);
                    while let Some((ff, fv)) = fr.next_field() {
                        if ff == 1 {
                            if let PbField::Varint(sid) = fv {
                                failed_stat_ids.push(sid as u32);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if eresult != 1 {
            return Err(format!(
                "Steam recusou a gravação de conquistas (EResult={eresult})."
            ));
        }

        let mut stored = 0usize;
        for (stat_id, ids) in touched_stat_ids {
            if failed_stat_ids.contains(&stat_id) {
                failed.extend(ids);
            } else {
                stored += ids.len();
            }
        }

        Ok(CmStoreStatsOutcome {
            stored,
            failed,
            protected_skipped,
        })
    }

    pub async fn disconnect(&self) {
        self.alive.store(false, Ordering::SeqCst);
        let _ = self.play_games(&[]);
        if let Some(tx) = self.shutdown_tx.lock().await.take() {
            let _ = tx.send(());
        }
        let _ = self.closed_tx.send(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_client_games_played_using_field_2_fixed64() {
        let body = encode_games_played_body(&[730, 570], None);
        let mut reader = PbReader::new(&body);
        let mut decoded_ids = Vec::new();
        while let Some((f, v)) = reader.next_field() {
            assert_eq!(f, 1, "games_played must be field 1");
            if let PbField::Bytes(gp_bytes) = v {
                assert_eq!(gp_bytes[0], 0x11);
                let mut gpr = PbReader::new(gp_bytes);
                let (gf, gv) = gpr.next_field().expect("game_id field missing");
                assert_eq!(gf, 2, "game_id must be field 2");
                match gv {
                    PbField::Fixed64(id) => decoded_ids.push(id),
                    other => panic!("game_id must be fixed64, got {other:?}"),
                }
            } else {
                panic!("games_played entry must be length-delimited bytes");
            }
        }
        assert_eq!(decoded_ids, vec![730u64, 570u64]);
    }

    #[test]
    fn encodes_stop_playing_with_zero_game_id() {
        let body = encode_games_played_body(&[], None);
        let mut reader = PbReader::new(&body);
        let (f, v) = reader.next_field().expect("stop entry missing");
        assert_eq!(f, 1);
        let PbField::Bytes(gp_bytes) = v else {
            panic!("expected bytes");
        };
        let mut gpr = PbReader::new(gp_bytes);
        let (gf, gv) = gpr.next_field().expect("game_id missing");
        assert_eq!(gf, 2);
        assert!(matches!(gv, PbField::Fixed64(0)));
    }

    #[test]
    fn encodes_custom_non_steam_game_with_extra_info() {
        let body = encode_games_played_body(&[730], Some("NextSAM Stealth"));
        let mut reader = PbReader::new(&body);
        let (_, v1) = reader.next_field().expect("custom entry missing");
        let PbField::Bytes(gp1) = v1 else { panic!("expected bytes") };
        let mut r1 = PbReader::new(gp1);
        let mut gid = 0u64;
        let mut extra = String::new();
        while let Some((f, v)) = r1.next_field() {
            match (f, v) {
                (2, PbField::Fixed64(id)) => gid = id,
                (7, PbField::Bytes(b)) => extra = String::from_utf8_lossy(b).into_owned(),
                _ => {}
            }
        }
        assert_eq!(extra, "NextSAM Stealth");
        assert_eq!((gid >> 24) & 0xFF, 2, "app_type must be SHORTCUT (2)");
        assert_ne!(gid & (1u64 << 63), 0, "high bit of mod_id must be set");
    }
}

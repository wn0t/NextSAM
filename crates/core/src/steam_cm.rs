use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use flate2::read::GzDecoder;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio_tungstenite::tungstenite::Message;

use crate::models::GameEntry;
use crate::pb::{self, PbField, PbReader};
use crate::steam_auth::{build_http_client, ensure_rustls_provider};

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
const EMSG_CLIENT_ACCOUNT_INFO: u32 = 768;
const EMSG_CLIENT_LOGON: u32 = 5514;
const EMSG_CLIENT_PLAYING_SESSION_STATE: u32 = 9600;

/// Public SteamID template (Universe=Public(1), Type=Individual(1), Instance=Desktop(1), AccountId=0)
const ANON_INDIVIDUAL_STEAM_ID: u64 = 0x0110_0001_0000_0000;

#[derive(Debug, Clone)]
pub enum CmEvent {
    LoggedOn { steam_id: u64, eresult: i32 },
    AccountInfo { persona_name: String },
    PlayingSessionState { blocked: bool, app_id: u32 },
    LoggedOff { eresult: i32 },
    Disconnected { reason: String },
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

/// Discovers live Steam3 CM WebSocket endpoints from Valve's directory API.
pub async fn discover_cm_servers() -> Result<Vec<String>, String> {
    let client = build_http_client()?;
    let url = "https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid=0&cmtype=websockets&maxcount=15";
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Falha ao consultar lista de servidores CM da Steam: {e}"))?;
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let mut endpoints = Vec::new();
    if let Some(arr) = json["response"]["serverlist"].as_array() {
        for item in arr {
            if let Some(ep) = item["endpoint"].as_str() {
                if !ep.is_empty() {
                    endpoints.push(ep.to_string());
                }
            }
        }
    }
    if endpoints.is_empty() {
        return Err("Nenhum servidor CM WebSocket retornado pela Steam.".into());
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

/// Live Steam3 CM WebSocket session handle (used on Android to idle up to 32 games,
/// toggle Online/Invisible, fetch Owned Games, and listen for PC/Deck play conflicts).
pub struct SteamCmSession {
    tx: mpsc::UnboundedSender<Vec<u8>>,
    steam_id: Arc<AtomicU64>,
    session_id: Arc<std::sync::atomic::AtomicI32>,
    job_seq: Arc<AtomicU64>,
    pending_jobs: Arc<Mutex<HashMap<u64, oneshot::Sender<(i32, Vec<u8>)>>>>,
    shutdown_tx: Mutex<Option<oneshot::Sender<()>>>,
}

/// Encodes `CMsgClientGamesPlayed` protobuf body.
/// Per Valve's `steammessages_clientserver.proto`:
///   message CMsgClientGamesPlayed {
///     message GamePlayed {
///       optional uint64 steam_id_gs = 1;
///       optional fixed64 game_id = 2;
///     }
///     repeated GamePlayed games_played = 1;
///   }
/// When `app_ids` is empty, sends a single entry with `game_id = 0` so Steam cleanly stops playing.
fn encode_games_played_body(app_ids: &[u32]) -> Vec<u8> {
    let mut body = Vec::new();
    if app_ids.is_empty() {
        let mut game_played = Vec::new();
        pb::write_fixed64(&mut game_played, 2, 0);
        pb::write_bytes(&mut body, 1, &game_played);
    } else {
        for &app_id in app_ids.iter().take(32) {
            let mut game_played = Vec::new();
            pb::write_fixed64(&mut game_played, 2, app_id as u64); // field 2 = game_id (fixed64)
            pb::write_bytes(&mut body, 1, &game_played);
        }
    }
    body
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
                Duration::from_secs(10),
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
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();

        let steam_id_atom = Arc::new(AtomicU64::new(ANON_INDIVIDUAL_STEAM_ID));
        let session_id_atom = Arc::new(std::sync::atomic::AtomicI32::new(0));
        let job_seq = Arc::new(AtomicU64::new(100));
        let pending_jobs: Arc<Mutex<HashMap<u64, oneshot::Sender<(i32, Vec<u8>)>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let (logon_tx, logon_rx) = oneshot::channel::<Result<(u64, i32, u64), String>>();
        let logon_slot = Arc::new(Mutex::new(Some(logon_tx)));
        let persona_slot = Arc::new(Mutex::new(String::new()));

        // Writer + Heartbeat task
        let hb_steam_id = Arc::clone(&steam_id_atom);
        let hb_session_id = Arc::clone(&session_id_atom);
        let writer_handle = tokio::spawn(async move {
            let mut hb_interval = tokio::time::interval(Duration::from_secs(28));
            hb_interval.tick().await;
            loop {
                tokio::select! {
                    Some(pkt) = out_rx.recv() => {
                        if ws_write.send(Message::Binary(pkt.into())).await.is_err() {
                            break;
                        }
                    }
                    _ = hb_interval.tick() => {
                        let sid = hb_steam_id.load(Ordering::Relaxed);
                        let sess = hb_session_id.load(Ordering::Relaxed);
                        if sess != 0 {
                            let hb = build_proto_packet(EMSG_CLIENT_HEARTBEAT, sid, sess, None, None, &[]);
                            if ws_write.send(Message::Binary(hb.into())).await.is_err() {
                                break;
                            }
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
                        break;
                    }
                }
            }
        });

        // Reader task
        let r_steam_id = Arc::clone(&steam_id_atom);
        let r_session_id = Arc::clone(&session_id_atom);
        let r_jobs = Arc::clone(&pending_jobs);
        let r_logon = Arc::clone(&logon_slot);
        let r_persona = Arc::clone(&persona_slot);
        let r_events = event_tx.clone();

        tokio::spawn(async move {
            let mut disconnect_reason = "Conexão encerrada".to_string();
            while let Some(msg_res) = ws_read.next().await {
                let msg = match msg_res {
                    Ok(m) => m,
                    Err(e) => {
                        disconnect_reason = format!("Erro WebSocket: {e}");
                        break;
                    }
                };
                let bytes = match msg {
                    Message::Binary(b) => b.to_vec(),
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
            let _ = r_events.send(CmEvent::Disconnected {
                reason: disconnect_reason,
            });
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
            .send(pkt)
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
            pending_jobs,
            shutdown_tx: Mutex::new(Some(shutdown_tx)),
        });

        Ok((handle, steam_id, persona))
    }

    pub fn steam_id(&self) -> u64 {
        self.steam_id.load(Ordering::Relaxed)
    }

    /// Simulates playing up to 32 Steam games simultaneously via `CMsgClientGamesPlayed` (EMsg 742).
    /// Passing an empty slice `&[]` sends `game_id = 0` to cleanly stop all idling sessions.
    pub fn play_games(&self, app_ids: &[u32]) -> Result<(), String> {
        let body = encode_games_played_body(app_ids);

        let pkt = build_proto_packet(
            EMSG_CLIENT_GAMES_PLAYED,
            self.steam_id.load(Ordering::Relaxed),
            self.session_id.load(Ordering::Relaxed),
            None,
            None,
            &body,
        );
        self.tx
            .send(pkt)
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
            .send(pkt)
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
            .send(pkt)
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
            .send(pkt)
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

    pub async fn disconnect(&self) {
        let _ = self.play_games(&[]);
        if let Some(tx) = self.shutdown_tx.lock().await.take() {
            let _ = tx.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_client_games_played_using_field_2_fixed64() {
        let body = encode_games_played_body(&[730, 570]);
        let mut reader = PbReader::new(&body);
        let mut decoded_ids = Vec::new();
        while let Some((f, v)) = reader.next_field() {
            assert_eq!(f, 1, "games_played must be field 1");
            if let PbField::Bytes(gp_bytes) = v {
                // Tag for field 2, wire type 1 (fixed64) = (2 << 3) | 1 = 0x11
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
        let body = encode_games_played_body(&[]);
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
}

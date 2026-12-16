use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use qrcode::render::svg;
use qrcode::QrCode;
use reqwest::header::{COOKIE, ORIGIN, REFERER, USER_AGENT};
use serde::{Deserialize, Serialize};

use crate::settings::{auth_path, dpapi_decrypt, dpapi_encrypt};

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamWebSession {
    pub steam_id64: u64,
    pub account_name: String,
    pub session_id: String,
    pub steam_login_secure: String,
    #[serde(default)]
    pub refresh_token: String,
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
pub struct QrSessionStart {
    pub client_id: String,
    pub request_id: String,
    pub challenge_url: String,
    pub qr_svg: String,
    pub interval_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrPollResult {
    /// "pending" | "updated" | "authenticated" | "expired"
    pub status: String,
    pub new_client_id: Option<String>,
    pub new_challenge_url: Option<String>,
    pub new_qr_svg: Option<String>,
    pub steam_id64: Option<String>,
    pub account_name: Option<String>,
    pub error: Option<String>,
}

pub fn load_saved_session() -> Option<SteamWebSession> {
    let path = auth_path();
    let cipher = fs::read(&path).ok()?;
    let plain = dpapi_decrypt(&cipher).ok()?;
    serde_json::from_slice(&plain).ok()
}

pub fn save_session(session: &SteamWebSession) -> Result<(), String> {
    let json = serde_json::to_vec(session).map_err(|e| e.to_string())?;
    let cipher = dpapi_encrypt(&json)?;
    fs::write(auth_path(), cipher).map_err(|e| format!("Falha ao salvar sessão: {e}"))
}

pub fn clear_saved_session() {
    let _ = fs::remove_file(auth_path());
}

pub fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(BROWSER_UA)
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| format!("Falha ao inicializar cliente HTTP: {e}"))
}

pub fn generate_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id() as u128;
    let mixed = nanos ^ (pid.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    format!("{:024x}", mixed & 0xFFFF_FFFF_FFFF_FFFF_FFFF_FFFF)
}

pub fn render_qr_svg(data: &str) -> Result<String, String> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| format!("Erro ao gerar QR Code: {e}"))?;
    let svg_str = code
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build();
    Ok(svg_str)
}

// =============================================================================
// Minimal Protobuf Wire Encoder & Decoder (matches Steam IAuthenticationService)
// =============================================================================
fn pb_write_varint(buf: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn pb_write_tag(buf: &mut Vec<u8>, field_num: u32, wire_type: u8) {
    pb_write_varint(buf, ((field_num as u64) << 3) | (wire_type as u64));
}

fn pb_write_bytes(buf: &mut Vec<u8>, field_num: u32, data: &[u8]) {
    pb_write_tag(buf, field_num, 2);
    pb_write_varint(buf, data.len() as u64);
    buf.extend_from_slice(data);
}

fn pb_write_string(buf: &mut Vec<u8>, field_num: u32, s: &str) {
    pb_write_bytes(buf, field_num, s.as_bytes());
}

fn pb_write_uint64(buf: &mut Vec<u8>, field_num: u32, v: u64) {
    pb_write_tag(buf, field_num, 0);
    pb_write_varint(buf, v);
}

struct PbReader<'a> {
    data: &'a [u8],
    pos: usize,
}

enum PbField<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}

impl<'a> PbReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_varint(&mut self) -> Option<u64> {
        let mut result = 0u64;
        let mut shift = 0u32;
        while self.pos < self.data.len() && shift < 64 {
            let b = self.data[self.pos];
            self.pos += 1;
            result |= ((b & 0x7F) as u64) << shift;
            if (b & 0x80) == 0 {
                return Some(result);
            }
            shift += 7;
        }
        None
    }

    fn next_field(&mut self) -> Option<(u32, PbField<'a>)> {
        if self.pos >= self.data.len() {
            return None;
        }
        let tag = self.read_varint()?;
        let field_num = (tag >> 3) as u32;
        let wire_type = (tag & 0x07) as u8;
        match wire_type {
            0 => Some((field_num, PbField::Varint(self.read_varint()?))),
            1 => {
                if self.pos + 8 > self.data.len() {
                    return None;
                }
                let val = u64::from_le_bytes(self.data[self.pos..self.pos + 8].try_into().ok()?);
                self.pos += 8;
                Some((field_num, PbField::Fixed64(val)))
            }
            2 => {
                let len = self.read_varint()? as usize;
                if self.pos + len > self.data.len() {
                    return None;
                }
                let slice = &self.data[self.pos..self.pos + len];
                self.pos += len;
                Some((field_num, PbField::Bytes(slice)))
            }
            5 => {
                if self.pos + 4 > self.data.len() {
                    return None;
                }
                let val = u32::from_le_bytes(self.data[self.pos..self.pos + 4].try_into().ok()?);
                self.pos += 4;
                Some((field_num, PbField::Fixed32(val)))
            }
            _ => None,
        }
    }
}

fn encode_begin_qr_request() -> String {
    // CAuthentication_DeviceDetails
    let mut details = Vec::new();
    pb_write_string(&mut details, 1, "NextSAM (Windows)");
    pb_write_uint64(&mut details, 2, 2); // k_EAuthTokenPlatformType_WebBrowser
    pb_write_uint64(&mut details, 3, 20); // Windows 11/10

    // CAuthentication_BeginAuthSessionViaQR_Request
    let mut req = Vec::new();
    pb_write_string(&mut req, 1, "NextSAM (Windows)");
    pb_write_uint64(&mut req, 2, 2); // WebBrowser
    pb_write_bytes(&mut req, 3, &details);
    pb_write_string(&mut req, 4, "Community");

    base64::engine::general_purpose::STANDARD.encode(req)
}

fn encode_poll_request(client_id: u64, request_id_bytes: &[u8]) -> String {
    // CAuthentication_PollAuthSessionStatus_Request
    let mut req = Vec::new();
    pb_write_uint64(&mut req, 1, client_id);
    pb_write_bytes(&mut req, 2, request_id_bytes);
    base64::engine::general_purpose::STANDARD.encode(req)
}

#[derive(Debug, Default)]
struct DecodedBeginQr {
    client_id: u64,
    challenge_url: String,
    request_id: Vec<u8>,
    interval: f32,
}

fn decode_begin_qr_response(bytes: &[u8]) -> Result<DecodedBeginQr, String> {
    let mut out = DecodedBeginQr {
        interval: 5.0,
        ..Default::default()
    };
    let mut reader = PbReader::new(bytes);
    while let Some((field, val)) = reader.next_field() {
        match (field, val) {
            (1, PbField::Varint(v)) => out.client_id = v,
            (2, PbField::Bytes(b)) => out.challenge_url = String::from_utf8_lossy(b).into_owned(),
            (3, PbField::Bytes(b)) => out.request_id = b.to_vec(),
            (4, PbField::Fixed32(bits)) => out.interval = f32::from_bits(bits),
            _ => {}
        }
    }
    if out.client_id == 0 || out.challenge_url.is_empty() || out.request_id.is_empty() {
        return Err("Resposta protobuf incompleta da Steam ao gerar QR Code.".into());
    }
    Ok(out)
}

#[derive(Debug, Default)]
struct DecodedPollQr {
    new_client_id: u64,
    new_challenge_url: String,
    refresh_token: String,
    access_token: String,
    account_name: String,
}

fn decode_poll_qr_response(bytes: &[u8]) -> DecodedPollQr {
    let mut out = DecodedPollQr::default();
    let mut reader = PbReader::new(bytes);
    while let Some((field, val)) = reader.next_field() {
        match (field, val) {
            (1, PbField::Varint(v)) => out.new_client_id = v,
            (2, PbField::Bytes(b)) => {
                out.new_challenge_url = String::from_utf8_lossy(b).into_owned();
            }
            (3, PbField::Bytes(b)) => out.refresh_token = String::from_utf8_lossy(b).into_owned(),
            (4, PbField::Bytes(b)) => out.access_token = String::from_utf8_lossy(b).into_owned(),
            (6, PbField::Bytes(b)) => out.account_name = String::from_utf8_lossy(b).into_owned(),
            _ => {}
        }
    }
    out
}

/// Starts a Steam Mobile QR login session via `IAuthenticationService/BeginAuthSessionViaQR/v1`.
pub async fn begin_qr_auth() -> Result<QrSessionStart, String> {
    let client = build_http_client()?;
    let encoded = encode_begin_qr_request();

    let resp = client
        .post("https://api.steampowered.com/IAuthenticationService/BeginAuthSessionViaQR/v1?origin=https://steamcommunity.com")
        .header(ORIGIN, "https://steamcommunity.com")
        .header(REFERER, "https://steamcommunity.com/")
        .form(&[("input_protobuf_encoded", encoded.as_str())])
        .send()
        .await
        .map_err(|e| format!("Erro de conexão com a Steam: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Steam recusou o início do QR Code (HTTP {}).",
            resp.status()
        ));
    }

    let eresult = resp
        .headers()
        .get("x-eresult")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("1")
        .to_string();
    if eresult != "1" {
        return Err(format!("Steam retornou erro X-eresult={eresult} ao gerar QR Code."));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Erro ao ler resposta da Steam: {e}"))?;

    let decoded = decode_begin_qr_response(&bytes)?;
    let qr_svg = render_qr_svg(&decoded.challenge_url)?;

    Ok(QrSessionStart {
        client_id: decoded.client_id.to_string(),
        request_id: base64::engine::general_purpose::STANDARD.encode(&decoded.request_id),
        challenge_url: decoded.challenge_url,
        qr_svg,
        interval_secs: (decoded.interval as f64).clamp(2.5, 10.0),
    })
}

/// Polls an active QR session. When approved on the Steam Mobile app, automatically
/// exchanges the tokens via `finalizelogin` + `settoken` and saves the encrypted session.
pub async fn poll_qr_auth(client_id_str: &str, request_id_b64: &str) -> Result<QrPollResult, String> {
    let client_id: u64 = client_id_str
        .parse()
        .map_err(|_| "client_id inválido.".to_string())?;
    let request_id_bytes = base64::engine::general_purpose::STANDARD
        .decode(request_id_b64)
        .map_err(|_| "request_id inválido.".to_string())?;

    let client = build_http_client()?;
    let encoded = encode_poll_request(client_id, &request_id_bytes);

    let resp = client
        .post("https://api.steampowered.com/IAuthenticationService/PollAuthSessionStatus/v1?origin=https://steamcommunity.com")
        .header(ORIGIN, "https://steamcommunity.com")
        .header(REFERER, "https://steamcommunity.com/")
        .form(&[("input_protobuf_encoded", encoded.as_str())])
        .send()
        .await
        .map_err(|e| format!("Erro ao consultar status do QR: {e}"))?;

    let eresult = resp
        .headers()
        .get("x-eresult")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("1")
        .to_string();

    if !resp.status().is_success() || eresult != "1" {
        return Ok(QrPollResult {
            status: "expired".into(),
            new_client_id: None,
            new_challenge_url: None,
            new_qr_svg: None,
            steam_id64: None,
            account_name: None,
            error: Some(format!(
                "Sessão QR expirada ou cancelada (HTTP {}, eresult={eresult}). Gere um novo QR Code.",
                resp.status()
            )),
        });
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Erro ao ler resposta do poll QR: {e}"))?;
    let decoded = decode_poll_qr_response(&bytes);

    // Case 1: Authenticated!
    if !decoded.refresh_token.is_empty() {
        let session = finalize_web_session(
            &client,
            &decoded.refresh_token,
            &decoded.access_token,
            &decoded.account_name,
        )
        .await?;
        save_session(&session)?;

        return Ok(QrPollResult {
            status: "authenticated".into(),
            new_client_id: None,
            new_challenge_url: None,
            new_qr_svg: None,
            steam_id64: Some(session.steam_id64.to_string()),
            account_name: Some(session.account_name),
            error: None,
        });
    }

    // Case 2: Steam rotated the QR code challenge URL
    if !decoded.new_challenge_url.is_empty() {
        let new_cid = if decoded.new_client_id > 0 {
            Some(decoded.new_client_id.to_string())
        } else {
            None
        };
        let new_svg = render_qr_svg(&decoded.new_challenge_url).ok();
        return Ok(QrPollResult {
            status: "updated".into(),
            new_client_id: new_cid,
            new_challenge_url: Some(decoded.new_challenge_url),
            new_qr_svg: new_svg,
            steam_id64: None,
            account_name: None,
            error: None,
        });
    }

    Ok(QrPollResult {
        status: "pending".into(),
        new_client_id: None,
        new_challenge_url: None,
        new_qr_svg: None,
        steam_id64: None,
        account_name: None,
        error: None,
    })
}

async fn finalize_web_session(
    client: &reqwest::Client,
    refresh_token: &str,
    access_token: &str,
    account_name: &str,
) -> Result<SteamWebSession, String> {
    let session_id = generate_session_id();

    let resp = client
        .post("https://login.steampowered.com/jwt/finalizelogin")
        .header(ORIGIN, "https://steamcommunity.com")
        .header(REFERER, "https://steamcommunity.com/")
        .header(USER_AGENT, BROWSER_UA)
        .form(&[
            ("nonce", refresh_token),
            ("sessionid", session_id.as_str()),
            ("redir", "https://steamcommunity.com/login/home/?goto="),
        ])
        .send()
        .await
        .map_err(|e| format!("Falha ao finalizar login Steam: {e}"))?;

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Resposta inválida em finalizelogin: {e}"))?;

    let steam_id_str = body["steamID"]
        .as_str()
        .ok_or_else(|| "Steam não retornou steamID em finalizelogin.".to_string())?;
    let steam_id64: u64 = steam_id_str
        .parse()
        .map_err(|_| "steamID inválido retornado pela Steam.".to_string())?;

    let mut steam_login_secure: Option<String> = None;

    if let Some(transfers) = body["transfer_info"].as_array() {
        for item in transfers {
            let Some(url) = item["url"].as_str() else {
                continue;
            };
            if !url.contains("steamcommunity.com") {
                continue;
            }
            let nonce = item["params"]["nonce"].as_str().unwrap_or("");
            let auth = item["params"]["auth"].as_str().unwrap_or("");
            if nonce.is_empty() || auth.is_empty() {
                continue;
            }

            if let Ok(t_resp) = client
                .post(url)
                .header(COOKIE, format!("sessionid={session_id}"))
                .header(ORIGIN, "https://steamcommunity.com")
                .header(REFERER, "https://steamcommunity.com/")
                .form(&[
                    ("nonce", nonce),
                    ("auth", auth),
                    ("steamID", steam_id_str),
                ])
                .send()
                .await
            {
                for hv in t_resp.headers().get_all(reqwest::header::SET_COOKIE) {
                    if let Ok(s) = hv.to_str() {
                        if let Some(val) = extract_cookie_value(s, "steamLoginSecure") {
                            if !val.is_empty() && val != "deleted" {
                                steam_login_secure = Some(val);
                                break;
                            }
                        }
                    }
                }
            }
            if steam_login_secure.is_some() {
                break;
            }
        }
    }

    // Fallback: Steam's steamLoginSecure cookie is `<steamID64>%7C%7C<access_token>`
    let final_cookie = steam_login_secure.unwrap_or_else(|| {
        if !access_token.is_empty() {
            format!("{steam_id64}%7C%7C{access_token}")
        } else {
            format!("{steam_id64}%7C%7C{refresh_token}")
        }
    });

    Ok(SteamWebSession {
        steam_id64,
        account_name: if account_name.is_empty() {
            steam_id_str.to_string()
        } else {
            account_name.to_string()
        },
        session_id,
        steam_login_secure: final_cookie,
        refresh_token: refresh_token.to_string(),
    })
}

fn extract_cookie_value(set_cookie: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    let first_part = set_cookie.split(';').next()?.trim();
    first_part.strip_prefix(&prefix).map(|v| v.to_string())
}

/// Validates and saves manually entered Steam cookies (`steamLoginSecure` + optional `sessionid`).
pub async fn login_with_cookies(
    raw_steam_login_secure: &str,
    raw_session_id: &str,
) -> Result<SteamWebSession, String> {
    let clean_sls = raw_steam_login_secure
        .trim()
        .trim_start_matches("steamLoginSecure=")
        .trim()
        .to_string();

    if clean_sls.is_empty() {
        return Err("Informe o cookie steamLoginSecure.".into());
    }

    let id_prefix: String = clean_sls.chars().take_while(|c| c.is_ascii_digit()).collect();
    let steam_id64: u64 = id_prefix.parse().map_err(|_| {
        "Cookie steamLoginSecure inválido: deve começar com seu SteamID64 (ex: 76561198...%7C%7C...).".to_string()
    })?;

    if steam_id64 < 76561197960265728 {
        return Err("SteamID64 inválido dentro de steamLoginSecure.".into());
    }

    let clean_sid = raw_session_id
        .trim()
        .trim_start_matches("sessionid=")
        .trim()
        .to_string();
    let session_id = if clean_sid.is_empty() {
        generate_session_id()
    } else {
        clean_sid
    };

    let session = SteamWebSession {
        steam_id64,
        account_name: steam_id64.to_string(),
        session_id,
        steam_login_secure: clean_sls,
        refresh_token: String::new(),
    };

    let client = build_http_client()?;
    let url = format!("https://steamcommunity.com/profiles/{steam_id64}/badges/?p=1&l=english");
    let resp = client
        .get(&url)
        .header(COOKIE, session.cookie_header())
        .send()
        .await
        .map_err(|e| format!("Erro ao verificar cookies na Steam: {e}"))?;

    let final_url = resp.url().to_string();
    let html = resp
        .text()
        .await
        .map_err(|e| format!("Erro ao ler resposta da Steam: {e}"))?;

    if is_unauthenticated_html(&final_url, &html) {
        return Err(
            "Cookies expirados ou inválidos. A Steam redirecionou para a página de login.".into(),
        );
    }

    save_session(&session)?;
    Ok(session)
}

pub fn is_unauthenticated_html(final_url: &str, html: &str) -> bool {
    let lower_url = final_url.to_lowercase();
    if lower_url.contains("/login/") || lower_url.contains("login.steampowered.com") {
        return true;
    }
    if html.contains("g_steamID = false")
        || html.contains("action=\"https://steamcommunity.com/login")
        || html.contains("id=\"login_btn_signin\"")
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_real_steam_begin_qr_protobuf_response() {
        let sample: [u8; 85] = [
            0x08, 0xC8, 0xE6, 0xC3, 0xD8, 0x8A, 0x8F, 0xEE, 0xCF, 0x97, 0x01, 0x12, 0x27, 0x68,
            0x74, 0x74, 0x70, 0x73, 0x3A, 0x2F, 0x2F, 0x73, 0x2E, 0x74, 0x65, 0x61, 0x6D, 0x2F,
            0x71, 0x2F, 0x31, 0x2F, 0x31, 0x30, 0x39, 0x32, 0x35, 0x36, 0x35, 0x34, 0x30, 0x34,
            0x39, 0x34, 0x32, 0x39, 0x37, 0x31, 0x33, 0x37, 0x33, 0x36, 0x1A, 0x10, 0x02, 0x6F,
            0x20, 0x37, 0x83, 0xBF, 0x43, 0x36, 0xF8, 0xBF, 0xFC, 0x86, 0x80, 0x64, 0xA8, 0x5E,
            0x25, 0x00, 0x00, 0xA0, 0x40, 0x2A, 0x02, 0x08, 0x04, 0x2A, 0x02, 0x08, 0x03, 0x30,
            0x01,
        ];
        let decoded = decode_begin_qr_response(&sample).unwrap();
        assert_eq!(decoded.client_id, 10925654049429713736);
        assert_eq!(
            decoded.challenge_url,
            "https://s.team/q/1/10925654049429713736"
        );
        assert_eq!(decoded.request_id.len(), 16);
        assert!((decoded.interval - 5.0).abs() < 0.01);
    }

    #[test]
    fn encodes_valid_begin_qr_request_roundtrip() {
        let b64 = encode_begin_qr_request();
        let raw = base64::engine::general_purpose::STANDARD.decode(&b64).unwrap();
        let mut r = PbReader::new(&raw);
        let mut saw_name = false;
        let mut saw_web = false;
        while let Some((f, v)) = r.next_field() {
            match (f, v) {
                (1, PbField::Bytes(b)) if b == b"NextSAM (Windows)" => saw_name = true,
                (4, PbField::Bytes(b)) if b == b"Community" => saw_web = true,
                _ => {}
            }
        }
        assert!(saw_name && saw_web);
    }
}

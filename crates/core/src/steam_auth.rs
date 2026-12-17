use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use qrcode::render::svg;
use qrcode::QrCode;
use reqwest::header::{COOKIE, ORIGIN, REFERER, USER_AGENT};
use rsa::pkcs1v15::Pkcs1v15Encrypt;
use rsa::{BigUint, RsaPublicKey};
use serde::{Deserialize, Serialize};

use crate::models::{SteamProfileSummary, SteamWebSession};
use crate::pb::{self, PbField, PbReader};

pub const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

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
pub struct CredentialsSessionStart {
    pub client_id: String,
    pub request_id: String,
    pub steam_id64: String,
    pub interval_secs: f64,
    /// Confirmation types allowed by Steam: "device_confirmation", "device_code", "email_code", "none"
    pub confirmations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthPollOutcome {
    /// "pending" | "updated" | "authenticated" | "expired"
    pub status: String,
    pub new_client_id: Option<String>,
    pub new_challenge_url: Option<String>,
    pub new_qr_svg: Option<String>,
    pub session: Option<SteamWebSession>,
    pub error: Option<String>,
}

pub fn ensure_rustls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn build_http_client() -> Result<reqwest::Client, String> {
    ensure_rustls_provider();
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
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

// =============================================================================
// 1. Steam QR Code Auth (IAuthenticationService/BeginAuthSessionViaQR/v1)
// =============================================================================
fn encode_begin_qr_request(device_name: &str) -> String {
    let mut details = Vec::new();
    pb::write_string(&mut details, 1, device_name);
    pb::write_uint64(&mut details, 2, 1); // SteamClient (works for BOTH CM logon + web tokens!)
    pb::write_uint64(&mut details, 3, 20);

    let mut req = Vec::new();
    pb::write_string(&mut req, 1, device_name);
    pb::write_uint64(&mut req, 2, 1); // SteamClient
    pb::write_bytes(&mut req, 3, &details);
    pb::write_string(&mut req, 4, "Community");

    base64::engine::general_purpose::STANDARD.encode(req)
}

fn encode_poll_request(client_id: u64, request_id_bytes: &[u8]) -> String {
    let mut req = Vec::new();
    pb::write_uint64(&mut req, 1, client_id);
    pb::write_bytes(&mut req, 2, request_id_bytes);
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

pub async fn begin_qr_auth(device_name: &str) -> Result<QrSessionStart, String> {
    let client = build_http_client()?;
    let encoded = encode_begin_qr_request(device_name);

    let resp = client
        .post("https://api.steampowered.com/IAuthenticationService/BeginAuthSessionViaQR/v1?origin=https://steamcommunity.com")
        .header(ORIGIN, "https://steamcommunity.com")
        .header(REFERER, "https://steamcommunity.com/")
        .form(&[("input_protobuf_encoded", encoded.as_str())])
        .send()
        .await
        .map_err(|e| format!("Erro de conexão com a Steam: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Steam recusou o início do QR Code (HTTP {}).", resp.status()));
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

    let bytes = resp.bytes().await.map_err(|e| format!("Erro ao ler resposta da Steam: {e}"))?;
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

// =============================================================================
// 2. Steam Credentials + RSA + Steam Guard Login (Ideal for Android single-device!)
// =============================================================================
pub async fn begin_credentials_auth(
    account_name: &str,
    password: &str,
    device_name: &str,
) -> Result<CredentialsSessionStart, String> {
    let username = account_name.trim();
    if username.is_empty() || password.is_empty() {
        return Err("Informe usuário e senha da Steam.".into());
    }

    let client = build_http_client()?;

    // Step 1: Fetch RSA public key for account_name
    let mut rsa_req = Vec::new();
    pb::write_string(&mut rsa_req, 1, username);
    let rsa_b64 = base64::engine::general_purpose::STANDARD.encode(rsa_req);

    let rsa_resp = client
        .get("https://api.steampowered.com/IAuthenticationService/GetPasswordRSAPublicKey/v1")
        .query(&[("input_protobuf_encoded", rsa_b64.as_str())])
        .send()
        .await
        .map_err(|e| format!("Falha ao obter chave RSA da Steam: {e}"))?;

    if !rsa_resp.status().is_success() {
        return Err(format!("Steam recusou chave RSA (HTTP {}).", rsa_resp.status()));
    }
    let rsa_bytes = rsa_resp.bytes().await.map_err(|e| e.to_string())?;
    let mut mod_hex = String::new();
    let mut exp_hex = String::new();
    let mut timestamp = 0u64;
    let mut reader = PbReader::new(&rsa_bytes);
    while let Some((f, v)) = reader.next_field() {
        match (f, v) {
            (1, PbField::Bytes(b)) => mod_hex = String::from_utf8_lossy(b).into_owned(),
            (2, PbField::Bytes(b)) => exp_hex = String::from_utf8_lossy(b).into_owned(),
            (3, PbField::Varint(t)) => timestamp = t,
            _ => {}
        }
    }

    if mod_hex.is_empty() || exp_hex.is_empty() || timestamp == 0 {
        return Err("Não foi possível obter a chave RSA da Steam para esta conta.".into());
    }

    let n = BigUint::parse_bytes(mod_hex.as_bytes(), 16)
        .ok_or_else(|| "Módulo RSA inválido da Steam.".to_string())?;
    let e = BigUint::parse_bytes(exp_hex.as_bytes(), 16)
        .ok_or_else(|| "Expoente RSA inválido da Steam.".to_string())?;
    let pub_key = RsaPublicKey::new(n, e).map_err(|err| format!("Chave RSA inválida: {err}"))?;

    let enc_pw = {
        let mut rng = rand::thread_rng();
        pub_key
            .encrypt(&mut rng, Pkcs1v15Encrypt, password.as_bytes())
            .map_err(|err| format!("Erro ao criptografar senha: {err}"))?
    };
    let enc_pw_b64 = base64::engine::general_purpose::STANDARD.encode(enc_pw);

    // Step 2: BeginAuthSessionViaCredentials/v1
    let mut details = Vec::new();
    pb::write_string(&mut details, 1, device_name);
    pb::write_uint64(&mut details, 2, 1); // SteamClient
    pb::write_int32(&mut details, 3, -500); // Android / Mobile

    let mut req = Vec::new();
    pb::write_string(&mut req, 1, device_name);
    pb::write_string(&mut req, 2, username);
    pb::write_string(&mut req, 3, &enc_pw_b64);
    pb::write_uint64(&mut req, 4, timestamp);
    pb::write_bool(&mut req, 5, true); // remember_login
    pb::write_uint64(&mut req, 6, 1); // EAuthTokenPlatformType_SteamClient
    pb::write_uint64(&mut req, 7, 1); // ESessionPersistence_Persistent
    pb::write_string(&mut req, 8, "Community");
    pb::write_bytes(&mut req, 9, &details);

    let req_b64 = base64::engine::general_purpose::STANDARD.encode(req);

    let resp = client
        .post("https://api.steampowered.com/IAuthenticationService/BeginAuthSessionViaCredentials/v1?origin=https://steamcommunity.com")
        .header(ORIGIN, "https://steamcommunity.com")
        .header(REFERER, "https://steamcommunity.com/")
        .form(&[("input_protobuf_encoded", req_b64.as_str())])
        .send()
        .await
        .map_err(|e| format!("Falha ao autenticar na Steam: {e}"))?;

    let eresult = resp
        .headers()
        .get("x-eresult")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("1")
        .to_string();

    if !resp.status().is_success() || eresult != "1" {
        return Err(match eresult.as_str() {
            "5" => "Usuário ou senha incorretos.".into(),
            "84" => "Muitas tentativas de login (Rate Limit). Aguarde alguns minutos.".into(),
            _ => format!("Steam recusou login (HTTP {}, eresult={eresult}).", resp.status()),
        });
    }

    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let mut client_id = 0u64;
    let mut request_id = Vec::new();
    let mut interval = 5.0f32;
    let mut steam_id = 0u64;
    let mut confirmations = Vec::new();

    let mut r = PbReader::new(&bytes);
    while let Some((f, v)) = r.next_field() {
        match (f, v) {
            (1, PbField::Varint(id)) => client_id = id,
            (2, PbField::Bytes(b)) => request_id = b.to_vec(),
            (3, PbField::Fixed32(bits)) => interval = f32::from_bits(bits),
            (4, PbField::Bytes(conf_bytes)) => {
                let mut cr = PbReader::new(conf_bytes);
                while let Some((cf, cv)) = cr.next_field() {
                    if cf == 1 {
                        if let PbField::Varint(ct) = cv {
                            let label = match ct {
                                1 => "none",
                                2 => "email_code",
                                3 => "device_code",
                                4 => "device_confirmation",
                                5 => "email_confirmation",
                                _ => "unknown",
                            };
                            confirmations.push(label.to_string());
                        }
                    }
                }
            }
            (5, PbField::Varint(sid)) => steam_id = sid,
            (5, PbField::Fixed64(sid)) => steam_id = sid,
            _ => {}
        }
    }

    if client_id == 0 || request_id.is_empty() {
        return Err("Steam não retornou sessão de autenticação válida.".into());
    }

    Ok(CredentialsSessionStart {
        client_id: client_id.to_string(),
        request_id: base64::engine::general_purpose::STANDARD.encode(request_id),
        steam_id64: steam_id.to_string(),
        interval_secs: (interval as f64).clamp(2.5, 10.0),
        confirmations,
    })
}

/// Submits a 5-char Steam Guard code (Email = 2, Mobile Authenticator = 3).
/// Automatically retries with the alternate code type if Steam reports a mismatch.
pub async fn submit_steam_guard_code(
    client_id_str: &str,
    steam_id64_str: &str,
    code: &str,
    code_type: &str,
) -> Result<(), String> {
    let client_id: u64 = client_id_str.parse().map_err(|_| "client_id inválido.")?;
    let steam_id: u64 = steam_id64_str.parse().map_err(|_| "steam_id inválido.")?;
    let clean_code = code.trim().to_uppercase();
    if clean_code.is_empty() {
        return Err("Digite o código do Steam Guard.".into());
    }

    let primary_type: u64 = match code_type {
        "email_code" | "email" => 2,
        _ => 3, // DeviceCode (Steam Mobile Authenticator 2FA)
    };
    let secondary_type: u64 = if primary_type == 3 { 2 } else { 3 };
    let client = build_http_client()?;

    let mut last_eresult = String::new();
    for ctype in [primary_type, secondary_type] {
        let mut req = Vec::new();
        pb::write_uint64(&mut req, 1, client_id);
        pb::write_fixed64(&mut req, 2, steam_id);
        pb::write_string(&mut req, 3, &clean_code);
        pb::write_uint64(&mut req, 4, ctype);

        let encoded = base64::engine::general_purpose::STANDARD.encode(req);
        let resp = client
            .post("https://api.steampowered.com/IAuthenticationService/UpdateAuthSessionWithSteamGuardCode/v1?origin=https://steamcommunity.com")
            .header(ORIGIN, "https://steamcommunity.com")
            .header(REFERER, "https://steamcommunity.com/")
            .form(&[("input_protobuf_encoded", encoded.as_str())])
            .send()
            .await
            .map_err(|e| format!("Falha ao enviar código Steam Guard: {e}"))?;

        let eresult = resp
            .headers()
            .get("x-eresult")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("1")
            .to_string();

        if resp.status().is_success() && eresult == "1" {
            return Ok(());
        }
        last_eresult = eresult.clone();
        // Only retry alternate type on code-type mismatch / invalid code errors
        if !matches!(eresult.as_str(), "65" | "88" | "8" | "15") {
            break;
        }
    }

    Err(match last_eresult.as_str() {
        "65" | "88" => "Código Steam Guard incorreto ou expirado. Tente novamente.".into(),
        "42" => "Sessão de login expirou. Clique em Entrar novamente.".into(),
        _ => format!("Steam recusou o código Steam Guard (eresult={last_eresult})."),
    })
}

// =============================================================================
// 3. Shared Poll & Finalize (Works for BOTH QR and Credentials Auth!)
// =============================================================================
pub async fn poll_auth_session(
    client_id_str: &str,
    request_id_b64: &str,
) -> Result<AuthPollOutcome, String> {
    let client_id: u64 = client_id_str.parse().map_err(|_| "client_id inválido.")?;
    let request_id_bytes = base64::engine::general_purpose::STANDARD
        .decode(request_id_b64)
        .map_err(|_| "request_id inválido.")?;

    let client = build_http_client()?;
    let encoded = encode_poll_request(client_id, &request_id_bytes);

    let resp = client
        .post("https://api.steampowered.com/IAuthenticationService/PollAuthSessionStatus/v1?origin=https://steamcommunity.com")
        .header(ORIGIN, "https://steamcommunity.com")
        .header(REFERER, "https://steamcommunity.com/")
        .form(&[("input_protobuf_encoded", encoded.as_str())])
        .send()
        .await
        .map_err(|e| format!("Erro ao consultar status do login: {e}"))?;

    let eresult = resp
        .headers()
        .get("x-eresult")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("1")
        .to_string();

    if !resp.status().is_success() || eresult != "1" {
        return Ok(AuthPollOutcome {
            status: "expired".into(),
            new_client_id: None,
            new_challenge_url: None,
            new_qr_svg: None,
            session: None,
            error: Some(format!(
                "Sessão expirada ou cancelada (HTTP {}, eresult={eresult}).",
                resp.status()
            )),
        });
    }

    let bytes = resp.bytes().await.map_err(|e| format!("Erro ao ler poll: {e}"))?;
    let decoded = decode_poll_qr_response(&bytes);

    if !decoded.refresh_token.is_empty() {
        let session = finalize_web_session(
            &client,
            &decoded.refresh_token,
            &decoded.access_token,
            &decoded.account_name,
        )
        .await?;

        return Ok(AuthPollOutcome {
            status: "authenticated".into(),
            new_client_id: None,
            new_challenge_url: None,
            new_qr_svg: None,
            session: Some(session),
            error: None,
        });
    }

    if !decoded.new_challenge_url.is_empty() {
        let new_cid = if decoded.new_client_id > 0 {
            Some(decoded.new_client_id.to_string())
        } else {
            None
        };
        let new_svg = render_qr_svg(&decoded.new_challenge_url).ok();
        return Ok(AuthPollOutcome {
            status: "updated".into(),
            new_client_id: new_cid,
            new_challenge_url: Some(decoded.new_challenge_url),
            new_qr_svg: new_svg,
            session: None,
            error: None,
        });
    }

    Ok(AuthPollOutcome {
        status: "pending".into(),
        new_client_id: None,
        new_challenge_url: None,
        new_qr_svg: None,
        session: None,
        error: None,
    })
}

/// Refreshes a short-lived web `steamLoginSecure` cookie from a persisted JWT `refresh_token`.
pub async fn refresh_web_cookies(session: &SteamWebSession) -> Result<SteamWebSession, String> {
    if session.refresh_token.is_empty() {
        return Ok(session.clone());
    }
    let client = build_http_client()?;

    // Try Steam's official GenerateAccessTokenForApp/v1 first
    let mut req = Vec::new();
    pb::write_string(&mut req, 1, &session.refresh_token);
    pb::write_fixed64(&mut req, 2, session.steam_id64);
    pb::write_uint64(&mut req, 3, 0);
    let encoded = base64::engine::general_purpose::STANDARD.encode(req);

    if let Ok(resp) = client
        .post("https://api.steampowered.com/IAuthenticationService/GenerateAccessTokenForApp/v1?origin=https://steamcommunity.com")
        .header(ORIGIN, "https://steamcommunity.com")
        .header(REFERER, "https://steamcommunity.com/")
        .form(&[("input_protobuf_encoded", encoded.as_str())])
        .send()
        .await
    {
        let eresult = resp
            .headers()
            .get("x-eresult")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("1");
        if resp.status().is_success() && eresult == "1" {
            if let Ok(bytes) = resp.bytes().await {
                let mut new_access = String::new();
                let mut new_refresh = String::new();
                let mut r = PbReader::new(&bytes);
                while let Some((f, v)) = r.next_field() {
                    match (f, v) {
                        (1, PbField::Bytes(b)) => new_access = String::from_utf8_lossy(b).into_owned(),
                        (2, PbField::Bytes(b)) => new_refresh = String::from_utf8_lossy(b).into_owned(),
                        _ => {}
                    }
                }
                if !new_access.is_empty() {
                    let mut updated = session.clone();
                    updated.session_id = generate_session_id();
                    updated.steam_login_secure = format!("{}%7C%7C{new_access}", session.steam_id64);
                    if !new_refresh.is_empty() {
                        updated.refresh_token = new_refresh;
                    }
                    return Ok(updated);
                }
            }
        }
    }

    // Fallback via finalizelogin only if we don't already have a valid cookie
    if let Ok(finalized) = finalize_web_session(&client, &session.refresh_token, "", &session.account_name).await {
        if !finalized.steam_login_secure.is_empty() {
            return Ok(finalized);
        }
    }
    Ok(session.clone())
}

/// Extracts `sub` (SteamID64) from a Steam JWT payload without external JWT deps.
pub fn parse_steam_id_from_jwt(jwt: &str) -> Option<u64> {
    let payload_b64 = jwt.split('.').nth(1)?.trim_end_matches('=');
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload_b64)
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    v["sub"].as_str()?.parse::<u64>().ok()
}

pub async fn finalize_web_session(
    client: &reqwest::Client,
    refresh_token: &str,
    access_token: &str,
    account_name: &str,
) -> Result<SteamWebSession, String> {
    let session_id = generate_session_id();

    let mut steam_id64 = parse_steam_id_from_jwt(refresh_token)
        .or_else(|| parse_steam_id_from_jwt(access_token))
        .unwrap_or(0);
    let mut steam_login_secure: Option<String> = None;

    if let Ok(resp) = client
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
    {
        if let Ok(body) = resp.json::<serde_json::Value>().await {
            if let Some(sid_str) = body["steamID"].as_str() {
                if let Ok(parsed) = sid_str.parse::<u64>() {
                    steam_id64 = parsed;
                }
            }
            if let Some(transfers) = body["transfer_info"].as_array() {
                for item in transfers {
                    let Some(url) = item["url"].as_str() else { continue };
                    if !url.contains("steamcommunity.com") { continue; }
                    let nonce = item["params"]["nonce"].as_str().unwrap_or("");
                    let auth = item["params"]["auth"].as_str().unwrap_or("");
                    if nonce.is_empty() || auth.is_empty() { continue; }
                    let sid_str = steam_id64.to_string();
                    if let Ok(t_resp) = client
                        .post(url)
                        .header(COOKIE, format!("sessionid={session_id}"))
                        .header(ORIGIN, "https://steamcommunity.com")
                        .header(REFERER, "https://steamcommunity.com/")
                        .form(&[("nonce", nonce), ("auth", auth), ("steamID", sid_str.as_str())])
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
        }
    }

    if steam_id64 == 0 {
        return Err("Não foi possível determinar o SteamID64 da conta autenticada.".into());
    }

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
            steam_id64.to_string()
        } else {
            account_name.to_string()
        },
        persona_name: account_name.to_string(),
        session_id,
        steam_login_secure: final_cookie,
        refresh_token: refresh_token.to_string(),
        avatar_hash: String::new(),
        avatar_url: String::new(),
    })
}

fn extract_cookie_value(set_cookie: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    let first_part = set_cookie.split(';').next()?.trim();
    first_part.strip_prefix(&prefix).map(|v| v.to_string())
}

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
        "Cookie steamLoginSecure inválido: deve começar com seu SteamID64.".to_string()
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
        persona_name: steam_id64.to_string(),
        session_id,
        steam_login_secure: clean_sls,
        refresh_token: String::new(),
        avatar_hash: String::new(),
        avatar_url: String::new(),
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
    let html = resp.text().await.map_err(|e| format!("Erro ao ler resposta: {e}"))?;
    if is_unauthenticated_html(&final_url, &html) {
        return Err("Cookies expirados ou inválidos. A Steam redirecionou para login.".into());
    }

    Ok(session)
}

pub fn is_unauthenticated_html(final_url: &str, html: &str) -> bool {
    let lower_url = final_url.to_lowercase();
    if lower_url.contains("/login/") || lower_url.contains("login.steampowered.com") {
        return true;
    }
    if html.contains("g_steamID = false") {
        return true;
    }
    // Positive proof of logged-in Steam Community session
    if html.contains("g_steamID = \"7656")
        || html.contains("id=\"account_pulldown\"")
        || html.contains("class=\"user_avatar")
    {
        return false;
    }
    html.contains("action=\"https://steamcommunity.com/login")
        || html.contains("id=\"login_btn_signin\"")
}

pub async fn fetch_global_rarity(app_id: u32) -> HashMap<String, f64> {
    let mut map = HashMap::new();
    let Ok(client) = build_http_client() else { return map };
    let url = format!(
        "https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/?gameid={app_id}"
    );
    let Ok(resp) = client.get(&url).send().await else { return map };
    let Ok(json) = resp.json::<serde_json::Value>().await else { return map };
    if let Some(arr) = json["achievementpercentages"]["achievements"].as_array() {
        for item in arr {
            let Some(name) = item["name"].as_str() else { continue };
            let percent = item["percent"]
                .as_f64()
                .or_else(|| item["percent"].as_str().and_then(|s| s.parse::<f64>().ok()));
            if let Some(p) = percent {
                map.insert(name.to_lowercase(), p);
            }
        }
    }
    map
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    let mut raw = xml[start..end].trim().to_string();
    if let Some(inner) = raw.strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")) {
        raw = inner.to_string();
    }
    let clean = raw
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

/// Fetches Steam profile persona name & avatar URL via Steam Community XML summary
/// (requires no Web API key, works even for private game lists).
pub async fn fetch_profile_summary(
    steam_id64: u64,
    session: Option<&SteamWebSession>,
) -> Option<SteamProfileSummary> {
    if steam_id64 == 0 {
        return None;
    }
    let client = build_http_client().ok()?;
    let url = format!("https://steamcommunity.com/profiles/{steam_id64}/?xml=1");
    let mut req = client.get(&url);
    if let Some(s) = session {
        if !s.steam_login_secure.is_empty() {
            req = req.header(COOKIE, s.cookie_header());
        }
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let xml = resp.text().await.ok()?;
    let persona_name = extract_xml_tag(&xml, "steamID").unwrap_or_default();
    let avatar_url = extract_xml_tag(&xml, "avatarFull")
        .or_else(|| extract_xml_tag(&xml, "avatarMedium"))
        .unwrap_or_default();
    if persona_name.is_empty() && avatar_url.is_empty() {
        return None;
    }
    Some(SteamProfileSummary {
        persona_name,
        avatar_url,
    })
}

/// Downloads a Steam avatar image to `<cache_dir>/avatars/<steam_id64>.jpg` and returns it as a
/// `data:image/jpeg;base64,...` URI. Falls back cleanly to disk cache if offline.
pub async fn fetch_or_load_avatar_data_url(
    cache_dir: &Path,
    steam_id64: u64,
    avatar_url: Option<&str>,
) -> Option<String> {
    if steam_id64 == 0 {
        return None;
    }
    let avatars_dir = cache_dir.join("avatars");
    let _ = std::fs::create_dir_all(&avatars_dir);
    let file_path = avatars_dir.join(format!("{steam_id64}.jpg"));

    if let Some(url) = avatar_url {
        if url.starts_with("http") {
            if let Ok(client) = build_http_client() {
                if let Ok(resp) = client.get(url).send().await {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() > 64 && bytes.len() < 1_000_000 {
                                let _ = std::fs::write(&file_path, &bytes);
                                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                                return Some(format!("data:image/jpeg;base64,{b64}"));
                            }
                        }
                    }
                }
            }
        }
    }

    load_cached_avatar_data_url(cache_dir, steam_id64)
}

pub fn load_cached_avatar_data_url(cache_dir: &Path, steam_id64: u64) -> Option<String> {
    if steam_id64 == 0 {
        return None;
    }
    let file_path = cache_dir.join("avatars").join(format!("{steam_id64}.jpg"));
    let bytes = std::fs::read(file_path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:image/jpeg;base64,{b64}"))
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
        assert_eq!(decoded.challenge_url, "https://s.team/q/1/10925654049429713736");
        assert_eq!(decoded.request_id.len(), 16);
        assert!((decoded.interval - 5.0).abs() < 0.01);
    }
}

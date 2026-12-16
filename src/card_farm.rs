use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::header::COOKIE;
use serde::{Deserialize, Serialize};

use crate::steam_auth::{build_http_client, is_unauthenticated_html, SteamWebSession};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BadgeDropGame {
    pub app_id: u32,
    pub name: String,
    pub drops_remaining: u32,
    pub playtime_hours: f64,
    pub cover_url: String,
    pub badge_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BadgesScanResult {
    pub games: Vec<BadgeDropGame>,
    pub total_cards_remaining: u32,
    pub pages_scanned: u32,
    pub profile_private: bool,
}

static RE_PAGE_LINK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"[?&]p=(\d+)"#).unwrap());
static RE_GAMECARD_APPID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"/gamecards/(\d+)"#).unwrap());
static RE_BADGE_TITLE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)class="badge_title"[^>]*>(.*?)<(?:a|span|div|/div)"#).unwrap());
static RE_DROPS_BOLD: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)class="progress_info_bold"[^>]*>(.*?)</span>"#).unwrap());
static RE_NUMBER: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(\d+)"#).unwrap());
static RE_HOURS: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"([\d.,]+)\s*(?:hrs?|hours?|horas?)\s*(?:on record|registrad)?"#).unwrap());
static RE_MINS: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"([\d.,]+)\s*(?:mins?|minutes?|minutos?)\s*(?:on record|registrad)?"#).unwrap());
static RE_PLAYTIME_BLOCK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)class="badge_title_stats_playtime"[^>]*>(.*?)</div>"#).unwrap());
static RE_HTML_TAGS: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"<[^>]+>"#).unwrap());

fn strip_tags_and_decode(input: &str) -> String {
    let without_tags = RE_HTML_TAGS.replace_all(input, " ");
    let decoded = without_tags
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses remaining card drop count from a `progress_info_bold` text snippet.
/// Works in English (`3 card drops remaining`), Portuguese (`3 cartas restantes`), and other languages.
fn parse_drops_remaining(bold_text: &str) -> u32 {
    let clean = strip_tags_and_decode(bold_text);
    let lower = clean.to_lowercase();

    // Explicitly reject zero-drop messages in multiple languages
    if lower.contains("no card")
        || lower.contains("nenhuma carta")
        || lower.contains("sem cartas")
        || lower.contains("0 card")
        || lower.contains("0 carta")
        || lower.contains("no quedan")
        || lower.contains("keine karten")
    {
        return 0;
    }

    // Must mention cards/drops so we never confuse badge level XP numbers with drops
    let mentions_drops = lower.contains("drop")
        || lower.contains("carta")
        || lower.contains("card")
        || lower.contains("restante")
        || lower.contains("remaining")
        || lower.contains("выпадени")
        || lower.contains("karten");

    if !mentions_drops {
        return 0;
    }

    RE_NUMBER
        .captures(&clean)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(0)
}

fn parse_playtime_hours(block: &str) -> f64 {
    let raw = RE_PLAYTIME_BLOCK
        .captures(block)
        .and_then(|c| c.get(1))
        .map(|m| strip_tags_and_decode(m.as_str()))
        .unwrap_or_default();

    if raw.is_empty() {
        return 0.0;
    }

    let lower = raw.to_lowercase();
    if let Some(cap) = RE_HOURS.captures(&lower) {
        if let Some(m) = cap.get(1) {
            let num_str = m.as_str().replace(',', ".");
            if let Ok(v) = num_str.parse::<f64>() {
                return v;
            }
        }
    }

    if let Some(cap) = RE_MINS.captures(&lower) {
        if let Some(m) = cap.get(1) {
            let num_str = m.as_str().replace(',', ".");
            if let Ok(v) = num_str.parse::<f64>() {
                return v / 60.0;
            }
        }
    }

    0.0
}

fn parse_badges_page_html(html: &str, steam_id64: u64) -> Vec<BadgeDropGame> {
    let mut results = Vec::new();
    // Split on badge_row blocks cleanly without brittle nested-div regexes
    let parts: Vec<&str> = html.split("class=\"badge_row ").collect();

    for chunk in parts.iter().skip(1) {
        // Limit scope to this badge card so we never bleed into the next row
        let row = if let Some(idx) = chunk.find("class=\"badge_row_overlay\"") {
            // Grab a generous slice around the row
            let end = chunk.len().min(idx + 4500);
            &chunk[..end]
        } else {
            &chunk[..chunk.len().min(4500)]
        };

        let Some(app_cap) = RE_GAMECARD_APPID.captures(row) else {
            continue;
        };
        let Ok(app_id) = app_cap[1].parse::<u32>() else {
            continue;
        };

        // Check every progress_info_bold inside this badge row
        let mut drops = 0u32;
        for cap in RE_DROPS_BOLD.captures_iter(row) {
            let d = parse_drops_remaining(&cap[1]);
            if d > 0 {
                drops = d;
                break;
            }
        }
        if drops == 0 {
            continue;
        }

        let name = RE_BADGE_TITLE
            .captures(row)
            .and_then(|c| c.get(1))
            .map(|m| strip_tags_and_decode(m.as_str()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("App {app_id}"));

        let playtime_hours = parse_playtime_hours(row);

        results.push(BadgeDropGame {
            app_id,
            name,
            drops_remaining: drops,
            playtime_hours,
            cover_url: format!(
                "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"
            ),
            badge_url: format!(
                "https://steamcommunity.com/profiles/{steam_id64}/gamecards/{app_id}/"
            ),
        });
    }

    results
}

/// Scans ALL pages of the user's Steam Badges page and returns every game with remaining card drops.
pub async fn scan_all_badge_drops(session: &SteamWebSession) -> Result<BadgesScanResult, String> {
    let client = build_http_client()?;
    let base_url = format!(
        "https://steamcommunity.com/profiles/{}/badges/",
        session.steam_id64
    );

    let page1_url = format!("{base_url}?p=1&l=english");
    let resp = client
        .get(&page1_url)
        .header(COOKIE, session.cookie_header())
        .send()
        .await
        .map_err(|e| format!("Erro ao acessar página de insígnias da Steam: {e}"))?;

    let final_url = resp.url().to_string();
    let html1 = resp
        .text()
        .await
        .map_err(|e| format!("Erro ao ler HTML de insígnias: {e}"))?;

    if is_unauthenticated_html(&final_url, &html1) {
        return Err(
            "SESSION_EXPIRED: Sua sessão Web da Steam expirou. Faça login novamente pelo QR Code ou cookies.".into(),
        );
    }

    if html1.contains("profile_private_info") {
        return Ok(BadgesScanResult {
            games: Vec::new(),
            total_cards_remaining: 0,
            pages_scanned: 1,
            profile_private: true,
        });
    }

    // Detect total pages from pagination links
    let mut max_page = 1u32;
    for cap in RE_PAGE_LINK.captures_iter(&html1) {
        if let Ok(p) = cap[1].parse::<u32>() {
            if p > max_page && p <= 100 {
                max_page = p;
            }
        }
    }

    let mut all_games = parse_badges_page_html(&html1, session.steam_id64);
    let mut seen_apps: std::collections::HashSet<u32> =
        all_games.iter().map(|g| g.app_id).collect();

    // Fetch remaining pages concurrently in small batches (4 at a time to stay polite with Steam)
    if max_page > 1 {
        let mut page = 2u32;
        while page <= max_page {
            let batch_end = (page + 3).min(max_page);
            let mut futs = Vec::new();
            for p in page..=batch_end {
                let url = format!("{base_url}?p={p}&l=english");
                let c = client.clone();
                let cookie = session.cookie_header();
                futs.push(async move {
                    let r = c.get(&url).header(COOKIE, cookie).send().await.ok()?;
                    r.text().await.ok()
                });
            }

            for fut in futs {
                if let Some(html) = fut.await {
                    for g in parse_badges_page_html(&html, session.steam_id64) {
                        if seen_apps.insert(g.app_id) {
                            all_games.push(g);
                        }
                    }
                }
            }
            page = batch_end + 1;
        }
    }

    // Sort: games already >= 2h first (closest to instant drops), then highest remaining drops
    all_games.sort_by(|a, b| {
        let a_ready = a.playtime_hours >= 2.0;
        let b_ready = b.playtime_hours >= 2.0;
        b_ready
            .cmp(&a_ready)
            .then_with(|| b.drops_remaining.cmp(&a.drops_remaining))
            .then_with(|| {
                b.playtime_hours
                    .partial_cmp(&a.playtime_hours)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    let total_cards_remaining: u32 = all_games.iter().map(|g| g.drops_remaining).sum();

    Ok(BadgesScanResult {
        games: all_games,
        total_cards_remaining,
        pages_scanned: max_page,
        profile_private: false,
    })
}

/// Fast single-game check via `/profiles/<id>/gamecards/<appid>/?l=english`.
/// Returns `(drops_remaining, playtime_hours)`.
pub async fn check_single_game_drops(
    session: &SteamWebSession,
    app_id: u32,
) -> Result<(u32, f64), String> {
    let client = build_http_client()?;
    let url = format!(
        "https://steamcommunity.com/profiles/{}/gamecards/{app_id}/?l=english",
        session.steam_id64
    );

    let resp = client
        .get(&url)
        .header(COOKIE, session.cookie_header())
        .send()
        .await
        .map_err(|e| format!("Erro ao verificar cartas do App {app_id}: {e}"))?;

    let final_url = resp.url().to_string();
    let html = resp
        .text()
        .await
        .map_err(|e| format!("Erro ao ler resposta do App {app_id}: {e}"))?;

    if is_unauthenticated_html(&final_url, &html) {
        return Err("SESSION_EXPIRED".into());
    }

    let mut drops = 0u32;
    for cap in RE_DROPS_BOLD.captures_iter(&html) {
        let d = parse_drops_remaining(&cap[1]);
        if d > 0 {
            drops = d;
            break;
        }
    }
    let hours = parse_playtime_hours(&html);
    Ok((drops, hours))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_english_and_portuguese_badge_drops_and_playtime() {
        let html = r#"
        <div class="badge_row is_link">
            <a class="badge_row_overlay" href="https://steamcommunity.com/profiles/76561198000000001/gamecards/620/"></a>
            <div class="badge_title">Portal 2 <a class="badge_view_details">View details</a></div>
            <div class="badge_title_stats_drops">
                <span class="progress_info_bold">3 card drops remaining</span>
            </div>
            <div class="badge_title_stats_playtime">2.4 hrs on record</div>
        </div>
        <div class="badge_row is_link">
            <a class="badge_row_overlay" href="https://steamcommunity.com/profiles/76561198000000001/gamecards/400/"></a>
            <div class="badge_title">Portal <span>&nbsp;</span></div>
            <div class="badge_title_stats_drops">
                <span class="progress_info_bold">No card drops remaining</span>
            </div>
            <div class="badge_title_stats_playtime">5.0 hrs on record</div>
        </div>
        <div class="badge_row is_link">
            <a class="badge_row_overlay" href="https://steamcommunity.com/profiles/76561198000000001/gamecards/730/"></a>
            <div class="badge_title">Counter-Strike 2 <div class="badge_xp"></div></div>
            <div class="badge_title_stats_drops">
                <span class="progress_info_bold">2 cartas restantes</span>
            </div>
            <div class="badge_title_stats_playtime">45 mins on record</div>
        </div>
        <div class="badge_row is_link">
            <a class="badge_row_overlay" href="https://steamcommunity.com/profiles/76561198000000001/badges/1"></a>
            <div class="badge_title">Years of Service</div>
            <span class="progress_info_bold">500 XP</span>
        </div>
        "#;

        let games = parse_badges_page_html(html, 76561198000000001);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].app_id, 620);
        assert_eq!(games[0].name, "Portal 2");
        assert_eq!(games[0].drops_remaining, 3);
        assert!((games[0].playtime_hours - 2.4).abs() < 0.01);

        assert_eq!(games[1].app_id, 730);
        assert_eq!(games[1].name, "Counter-Strike 2");
        assert_eq!(games[1].drops_remaining, 2);
        assert!((games[1].playtime_hours - 0.75).abs() < 0.01);
    }
}

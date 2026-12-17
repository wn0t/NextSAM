use std::collections::HashMap;

/// Parsed node from Valve's Binary KeyValues (Binary VDF) format used in
/// `CMsgClientGetUserStatsResponse.schema` (`UserGameStatsSchema_<appid>.bin`).
#[derive(Debug, Clone)]
pub enum BvdfVal {
    Map(HashMap<String, BvdfVal>),
    Str(String),
    Int32(i32),
    Float32(f32),
    UInt64(u64),
}

impl BvdfVal {
    pub fn as_map(&self) -> Option<&HashMap<String, BvdfVal>> {
        match self {
            BvdfVal::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            BvdfVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            BvdfVal::Int32(v) => Some(*v),
            BvdfVal::Str(s) => s.parse::<i32>().ok(),
            _ => None,
        }
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u8(&mut self) -> Option<u8> {
        if self.pos >= self.data.len() {
            return None;
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Some(b)
    }

    fn read_i32(&mut self) -> Option<i32> {
        if self.pos + 4 > self.data.len() {
            return None;
        }
        let v = i32::from_le_bytes(self.data[self.pos..self.pos + 4].try_into().ok()?);
        self.pos += 4;
        Some(v)
    }

    fn read_f32(&mut self) -> Option<f32> {
        if self.pos + 4 > self.data.len() {
            return None;
        }
        let v = f32::from_le_bytes(self.data[self.pos..self.pos + 4].try_into().ok()?);
        self.pos += 4;
        Some(v)
    }

    fn read_u64(&mut self) -> Option<u64> {
        if self.pos + 8 > self.data.len() {
            return None;
        }
        let v = u64::from_le_bytes(self.data[self.pos..self.pos + 8].try_into().ok()?);
        self.pos += 8;
        Some(v)
    }

    fn read_cstr(&mut self) -> Option<String> {
        let start = self.pos;
        while self.pos < self.data.len() {
            if self.data[self.pos] == 0 {
                let s = String::from_utf8_lossy(&self.data[start..self.pos]).into_owned();
                self.pos += 1;
                return Some(s);
            }
            self.pos += 1;
        }
        None
    }

    fn read_wstring(&mut self) -> Option<String> {
        let mut units = Vec::new();
        while self.pos + 1 < self.data.len() {
            let u = u16::from_le_bytes([self.data[self.pos], self.data[self.pos + 1]]);
            self.pos += 2;
            if u == 0 {
                break;
            }
            units.push(u);
        }
        Some(String::from_utf16_lossy(&units))
    }

    fn read_map(&mut self, depth: usize) -> HashMap<String, BvdfVal> {
        let mut map = HashMap::new();
        if depth > 24 {
            return map;
        }
        while let Some(ty) = self.read_u8() {
            if ty == 0x08 || ty == 0x0B {
                break;
            }
            let Some(key) = self.read_cstr() else { break };
            let key_lower = key.to_lowercase();
            let val = match ty {
                0x00 => BvdfVal::Map(self.read_map(depth + 1)),
                0x01 => {
                    let Some(s) = self.read_cstr() else { break };
                    BvdfVal::Str(s)
                }
                0x02 => {
                    let Some(v) = self.read_i32() else { break };
                    BvdfVal::Int32(v)
                }
                0x03 => {
                    let Some(v) = self.read_f32() else { break };
                    BvdfVal::Float32(v)
                }
                0x04 => {
                    // Pointer (4 bytes)
                    let Some(v) = self.read_i32() else { break };
                    BvdfVal::Int32(v)
                }
                0x05 => {
                    let Some(s) = self.read_wstring() else { break };
                    BvdfVal::Str(s)
                }
                0x06 => {
                    // Color RGBA (4 bytes)
                    let Some(v) = self.read_i32() else { break };
                    BvdfVal::Int32(v)
                }
                0x07 | 0x0A => {
                    let Some(v) = self.read_u64() else { break };
                    BvdfVal::UInt64(v)
                }
                _ => break,
            };
            map.insert(key_lower, val);
        }
        map
    }
}

pub fn parse_binary_vdf(bytes: &[u8]) -> HashMap<String, BvdfVal> {
    let mut cur = Cursor::new(bytes);
    cur.read_map(0)
}

#[derive(Debug, Clone)]
pub struct SchemaAchievement {
    pub stat_id: u32,
    pub bit: u32,
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub icon_gray: String,
    pub hidden: bool,
    pub permission: i32,
}

fn pick_localized(val: Option<&BvdfVal>, fallback: &str) -> String {
    let Some(v) = val else {
        return fallback.to_string();
    };
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    if let Some(m) = v.as_map() {
        for lang in ["brazilian", "portuguese", "english"] {
            if let Some(s) = m.get(lang).and_then(|x| x.as_str()) {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
        for x in m.values() {
            if let Some(s) = x.as_str() {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
    }
    fallback.to_string()
}

/// Extracts all achievement definitions (with `stat_id`, `bit`, display name, description,
/// icons, hidden flag, and Valve `permission` bitmask) from a Steam binary VDF schema blob.
pub fn parse_achievements_schema(bytes: &[u8]) -> Vec<SchemaAchievement> {
    let root = parse_binary_vdf(bytes);
    // Schema root has a single top-level key named after the AppID (e.g. "620")
    let app_node = if root.contains_key("stats") {
        Some(&root)
    } else {
        root.values().find_map(|v| v.as_map())
    };
    let Some(app_map) = app_node else {
        return Vec::new();
    };
    let Some(stats_map) = app_map.get("stats").and_then(|v| v.as_map()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (stat_key, stat_val) in stats_map {
        let Some(stat_map) = stat_val.as_map() else { continue };
        // Steam stat type 4 = ACHIEVEMENTS (bitfield)
        let stat_type = stat_map.get("type").and_then(|v| v.as_i32()).unwrap_or(0);
        let Some(bits_map) = stat_map.get("bits").and_then(|v| v.as_map()) else {
            continue;
        };
        if stat_type != 0 && stat_type != 4 {
            continue;
        }
        let stat_id: u32 = stat_map
            .get("id")
            .and_then(|v| v.as_i32())
            .and_then(|n| u32::try_from(n).ok())
            .or_else(|| stat_key.parse::<u32>().ok())
            .unwrap_or(0);
        let stat_perm = stat_map
            .get("permission")
            .and_then(|v| v.as_i32())
            .unwrap_or(0);

        for (bit_key, bit_val) in bits_map {
            let Some(bit_map) = bit_val.as_map() else { continue };
            let bit: u32 = bit_map
                .get("bit")
                .and_then(|v| v.as_i32())
                .and_then(|n| u32::try_from(n).ok())
                .or_else(|| bit_key.parse::<u32>().ok())
                .unwrap_or(0);
            let id = bit_map
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                continue;
            }
            let display = bit_map.get("display").and_then(|v| v.as_map());
            let name = display
                .map(|d| pick_localized(d.get("name"), &id))
                .unwrap_or_else(|| id.clone());
            let description = display
                .map(|d| pick_localized(d.get("desc"), ""))
                .unwrap_or_default();
            let icon = display
                .and_then(|d| d.get("icon"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let icon_gray = display
                .and_then(|d| d.get("icon_gray"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let hidden = display
                .and_then(|d| d.get("hidden"))
                .and_then(|v| v.as_i32())
                .map(|n| n != 0)
                .unwrap_or(false);
            let permission = bit_map
                .get("permission")
                .and_then(|v| v.as_i32())
                .unwrap_or(stat_perm);

            out.push(SchemaAchievement {
                stat_id,
                bit,
                id,
                name,
                description,
                icon,
                icon_gray,
                hidden,
                permission,
            });
        }
    }

    out.sort_by(|a, b| a.stat_id.cmp(&b.stat_id).then_with(|| a.bit.cmp(&b.bit)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_cstr(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }

    #[test]
    fn parses_binary_vdf_achievement_schema() {
        // Build a valid minimal Valve binary VDF schema for AppID 620
        let mut b = Vec::new();
        b.push(0x00); push_cstr(&mut b, "620");
          b.push(0x00); push_cstr(&mut b, "stats");
            b.push(0x00); push_cstr(&mut b, "1");
              b.push(0x02); push_cstr(&mut b, "type"); b.extend_from_slice(&4i32.to_le_bytes());
              b.push(0x02); push_cstr(&mut b, "id"); b.extend_from_slice(&7i32.to_le_bytes());
              b.push(0x00); push_cstr(&mut b, "bits");
                b.push(0x00); push_cstr(&mut b, "3");
                  b.push(0x01); push_cstr(&mut b, "name"); push_cstr(&mut b, "ACH_PORTAL");
                  b.push(0x00); push_cstr(&mut b, "display");
                    b.push(0x00); push_cstr(&mut b, "name");
                      b.push(0x01); push_cstr(&mut b, "english"); push_cstr(&mut b, "Wake Up Call");
                      b.push(0x01); push_cstr(&mut b, "brazilian"); push_cstr(&mut b, "Hora de Acordar");
                    b.push(0x08);
                    b.push(0x01); push_cstr(&mut b, "desc"); push_cstr(&mut b, "Survive the manual override");
                    b.push(0x01); push_cstr(&mut b, "icon"); push_cstr(&mut b, "abc123.jpg");
                    b.push(0x01); push_cstr(&mut b, "hidden"); push_cstr(&mut b, "1");
                  b.push(0x08);
                b.push(0x08);
              b.push(0x08);
            b.push(0x08);
          b.push(0x08);
        b.push(0x08);
        b.push(0x08);

        let achs = parse_achievements_schema(&b);
        assert_eq!(achs.len(), 1);
        assert_eq!(achs[0].stat_id, 7);
        assert_eq!(achs[0].bit, 3);
        assert_eq!(achs[0].id, "ACH_PORTAL");
        assert_eq!(achs[0].name, "Hora de Acordar");
        assert_eq!(achs[0].icon, "abc123.jpg");
        assert!(achs[0].hidden);
    }
}

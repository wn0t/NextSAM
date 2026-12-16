use std::fs;
use std::path::Path;

/// Fast linear-time parser for Valve's text KeyValues format (VDF / ACF).
#[derive(Debug, Clone)]
pub enum VdfValue {
    Str(String),
    Obj(Vec<(String, VdfValue)>),
}

impl VdfValue {
    pub fn load(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        Some(Self::parse(&text))
    }

    pub fn parse(text: &str) -> Self {
        let mut cursor = Cursor::new(text.as_bytes());
        parse_object(&mut cursor)
    }

    pub fn get(&self, key: &str) -> Option<&VdfValue> {
        if let VdfValue::Obj(entries) = self {
            for (k, v) in entries {
                if k.eq_ignore_ascii_case(key) {
                    return Some(v);
                }
            }
        }
        None
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            VdfValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&[(String, VdfValue)]> {
        match self {
            VdfValue::Obj(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get_str(key)?.trim().parse().ok()
    }

    pub fn get_bool(&self, key: &str) -> bool {
        self.get_str(key).map(|s| s == "1" || s.eq_ignore_ascii_case("true")).unwrap_or(false)
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        // Strip UTF-8 BOM if present
        let pos = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
        Self { bytes, pos }
    }

    fn skip_ws_and_comments(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else if b == b'/' && self.pos + 1 < self.bytes.len() && self.bytes[self.pos + 1] == b'/' {
                self.pos += 2;
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn next_token(&mut self) -> Option<Token> {
        self.skip_ws_and_comments();
        if self.pos >= self.bytes.len() {
            return None;
        }
        let b = self.bytes[self.pos];
        if b == b'{' {
            self.pos += 1;
            return Some(Token::Open);
        }
        if b == b'}' {
            self.pos += 1;
            return Some(Token::Close);
        }
        if b == b'"' {
            self.pos += 1;
            let mut out = Vec::with_capacity(32);
            while self.pos < self.bytes.len() {
                let c = self.bytes[self.pos];
                if c == b'"' {
                    self.pos += 1;
                    break;
                }
                if c == b'\\' && self.pos + 1 < self.bytes.len() {
                    self.pos += 1;
                    let esc = self.bytes[self.pos];
                    match esc {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        other => out.push(other),
                    }
                    self.pos += 1;
                } else {
                    out.push(c);
                    self.pos += 1;
                }
            }
            return Some(Token::Text(String::from_utf8_lossy(&out).into_owned()));
        }

        let start = self.pos;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if c.is_ascii_whitespace() || c == b'{' || c == b'}' || c == b'"' {
                break;
            }
            self.pos += 1;
        }
        let s = String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned();
        Some(Token::Text(s))
    }
}

enum Token {
    Open,
    Close,
    Text(String),
}

fn parse_object(cursor: &mut Cursor) -> VdfValue {
    let mut entries = Vec::new();
    while let Some(tok) = cursor.next_token() {
        match tok {
            Token::Close => break,
            Token::Open => {
                // Unexpected brace; consume balanced sub-object
                let _ = parse_object(cursor);
            }
            Token::Text(key) => {
                match cursor.next_token() {
                    Some(Token::Open) => {
                        let child = parse_object(cursor);
                        entries.push((key, child));
                    }
                    Some(Token::Text(val)) => {
                        entries.push((key, VdfValue::Str(val)));
                    }
                    Some(Token::Close) | None => break,
                }
            }
        }
    }
    VdfValue::Obj(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_loginusers_and_escaped_strings() {
        let sample = r#"
        // comment line
        "users"
        {
            "76561198000000001"
            {
                "AccountName"   "player_one"
                "PersonaName"   "Neo \"One\""
                "MostRecent"    "1"
                "Timestamp"     "1700000000"
            }
        }
        "#;
        let root = VdfValue::parse(sample);
        let user = root.get("users").unwrap().get("76561198000000001").unwrap();
        assert_eq!(user.get_str("AccountName"), Some("player_one"));
        assert_eq!(user.get_str("PersonaName"), Some("Neo \"One\""));
        assert!(user.get_bool("MostRecent"));
        assert_eq!(user.get_i64("Timestamp"), Some(1700000000));
    }
}

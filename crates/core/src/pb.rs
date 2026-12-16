/// Minimal, zero-dependency Protobuf wire encoder & decoder used by both
/// `IAuthenticationService` HTTP endpoints and Steam3 CM WebSocket packets.

pub fn write_varint(buf: &mut Vec<u8>, mut v: u64) {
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

pub fn write_tag(buf: &mut Vec<u8>, field_num: u32, wire_type: u8) {
    write_varint(buf, ((field_num as u64) << 3) | (wire_type as u64));
}

pub fn write_uint64(buf: &mut Vec<u8>, field_num: u32, v: u64) {
    write_tag(buf, field_num, 0);
    write_varint(buf, v);
}

pub fn write_int32(buf: &mut Vec<u8>, field_num: u32, v: i32) {
    write_tag(buf, field_num, 0);
    write_varint(buf, v as i64 as u64);
}

pub fn write_bool(buf: &mut Vec<u8>, field_num: u32, v: bool) {
    write_uint64(buf, field_num, if v { 1 } else { 0 });
}

pub fn write_fixed64(buf: &mut Vec<u8>, field_num: u32, v: u64) {
    write_tag(buf, field_num, 1);
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn write_bytes(buf: &mut Vec<u8>, field_num: u32, data: &[u8]) {
    write_tag(buf, field_num, 2);
    write_varint(buf, data.len() as u64);
    buf.extend_from_slice(data);
}

pub fn write_string(buf: &mut Vec<u8>, field_num: u32, s: &str) {
    write_bytes(buf, field_num, s.as_bytes());
}

pub struct PbReader<'a> {
    data: &'a [u8],
    pos: usize,
}

#[derive(Debug)]
pub enum PbField<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}

impl<'a> PbReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn read_varint(&mut self) -> Option<u64> {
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

    pub fn next_field(&mut self) -> Option<(u32, PbField<'a>)> {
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

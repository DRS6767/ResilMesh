//! 最小 Protobuf 线格式编解码器（仅实现本项目需要的 wire type 0 / 1 / 2 / 5）。
//!
//! 不依赖代码生成，便于在跨平台静态库中保持零构建脚本；字段编号与
//! `proto/resilmesh/v1/*.proto` 保持一致。

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PbError {
    Truncated,
    VarintOverflow,
    InvalidWireType(u8),
    InvalidUtf8,
    MissingField(&'static str),
}

impl fmt::Display for PbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PbError::Truncated => write!(f, "protobuf: truncated input"),
            PbError::VarintOverflow => write!(f, "protobuf: varint overflow"),
            PbError::InvalidWireType(w) => write!(f, "protobuf: invalid wire type {w}"),
            PbError::InvalidUtf8 => write!(f, "protobuf: invalid utf-8 string"),
            PbError::MissingField(n) => write!(f, "protobuf: missing required field {n}"),
        }
    }
}

impl std::error::Error for PbError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PbValue {
    Varint(u64),
    Fixed64(u64),
    Bytes(Vec<u8>),
    Fixed32(u32),
}

pub struct PbWriter {
    buf: Vec<u8>,
}

impl PbWriter {
    pub fn new() -> Self {
        PbWriter { buf: Vec::new() }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn varint(&mut self, mut v: u64) {
        loop {
            let mut byte = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                byte |= 0x80;
            }
            self.buf.push(byte);
            if v == 0 {
                break;
            }
        }
    }

    fn key(&mut self, field: u32, wire: u8) {
        self.varint(((field as u64) << 3) | wire as u64);
    }

    pub fn uint32(&mut self, field: u32, v: u32) {
        self.key(field, 0);
        self.varint(v as u64);
    }

    pub fn uint64(&mut self, field: u32, v: u64) {
        self.key(field, 0);
        self.varint(v);
    }

    pub fn int32(&mut self, field: u32, v: i32) {
        // 负数按 64 位补码 varint 编码（与 Protobuf 规范一致）
        self.key(field, 0);
        self.varint(v as i64 as u64);
    }

    pub fn bool_field(&mut self, field: u32, v: bool) {
        self.key(field, 0);
        self.varint(v as u64);
    }

    /// 仅在值非空时写入（节省空间；解码时缺省为空）。
    pub fn string(&mut self, field: u32, v: &str) {
        if v.is_empty() {
            return;
        }
        self.bytes(field, v.as_bytes());
    }

    pub fn bytes(&mut self, field: u32, v: &[u8]) {
        if v.is_empty() {
            return;
        }
        self.key(field, 2);
        self.varint(v.len() as u64);
        self.buf.extend_from_slice(v);
    }

    pub fn message(&mut self, field: u32, body: &[u8]) {
        self.key(field, 2);
        self.varint(body.len() as u64);
        self.buf.extend_from_slice(body);
    }

    pub fn packed_u32(&mut self, field: u32, values: &[u32]) {
        if values.is_empty() {
            return;
        }
        let mut inner = PbWriter::new();
        for v in values {
            inner.varint(*v as u64);
        }
        self.message(field, &inner.into_bytes());
    }
}

impl Default for PbWriter {
    fn default() -> Self {
        Self::new()
    }
}

pub struct PbReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> PbReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        PbReader { buf, pos: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }

    fn read_varint(&mut self) -> Result<u64, PbError> {
        let mut out: u64 = 0;
        let mut shift = 0u32;
        loop {
            if self.pos >= self.buf.len() {
                return Err(PbError::Truncated);
            }
            let b = self.buf[self.pos];
            self.pos += 1;
            if shift >= 64 {
                return Err(PbError::VarintOverflow);
            }
            out |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(out);
            }
            shift += 7;
        }
    }

    /// 读取下一个字段：返回 (field_number, value)。到尾部返回 `Ok(None)`。
    pub fn next_field(&mut self) -> Result<Option<(u32, PbValue)>, PbError> {
        if self.is_empty() {
            return Ok(None);
        }
        let key = self.read_varint()?;
        let field = (key >> 3) as u32;
        let wire = (key & 0x07) as u8;
        if field == 0 {
            return Err(PbError::InvalidWireType(wire));
        }
        let value = match wire {
            0 => PbValue::Varint(self.read_varint()?),
            1 => {
                if self.pos + 8 > self.buf.len() {
                    return Err(PbError::Truncated);
                }
                let mut a = [0u8; 8];
                a.copy_from_slice(&self.buf[self.pos..self.pos + 8]);
                self.pos += 8;
                PbValue::Fixed64(u64::from_le_bytes(a))
            }
            2 => {
                let len = self.read_varint()? as usize;
                if self.pos + len > self.buf.len() {
                    return Err(PbError::Truncated);
                }
                let v = self.buf[self.pos..self.pos + len].to_vec();
                self.pos += len;
                PbValue::Bytes(v)
            }
            5 => {
                if self.pos + 4 > self.buf.len() {
                    return Err(PbError::Truncated);
                }
                let mut a = [0u8; 4];
                a.copy_from_slice(&self.buf[self.pos..self.pos + 4]);
                self.pos += 4;
                PbValue::Fixed32(u32::from_le_bytes(a))
            }
            other => return Err(PbError::InvalidWireType(other)),
        };
        Ok(Some((field, value)))
    }
}

pub fn as_u32(v: &PbValue) -> Option<u32> {
    match v {
        PbValue::Varint(x) => Some(*x as u32),
        _ => None,
    }
}

pub fn as_u64(v: &PbValue) -> Option<u64> {
    match v {
        PbValue::Varint(x) => Some(*x),
        _ => None,
    }
}

pub fn as_i32(v: &PbValue) -> Option<i32> {
    match v {
        PbValue::Varint(x) => Some(*x as i64 as i32),
        _ => None,
    }
}

pub fn as_bool(v: &PbValue) -> Option<bool> {
    match v {
        PbValue::Varint(x) => Some(*x != 0),
        _ => None,
    }
}

pub fn as_bytes(v: &PbValue) -> Option<&[u8]> {
    match v {
        PbValue::Bytes(b) => Some(b),
        _ => None,
    }
}

pub fn as_string(v: &PbValue) -> Result<Option<String>, PbError> {
    match v {
        PbValue::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) => Ok(Some(s.to_string())),
            Err(_) => Err(PbError::InvalidUtf8),
        },
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip_edge_values() {
        for v in [0u64, 1, 127, 128, 300, 16_383, 16_384, u32::MAX as u64, u64::MAX] {
            let mut w = PbWriter::new();
            w.uint64(1, v);
            let bytes = w.into_bytes();
            let mut r = PbReader::new(&bytes);
            let (f, val) = r.next_field().unwrap().unwrap();
            assert_eq!(f, 1);
            assert_eq!(as_u64(&val), Some(v));
            assert!(r.next_field().unwrap().is_none());
        }
    }

    #[test]
    fn negative_int32_uses_ten_byte_varint() {
        let mut w = PbWriter::new();
        w.int32(3, -1);
        let bytes = w.into_bytes();
        let mut r = PbReader::new(&bytes);
        let (f, val) = r.next_field().unwrap().unwrap();
        assert_eq!(f, 3);
        assert_eq!(as_i32(&val), Some(-1));
    }

    #[test]
    fn strings_bytes_and_nested_messages() {
        let mut inner = PbWriter::new();
        inner.string(1, "层 8-15");
        inner.uint32(2, 42);
        let mut outer = PbWriter::new();
        outer.string(1, "node-a");
        outer.message(2, &inner.into_bytes());
        let bytes = outer.into_bytes();
        let mut r = PbReader::new(&bytes);
        let (f, v) = r.next_field().unwrap().unwrap();
        assert_eq!((f, as_string(&v).unwrap().unwrap().as_str()), (1, "node-a"));
        let (f, v) = r.next_field().unwrap().unwrap();
        assert_eq!(f, 2);
        let mut nested = PbReader::new(as_bytes(&v).unwrap());
        let mut got = Vec::new();
        while let Some((nf, nv)) = nested.next_field().unwrap() {
            got.push((nf, nv));
        }
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn truncated_input_returns_error() {
        let mut w = PbWriter::new();
        w.string(1, "hello");
        let bytes = w.into_bytes();
        let mut r = PbReader::new(&bytes[..bytes.len() - 2]);
        assert_eq!(r.next_field(), Err(PbError::Truncated));
    }
}
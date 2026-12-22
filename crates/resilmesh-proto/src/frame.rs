//! 24 字节固定帧头与完整帧编解码。
//!
//! 线格式（大端序）：
//! ```text
//! offset 0   u8   version (1)
//! offset 1   u8   channel (0..4)
//! offset 2   u8   priority (0..4)
//! offset 3   u8   flags
//! offset 4   u16  msg_type
//! offset 6   u32  stream_id
//! offset 10  u32  seq
//! offset 14  u32  payload_len
//! offset 18  u32  reserved (0)
//! offset 22  u16  header_crc16（覆盖 offset 0..22）
//! offset 24  ...  payload
//! offset 24+len  u32 payload_crc32c（覆盖 header 24 字节 + payload）
//! ```

use crate::crc::{crc16_ccitt, crc32c};
use resilmesh_core::constants::{FRAME_HEADER_LEN, MAX_FRAME_PAYLOAD, PROTOCOL_VERSION};
use resilmesh_core::error::{Code, RmError, RmResult};

pub const HEADER_LEN: usize = FRAME_HEADER_LEN;
pub const TRAILER_LEN: usize = 4;

/// 逻辑通道（对应设计文档 channel 0–4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Channel {
    Control = 0,
    Chat = 1,
    Sync = 2,
    Infer = 3,
    Rpc = 4,
}

impl Channel {
    pub fn from_u8(v: u8) -> Option<Channel> {
        Some(match v {
            0 => Channel::Control,
            1 => Channel::Chat,
            2 => Channel::Sync,
            3 => Channel::Infer,
            4 => Channel::Rpc,
            _ => return None,
        })
    }
}

/// 帧标志位。
pub struct Flags;
impl Flags {
    pub const ACK_REQ: u8 = 0x01;
    pub const E2E: u8 = 0x02;
    pub const RESUMABLE: u8 = 0x04;
    pub const PAUSE: u8 = 0x08;
    pub const FRAGMENT: u8 = 0x10;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameHeader {
    pub version: u8,
    pub channel: u8,
    pub priority: u8,
    pub flags: u8,
    pub msg_type: u16,
    pub stream_id: u32,
    pub seq: u32,
    pub payload_len: u32,
    pub reserved: u32,
}

impl FrameHeader {
    fn encode(&self, out: &mut [u8; HEADER_LEN]) {
        out[0] = self.version;
        out[1] = self.channel;
        out[2] = self.priority;
        out[3] = self.flags;
        out[4..6].copy_from_slice(&self.msg_type.to_be_bytes());
        out[6..10].copy_from_slice(&self.stream_id.to_be_bytes());
        out[10..14].copy_from_slice(&self.seq.to_be_bytes());
        out[14..18].copy_from_slice(&self.payload_len.to_be_bytes());
        out[18..22].copy_from_slice(&self.reserved.to_be_bytes());
        let crc = crc16_ccitt(&out[..22]);
        out[22..24].copy_from_slice(&crc.to_be_bytes());
    }

    fn decode(bytes: &[u8]) -> RmResult<FrameHeader> {
        if bytes.len() < HEADER_LEN {
            return Err(RmError::new(Code::InvalidFrame, "frame shorter than 24-byte header"));
        }
        let expect_crc = u16::from_be_bytes([bytes[22], bytes[23]]);
        let actual_crc = crc16_ccitt(&bytes[..22]);
        if expect_crc != actual_crc {
            return Err(RmError::new(Code::InvalidFrame, "header CRC16 mismatch"));
        }
        let u32be = |o: usize| u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        Ok(FrameHeader {
            version: bytes[0],
            channel: bytes[1],
            priority: bytes[2],
            flags: bytes[3],
            msg_type: u16::from_be_bytes([bytes[4], bytes[5]]),
            stream_id: u32be(6),
            seq: u32be(10),
            payload_len: u32be(14),
            reserved: u32be(18),
        })
    }
}

/// 完整帧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub header: FrameHeader,
    pub payload: Vec<u8>,
}

impl Frame {
    /// 构造并做基本合法性校验（版本、通道、优先级、长度上限）。
    pub fn new(channel: Channel, priority: u8, flags: u8, msg_type: u16, stream_id: u32, seq: u32, payload: Vec<u8>) -> RmResult<Self> {
        if priority > 4 {
            return Err(RmError::new(Code::InvalidFrame, "priority out of range 0..4"));
        }
        if payload.len() > MAX_FRAME_PAYLOAD {
            return Err(RmError::new(Code::InvalidFrame, "payload exceeds 1 MiB frame limit"));
        }
        Ok(Frame {
            header: FrameHeader {
                version: PROTOCOL_VERSION as u8,
                channel: channel as u8,
                priority,
                flags,
                msg_type,
                stream_id,
                seq,
                payload_len: payload.len() as u32,
                reserved: 0,
            },
            payload,
        })
    }

    /// 编码为线上字节：header(24) + payload + crc32c(4)。
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + self.payload.len() + TRAILER_LEN);
        let mut hdr = [0u8; HEADER_LEN];
        let mut h = self.header.clone();
        h.payload_len = self.payload.len() as u32;
        h.reserved = 0;
        h.encode(&mut hdr);
        out.extend_from_slice(&hdr);
        out.extend_from_slice(&self.payload);
        let crc = crc32c(&out);
        out.extend_from_slice(&crc.to_be_bytes());
        out
    }

    /// 解码并校验版本、通道、长度、CRC。多余尾随字节会被拒绝（调用方按流切帧）。
    pub fn decode(buf: &[u8]) -> RmResult<Frame> {
        if buf.len() < HEADER_LEN + TRAILER_LEN {
            return Err(RmError::new(Code::InvalidFrame, "buffer too short for frame"));
        }
        let header = FrameHeader::decode(&buf[..HEADER_LEN])?;
        if header.version != PROTOCOL_VERSION as u8 {
            return Err(RmError::new(
                Code::UnsupportedVersion,
                format!("unsupported frame version {}", header.version),
            ));
        }
        if Channel::from_u8(header.channel).is_none() {
            return Err(RmError::new(Code::InvalidFrame, "unknown channel"));
        }
        if header.priority > 4 {
            return Err(RmError::new(Code::InvalidFrame, "priority out of range"));
        }
        let plen = header.payload_len as usize;
        if plen > MAX_FRAME_PAYLOAD {
            return Err(RmError::new(Code::InvalidFrame, "payload length exceeds limit"));
        }
        let total = HEADER_LEN + plen + TRAILER_LEN;
        if buf.len() != total {
            return Err(RmError::new(
                Code::InvalidFrame,
                format!("frame length mismatch: expected {total}, got {}", buf.len()),
            ));
        }
        let body = &buf[..HEADER_LEN + plen];
        let expect = u32::from_be_bytes([
            buf[HEADER_LEN + plen],
            buf[HEADER_LEN + plen + 1],
            buf[HEADER_LEN + plen + 2],
            buf[HEADER_LEN + plen + 3],
        ]);
        if crc32c(body) != expect {
            return Err(RmError::new(Code::InvalidFrame, "payload CRC32C mismatch"));
        }
        Ok(Frame { header, payload: buf[HEADER_LEN..HEADER_LEN + plen].to_vec() })
    }

    /// 从字节流读取一帧，返回 (Frame, consumed)。
    pub fn decode_prefix(buf: &[u8]) -> RmResult<(Frame, usize)> {
        if buf.len() < HEADER_LEN {
            return Err(RmError::new(Code::InvalidFrame, "incomplete header"));
        }
        let header = FrameHeader::decode(&buf[..HEADER_LEN])?;
        let plen = header.payload_len as usize;
        if plen > MAX_FRAME_PAYLOAD {
            return Err(RmError::new(Code::InvalidFrame, "payload length exceeds limit"));
        }
        let total = HEADER_LEN + plen + TRAILER_LEN;
        if buf.len() < total {
            return Err(RmError::new(Code::InvalidFrame, "incomplete frame"));
        }
        Ok((Frame::decode(&buf[..total])?, total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Frame {
        Frame::new(Channel::Chat, 0, Flags::E2E | Flags::ACK_REQ, 0x0100, 42, 7, b"hello mesh".to_vec()).unwrap()
    }

    #[test]
    fn encode_decode_roundtrip() {
        let f = sample();
        let bytes = f.encode();
        assert_eq!(bytes.len(), 24 + 10 + 4);
        let back = Frame::decode(&bytes).unwrap();
        assert_eq!(back, f);
        let (back2, used) = Frame::decode_prefix(&bytes).unwrap();
        assert_eq!(used, bytes.len());
        assert_eq!(back2, f);
    }

    #[test]
    fn corrupt_payload_is_rejected_by_crc32c() {
        let mut bytes = sample().encode();
        bytes[28] ^= 0xFF;
        let e = Frame::decode(&bytes).unwrap_err();
        assert_eq!(e.code, Code::InvalidFrame);
        assert!(e.message.contains("CRC32C"));
    }

    #[test]
    fn tampered_priority_is_rejected_by_header_crc() {
        let mut bytes = sample().encode();
        bytes[2] = 4; // 企图把求救帧改成 RPC 优先级
        let e = Frame::decode(&bytes).unwrap_err();
        assert!(e.message.contains("header CRC16"));
    }

    #[test]
    fn version_and_priority_validation() {
        let mut f = sample();
        f.header.version = 9;
        let e = Frame::decode(&f.encode()).unwrap_err();
        assert_eq!(e.code, Code::UnsupportedVersion);
        assert!(Frame::new(Channel::Chat, 5, 0, 1, 0, 0, vec![]).is_err());
        assert!(Frame::new(Channel::Rpc, 4, 0, 1, 0, 0, vec![0u8; MAX_FRAME_PAYLOAD + 1]).is_err());
    }

    #[test]
    fn oversized_or_trailing_bytes_are_rejected() {
        let mut bytes = sample().encode();
        bytes.push(0);
        assert!(Frame::decode(&bytes).is_err());
        let short = &sample().encode()[..20];
        assert!(Frame::decode(short).is_err());
    }
}
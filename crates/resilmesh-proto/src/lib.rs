//! ResilMesh 线上协议：24 字节固定帧头 + CRC32C 校验 + 最小 Protobuf 线格式编解码。
//!
//! 与设计文档第 5 章对应：
//! - 帧头固定 24 字节，大端序；负载尾部 4 字节为 CRC32C（Castagnoli），覆盖帧头 + 负载；
//! - 帧头自带 CRC16/CCITT，用于在解析负载前快速丢弃损坏帧；
//! - 消息体采用 Protobuf 线格式（`proto/resilmesh/v1/*.proto` 给出等价 schema）。

pub mod crc;
pub mod frame;
pub mod messages;
pub mod wire;

pub use crc::{crc16_ccitt, crc32c};
pub use frame::{Channel, Flags, Frame, FrameHeader, HEADER_LEN};
pub use messages::*;
pub use wire::{PbError, PbReader, PbValue, PbWriter};
//! ResilMesh 基础库：错误码、HLC、G-Set、角色权限、离线守卫与全局常量。
//!
//! 设计对照：《应急兜底自组网平台（ResilMesh）完整项目方案》第 5 / 8 / 11 章。
//! 本 crate 不依赖任何平台 API 或网络库，可在所有目标平台复用。

pub mod constants;
pub mod error;
pub mod gset;
pub mod hlc;
pub mod offline;
pub mod permissions;

pub use error::{Code, RmError};
pub use gset::GSet;
pub use hlc::{Hlc, HlcClock};
pub use offline::{Egress, HostClass, OfflineGuard};
pub use permissions::{Action, Role};

/// 节点标识（可读字符串，例如 "master" / "phone-a"）。
pub type NodeId = String;
/// 房间标识。
pub type RoomId = String;
/// 消息标识（128-bit 的十六进制字符串，或可读 ID）。
pub type MsgId = String;
/// 毫秒时间戳（Unix epoch，测试与仿真中使用逻辑时钟毫秒数）。
pub type MsMillis = u64;
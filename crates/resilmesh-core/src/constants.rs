//! 全系统常量（与设计文档保持一致）。

/// 默认 QUIC 端口。
pub const DEFAULT_QUIC_PORT: u16 = 4433;
/// 主控管理 / OpenAI 兼容网关默认端口（仅局域网 / 回环监听由上层决定）。
pub const DEFAULT_GATEWAY_PORT: u16 = 8443;
/// 本地 UDP 广播端口。
pub const DISCOVERY_PORT: u16 = 47820;
/// mDNS 服务类型。
pub const MDNS_SERVICE: &str = "_resilmesh._udp.local";
/// Mesh ALPN。
pub const ALPN_MESH: &[u8] = b"resilmesh-mesh/1";
/// API ALPN。
pub const ALPN_API: &[u8] = b"resilmesh-api/1";
/// 配置快照文件扩展名。
pub const SNAPSHOT_EXT: &str = ".resilmesh-snapshot";
/// 配置快照 magic。
pub const SNAPSHOT_MAGIC: &[u8; 8] = b"RMSNAP01";
/// 导出包扩展名。
pub const EXPORT_EXT: &str = ".resilmesh-export";
/// API Key 前缀。
pub const API_KEY_PREFIX: &str = "rm_live_";
/// 协议版本。
pub const PROTOCOL_VERSION: u16 = 1;
/// 24 字节固定帧头长度。
pub const FRAME_HEADER_LEN: usize = 24;
/// 默认最大帧负载（1 MiB，超长消息分片）。
pub const MAX_FRAME_PAYLOAD: usize = 1024 * 1024;
/// 默认上下文长度。
pub const DEFAULT_CONTEXT_LEN: u32 = 4096;
/// SOS 消息本地保留天数。
pub const SOS_RETENTION_DAYS: u32 = 7;
/// 普通消息本地保留小时数。
pub const NORMAL_RETENTION_HOURS: u32 = 72;

/// 五级业务优先级（数值越小优先级越高，对应帧头 priority 0..4）。
pub const PRIORITY_SOS: u8 = 0;
pub const PRIORITY_COMMAND: u8 = 1;
pub const PRIORITY_CHAT: u8 = 2;
pub const PRIORITY_API: u8 = 3;
pub const PRIORITY_RPC: u8 = 4;

/// 链路带宽低于该值时 QoS 退化为纯严格优先级（bytes/s）。
pub const LOW_LINK_THRESHOLD_BPS: f64 = 256_000.0 / 8.0;
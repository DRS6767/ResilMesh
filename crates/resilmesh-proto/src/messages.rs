//! 协议消息类型编号与消息体（Protobuf 手写编解码，字段号与 `proto/` 中 `.proto` 对应）。

use crate::wire::*;

/// 消息类型常量（与设计文档 5.3 节风格一致）。
pub mod msg_type {
    pub const HELLO: u16 = 0x0001;
    pub const HELLO_ACK: u16 = 0x0002;
    pub const JOIN_REQUEST: u16 = 0x0010;
    pub const JOIN_CHALLENGE: u16 = 0x0011;
    pub const JOIN_PROOF: u16 = 0x0012;
    pub const JOIN_ACCEPT: u16 = 0x0013;
    pub const JOIN_REJECT: u16 = 0x0014;
    pub const NODE_STATUS: u16 = 0x0020;
    pub const HEARTBEAT: u16 = 0x0021;
    pub const PAUSE_RPC: u16 = 0x0022;
    pub const RESUME_RPC: u16 = 0x0023;
    pub const CHAT_ENVELOPE: u16 = 0x0100;
    pub const CHAT_ACK: u16 = 0x0101;
    pub const SYNC_SUMMARY: u16 = 0x0110;
    pub const SYNC_REQUEST: u16 = 0x0111;
    pub const SYNC_RESPONSE: u16 = 0x0112;
    pub const PLAN_PROPOSE: u16 = 0x0200;
    pub const STAGE_PLAN: u16 = 0x0201;
    pub const SHARD_LOAD: u16 = 0x0202;
    pub const INFER_REQUEST: u16 = 0x0210;
    pub const INFER_TOKEN: u16 = 0x0211;
    pub const INFER_DONE: u16 = 0x0212;
    pub const INFER_ERROR: u16 = 0x0213;
    pub const RPC_FRAME: u16 = 0x0220;
    pub const RPC_CREDIT: u16 = 0x0221;

    pub fn name(t: u16) -> &'static str {
        match t {
            HELLO => "HELLO",
            HELLO_ACK => "HELLO_ACK",
            JOIN_REQUEST => "JOIN_REQUEST",
            JOIN_CHALLENGE => "JOIN_CHALLENGE",
            JOIN_PROOF => "JOIN_PROOF",
            JOIN_ACCEPT => "JOIN_ACCEPT",
            JOIN_REJECT => "JOIN_REJECT",
            NODE_STATUS => "NODE_STATUS",
            HEARTBEAT => "HEARTBEAT",
            PAUSE_RPC => "PAUSE_RPC",
            RESUME_RPC => "RESUME_RPC",
            CHAT_ENVELOPE => "CHAT_ENVELOPE",
            CHAT_ACK => "CHAT_ACK",
            SYNC_SUMMARY => "SYNC_SUMMARY",
            SYNC_REQUEST => "SYNC_REQUEST",
            SYNC_RESPONSE => "SYNC_RESPONSE",
            PLAN_PROPOSE => "PLAN_PROPOSE",
            STAGE_PLAN => "STAGE_PLAN",
            SHARD_LOAD => "SHARD_LOAD",
            INFER_REQUEST => "INFER_REQUEST",
            INFER_TOKEN => "INFER_TOKEN",
            INFER_DONE => "INFER_DONE",
            INFER_ERROR => "INFER_ERROR",
            RPC_FRAME => "RPC_FRAME",
            RPC_CREDIT => "RPC_CREDIT",
            _ => "UNKNOWN",
        }
    }
}

/// 握手：HELLO。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hello {
    pub protocol_version: u32,
    pub node_id: String,
    pub cert_fingerprint: Vec<u8>,
    pub nonce: Vec<u8>,
    pub capabilities: u32,
}

impl Hello {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = PbWriter::new();
        w.uint32(1, self.protocol_version);
        w.string(2, &self.node_id);
        w.bytes(3, &self.cert_fingerprint);
        w.bytes(4, &self.nonce);
        w.uint32(5, self.capabilities);
        w.into_bytes()
    }

    pub fn decode(buf: &[u8]) -> Result<Hello, PbError> {
        let mut m = Hello::default();
        let mut r = PbReader::new(buf);
        while let Some((f, v)) = r.next_field()? {
            match f {
                1 => m.protocol_version = as_u32(&v).unwrap_or(0),
                2 => m.node_id = as_string(&v)?.unwrap_or_default(),
                3 => m.cert_fingerprint = as_bytes(&v).unwrap_or_default().to_vec(),
                4 => m.nonce = as_bytes(&v).unwrap_or_default().to_vec(),
                5 => m.capabilities = as_u32(&v).unwrap_or(0),
                _ => {} // 未知字段：向前兼容，跳过
            }
        }
        Ok(m)
    }
}

/// 节点状态上报：NODE_STATUS（每 2 s）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeStatusMsg {
    pub node_id: String,
    /// "MASTER" | "MEMBER" | "WORKER_COMPUTE" | "OFFLINE"
    pub state: String,
    pub battery_pct: u32,
    pub charging: bool,
    pub free_mem_mb: u32,
    pub temp_c: u32,
    pub rtt_ms: u32,
    pub thermal_throttled: bool,
    pub compute_opt_in: bool,
    pub seq: u32,
}

impl NodeStatusMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = PbWriter::new();
        w.string(1, &self.node_id);
        w.string(2, &self.state);
        w.uint32(3, self.battery_pct);
        w.bool_field(4, self.charging);
        w.uint32(5, self.free_mem_mb);
        w.uint32(6, self.temp_c);
        w.uint32(7, self.rtt_ms);
        w.bool_field(8, self.thermal_throttled);
        w.bool_field(9, self.compute_opt_in);
        w.uint32(10, self.seq);
        w.into_bytes()
    }

    pub fn decode(buf: &[u8]) -> Result<NodeStatusMsg, PbError> {
        let mut m = NodeStatusMsg::default();
        let mut r = PbReader::new(buf);
        while let Some((f, v)) = r.next_field()? {
            match f {
                1 => m.node_id = as_string(&v)?.unwrap_or_default(),
                2 => m.state = as_string(&v)?.unwrap_or_default(),
                3 => m.battery_pct = as_u32(&v).unwrap_or(0),
                4 => m.charging = as_bool(&v).unwrap_or(false),
                5 => m.free_mem_mb = as_u32(&v).unwrap_or(0),
                6 => m.temp_c = as_u32(&v).unwrap_or(0),
                7 => m.rtt_ms = as_u32(&v).unwrap_or(0),
                8 => m.thermal_throttled = as_bool(&v).unwrap_or(false),
                9 => m.compute_opt_in = as_bool(&v).unwrap_or(false),
                10 => m.seq = as_u32(&v).unwrap_or(0),
                _ => {}
            }
        }
        Ok(m)
    }
}

/// 聊天明文负载：ChatPayload（被 AEAD 加密后放入 ChatEnvelope.ciphertext）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatPayload {
    pub text: String,
    pub created_at_ms: u64,
    pub reply_to: String,
    pub has_location: bool,
    /// 纬度 × 1e6（-90e6..90e6）
    pub lat_e6: i32,
    /// 经度 × 1e6（-180e6..180e6）
    pub lon_e6: i32,
    pub tags: Vec<String>,
}

impl ChatPayload {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = PbWriter::new();
        w.string(1, &self.text);
        w.uint64(2, self.created_at_ms);
        w.string(3, &self.reply_to);
        w.bool_field(4, self.has_location);
        if self.has_location {
            w.int32(5, self.lat_e6);
            w.int32(6, self.lon_e6);
        }
        for tag in &self.tags {
            w.string(7, tag);
        }
        w.into_bytes()
    }

    pub fn decode(buf: &[u8]) -> Result<ChatPayload, PbError> {
        let mut m = ChatPayload::default();
        let mut r = PbReader::new(buf);
        while let Some((f, v)) = r.next_field()? {
            match f {
                1 => m.text = as_string(&v)?.unwrap_or_default(),
                2 => m.created_at_ms = as_u64(&v).unwrap_or(0),
                3 => m.reply_to = as_string(&v)?.unwrap_or_default(),
                4 => m.has_location = as_bool(&v).unwrap_or(false),
                5 => m.lat_e6 = as_i32(&v).unwrap_or(0),
                6 => m.lon_e6 = as_i32(&v).unwrap_or(0),
                7 => m.tags.push(as_string(&v)?.unwrap_or_default()),
                _ => {}
            }
        }
        Ok(m)
    }
}

/// 聊天信封：ChatEnvelope（线上传输的密文 + 明文路由元数据）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatEnvelope {
    pub room_id: String,
    pub msg_id: String,
    pub sender_id: String,
    pub epoch: u32,
    /// 语义类型：0 text / 1 sos / 2 official_notice / 3 location / 4 status_card / 5 resource_request / 6 resource_offer / 7 reply
    pub kind: u32,
    /// 0..4 五级优先级
    pub priority: u32,
    /// 0 info / 1 warning / 2 high / 3 critical
    pub severity: u32,
    pub hlc_wall_ms: u64,
    pub hlc_counter: u32,
    pub hlc_node: String,
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
    pub signature: Vec<u8>,
}

impl ChatEnvelope {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = PbWriter::new();
        w.string(1, &self.room_id);
        w.string(2, &self.msg_id);
        w.string(3, &self.sender_id);
        w.uint32(4, self.epoch);
        w.uint32(5, self.kind);
        w.uint32(6, self.priority);
        w.uint32(7, self.severity);
        w.uint64(8, self.hlc_wall_ms);
        w.uint32(9, self.hlc_counter);
        w.string(10, &self.hlc_node);
        w.bytes(11, &self.nonce);
        w.bytes(12, &self.ciphertext);
        w.bytes(13, &self.signature);
        w.into_bytes()
    }

    pub fn decode(buf: &[u8]) -> Result<ChatEnvelope, PbError> {
        let mut m = ChatEnvelope::default();
        let mut r = PbReader::new(buf);
        while let Some((f, v)) = r.next_field()? {
            match f {
                1 => m.room_id = as_string(&v)?.unwrap_or_default(),
                2 => m.msg_id = as_string(&v)?.unwrap_or_default(),
                3 => m.sender_id = as_string(&v)?.unwrap_or_default(),
                4 => m.epoch = as_u32(&v).unwrap_or(0),
                5 => m.kind = as_u32(&v).unwrap_or(0),
                6 => m.priority = as_u32(&v).unwrap_or(2),
                7 => m.severity = as_u32(&v).unwrap_or(0),
                8 => m.hlc_wall_ms = as_u64(&v).unwrap_or(0),
                9 => m.hlc_counter = as_u32(&v).unwrap_or(0),
                10 => m.hlc_node = as_string(&v)?.unwrap_or_default(),
                11 => m.nonce = as_bytes(&v).unwrap_or_default().to_vec(),
                12 => m.ciphertext = as_bytes(&v).unwrap_or_default().to_vec(),
                13 => m.signature = as_bytes(&v).unwrap_or_default().to_vec(),
                _ => {}
            }
        }
        Ok(m)
    }
}

/// 同步摘要：SYNC_SUMMARY（反熵同步第一步）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncSummary {
    pub room_id: String,
    pub count: u32,
    /// 排序后的 msg_id 集合的 SHA-256（由上层计算，长度 32）。
    pub root_hash: Vec<u8>,
    pub hlc_max_wall_ms: u64,
    /// 摘要桶（每桶一个 hash），用于只拉取有差异的桶。
    pub bucket_hashes: Vec<Vec<u8>>,
}

impl SyncSummary {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = PbWriter::new();
        w.string(1, &self.room_id);
        w.uint32(2, self.count);
        w.bytes(3, &self.root_hash);
        w.uint64(4, self.hlc_max_wall_ms);
        for b in &self.bucket_hashes {
            w.bytes(5, b);
        }
        w.into_bytes()
    }

    pub fn decode(buf: &[u8]) -> Result<SyncSummary, PbError> {
        let mut m = SyncSummary::default();
        let mut r = PbReader::new(buf);
        while let Some((f, v)) = r.next_field()? {
            match f {
                1 => m.room_id = as_string(&v)?.unwrap_or_default(),
                2 => m.count = as_u32(&v).unwrap_or(0),
                3 => m.root_hash = as_bytes(&v).unwrap_or_default().to_vec(),
                4 => m.hlc_max_wall_ms = as_u64(&v).unwrap_or(0),
                5 => m.bucket_hashes.push(as_bytes(&v).unwrap_or_default().to_vec()),
                _ => {}
            }
        }
        Ok(m)
    }
}

/// 推理请求：INFER_REQUEST。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InferRequestMsg {
    pub request_id: String,
    pub session_id: String,
    pub model_id: String,
    pub prompt_tokens: u32,
    pub max_tokens: u32,
    pub priority: u32,
}

impl InferRequestMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = PbWriter::new();
        w.string(1, &self.request_id);
        w.string(2, &self.session_id);
        w.string(3, &self.model_id);
        w.uint32(4, self.prompt_tokens);
        w.uint32(5, self.max_tokens);
        w.uint32(6, self.priority);
        w.into_bytes()
    }

    pub fn decode(buf: &[u8]) -> Result<InferRequestMsg, PbError> {
        let mut m = InferRequestMsg::default();
        let mut r = PbReader::new(buf);
        while let Some((f, v)) = r.next_field()? {
            match f {
                1 => m.request_id = as_string(&v)?.unwrap_or_default(),
                2 => m.session_id = as_string(&v)?.unwrap_or_default(),
                3 => m.model_id = as_string(&v)?.unwrap_or_default(),
                4 => m.prompt_tokens = as_u32(&v).unwrap_or(0),
                5 => m.max_tokens = as_u32(&v).unwrap_or(0),
                6 => m.priority = as_u32(&v).unwrap_or(3),
                _ => {}
            }
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_roundtrip_and_unknown_field_skipped() {
        let h = Hello {
            protocol_version: 1,
            node_id: "phone-a".into(),
            cert_fingerprint: vec![1, 2, 3, 4],
            nonce: vec![9; 16],
            capabilities: 0b1011,
        };
        let bytes = h.encode();
        assert_eq!(Hello::decode(&bytes).unwrap(), h);

        // 追加一个未知字段（field 99, wire 0, value 7），解码应忽略
        let mut with_unknown = bytes.clone();
        let mut w = PbWriter::new();
        w.uint64(99, 7);
        with_unknown.extend(w.into_bytes());
        assert_eq!(Hello::decode(&with_unknown).unwrap(), h);
    }

    #[test]
    fn node_status_roundtrip() {
        let s = NodeStatusMsg {
            node_id: "phone-b".into(),
            state: "WORKER_COMPUTE".into(),
            battery_pct: 64,
            charging: false,
            free_mem_mb: 2100,
            temp_c: 39,
            rtt_ms: 23,
            thermal_throttled: false,
            compute_opt_in: true,
            seq: 12345,
        };
        assert_eq!(NodeStatusMsg::decode(&s.encode()).unwrap(), s);
    }

    #[test]
    fn chat_payload_with_negative_coordinates_roundtrip() {
        let p = ChatPayload {
            text: "A栋 3 单元有 2 人被困，缺水".into(),
            created_at_ms: 1_790_000_000_000,
            reply_to: "msg-0001".into(),
            has_location: true,
            lat_e6: 23_129_400,   // 广州
            lon_e6: 113_264_000,
            tags: vec!["被困".into(), "缺水".into()],
        };
        assert_eq!(ChatPayload::decode(&p.encode()).unwrap(), p);

        let south = ChatPayload { has_location: true, lat_e6: -33_868_200, lon_e6: -151_209_300, ..Default::default() };
        assert_eq!(ChatPayload::decode(&south.encode()).unwrap(), south);
    }

    #[test]
    fn chat_envelope_roundtrip() {
        let e = ChatEnvelope {
            room_id: "room-hq".into(),
            msg_id: "m-1".into(),
            sender_id: "phone-a".into(),
            epoch: 3,
            kind: 1,
            priority: 0,
            severity: 3,
            hlc_wall_ms: 1_790_000_000_000,
            hlc_counter: 4,
            hlc_node: "phone-a".into(),
            nonce: vec![7; 24],
            ciphertext: vec![0xAB; 64],
            signature: vec![0xCD; 64],
        };
        assert_eq!(ChatEnvelope::decode(&e.encode()).unwrap(), e);
    }

    #[test]
    fn sync_summary_and_infer_request_roundtrip() {
        let s = SyncSummary {
            room_id: "room-hq".into(),
            count: 57,
            root_hash: vec![0u8; 32],
            hlc_max_wall_ms: 123456,
            bucket_hashes: vec![vec![1; 32], vec![2; 32]],
        };
        assert_eq!(SyncSummary::decode(&s.encode()).unwrap(), s);

        let r = InferRequestMsg {
            request_id: "req-1".into(),
            session_id: "sess-1".into(),
            model_id: "qwen3-4b-q4km".into(),
            prompt_tokens: 320,
            max_tokens: 256,
            priority: 3,
        };
        assert_eq!(InferRequestMsg::decode(&r.encode()).unwrap(), r);
    }
}
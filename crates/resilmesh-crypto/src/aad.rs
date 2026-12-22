//! AAD（Additional Authenticated Data）规范编码：把必须防篡改的路由 / 权限字段绑定进密文认证。

use crate::room::SealParams;

const DOMAIN_WRAP: &[u8] = b"resilmesh/wrap-room-key/v1";
const DOMAIN_CHAT: &[u8] = b"resilmesh/chat-envelope/v1";

fn push_lp(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// 房间密钥封装 AAD：绑定 room_id 与 epoch（防止密钥被换房间 / 降级重放）。
pub fn wrap_aad(room_id: &str, epoch: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(DOMAIN_WRAP);
    push_lp(&mut out, room_id.as_bytes());
    push_u32(&mut out, epoch);
    out
}

/// 聊天消息 AAD：绑定 room_id、msg_id、sender、epoch、kind、priority、severity、HLC。
/// 任何对优先级或类型（例如把普通消息改成官方通知 / 求救）的篡改都会导致解密失败。
pub fn chat_aad(p: &SealParams) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(DOMAIN_CHAT);
    push_lp(&mut out, p.room_id.as_bytes());
    push_lp(&mut out, p.msg_id.as_bytes());
    push_lp(&mut out, p.sender_id.as_bytes());
    push_u32(&mut out, p.epoch);
    push_u32(&mut out, p.kind);
    push_u32(&mut out, p.priority);
    push_u32(&mut out, p.severity);
    push_lp(&mut out, p.hlc_node.as_bytes());
    out.extend_from_slice(&p.hlc_wall_ms.to_be_bytes());
    push_u32(&mut out, p.hlc_counter);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aad_fields_are_unambiguous() {
        // "ab"+"c" 与 "a"+"bc" 必须产生不同 AAD（长度前缀保证）
        let mut a = Vec::new();
        push_lp(&mut a, b"ab");
        push_lp(&mut a, b"c");
        let mut b = Vec::new();
        push_lp(&mut b, b"a");
        push_lp(&mut b, b"bc");
        assert_ne!(a, b);
    }

    #[test]
    fn wrap_aad_binds_room_and_epoch() {
        assert_ne!(wrap_aad("room-a", 1), wrap_aad("room-a", 2));
        assert_ne!(wrap_aad("room-a", 1), wrap_aad("room-b", 1));
    }
}
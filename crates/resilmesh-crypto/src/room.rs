//! 房间密钥与聊天端到端加密（XChaCha20-Poly1305 + AAD + Ed25519 签名）。

use crate::aad::chat_aad;
use crate::{random_bytes, verify_with};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use ed25519_dalek::VerifyingKey;
use resilmesh_core::error::{Code, RmError, RmResult};
use serde::{Deserialize, Serialize};

/// 256-bit 房间密钥（按 epoch 轮换；新成员只能获得当前 epoch 的密钥）。
#[derive(Clone, PartialEq, Eq)]
pub struct RoomKey(pub [u8; 32]);

impl RoomKey {
    pub fn generate() -> Self {
        let b = random_bytes(32);
        let mut k = [0u8; 32];
        k.copy_from_slice(&b);
        RoomKey(k)
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        RoomKey(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// 从房间主密钥 + epoch 派生该 epoch 的实际加密密钥。
    pub fn for_epoch(&self, room_id: &str, epoch: u32) -> RoomKey {
        let info = format!("resilmesh/room-epoch/v1|{room_id}|{epoch}");
        let k = crate::hkdf::hkdf_sha256(Some(&self.0), b"", info.as_bytes(), 32);
        let mut out = [0u8; 32];
        out.copy_from_slice(&k);
        RoomKey(out)
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }
}

impl std::fmt::Debug for RoomKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RoomKey(<32 bytes redacted>)")
    }
}

/// 需要绑定进 AAD 的元数据（解密方必须使用收到的相同字段）。
#[derive(Debug, Clone)]
pub struct SealParams {
    pub room_id: String,
    pub msg_id: String,
    pub sender_id: String,
    pub epoch: u32,
    pub kind: u32,
    pub priority: u32,
    pub severity: u32,
    pub hlc_wall_ms: u64,
    pub hlc_counter: u32,
    pub hlc_node: String,
}

/// 封装后的密文（nonce 24 字节 + 密文含 16 字节 tag）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SealedMessage {
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
    pub ephemeral_public: Vec<u8>,
}

/// 用房间密钥加密聊天负载，并用发送方 Ed25519 私钥对密文信封签名（Encrypt-then-Sign）。
/// 返回 (nonce, ciphertext, signature)。
pub fn seal_chat(
    epoch_key: &RoomKey,
    params: &SealParams,
    plaintext: &[u8],
    sender_signing_key: &ed25519_dalek::SigningKey,
) -> RmResult<SealedMessage> {
    let aad = chat_aad(params);
    let cipher = XChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(&epoch_key.0));
    let nonce_bytes = random_bytes(24);
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, Payload { msg: plaintext, aad: &aad })
        .map_err(|_| RmError::new(Code::Internal, "encryption failed"))?;
    use ed25519_dalek::Signer;
    let to_sign = sign_input(&params.room_id, &params.msg_id, &params.sender_id, &nonce_bytes, &ciphertext);
    let sig = sender_signing_key.sign(&to_sign).to_bytes().to_vec();
    Ok(SealedMessage { nonce: nonce_bytes, ciphertext, ephemeral_public: sig })
}

/// 解密并返回明文（调用方应先用 `verify_chat_signature` 验证发送方签名与成员身份）。
/// 任何 AAD 字段不匹配（优先级篡改、房间/epoch 不一致）都会返回 `NotAuthorized`。
pub fn open_chat(epoch_key: &RoomKey, params: &SealParams, nonce: &[u8], ciphertext: &[u8]) -> RmResult<Vec<u8>> {
    if nonce.len() != 24 {
        return Err(RmError::new(Code::InvalidFrame, "bad chat nonce length"));
    }
    let aad = chat_aad(params);
    let cipher = XChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(&epoch_key.0));
    cipher
        .decrypt(XNonce::from_slice(nonce), Payload { msg: ciphertext, aad: &aad })
        .map_err(|_| RmError::new(Code::NotAuthorized, "chat message failed AEAD verification (tampered or wrong key/epoch)"))
}

fn sign_input(room_id: &str, msg_id: &str, sender_id: &str, nonce: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(b"resilmesh/chat-sig/v1");
    for part in [room_id.as_bytes(), msg_id.as_bytes(), sender_id.as_bytes(), nonce, ciphertext] {
        v.extend_from_slice(&(part.len() as u32).to_be_bytes());
        v.extend_from_slice(part);
    }
    v
}

/// 验证聊天信封签名（Ed25519，公钥 = 发送方证书公钥）。
pub fn verify_chat_signature(
    vk: &VerifyingKey,
    params: &SealParams,
    nonce: &[u8],
    ciphertext: &[u8],
    signature: &[u8],
) -> bool {
    let input = sign_input(&params.room_id, &params.msg_id, &params.sender_id, nonce, ciphertext);
    verify_with(vk, &input, signature)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceIdentity, ClusterRootKey};
    use resilmesh_core::constants::{PRIORITY_CHAT, PRIORITY_SOS};

    fn params() -> SealParams {
        SealParams {
            room_id: "room-hq".into(),
            msg_id: "m-001".into(),
            sender_id: "phone-a".into(),
            epoch: 1,
            kind: 1,
            priority: PRIORITY_SOS as u32,
            severity: 3,
            hlc_wall_ms: 1000,
            hlc_counter: 2,
            hlc_node: "phone-a".into(),
        }
    }

    #[test]
    fn seal_open_roundtrip_and_signature_verifies() {
        let key = RoomKey::generate().for_epoch("room-hq", 1);
        let alice = DeviceIdentity::generate();
        let p = params();
        let sealed = seal_chat(&key, &p, b"3 \xe6\xa0\x8b\xe8\xa2\xab\xe5\x9b\xb0", alice.signing_key()).unwrap();
        let pt = open_chat(&key, &p, &sealed.nonce, &sealed.ciphertext).unwrap();
        assert_eq!(pt, b"3 \xe6\xa0\x8b\xe8\xa2\xab\xe5\x9b\xb0");
        assert!(verify_chat_signature(&alice.verifying_key(), &p, &sealed.nonce, &sealed.ciphertext, &sealed.ephemeral_public));
    }

    #[test]
    fn tampering_priority_from_chat_to_sos_fails_decryption() {
        let key = RoomKey::generate().for_epoch("room-hq", 1);
        let alice = DeviceIdentity::generate();
        let mut p = params();
        p.priority = PRIORITY_CHAT as u32;
        let sealed = seal_chat(&key, &p, b"hello", alice.signing_key()).unwrap();
        let mut forged = p.clone();
        forged.priority = PRIORITY_SOS as u32; // 攻击者把普通消息改成求救 / 或反过来
        let err = open_chat(&key, &forged, &sealed.nonce, &sealed.ciphertext).unwrap_err();
        assert_eq!(err.code, Code::NotAuthorized);
    }

    #[test]
    fn wrong_room_epoch_or_key_fails() {
        let master = RoomKey::generate();
        let k1 = master.for_epoch("room-hq", 1);
        let k2 = master.for_epoch("room-hq", 2);
        let other = RoomKey::generate().for_epoch("room-hq", 1);
        let alice = DeviceIdentity::generate();
        let p = params();
        let sealed = seal_chat(&k1, &p, b"secret", alice.signing_key()).unwrap();
        assert!(open_chat(&k2, &p, &sealed.nonce, &sealed.ciphertext).is_err());
        assert!(open_chat(&other, &p, &sealed.nonce, &sealed.ciphertext).is_err());
        let mut wrong_room = p.clone();
        wrong_room.room_id = "room-b".into();
        assert!(open_chat(&k1, &wrong_room, &sealed.nonce, &sealed.ciphertext).is_err());
    }

    #[test]
    fn attacker_without_key_cannot_forge_official_notice() {
        let key = RoomKey::generate().for_epoch("room-hq", 1);
        let attacker = DeviceIdentity::generate();
        let mut p = params();
        p.kind = 2; // official notice
        p.priority = 1;
        let sealed = seal_chat(&RoomKey::generate(), &p, "官方：立即撤离".as_bytes(), attacker.signing_key()).unwrap();
        assert!(open_chat(&key, &p, &sealed.nonce, &sealed.ciphertext).is_err());
    }

    #[test]
    fn root_key_wrap_unwrap_room_key() {
        let crk = ClusterRootKey::generate();
        let rk = RoomKey::generate();
        let wrapped = crk.wrap_room_key(&rk, "room-hq", 3);
        let back = crk.unwrap_room_key(&wrapped, "room-hq", 3).unwrap();
        assert_eq!(back, rk);
        assert!(crk.unwrap_room_key(&wrapped, "room-hq", 4).is_err());
        assert!(crk.unwrap_room_key(&wrapped, "room-other", 3).is_err());
        let other_crk = ClusterRootKey::generate();
        assert!(other_crk.unwrap_room_key(&wrapped, "room-hq", 3).is_err());
    }

    #[test]
    fn epoch_keys_are_distinct_and_deterministic() {
        let master = RoomKey::generate();
        let a1 = master.for_epoch("r", 1);
        let a2 = master.for_epoch("r", 2);
        assert_eq!(a1, master.for_epoch("r", 1));
        assert_ne!(a1, a2);
    }
}
//! ResilMesh 密码学原语：集群根密钥、设备证书、房间密钥与聊天 E2E 加密、API Key、
//! 短码配对原型（SCKE v1）与 (t, n) Shamir 恢复分片。
//!
//! 对应设计文档第 11 章。**双密钥体系物理分离**：本 crate 中 `ClusterRootKey` / `DeviceIdentity`
//! / `RoomKey` 与 `ApiKeyRecord` 互不引用、互不派生，是"Mesh 密钥 vs API Key"分离断言的基础。
//!
//! 诚实标注：`pake` 模块不是 SPAKE2+（RFC 9382），而是用于 v1 原型的短码配对（X25519 + 短码
//! 绑定的 HMAC 确认）；在阶段 0/安全评审后应替换为经过审计的 SPAKE2+ 实现。

pub mod aad;
pub mod api_key;
pub mod cert;
pub mod hkdf;
pub mod pake;
pub mod room;
pub mod shamir;

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand_core::{OsRng, RngCore};
use resilmesh_core::error::{Code, RmError, RmResult};
use x25519_dalek::{PublicKey, StaticSecret};

pub use api_key::{ApiKeyMaterial, ApiKeyRecord, Scope};
pub use cert::{DeviceCert, RevocationList, SignedCert};
pub use room::{RoomKey, SealedMessage, SealParams};

/// 填充密码学安全随机字节。
pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    OsRng.fill_bytes(&mut buf);
    buf
}

/// 集群根密钥（CRK）：Ed25519 用于签发设备证书 / CRL，X25519 用于封装房间密钥（WrappedRoomKey）。
/// 仅在主控初始化时生成，建议离线备份（Shamir 分片）。
pub struct ClusterRootKey {
    signing: SigningKey,
    wrapping: StaticSecret,
    /// 短指纹（十六进制，前 8 字节），用于 UI 展示与人工核对。
    pub key_id: String,
}

impl ClusterRootKey {
    pub fn generate() -> Self {
        let signing = SigningKey::generate(&mut OsRng);
        let wrapping = StaticSecret::random_from_rng(OsRng);
        let vk = signing.verifying_key().to_bytes();
        ClusterRootKey { signing, wrapping, key_id: hex::encode(&vk[..8]) }
    }

    /// 用于测试 / 恢复：从 32 字节 Ed25519 种子派生（X25519 密钥由种子经域分离哈希派生）。
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        let signing = SigningKey::from_bytes(seed);
        let wrap_seed = hkdf::hkdf_sha256(Some(b"resilmesh-crk-wrap-v1"), seed, b"x25519", 32);
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&wrap_seed);
        let wrapping = StaticSecret::from(arr);
        let vk = signing.verifying_key().to_bytes();
        ClusterRootKey { signing, wrapping, key_id: hex::encode(&vk[..8]) }
    }

    pub fn signing_key(&self) -> &SigningKey {
        &self.signing
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing.verifying_key()
    }

    pub fn wrapping_public(&self) -> PublicKey {
        PublicKey::from(&self.wrapping)
    }

    pub fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.signing.sign(msg).to_bytes().to_vec()
    }

    pub fn verify(&self, msg: &[u8], sig: &[u8]) -> bool {
        verify_with(&self.verifying_key(), msg, sig)
    }

    /// 封装房间密钥：X25519 ECDH（每次随机临时密钥）+ HKDF 派生 + XChaCha20-Poly1305。
    pub fn wrap_room_key(&self, room_key: &RoomKey, room_id: &str, epoch: u32) -> SealedMessage {
        let eph = StaticSecret::random_from_rng(OsRng);
        let eph_pub = PublicKey::from(&eph);
        let peer_pub = PublicKey::from(&self.wrapping);
        let shared = eph.diffie_hellman(&peer_pub);
        let aad = aad::wrap_aad(room_id, epoch);
        let key = hkdf::hkdf_sha256(Some(shared.as_bytes()), &eph_pub.to_bytes(), &aad, 32);
        let cipher = XChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(&key));
        let nonce_bytes = random_bytes(24);
        let nonce = XNonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(nonce, Payload { msg: room_key.as_bytes(), aad: &aad })
            .expect("XChaCha20-Poly1305 encryption cannot fail for in-memory buffers");
        SealedMessage { nonce: nonce_bytes, ciphertext, ephemeral_public: eph_pub.to_bytes().to_vec() }
    }

    /// 解封被 `wrap_room_key` 封装的房间密钥（主控 / 恢复流程使用）。
    pub fn unwrap_room_key(&self, wrapped: &SealedMessage, room_id: &str, epoch: u32) -> RmResult<RoomKey> {
        if wrapped.ephemeral_public.len() != 32 {
            return Err(RmError::new(Code::CertInvalid, "bad wrapped room key ephemeral public key"));
        }
        let mut pk = [0u8; 32];
        pk.copy_from_slice(&wrapped.ephemeral_public);
        let peer_pub = PublicKey::from(pk);
        let shared = self.wrapping.diffie_hellman(&peer_pub);
        let aad = aad::wrap_aad(room_id, epoch);
        let key = hkdf::hkdf_sha256(Some(shared.as_bytes()), &peer_pub.to_bytes(), &aad, 32);
        let cipher = XChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(&key));
        let nonce = XNonce::from_slice(&wrapped.nonce);
        let pt = cipher
            .decrypt(nonce, Payload { msg: &wrapped.ciphertext, aad: &aad })
            .map_err(|_| RmError::new(Code::NotAuthorized, "cannot unwrap room key (wrong root key / room / epoch)"))?;
        if pt.len() != 32 {
            return Err(RmError::new(Code::CertInvalid, "unwrapped room key has invalid length"));
        }
        let mut out = [0u8; 32];
        out.copy_from_slice(&pt);
        Ok(RoomKey(out))
    }
}

/// 设备身份（每个节点独立生成，私钥不出本机）。
pub struct DeviceIdentity {
    signing: SigningKey,
}

impl DeviceIdentity {
    pub fn generate() -> Self {
        DeviceIdentity { signing: SigningKey::generate(&mut OsRng) }
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing.verifying_key()
    }

    pub fn public_bytes(&self) -> [u8; 32] {
        self.signing.verifying_key().to_bytes()
    }

    /// 证书指纹 = SHA-256(公钥) 的前 16 字节（十六进制 32 字符）。
    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let d = Sha256::digest(self.public_bytes());
        hex::encode(&d[..16])
    }

    pub fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.signing.sign(msg).to_bytes().to_vec()
    }

    /// 仅用于本 crate 内部与测试构造签名（生产代码不应导出私钥）。
    pub fn signing_key(&self) -> &SigningKey {
        &self.signing
    }
}

pub(crate) fn verify_with(vk: &VerifyingKey, msg: &[u8], sig: &[u8]) -> bool {
    match Signature::from_slice(sig) {
        Ok(s) => vk.verify_strict(msg, &s).is_ok(),
        Err(_) => false,
    }}

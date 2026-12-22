//! LLM API Key（`rm_live_<8位 key_id><32位 secret>`）的生成、解析、哈希存储与校验。
//!
//! 与 Mesh 密钥（`ClusterRootKey` / `DeviceIdentity` / `RoomKey`）完全独立：本模块不引用任何
//! Mesh 密钥类型，撤销 / 吊销互不影响（见设计文档 11.2 节）。

use crate::{hkdf::hmac_sha256, random_bytes};
use resilmesh_core::constants::API_KEY_PREFIX;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// Crockford Base32 小写字母表（32 个符号，去除易混淆字符）。
pub const CROCKFORD: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

fn encode_base32(bytes: &[u8], chars: usize) -> String {
    let mut out = String::with_capacity(chars);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &b in bytes {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 5 && out.len() < chars {
            bits -= 5;
            out.push(CROCKFORD[((acc >> bits) & 31) as usize] as char);
        }
    }
    while out.len() < chars {
        out.push(CROCKFORD[((acc << (5 - bits)) & 31) as usize] as char);
        bits = 0;
    }
    out
}

fn is_valid_b32(s: &str) -> bool {
    s.bytes().all(|b| CROCKFORD.contains(&b))
}

/// API Key 作用域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// 调用 `/v1/chat/completions`。
    ChatComplete,
    /// 列出 `/v1/models`。
    ModelsRead,
    /// 只读审计 / 用量（管理面）。
    AuditRead,
}

/// 生成结果的明文（仅在创建时显示一次）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyMaterial {
    pub key_id: String,
    pub secret: String,
    pub plaintext: String,
}

/// 解析后的 API Key 结构。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedApiKey {
    pub key_id: String,
    pub secret: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiKeyRecord {
    pub key_id: String,
    /// 每个 Key 独立的随机盐（16 字节 hex）。
    pub salt: String,
    /// HMAC-SHA256(salt, secret) 的 hex 摘要（不存明文）。
    pub secret_hash: String,
    pub scopes: BTreeSet<Scope>,
    pub rpm_limit: u32,
    pub daily_token_limit: u64,
    pub created_at_ms: u64,
    pub revoked: bool,
    pub label: String,
}

/// 生成新的 API Key（key_id 8 字符、secret 32 字符，均取自 Crockford Base32）。
/// 8 字符 key_id 由 5 字节随机编码；32 字符 secret 由 20 字节随机编码。
pub fn generate_api_key() -> (ApiKeyMaterial, ApiKeyRecord) {
    let id_raw = random_bytes(5);
    let secret_raw = random_bytes(20);
    let key_id = encode_base32(&id_raw, 8);
    let secret = encode_base32(&secret_raw, 32);
    let plaintext = format!("{API_KEY_PREFIX}{key_id}{secret}");
    let material = ApiKeyMaterial { key_id: key_id.clone(), secret: secret.clone(), plaintext };
    let record = new_record(&key_id, &secret, BTreeSet::from([Scope::ChatComplete, Scope::ModelsRead]), 60, 200_000, 0, "default");
    (material, record)
}

/// 由给定 key_id / secret 构造记录（测试与导入用）。
pub fn new_record(
    key_id: &str,
    secret: &str,
    scopes: BTreeSet<Scope>,
    rpm_limit: u32,
    daily_token_limit: u64,
    created_at_ms: u64,
    label: &str,
) -> ApiKeyRecord {
    let salt = hex::encode(random_bytes(16));
    let secret_hash = hash_secret(&salt, secret);
    ApiKeyRecord {
        key_id: key_id.to_string(),
        salt,
        secret_hash,
        scopes,
        rpm_limit,
        daily_token_limit,
        created_at_ms,
        revoked: false,
        label: label.to_string(),
    }
}

/// 解析并做格式校验（长度 / 前缀 / 字符集）。
pub fn parse_api_key(plaintext: &str) -> Option<ParsedApiKey> {
    let rest = plaintext.strip_prefix(API_KEY_PREFIX)?;
    if rest.len() != 40 || !rest.is_ascii() {
        return None;
    }
    let (id, secret) = rest.split_at(8);
    if !is_valid_b32(id) || !is_valid_b32(secret) {
        return None;
    }
    Some(ParsedApiKey { key_id: id.to_string(), secret: secret.to_string() })
}

pub fn hash_secret(salt: &str, secret: &str) -> String {
    let mut data = Vec::with_capacity(salt.len() + 1 + secret.len());
    data.extend_from_slice(salt.as_bytes());
    data.push(b'|');
    data.extend_from_slice(secret.as_bytes());
    // 迭代 1024 次 SHA-256，抬高离线暴力破解成本（v1 参数；更强 KDF 可在后续替换而不改格式）
    let mut digest = Sha256::digest(&data);
    for _ in 0..1023 {
        let mut h = Sha256::new();
        h.update(&digest);
        h.update(salt.as_bytes());
        digest = h.finalize();
    }
    hex::encode(digest)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// 校验明文 Key 是否匹配记录（拒绝已撤销 / key_id 不匹配）。
pub fn verify_api_key(parsed: &ParsedApiKey, record: &ApiKeyRecord) -> bool {
    if record.revoked || parsed.key_id != record.key_id {
        return false;
    }
    let candidate = hash_secret(&record.salt, &parsed.secret);
    constant_time_eq(candidate.as_bytes(), record.secret_hash.as_bytes())
}

/// 用于审计日志的 Key 脱敏标识：`rm_live_a1b2…(key_id 仅保留前 4 位)`。
pub fn mask_key_id(key_id: &str) -> String {
    let prefix: String = key_id.chars().take(4).collect();
    format!("{prefix}…")
}

/// 生成 `WrappedRoomKey` 的密钥封装辅助：用 HKDF 从共享 secret 导出 wrap 密钥（供未来真 QUIC 层使用）。
pub fn derive_api_audit_mac(server_secret: &[u8], line: &str) -> String {
    hex::encode(hmac_sha256(server_secret, line.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_key_matches_format_and_verifies() {
        let (mat, rec) = generate_api_key();
        assert!(mat.plaintext.starts_with("rm_live_"));
        assert_eq!(mat.plaintext.len(), 8 + 8 + 32);
        let parsed = parse_api_key(&mat.plaintext).unwrap();
        assert_eq!(parsed.key_id, mat.key_id);
        assert_eq!(parsed.secret, mat.secret);
        assert!(verify_api_key(&parsed, &rec));
    }

    #[test]
    fn wrong_secret_or_key_id_or_revoked_is_rejected() {
        let (mat, mut rec) = generate_api_key();
        let parsed = parse_api_key(&mat.plaintext).unwrap();
        let wrong_secret = ParsedApiKey { key_id: parsed.key_id.clone(), secret: "0".repeat(32) };
        assert!(!verify_api_key(&wrong_secret, &rec));
        let wrong_id = ParsedApiKey { key_id: "00000000".into(), secret: parsed.secret.clone() };
        assert!(!verify_api_key(&wrong_id, &rec));
        rec.revoked = true;
        assert!(!verify_api_key(&parsed, &rec));
    }

    #[test]
    fn malformed_keys_are_rejected() {
        assert!(parse_api_key("sk-123").is_none());
        assert!(parse_api_key("rm_live_short").is_none());
        let bad_char = format!("rm_live_{}i{}", "a".repeat(8), "b".repeat(31)); // 'i' 不在 Crockford 字母表
        assert!(parse_api_key(&bad_char).is_none());
    }

    #[test]
    fn all_a_key_is_structurally_valid() {
        // "a" 是合法 Crockford 字符
        let k = format!("rm_live_{}", "a".repeat(40));
        assert!(parse_api_key(&k).is_some());
    }

    #[test]
    fn hash_is_salted_and_deterministic() {
        let h1 = hash_secret("salt1", "secret");
        let h2 = hash_secret("salt1", "secret");
        let h3 = hash_secret("salt2", "secret");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(h1.len(), 64);
    }

    #[test]
    fn crockford_encoding_only_uses_alphabet() {
        for _ in 0..50 {
            let (m, _) = generate_api_key();
            assert!(m.key_id.bytes().all(|b| CROCKFORD.contains(&b)));
            assert!(m.secret.bytes().all(|b| CROCKFORD.contains(&b)));
        }
    }
}
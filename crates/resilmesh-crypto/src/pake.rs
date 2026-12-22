//! 入网凭据原语：
//! - `JoinToken`：二维码一次性令牌（128-bit 随机，默认 5 分钟有效、单次使用）；
//! - `ShortCodeGuard`：6 位短码的失败计数与锁定（5 分钟窗口、3 次失败锁定 5 分钟）；
//! - `PakeInitiator` / `PakeResponder`：**SCKE v1 原型**（X25519 ECDH + 短码绑定 HMAC 双向确认）。
//!
//! 注意：SCKE v1 不是 SPAKE2+；它要求在 6 位码之外攻击者不能实时主动中间人且只能在线猜，
//! 配合 ShortCodeGuard 的限速锁定可满足"原型阶段"要求，但上线前需由密码学评审替换为 SPAKE2+。

use crate::hkdf::{hkdf_sha256, hmac_sha256};
use crate::random_bytes;
use resilmesh_core::error::{Code, RmError, RmResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use x25519_dalek::{EphemeralSecret, PublicKey};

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

// ============================== 一次性二维码令牌 ==============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinToken {
    /// 128-bit 随机令牌（hex，32 字符）。
    pub token: String,
    pub host_hint: String,
    pub expires_at_ms: u64,
    pub used: bool,
}

impl JoinToken {
    pub fn generate(host_hint: &str, now_ms: u64, ttl_ms: u64) -> Self {
        JoinToken { token: hex::encode(random_bytes(16)), host_hint: host_hint.to_string(), expires_at_ms: now_ms + ttl_ms, used: false }
    }

    /// 校验收到的 token 并标记为已用（一次性）。失败时区分过期 / 已用 / 无效（不泄露额外信息）。
    pub fn consume(&mut self, candidate: &str, now_ms: u64) -> RmResult<()> {
        if now_ms > self.expires_at_ms {
            return Err(RmError::new(Code::JoinTokenExpired, "join token expired"));
        }
        if self.used {
            return Err(RmError::new(Code::JoinTokenUsed, "join token already used"));
        }
        let ok = candidate.len() == self.token.len() && constant_time_eq(candidate.as_bytes(), self.token.as_bytes());
        if !ok {
            return Err(RmError::new(Code::NotAuthorized, "invalid join token"));
        }
        self.used = true;
        Ok(())
    }
}

// ============================== 6 位短码锁定 ==============================

#[derive(Debug, Clone)]
struct Attempts {
    failures: u32,
    locked_until_ms: u64,
    last_failure_ms: u64,
}

/// 6 位短码校验器（主控侧）：每个短码独立记录失败次数；连续 3 次失败锁定 5 分钟。
#[derive(Debug, Clone)]
pub struct ShortCodeGuard {
    /// 短码本身的 SHA-256 摘要（不存明文）。
    code_hash: [u8; 32],
    window_ms: u64,
    max_attempts: u32,
    lock_ms: u64,
    window_start_ms: u64,
    state: Attempts,
}

impl ShortCodeGuard {
    pub fn new(code: &str, now_ms: u64) -> RmResult<Self> {
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(RmError::new(Code::Internal, "short code must be exactly 6 digits"));
        }
        let h = hmac_sha256(b"resilmesh-shortcode-v1", code.as_bytes());
        Ok(ShortCodeGuard {
            code_hash: h,
            window_ms: 5 * 60 * 1000,
            max_attempts: 3,
            lock_ms: 5 * 60 * 1000,
            window_start_ms: now_ms,
            state: Attempts { failures: 0, locked_until_ms: 0, last_failure_ms: 0 },
        })
    }

    pub fn is_locked(&self, now_ms: u64) -> bool {
        now_ms < self.state.locked_until_ms
    }

    /// 校验短码。
    pub fn verify(&mut self, code: &str, now_ms: u64) -> RmResult<()> {
        if now_ms < self.state.locked_until_ms {
            return Err(RmError::new(
                Code::ShortCodeLocked,
                format!("short code locked for {} more ms", self.state.locked_until_ms - now_ms),
            ));
        }
        // 锁定已过期或窗口已过期：重置计数
        if now_ms > self.state.locked_until_ms && self.state.locked_until_ms != 0 {
            self.state.failures = 0;
            self.state.locked_until_ms = 0;
            self.window_start_ms = now_ms;
        } else if now_ms.saturating_sub(self.window_start_ms) > self.window_ms {
            self.state.failures = 0;
            self.window_start_ms = now_ms;
        }

        let candidate = hmac_sha256(b"resilmesh-shortcode-v1", code.as_bytes());
        if constant_time_eq(&candidate, &self.code_hash) {
            self.state.failures = 0;
            self.window_start_ms = now_ms;
            return Ok(());
        }
        self.state.failures += 1;
        self.state.last_failure_ms = now_ms;
        if self.state.failures >= self.max_attempts {
            self.state.locked_until_ms = now_ms + self.lock_ms;
            return Err(RmError::new(Code::ShortCodeLocked, "too many failed attempts; locked for 5 minutes"));
        }
        Err(RmError::new(Code::ShortCodeInvalid, format!("invalid short code ({} attempts left)", self.max_attempts - self.state.failures)))
    }
}

// ============================== SCKE v1 短码配对（原型） ==============================

struct Transcript {
    initiator_public: [u8; 32],
    responder_public: [u8; 32],
}

fn transcript_bytes(t: &Transcript) -> Vec<u8> {
    let mut v = Vec::with_capacity(64 + 24);
    v.extend_from_slice(b"resilmesh-scke-v1");
    v.extend_from_slice(&t.initiator_public);
    v.extend_from_slice(&t.responder_public);
    v
}

fn confirm_mac(shared: &[u8], code: &str, t: &Transcript, side: &str) -> [u8; 32] {
    let mut msg = transcript_bytes(t);
    msg.extend_from_slice(side.as_bytes());
    msg.extend_from_slice(code.as_bytes());
    hmac_sha256(shared, &msg)
}

fn session_key(shared: &[u8], code: &str, t: &Transcript) -> [u8; 32] {
    let mut info = Vec::new();
    info.extend_from_slice(b"resilmesh-scke-session-v1");
    info.extend_from_slice(&transcript_bytes(t));
    info.extend_from_slice(code.as_bytes());
    let k = hkdf_sha256(Some(shared), b"", &info, 32);
    let mut out = [0u8; 32];
    out.copy_from_slice(&k);
    out
}

/// 发起方（分机）：`round1` 产生临时公钥，`round2` 用短码验证响应方并生成确认 + 会话密钥。
pub struct PakeInitiator {
    secret: EphemeralSecret,
    public: [u8; 32],
    code: String,
}

impl PakeInitiator {
    pub fn new(code: &str) -> Self {
        let secret = EphemeralSecret::random_from_rng(rand_core::OsRng);
        let public = PublicKey::from(&secret).to_bytes();
        PakeInitiator { secret, public, code: code.to_string() }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    /// 输入响应方公钥与其确认码（`responder_confirm`）。返回 (initiator_confirm, session_key)。
    pub fn finish(self, responder_public: [u8; 32], responder_confirm: &[u8]) -> RmResult<([u8; 32], [u8; 32])> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(responder_public));
        let t = Transcript { initiator_public: self.public, responder_public };
        let expected = confirm_mac(shared.as_bytes(), &self.code, &t, "responder");
        if !constant_time_eq(&expected, responder_confirm) {
            return Err(RmError::new(Code::ShortCodeInvalid, "responder confirmation mismatch (wrong code or MITM)"));
        }
        let my_confirm = confirm_mac(shared.as_bytes(), &self.code, &t, "initiator");
        let key = session_key(shared.as_bytes(), &self.code, &t);
        Ok((my_confirm, key))
    }
}

/// 响应方（主控）：`accept` 输入发起方公钥，返回响应方确认码与一个"等待验证发起方"的状态。
pub struct PakeResponder {
    secret: EphemeralSecret,
    public: [u8; 32],
    code: String,
}

impl PakeResponder {
    pub fn new(code: &str) -> Self {
        let secret = EphemeralSecret::random_from_rng(rand_core::OsRng);
        let public = PublicKey::from(&secret).to_bytes();
        // secret 在 accept() 中被消费；这里用 Option 逻辑由调用方保证只调用一次
        PakeResponder { secret, public, code: code.to_string() }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    /// 处理发起方公钥，输出 (responder_confirm, session_key_after_initiator_verified)?
    /// 返回 `ResponderPending`，调用 `verify_initiator` 后才得到会话密钥。
    pub fn accept(self, initiator_public: [u8; 32]) -> ResponderPending {
        let shared = self.secret.diffie_hellman(&PublicKey::from(initiator_public));
        let transcript = Transcript { initiator_public, responder_public: self.public };
        let confirm = confirm_mac(shared.as_bytes(), &self.code, &transcript, "responder");
        let expected_init = confirm_mac(shared.as_bytes(), &self.code, &transcript, "initiator");
        let key = session_key(shared.as_bytes(), &self.code, &transcript);
        let mut shared_arr = [0u8; 32];
        shared_arr.copy_from_slice(shared.as_bytes());
        ResponderPending {
            responder_confirm: confirm,
            expected_initiator_confirm: expected_init,
            session_key: key,
            shared: shared_arr,
            code: self.code,
            transcript,
        }
    }
}

pub struct ResponderPending {
    pub responder_confirm: [u8; 32],
    expected_initiator_confirm: [u8; 32],
    session_key: [u8; 32],
    shared: [u8; 32],
    code: String,
    transcript: Transcript,
}

impl ResponderPending {
    /// 验证发起方确认码；成功后返回会话密钥。
    pub fn verify_initiator(self, initiator_confirm: &[u8]) -> RmResult<[u8; 32]> {
        if !constant_time_eq(&self.expected_initiator_confirm, initiator_confirm) {
            return Err(RmError::new(Code::ShortCodeInvalid, "initiator confirmation mismatch"));
        }
        let _ = (&self.shared, &self.code, &self.transcript);
        Ok(self.session_key)
    }
}

/// 主控侧短码会话表：一次一码，过期即废。
#[derive(Debug, Default)]
pub struct ShortCodeRegistry {
    guards: BTreeMap<String, ShortCodeGuard>,
}

impl ShortCodeRegistry {
    pub fn insert(&mut self, code: &str, now_ms: u64) -> RmResult<()> {
        self.guards.insert(code.to_string(), ShortCodeGuard::new(code, now_ms)?);
        Ok(())
    }

    pub fn verify(&mut self, code: &str, now_ms: u64) -> RmResult<()> {
        match self.guards.get_mut(code) {
            Some(g) => g.verify(code, now_ms),
            None => Err(RmError::new(Code::ShortCodeInvalid, "unknown short code")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_token_single_use_and_expiry() {
        let mut t = JoinToken::generate("192.168.49.1:4433", 1_000, 300_000);
        assert!(t.consume("wrong", 2_000).is_err());
        assert!(!t.used);
        t.consume(&t.token.clone(), 2_000).unwrap();
        assert!(t.used);
        let e = t.consume(&t.token.clone(), 2_001).unwrap_err();
        assert_eq!(e.code, Code::JoinTokenUsed);

        let mut t2 = JoinToken::generate("h", 1_000, 300_000);
        let e = t2.consume(&t2.token.clone(), 301_001).unwrap_err();
        assert_eq!(e.code, Code::JoinTokenExpired);
    }

    #[test]
    fn short_code_locks_after_three_failures() {
        let mut g = ShortCodeGuard::new("482913", 0).unwrap();
        assert!(g.verify("000000", 1_000).is_err());
        assert!(g.verify("000001", 2_000).is_err());
        let e = g.verify("000002", 3_000).unwrap_err();
        assert_eq!(e.code, Code::ShortCodeLocked);
        // 锁定中即使输入正确也拒绝
        let e = g.verify("482913", 4_000).unwrap_err();
        assert_eq!(e.code, Code::ShortCodeLocked);
        // 5 分钟后恢复
        assert!(!g.is_locked(3_000 + 5 * 60 * 1000));
        g.verify("482913", 3_000 + 5 * 60 * 1000 + 1).unwrap();
    }

    #[test]
    fn correct_code_before_lock_succeeds_and_resets_counter() {
        let mut g = ShortCodeGuard::new("123456", 0).unwrap();
        assert!(g.verify("111111", 10).is_err());
        assert!(g.verify("111112", 20).is_err());
        g.verify("123456", 30).unwrap();
        assert!(g.verify("111113", 40).is_err());
        assert!(g.verify("123456", 50).is_ok());
    }

    #[test]
    fn short_code_guard_rejects_malformed_codes() {
        assert!(ShortCodeGuard::new("12345", 0).is_err());
        assert!(ShortCodeGuard::new("12a456", 0).is_err());
    }

    #[test]
    fn scke_matching_code_derives_same_session_key() {
        let code = "482913";
        let init = PakeInitiator::new(code);
        let resp = PakeResponder::new(code);
        let init_pub = init.public_key();
        let resp_pub = resp.public_key();
        let pending = resp.accept(init_pub);
        let resp_confirm = pending.responder_confirm;
        let (init_confirm, key_i) = init.finish(resp_pub, &resp_confirm).unwrap();
        let key_r = pending.verify_initiator(&init_confirm).unwrap();
        assert_eq!(key_i, key_r);
    }

    #[test]
    fn scke_wrong_code_or_mitm_fails_mutual_confirmation() {
        let init = PakeInitiator::new("482913");
        let resp = PakeResponder::new("000000"); // 短码不一致
        let init_pub = init.public_key();
        let resp_pub = resp.public_key();
        let pending = resp.accept(init_pub);
        let resp_confirm = pending.responder_confirm;
        assert!(init.finish(resp_pub, &resp_confirm).is_err());

        // 篡改响应方确认码
        let init2 = PakeInitiator::new("482913");
        let resp2 = PakeResponder::new("482913");
        let init2_pub = init2.public_key();
        let resp2_pub = resp2.public_key();
        let pending2 = resp2.accept(init2_pub);
        let mut bad = pending2.responder_confirm;
        bad[0] ^= 1;
        assert!(init2.finish(resp2_pub, &bad).is_err());
    }
}
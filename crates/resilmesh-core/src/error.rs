//! 统一错误码（数值与设计文档 5.8 节风格一致；网关错误体可直接映射 HTTP 状态码）。

use serde::{Deserialize, Serialize};
use std::fmt;

/// 错误码枚举。`as_u32` 为线上传输值。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u32)]
pub enum Code {
    Ok = 0x0000,
    // ---- 协议 / 传输（0x1xxx，对应 HTTP 400/408/409/401/429） ----
    InvalidFrame = 0x1001,
    UnsupportedVersion = 0x1002,
    HandshakeTimeout = 0x1003,
    JoinTokenExpired = 0x1004,
    JoinTokenUsed = 0x1005,
    ShortCodeInvalid = 0x1006,
    ShortCodeLocked = 0x1007,
    CertInvalid = 0x1008,
    CertRevoked = 0x1009,
    NotAuthorized = 0x100A,
    RateLimited = 0x100B,
    // ---- 聊天（0x2xxx） ----
    RoomNotFound = 0x2001,
    NotAMember = 0x2002,
    PermissionDenied = 0x2003,
    MessageRejected = 0x2004,
    ForgedOfficialNotice = 0x2005,
    // ---- 模型管理（0x3xxx） ----
    ModelNotFound = 0x3001,
    ModelVerifyFailed = 0x3002,
    DiskFull = 0x3003,
    OfflineModeBlocked = 0x3004,
    LicenseNotAccepted = 0x3005,
    // ---- 推理（0x4xxx） ----
    AiUnavailable = 0x4001,
    InferTimeout = 0x4002,
    InferPaused = 0x4003,
    PlanUnfeasible = 0x4004,
    NoEngine = 0x4005,
    // ---- API 网关（0x5xxx） ----
    ApiUnauthenticated = 0x5001,
    ApiForbidden = 0x5002,
    ApiQuotaExceeded = 0x5003,
    ApiOverloaded = 0x5004,
    // ---- 内部（0x9xxx） ----
    Internal = 0x9001,
}

impl Code {
    pub fn as_u32(self) -> u32 {
        self as u32
    }

    pub fn from_u32(v: u32) -> Option<Code> {
        use Code::*;
        Some(match v {
            0x0000 => Ok,
            0x1001 => InvalidFrame,
            0x1002 => UnsupportedVersion,
            0x1003 => HandshakeTimeout,
            0x1004 => JoinTokenExpired,
            0x1005 => JoinTokenUsed,
            0x1006 => ShortCodeInvalid,
            0x1007 => ShortCodeLocked,
            0x1008 => CertInvalid,
            0x1009 => CertRevoked,
            0x100A => NotAuthorized,
            0x100B => RateLimited,
            0x2001 => RoomNotFound,
            0x2002 => NotAMember,
            0x2003 => PermissionDenied,
            0x2004 => MessageRejected,
            0x2005 => ForgedOfficialNotice,
            0x3001 => ModelNotFound,
            0x3002 => ModelVerifyFailed,
            0x3003 => DiskFull,
            0x3004 => OfflineModeBlocked,
            0x3005 => LicenseNotAccepted,
            0x4001 => AiUnavailable,
            0x4002 => InferTimeout,
            0x4003 => InferPaused,
            0x4004 => PlanUnfeasible,
            0x4005 => NoEngine,
            0x5001 => ApiUnauthenticated,
            0x5002 => ApiForbidden,
            0x5003 => ApiQuotaExceeded,
            0x5004 => ApiOverloaded,
            0x9001 => Internal,
            _ => return None,
        })
    }

    /// 稳定的机器可读错误名（snake-case，供审计 / 日志 / 测试断言）。
    pub fn name(self) -> &'static str {
        match self {
            Code::Ok => "ok",
            Code::InvalidFrame => "invalid_frame",
            Code::UnsupportedVersion => "unsupported_version",
            Code::HandshakeTimeout => "handshake_timeout",
            Code::JoinTokenExpired => "join_token_expired",
            Code::JoinTokenUsed => "join_token_used",
            Code::ShortCodeInvalid => "short_code_invalid",
            Code::ShortCodeLocked => "short_code_locked",
            Code::CertInvalid => "cert_invalid",
            Code::CertRevoked => "cert_revoked",
            Code::NotAuthorized => "not_authorized",
            Code::RateLimited => "rate_limited",
            Code::RoomNotFound => "room_not_found",
            Code::NotAMember => "not_a_member",
            Code::PermissionDenied => "permission_denied",
            Code::MessageRejected => "message_rejected",
            Code::ForgedOfficialNotice => "forged_official_notice",
            Code::ModelNotFound => "model_not_found",
            Code::ModelVerifyFailed => "model_verify_failed",
            Code::DiskFull => "disk_full",
            Code::OfflineModeBlocked => "offline_mode_blocked",
            Code::LicenseNotAccepted => "license_not_accepted",
            Code::AiUnavailable => "ai_unavailable",
            Code::InferTimeout => "infer_timeout",
            Code::InferPaused => "infer_paused",
            Code::PlanUnfeasible => "plan_unfeasible",
            Code::NoEngine => "no_engine",
            Code::ApiUnauthenticated => "api_unauthorized",
            Code::ApiForbidden => "api_forbidden",
            Code::ApiQuotaExceeded => "api_quota_exceeded",
            Code::ApiOverloaded => "api_overloaded",
            Code::Internal => "internal_error",
        }
    }

    /// 网关 HTTP 状态码映射。
    pub fn http_status(self) -> u16 {
        match self {
            Code::Ok => 200,
            Code::InvalidFrame | Code::UnsupportedVersion | Code::MessageRejected => 400,
            Code::HandshakeTimeout => 408,
            Code::JoinTokenExpired | Code::JoinTokenUsed => 410,
            Code::ShortCodeInvalid | Code::ShortCodeLocked | Code::CertInvalid
            | Code::CertRevoked | Code::NotAuthorized => 401,
            Code::RateLimited | Code::ApiQuotaExceeded => 429,
            Code::RoomNotFound | Code::ModelNotFound | Code::NoEngine => 404,
            Code::NotAMember | Code::PermissionDenied | Code::ForgedOfficialNotice
            | Code::ApiForbidden => 403,
            Code::ModelVerifyFailed => 422,
            Code::DiskFull => 507,
            Code::OfflineModeBlocked | Code::LicenseNotAccepted | Code::PlanUnfeasible => 409,
            Code::AiUnavailable | Code::InferPaused | Code::ApiOverloaded => 503,
            Code::InferTimeout => 504,
            Code::ApiUnauthenticated => 401,
            Code::Internal => 500,
        }
    }

    pub fn retryable(self) -> bool {
        matches!(
            self,
            Code::RateLimited
                | Code::ApiQuotaExceeded
                | Code::ApiOverloaded
                | Code::AiUnavailable
                | Code::InferPaused
                | Code::InferTimeout
                | Code::NoEngine
                | Code::Internal
        )
    }
}

/// 统一错误类型：携带错误码与人类可读信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RmError {
    pub code: Code,
    pub message: String,
}

impl RmError {
    pub fn new(code: Code, msg: impl Into<String>) -> Self {
        RmError { code, message: msg.into() }
    }
}

impl fmt::Display for RmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{} 0x{:04X}] {}", self.code.name(), self.code.as_u32(), self.message)
    }
}

impl std::error::Error for RmError {}

pub type RmResult<T> = Result<T, RmError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_roundtrip_and_http() {
        for c in [Code::Ok, Code::ShortCodeLocked, Code::ForgedOfficialNotice, Code::ApiOverloaded, Code::Internal] {
            assert_eq!(Code::from_u32(c.as_u32()), Some(c));
        }
        assert_eq!(Code::ApiUnauthenticated.http_status(), 401);
        assert_eq!(Code::ApiQuotaExceeded.http_status(), 429);
        assert_eq!(Code::OfflineModeBlocked.http_status(), 409);
        assert_eq!(Code::AiUnavailable.http_status(), 503);
        assert!(Code::ApiOverloaded.retryable());
        assert!(!Code::PermissionDenied.retryable());
    }

    #[test]
    fn error_display_contains_code() {
        let e = RmError::new(Code::NotAMember, "not in room");
        let s = e.to_string();
        assert!(s.contains("not_a_member"));
        assert!(s.contains("0x2002"));
    }
}
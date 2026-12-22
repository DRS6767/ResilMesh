//! 灾难离线模式守卫（`OfflineGuard`）。
//!
//! 开启后，核心层统一拦截所有「外网」出口（模型下载 / 更新 / 遥测 / 远程中继等），
//! 仅允许回环与本机 / 局域网流量（本地模型、局域网 API、Mesh 通信）。

use crate::error::{Code, RmError, RmResult};
use serde::{Deserialize, Serialize};

/// 请求发起方的宿主类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostClass {
    /// 回环地址 / 本机进程（本地模型、管理页面）。
    Loopback,
    /// 局域网 / 热点直连（Mesh 通信、局域网 API 调用方）。
    Lan,
    /// 互联网（模型源、更新、遥测、公共中继）。
    Internet,
}

/// 对外发送（egress）的抽象。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Egress {
    pub host_class: HostClass,
    pub destination: String,
    pub purpose: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OfflineGuard {
    enabled: bool,
    blocked_attempts: Vec<Egress>,
    allowed_local: u64,
}

impl OfflineGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// 开启 / 关闭离线模式。
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// 所有外联（包括模型下载、更新检查、遥测、远程 relay 注册）必须经过此守卫。
    pub fn allow(&mut self, egress: &Egress) -> RmResult<()> {
        if !self.enabled {
            return Ok(());
        }
        match egress.host_class {
            HostClass::Loopback | HostClass::Lan => {
                if egress.host_class == HostClass::Lan && egress.purpose.starts_with("update") {
                    self.blocked_attempts.push(egress.clone());
                    return Err(RmError::new(
                        Code::OfflineModeBlocked,
                        format!("offline mode: {} blocked", egress.purpose),
                    ));
                }
                self.allowed_local += 1;
                Ok(())
            }
            HostClass::Internet => {
                self.blocked_attempts.push(egress.clone());
                Err(RmError::new(
                    Code::OfflineModeBlocked,
                    format!("offline mode: internet egress to {} blocked", egress.destination),
                ))
            }
        }
    }

    pub fn blocked_attempts(&self) -> &[Egress] {
        &self.blocked_attempts
    }

    pub fn allowed_local_count(&self) -> u64 {
        self.allowed_local
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn egress(host_class: HostClass, purpose: &str) -> Egress {
        Egress { host_class, destination: "example.invalid".into(), purpose: purpose.into() }
    }

    #[test]
    fn online_mode_allows_everything() {
        let mut g = OfflineGuard::new();
        assert!(g.allow(&egress(HostClass::Internet, "model_download")).is_ok());
        assert_eq!(g.blocked_attempts().len(), 0);
    }

    #[test]
    fn offline_blocks_internet_but_allows_loopback_and_lan() {
        let mut g = OfflineGuard::new();
        g.set_enabled(true);
        assert!(g.allow(&egress(HostClass::Loopback, "local_inference")).is_ok());
        assert!(g.allow(&egress(HostClass::Lan, "mesh_chat")).is_ok());
        let err = g.allow(&egress(HostClass::Internet, "model_download")).unwrap_err();
        assert_eq!(err.code, Code::OfflineModeBlocked);
        assert_eq!(err.code.http_status(), 409);
        assert_eq!(g.blocked_attempts().len(), 1);
        assert_eq!(g.allowed_local_count(), 2);
    }

    #[test]
    fn offline_blocks_lan_update_lookups_too() {
        let mut g = OfflineGuard::new();
        g.set_enabled(true);
        assert!(g.allow(&egress(HostClass::Lan, "update_check")).is_err());
    }

    #[test]
    fn disabling_offline_restores_egress() {
        let mut g = OfflineGuard::new();
        g.set_enabled(true);
        assert!(g.allow(&egress(HostClass::Internet, "x")).is_err());
        g.set_enabled(false);
        assert!(g.allow(&egress(HostClass::Internet, "x")).is_ok());
    }
}
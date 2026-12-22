//! 角色与权限矩阵（对应设计文档 8.2 节）。
//!
//! 权限是六角色 × 动作的确定性矩阵；核心层永远先检查权限再处理请求（UI 置灰只是辅助）。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Admin,
    Commander,
    Responder,
    Member,
    Guest,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Owner => "房主",
            Role::Admin => "管理员",
            Role::Commander => "指挥员",
            Role::Responder => "救援队员",
            Role::Member => "普通成员",
            Role::Guest => "受限访客",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Commander => "commander",
            Role::Responder => "responder",
            Role::Member => "member",
            Role::Guest => "guest",
        }
    }

    /// 权限位（0–14），便于证书 / 能力位压缩表示。
    pub fn permission_bits(self) -> u16 {
        let mut bits = 0u16;
        for (i, a) in Action::ALL.iter().enumerate() {
            if allows(self, *a) {
                bits |= 1 << i;
            }
        }
        bits
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    SendMessage,
    SendSos,
    SendOfficialNotice,
    PinMessage,
    PublishAnnouncement,
    InviteMember,
    ApproveJoin,
    MuteMember,
    KickMember,
    CreateRoom,
    DissolveRoom,
    ManageRoles,
    ChangeRoomKey,
    ViewAudit,
    ManageCluster,
}

impl Action {
    pub const ALL: [Action; 15] = [
        Action::SendMessage,
        Action::SendSos,
        Action::SendOfficialNotice,
        Action::PinMessage,
        Action::PublishAnnouncement,
        Action::InviteMember,
        Action::ApproveJoin,
        Action::MuteMember,
        Action::KickMember,
        Action::CreateRoom,
        Action::DissolveRoom,
        Action::ManageRoles,
        Action::ChangeRoomKey,
        Action::ViewAudit,
        Action::ManageCluster,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::SendMessage => "发消息",
            Action::SendSos => "发求救",
            Action::SendOfficialNotice => "发官方通知",
            Action::PinMessage => "置顶消息",
            Action::PublishAnnouncement => "发布公告",
            Action::InviteMember => "邀请成员",
            Action::ApproveJoin => "审批入房",
            Action::MuteMember => "禁言",
            Action::KickMember => "移出房间",
            Action::CreateRoom => "创建房间",
            Action::DissolveRoom => "解散房间",
            Action::ManageRoles => "分配角色",
            Action::ChangeRoomKey => "轮换房间密钥",
            Action::ViewAudit => "查看审计",
            Action::ManageCluster => "集群管理",
        }
    }
}

/// 权限矩阵（与设计文档 8.2 节一致）。
///
/// | 动作 | Owner | Admin | Commander | Responder | Member | Guest |
/// |---|---|---|---|---|---|---|
/// | 发普通消息 | ✅ | ✅ | ✅ | ✅ | ✅ | ✅（受限） |
/// | 发求救 SOS | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
/// | 发官方通知 | ✅ | ✅ | ✅ | ❌ | ❌ | ❌ |
pub fn allows(role: Role, action: Action) -> bool {
    use Action::*;
    use Role::*;
    match action {
        // 所有人都可以发消息与求救（求救永不因角色被禁；访客受频率限制由上层施加）
        SendMessage | SendSos => true,
        SendOfficialNotice => matches!(role, Owner | Admin | Commander),
        PinMessage => matches!(role, Owner | Admin | Commander),
        PublishAnnouncement => matches!(role, Owner | Admin | Commander),
        InviteMember => matches!(role, Owner | Admin | Commander),
        ApproveJoin => matches!(role, Owner | Admin),
        MuteMember => matches!(role, Owner | Admin | Commander),
        KickMember => matches!(role, Owner | Admin),
        CreateRoom => matches!(role, Owner | Admin | Commander | Responder | Member),
        DissolveRoom => matches!(role, Owner),
        ManageRoles => matches!(role, Owner | Admin),
        ChangeRoomKey => matches!(role, Owner | Admin),
        ViewAudit => matches!(role, Owner | Admin | Commander),
        ManageCluster => matches!(role, Owner | Admin),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_cannot_send_official_or_kick() {
        assert!(!allows(Role::Member, Action::SendOfficialNotice));
        assert!(!allows(Role::Member, Action::KickMember));
        assert!(!allows(Role::Member, Action::MuteMember));
        assert!(allows(Role::Member, Action::SendMessage));
        assert!(allows(Role::Member, Action::SendSos));
        assert!(allows(Role::Member, Action::CreateRoom));
    }

    #[test]
    fn guest_can_still_sos() {
        for role in [Role::Owner, Role::Admin, Role::Commander, Role::Responder, Role::Member, Role::Guest] {
            assert!(allows(role, Action::SendSos), "SOS must never be role-gated");
        }
    }

    #[test]
    fn responder_can_send_message_but_not_official_notice() {
        assert!(allows(Role::Responder, Action::SendMessage));
        assert!(!allows(Role::Responder, Action::SendOfficialNotice));
        assert!(allows(Role::Commander, Action::SendOfficialNotice));
    }

    #[test]
    fn commander_is_not_admin() {
        assert!(!allows(Role::Commander, Action::KickMember));
        assert!(!allows(Role::Commander, Action::ChangeRoomKey));
        assert!(allows(Role::Commander, Action::MuteMember));
        assert!(allows(Role::Admin, Action::ChangeRoomKey));
    }

    #[test]
    fn bitmask_has_15_bits_and_owner_is_superset() {
        let owner_bits = Role::Owner.permission_bits();
        assert_eq!(owner_bits & 0x7FFF, 0x7FFF);
        for role in [Role::Admin, Role::Commander, Role::Responder, Role::Member, Role::Guest] {
            let b = role.permission_bits();
            assert_eq!(b & !owner_bits, 0, "owner must be superset of {}", role.code());
        }
        for r in [Role::Owner, Role::Admin, Role::Commander] {
            assert_ne!(r.permission_bits() & (1 << 2), 0);
        }
    }
}
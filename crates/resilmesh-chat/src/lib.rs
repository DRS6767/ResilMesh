//! ResilMesh 应急聊天室核心逻辑（设计文档第 8 章）。
//!
//! - 房间 / 成员 / 角色（权限矩阵在 `resilmesh-core::permissions`）；
//! - 消息分级：SOS（P0）> 官方通知（P1）> 普通消息（P2）；
//! - 多副本同步：G-Set（只增集合）+ HLC 排序 + 分桶摘要反熵同步；
//! - 发件箱状态机与指数退避重试；
//! - SOS 防误触状态机（Arm → 1.5–8 s 内二次确认 → Sent → 冷却）。
//!
//! 说明：本 crate 是纯逻辑参考实现（内存副本 + JSON 导出）。生产版的 SQLCipher 持久化层
//! 应替换 `ChatStore` 的存储后端而不改变协议与状态机。

use resilmesh_core::constants::{PRIORITY_CHAT, PRIORITY_COMMAND, PRIORITY_SOS};
use resilmesh_core::error::{Code, RmError, RmResult};
use resilmesh_core::permissions::{allows, Action, Role};
use resilmesh_core::{Hlc, HlcClock};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

// ============================== 基础模型 ==============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Text,
    Sos,
    OfficialNotice,
    Location,
    StatusCard,
    ResourceRequest,
    ResourceOffer,
    Reply,
}

impl MessageKind {
    pub fn code(self) -> u32 {
        match self {
            MessageKind::Text => 0,
            MessageKind::Sos => 1,
            MessageKind::OfficialNotice => 2,
            MessageKind::Location => 3,
            MessageKind::StatusCard => 4,
            MessageKind::ResourceRequest => 5,
            MessageKind::ResourceOffer => 6,
            MessageKind::Reply => 7,
        }
    }

    pub fn from_code(c: u32) -> Option<Self> {
        Some(match c {
            0 => MessageKind::Text,
            1 => MessageKind::Sos,
            2 => MessageKind::OfficialNotice,
            3 => MessageKind::Location,
            4 => MessageKind::StatusCard,
            5 => MessageKind::ResourceRequest,
            6 => MessageKind::ResourceOffer,
            7 => MessageKind::Reply,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            MessageKind::Text => "普通消息",
            MessageKind::Sos => "求救 SOS",
            MessageKind::OfficialNotice => "官方通知",
            MessageKind::Location => "位置卡片",
            MessageKind::StatusCard => "状态标签",
            MessageKind::ResourceRequest => "物资求助",
            MessageKind::ResourceOffer => "物资提供",
            MessageKind::Reply => "回复",
        }
    }

    /// 该类型消息的强制业务优先级（帧头 priority）。
    pub fn priority(self) -> u8 {
        match self {
            MessageKind::Sos => PRIORITY_SOS,
            MessageKind::OfficialNotice => PRIORITY_COMMAND,
            _ => PRIORITY_CHAT,
        }
    }

    pub fn is_official(self) -> bool {
        matches!(self, MessageKind::OfficialNotice)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info = 0,
    Warning = 1,
    High = 2,
    Critical = 3,
}

impl Severity {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Severity::Info,
            1 => Severity::Warning,
            2 => Severity::High,
            _ => Severity::Critical,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Severity::Info => "提示",
            Severity::Warning => "关注",
            Severity::High => "紧急",
            Severity::Critical => "危急",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub lat_e6: i32,
    pub lon_e6: i32,
    pub label: String,
}

impl Location {
    pub fn lat(&self) -> f64 {
        self.lat_e6 as f64 / 1_000_000.0
    }
    pub fn lon(&self) -> f64 {
        self.lon_e6 as f64 / 1_000_000.0
    }
}

/// 聊天消息（副本集合中的元素；跨节点 CRDT 合并以 msg_id 为键）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub msg_id: String,
    pub room_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub kind: MessageKind,
    pub priority: u8,
    pub severity: Severity,
    pub text: String,
    pub hlc: Hlc,
    pub created_at_ms: u64,
    pub reply_to: Option<String>,
    pub location: Option<Location>,
    pub tags: Vec<String>,
    /// 发送者当时使用的房间密钥 epoch（用于审计与轮换判断）。
    pub epoch: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomTemplate {
    CommandCenter,
    RescueGroup,
    Area,
    Supply,
    Announcement,
    Custom,
}

impl RoomTemplate {
    pub fn name(self) -> &'static str {
        match self {
            RoomTemplate::CommandCenter => "总指挥房",
            RoomTemplate::RescueGroup => "救援小组",
            RoomTemplate::Area => "片区 / 楼栋",
            RoomTemplate::Supply => "物资调度",
            RoomTemplate::Announcement => "公告（只读）",
            RoomTemplate::Custom => "自定义",
        }
    }

    pub fn default_requires_approval(self) -> bool {
        !matches!(self, RoomTemplate::Announcement)
    }

    pub fn default_room_id(self, seq: u32) -> String {
        let p = match self {
            RoomTemplate::CommandCenter => "hq",
            RoomTemplate::RescueGroup => "rescue",
            RoomTemplate::Area => "area",
            RoomTemplate::Supply => "supply",
            RoomTemplate::Announcement => "notice",
            RoomTemplate::Custom => "room",
        };
        format!("{p}-{seq:03}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub node_id: String,
    pub name: String,
    pub role: Role,
    pub joined_at_ms: u64,
    pub muted: bool,
    /// 加入时的房间密钥 epoch（新成员只能看到加入后的消息）。
    pub joined_epoch: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub room_id: String,
    pub name: String,
    pub template: RoomTemplate,
    pub owner_id: String,
    pub members: BTreeMap<String, Member>,
    pub epoch: u32,
    pub announcement: Option<String>,
    pub pinned: Vec<String>,
    pub created_at_ms: u64,
    pub requires_approval: bool,
    pub pending_join: Vec<String>,
    pub archived: bool,
}

impl Room {
    pub fn new(room_id: &str, name: &str, template: RoomTemplate, owner_id: &str, owner_name: &str, now_ms: u64) -> Self {
        let mut members = BTreeMap::new();
        members.insert(
            owner_id.to_string(),
            Member { node_id: owner_id.to_string(), name: owner_name.to_string(), role: Role::Owner, joined_at_ms: now_ms, muted: false, joined_epoch: 1 },
        );
        Room {
            room_id: room_id.to_string(),
            name: name.to_string(),
            template,
            owner_id: owner_id.to_string(),
            members,
            epoch: 1,
            announcement: None,
            pinned: Vec::new(),
            created_at_ms: now_ms,
            requires_approval: template.default_requires_approval(),
            pending_join: Vec::new(),
            archived: false,
        }
    }
}

/// 发送新消息的参数。
#[derive(Debug, Clone)]
pub struct NewMessage {
    pub kind: MessageKind,
    pub severity: Severity,
    pub text: String,
    pub reply_to: Option<String>,
    pub location: Option<Location>,
    pub tags: Vec<String>,
}

impl NewMessage {
    pub fn text(text: &str) -> Self {
        NewMessage { kind: MessageKind::Text, severity: Severity::Info, text: text.to_string(), reply_to: None, location: None, tags: vec![] }
    }
    pub fn sos(text: &str, loc: Option<Location>) -> Self {
        NewMessage { kind: MessageKind::Sos, severity: Severity::Critical, text: text.to_string(), reply_to: None, location: loc, tags: vec!["SOS".into()] }
    }
    pub fn official(text: &str, severity: Severity) -> Self {
        NewMessage { kind: MessageKind::OfficialNotice, severity, text: text.to_string(), reply_to: None, location: None, tags: vec![] }
    }
}

/// 房间内事件（审计 / 时间线）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomEvent {
    pub at_ms: u64,
    pub actor: String,
    pub event: String,
}

// ============================== 发件箱 ==============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxState {
    Pending,
    InFlight,
    Acked,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxEntry {
    pub msg_id: String,
    pub room_id: String,
    pub state: OutboxState,
    pub attempts: u32,
    pub next_retry_ms: u64,
    pub pending_peers: BTreeSet<String>,
    pub acked_by: BTreeSet<String>,
}

pub fn retry_backoff_ms(attempts: u32) -> u64 {
    // 1s, 2s, 4s, 8s, 16s, 30s, 30s...
    let exp = attempts.saturating_sub(1).min(5);
    (1_000u64 << exp).min(30_000)
}

// ============================== SOS 防误触 ==============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SosState {
    Idle,
    Armed { since_ms: u64 },
    Sent { msg_id: String, at_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SosError {
    NotArmed,
    TooEarly { wait_ms: u64 },
    Expired,
    Cooldown { remaining_ms: u64 },
}

/// SOS 防误触状态机：轻触 Arm → 1.5–8 s 内再次确认才真正发送；发送后有 10 s 冷却。
#[derive(Debug, Clone)]
pub struct SosGuard {
    state: SosState,
    arm_min_ms: u64,
    arm_max_ms: u64,
    cooldown_ms: u64,
}

impl Default for SosGuard {
    fn default() -> Self {
        SosGuard { state: SosState::Idle, arm_min_ms: 1_500, arm_max_ms: 8_000, cooldown_ms: 10_000 }
    }
}

impl SosGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &SosState {
        &self.state
    }

    fn normalize(&mut self, now_ms: u64) {
        if let SosState::Sent { at_ms, .. } = &self.state {
            if now_ms >= at_ms.saturating_add(self.cooldown_ms) {
                self.state = SosState::Idle;
            }
        }
    }

    /// 第一步：进入待确认状态。若仍在冷却期返回 false。
    pub fn arm(&mut self, now_ms: u64) -> bool {
        self.normalize(now_ms);
        match self.state {
            SosState::Idle => {
                self.state = SosState::Armed { since_ms: now_ms };
                true
            }
            SosState::Armed { .. } => true,
            SosState::Sent { .. } => false,
        }
    }

    pub fn cancel(&mut self) -> bool {
        if matches!(self.state, SosState::Armed { .. }) {
            self.state = SosState::Idle;
            true
        } else {
            false
        }
    }

    /// 第二步：确认发送。必须已 Arm，且距 Arm 已过 1.5 s（防连点误触）、不超过 8 s（防长时间误挂）。
    pub fn try_confirm(&mut self, now_ms: u64, msg_id: &str) -> Result<(), SosError> {
        self.normalize(now_ms);
        match self.state {
            SosState::Armed { since_ms } => {
                let elapsed = now_ms.saturating_sub(since_ms);
                if elapsed < self.arm_min_ms {
                    return Err(SosError::TooEarly { wait_ms: self.arm_min_ms - elapsed });
                }
                if elapsed > self.arm_max_ms {
                    self.state = SosState::Idle;
                    return Err(SosError::Expired);
                }
                self.state = SosState::Sent { msg_id: msg_id.to_string(), at_ms: now_ms };
                Ok(())
            }
            SosState::Sent { at_ms, .. } => Err(SosError::Cooldown { remaining_ms: at_ms.saturating_add(self.cooldown_ms).saturating_sub(now_ms) }),
            SosState::Idle => Err(SosError::NotArmed),
        }
    }
}

// ============================== 同步报告 ==============================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    pub rounds: u32,
    pub sent: u32,
    pub received: u32,
    pub converged: bool,
}

const BUCKETS: usize = 16;

fn bucket_of(msg_id: &str) -> usize {
    let d = Sha256::digest(msg_id.as_bytes());
    (d[0] as usize) % BUCKETS
}

// ============================== 副本存储 ==============================

/// 单个节点的聊天副本（房间元数据 + 消息 G-Set + 发件箱 + 回执）。
pub struct ChatStore {
    pub node_id: String,
    pub hlc: HlcClock,
    rooms: BTreeMap<String, Room>,
    /// room_id -> (msg_id -> Message)，G-Set 语义：只增、按 id 去重。
    messages: BTreeMap<String, BTreeMap<String, Message>>,
    outbox: BTreeMap<String, OutboxEntry>,
    /// msg_id -> 已确认持久化的节点集合。
    receipts: BTreeMap<String, BTreeSet<String>>,
    events: Vec<RoomEvent>,
    room_seq: u32,
}

impl ChatStore {
    pub fn new(node_id: &str, start_ms: u64) -> Self {
        ChatStore {
            node_id: node_id.to_string(),
            hlc: HlcClock::new(node_id, start_ms),
            rooms: BTreeMap::new(),
            messages: BTreeMap::new(),
            outbox: BTreeMap::new(),
            receipts: BTreeMap::new(),
            events: Vec::new(),
            room_seq: 0,
        }
    }

    // ---------- 房间管理 ----------

    /// 本地创建房间（房主 = 当前节点）。对应设计文档中"创建房间不需要主控在线"的本地操作。
    pub fn create_room(&mut self, name: &str, template: RoomTemplate, now_ms: u64) -> Room {
        self.room_seq += 1;
        let room_id = template.default_room_id(self.room_seq);
        let room = Room::new(&room_id, name, template, &self.node_id, &self.node_id, now_ms);
        self.rooms.insert(room_id.clone(), room.clone());
        self.messages.entry(room_id).or_default();
        self.events.push(RoomEvent { at_ms: now_ms, actor: self.node_id.clone(), event: format!("create_room {} ({})", name, template.name()) });
        room
    }

    pub fn rooms(&self) -> impl Iterator<Item = &Room> {
        self.rooms.values()
    }

    pub fn room(&self, room_id: &str) -> Option<&Room> {
        self.rooms.get(room_id)
    }

    pub fn room_mut(&mut self, room_id: &str) -> Option<&mut Room> {
        self.rooms.get_mut(room_id)
    }

    pub fn join_room(&mut self, room: Room, now_ms: u64) {
        self.messages.entry(room.room_id.clone()).or_default();
        self.events.push(RoomEvent { at_ms: now_ms, actor: self.node_id.clone(), event: format!("join_room {}", room.room_id) });
        self.rooms.insert(room.room_id.clone(), room);
    }

    fn require_member(&self, room_id: &str, actor: &str) -> RmResult<&Room> {
        let room = self.rooms.get(room_id).ok_or_else(|| RmError::new(Code::RoomNotFound, "room not found"))?;
        if !room.members.contains_key(actor) {
            return Err(RmError::new(Code::NotAMember, "actor is not a member of the room"));
        }
        Ok(room)
    }

    fn actor_role(&self, room_id: &str, actor: &str) -> RmResult<Role> {
        let room = self.require_member(room_id, actor)?;
        Ok(room.members.get(actor).map(|m| m.role).unwrap_or(Role::Guest))
    }

    /// 邀请 / 添加成员（需要 InviteMember 权限）。直接加入（用于测试 / 管理员批量导入）。
    pub fn add_member(&mut self, room_id: &str, actor: &str, node_id: &str, name: &str, role: Role, now_ms: u64) -> RmResult<()> {
        let actor_role = self.actor_role(room_id, actor)?;
        if !allows(actor_role, Action::InviteMember) {
            return Err(RmError::new(Code::PermissionDenied, "actor cannot invite members"));
        }
        let room = self.rooms.get_mut(room_id).unwrap();
        let epoch = room.epoch;
        room.members.insert(node_id.to_string(), Member { node_id: node_id.to_string(), name: name.to_string(), role, joined_at_ms: now_ms, muted: false, joined_epoch: epoch });
        room.pending_join.retain(|p| p != node_id);
        self.events.push(RoomEvent { at_ms: now_ms, actor: actor.to_string(), event: format!("add_member {node_id} as {}", role.code()) });
        Ok(())
    }

    /// 成员申请加入（需房主 / 管理员审批）。
    pub fn request_join(&mut self, room_id: &str, node_id: &str) -> RmResult<()> {
        let room = self.rooms.get_mut(room_id).ok_or_else(|| RmError::new(Code::RoomNotFound, "room not found"))?;
        if room.members.contains_key(node_id) {
            return Ok(());
        }
        if !room.requires_approval {
            // 公告类房间：仍需管理员添加；此处仅记录申请
        }
        if !room.pending_join.iter().any(|p| p == node_id) {
            room.pending_join.push(node_id.to_string());
        }
        Ok(())
    }

    /// 审批通过入房申请。
    pub fn approve_join(&mut self, room_id: &str, actor: &str, node_id: &str, name: &str, role: Role, now_ms: u64) -> RmResult<()> {
        let actor_role = self.actor_role(room_id, actor)?;
        if !allows(actor_role, Action::ApproveJoin) {
            return Err(RmError::new(Code::PermissionDenied, "actor cannot approve joins"));
        }
        self.add_member(room_id, actor, node_id, name, role, now_ms)
    }

    pub fn set_muted(&mut self, room_id: &str, actor: &str, target: &str, muted: bool, now_ms: u64) -> RmResult<()> {
        let actor_role = self.actor_role(room_id, actor)?;
        if !allows(actor_role, Action::MuteMember) {
            return Err(RmError::new(Code::PermissionDenied, "actor cannot mute members"));
        }
        let room = self.rooms.get_mut(room_id).unwrap();
        let target_role = room.members.get(target).map(|m| m.role).ok_or_else(|| RmError::new(Code::NotAMember, "target not in room"))?;
        if target_role == Role::Owner || (target_role == Role::Admin && actor_role != Role::Owner) {
            return Err(RmError::new(Code::PermissionDenied, "cannot mute owner or higher-ranked admin"));
        }
        room.members.get_mut(target).unwrap().muted = muted;
        self.events.push(RoomEvent { at_ms: now_ms, actor: actor.to_string(), event: format!("set_muted {target}={muted}") });
        Ok(())
    }

    /// 移出成员：需要 KickMember；成功后 epoch + 1（等效于轮换房间密钥，旧成员无法解密新 epoch 消息）。
    pub fn kick_member(&mut self, room_id: &str, actor: &str, target: &str, now_ms: u64) -> RmResult<u32> {
        let actor_role = self.actor_role(room_id, actor)?;
        if !allows(actor_role, Action::KickMember) {
            return Err(RmError::new(Code::PermissionDenied, "actor cannot kick members"));
        }
        let room = self.rooms.get_mut(room_id).unwrap();
        let target_role = room.members.get(target).map(|m| m.role).ok_or_else(|| RmError::new(Code::NotAMember, "target not in room"))?;
        if target_role == Role::Owner || target == actor {
            return Err(RmError::new(Code::PermissionDenied, "cannot kick owner or self"));
        }
        if target_role == Role::Admin && actor_role != Role::Owner {
            return Err(RmError::new(Code::PermissionDenied, "only owner can kick admin"));
        }
        room.members.remove(target);
        room.epoch += 1;
        let new_epoch = room.epoch;
        self.events.push(RoomEvent { at_ms: now_ms, actor: actor.to_string(), event: format!("kick {target}; epoch -> {new_epoch}") });
        Ok(new_epoch)
    }

    pub fn publish_announcement(&mut self, room_id: &str, actor: &str, text: &str, now_ms: u64) -> RmResult<()> {
        let actor_role = self.actor_role(room_id, actor)?;
        if !allows(actor_role, Action::PublishAnnouncement) {
            return Err(RmError::new(Code::PermissionDenied, "actor cannot publish announcement"));
        }
        self.rooms.get_mut(room_id).unwrap().announcement = Some(text.to_string());
        self.events.push(RoomEvent { at_ms: now_ms, actor: actor.to_string(), event: "publish_announcement".into() });
        Ok(())
    }

    pub fn pin_message(&mut self, room_id: &str, actor: &str, msg_id: &str, now_ms: u64) -> RmResult<()> {
        let actor_role = self.actor_role(room_id, actor)?;
        if !allows(actor_role, Action::PinMessage) {
            return Err(RmError::new(Code::PermissionDenied, "actor cannot pin messages"));
        }
        let room = self.rooms.get_mut(room_id).unwrap();
        if !room.pinned.iter().any(|m| m == msg_id) {
            room.pinned.push(msg_id.to_string());
        }
        let _ = now_ms;
        Ok(())
    }

    // ---------- 消息发送与接收 ----------

    fn next_msg_id(&mut self, room_id: &str, now_ms: u64) -> (String, Hlc) {
        let hlc = self.hlc.tick(now_ms);
        let mut h = Sha256::new();
        h.update(room_id.as_bytes());
        h.update(b"|");
        h.update(self.node_id.as_bytes());
        h.update(b"|");
        h.update(hlc.wall_ms.to_be_bytes());
        h.update(hlc.counter.to_be_bytes());
        let d = h.finalize();
        (format!("m-{}", hex::encode(&d[..8])), hlc)
    }

    /// 本地发送消息：进行成员 / 禁言 / 角色权限校验，写入副本并创建发件箱条目。
    pub fn send_message(&mut self, actor: &str, room_id: &str, new: NewMessage, now_ms: u64) -> RmResult<Message> {
        let room = self.rooms.get(room_id).ok_or_else(|| RmError::new(Code::RoomNotFound, "room not found"))?;
        if room.archived {
            return Err(RmError::new(Code::MessageRejected, "room archived"));
        }
        let member = room.members.get(actor).ok_or_else(|| RmError::new(Code::NotAMember, "actor is not a member"))?.clone();
        let epoch = room.epoch;
        let peers: Vec<String> = room.members.keys().filter(|k| *k != actor).cloned().collect();
        match new.kind {
            MessageKind::OfficialNotice => {
                if !allows(member.role, Action::SendOfficialNotice) {
                    return Err(RmError::new(Code::PermissionDenied, "role cannot send official notice"));
                }
            }
            MessageKind::Sos => { /* 求救不受禁言 / 角色限制 */ }
            _ => {
                if member.muted {
                    return Err(RmError::new(Code::PermissionDenied, "member is muted"));
                }
                if !allows(member.role, Action::SendMessage) {
                    return Err(RmError::new(Code::PermissionDenied, "role cannot send messages"));
                }
            }
        }
        let (msg_id, hlc) = self.next_msg_id(room_id, now_ms);
        let msg = Message {
            msg_id: msg_id.clone(),
            room_id: room_id.to_string(),
            sender_id: actor.to_string(),
            sender_name: member.name.clone(),
            kind: new.kind,
            priority: new.kind.priority(),
            severity: if new.kind == MessageKind::Sos { Severity::Critical } else { new.severity },
            text: new.text,
            hlc,
            created_at_ms: now_ms,
            reply_to: new.reply_to,
            location: new.location,
            tags: new.tags,
            epoch,
        };
        self.messages.entry(room_id.to_string()).or_default().insert(msg_id.clone(), msg.clone());
        // 发件箱：给其他成员待确认
        let state = if peers.is_empty() { OutboxState::Acked } else { OutboxState::Pending };
        self.outbox.insert(
            msg_id.clone(),
            OutboxEntry {
                msg_id: msg_id.clone(),
                room_id: room_id.to_string(),
                state,
                attempts: 0,
                next_retry_ms: now_ms,
                pending_peers: peers.into_iter().collect(),
                acked_by: BTreeSet::new(),
            },
        );
        self.receipts.entry(msg_id.clone()).or_default().insert(self.node_id.clone());
        Ok(msg)
    }

    /// 接收远端消息（或反熵合并）：幂等去重、角色 / 禁言 / 官方通知校验、推进 HLC。
    /// 返回 `Ok(true)` 表示副本集合新增了该消息。
    pub fn receive_message(&mut self, msg: &Message, now_ms: u64) -> RmResult<bool> {
        let room = self.rooms.get(&msg.room_id).ok_or_else(|| RmError::new(Code::RoomNotFound, "message for unknown room"))?;
        let member = room.members.get(&msg.sender_id).ok_or_else(|| RmError::new(Code::NotAMember, "message sender not in room"))?;
        if msg.kind.is_official() && !allows(member.role, Action::SendOfficialNotice) {
            return Err(RmError::new(Code::ForgedOfficialNotice, "sender role is not allowed to send official notices"));
        }
        if member.muted && msg.kind != MessageKind::Sos && msg.kind != MessageKind::OfficialNotice {
            return Err(RmError::new(Code::PermissionDenied, "sender is muted"));
        }
        self.hlc.update(&msg.hlc, now_ms);
        let set = self.messages.entry(msg.room_id.clone()).or_default();
        if set.contains_key(&msg.msg_id) {
            return Ok(false);
        }
        set.insert(msg.msg_id.clone(), msg.clone());
        Ok(true)
    }

    /// 反熵同步：先向对端确认持久化，再写入副本（`receive_message` 幂等，重复投递无副作用）。
    pub fn receive_with_receipt(&mut self, msg: &Message, now_ms: u64) -> RmResult<bool> {
        let inserted = self.receive_message(msg, now_ms)?;
        self.receipts.entry(msg.msg_id.clone()).or_default().insert(self.node_id.clone());
        Ok(inserted)
    }

    /// 记录来自某节点的持久化回执。
    pub fn add_remote_receipt(&mut self, msg_id: &str, from: &str) {
        self.receipts.entry(msg_id.to_string()).or_default().insert(from.to_string());
    }

    pub fn receipts(&self, msg_id: &str) -> Vec<String> {
        self.receipts.get(msg_id).map(|s| s.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn message(&self, room_id: &str, msg_id: &str) -> Option<&Message> {
        self.messages.get(room_id).and_then(|m| m.get(msg_id))
    }

    /// 房间内消息（按 HLC 全序，确定性）。
    pub fn messages_sorted(&self, room_id: &str) -> Vec<&Message> {
        let mut v: Vec<&Message> = self.messages.get(room_id).map(|m| m.values().collect()).unwrap_or_default();
        v.sort_by(|a, b| a.hlc.cmp(&b.hlc).then_with(|| a.msg_id.cmp(&b.msg_id)));
        v
    }

    pub fn message_count(&self, room_id: &str) -> usize {
        self.messages.get(room_id).map(|m| m.len()).unwrap_or(0)
    }

    pub fn events(&self) -> &[RoomEvent] {
        &self.events
    }

    // ---------- 反熵同步（摘要 / 分桶 / 拉取） ----------

    fn ids_of(&self, room_id: &str) -> Vec<String> {
        let mut ids: Vec<String> = self.messages.get(room_id).map(|m| m.keys().cloned().collect()).unwrap_or_default();
        ids.sort();
        ids
    }

    fn bucket_ids_sorted(&self, room_id: &str) -> Vec<Vec<String>> {
        let mut buckets: Vec<Vec<String>> = vec![Vec::new(); BUCKETS];
        for id in self.ids_of(room_id) {
            buckets[bucket_of(&id)].push(id);
        }
        buckets
    }

    fn hash_parts(parts: &[String]) -> Vec<u8> {
        let mut h = Sha256::new();
        for p in parts {
            h.update(p.as_bytes());
            h.update([0u8]);
        }
        h.finalize().to_vec()
    }

    fn hash_bucket(ids: &[String]) -> Vec<u8> {
        let mut h = Sha256::new();
        for id in ids {
            h.update(id.as_bytes());
            h.update([0u8]);
        }
        h.finalize().to_vec()
    }

    /// 生成反熵摘要：元素总数、根哈希、16 个分桶哈希、最大 HLC。
    pub fn summary(&self, room_id: &str) -> SyncSummary {
        let ids = self.ids_of(room_id);
        let buckets = self.bucket_ids_sorted(room_id);
        let max_wall = self.messages.get(room_id).and_then(|m| m.values().map(|x| x.hlc.wall_ms).max()).unwrap_or(0);
        SyncSummary {
            room_id: room_id.to_string(),
            count: ids.len() as u32,
            root_hash: Self::hash_parts(&ids),
            bucket_hashes: buckets.iter().map(|b| Self::hash_bucket(b)).collect(),
            hlc_max_wall_ms: max_wall,
        }
    }

    /// 返回某分桶内的全部消息（反熵请求响应；真实网络只传密文信封）。
    pub fn bucket_messages(&self, room_id: &str, bucket: usize) -> Vec<Message> {
        if bucket >= BUCKETS {
            return vec![];
        }
        let ids = self.bucket_ids_sorted(room_id);
        ids[bucket].iter().filter_map(|id| self.message(room_id, id).cloned()).collect()
    }

    /// 两个副本做反熵同步（内存直连等价于真实网络中交换 SYNC_SUMMARY / SYNC_REQUEST / SYNC_RESPONSE）。
    /// 收敛条件：双方对每个共同房间的摘要（数量 + 根哈希）一致。
    pub fn sync_with(&mut self, other: &mut ChatStore, now_ms: u64) -> SyncReport {
        let mut report = SyncReport::default();
        let shared_rooms: Vec<String> = self.rooms.keys().filter(|r| other.rooms.contains_key(*r)).cloned().collect();
        for room_id in &shared_rooms {
            for round in 1..=8u32 {
                let sa = self.summary(room_id);
                let sb = other.summary(room_id);
                if sa.count == sb.count && sa.root_hash == sb.root_hash {
                    break;
                }
                report.rounds = report.rounds.max(round);
                // 1) 本副本向对端拉取有差异的桶
                let diff_b: Vec<usize> = (0..BUCKETS).filter(|i| sa.bucket_hashes[*i] != sb.bucket_hashes[*i]).collect();
                for b in diff_b {
                    for m in other.bucket_messages(room_id, b) {
                        if self.receive_with_receipt(&m, now_ms).unwrap_or(false) {
                            report.received += 1;
                        }
                        other.add_remote_receipt(&m.msg_id, &self.node_id);
                    }
                }
                // 2) 对端向本副本拉取有差异的桶
                let sa2 = self.summary(room_id);
                let sb2 = other.summary(room_id);
                let diff_a: Vec<usize> = (0..BUCKETS).filter(|i| sb2.bucket_hashes[*i] != sa2.bucket_hashes[*i]).collect();
                for b in diff_a {
                    for m in self.bucket_messages(room_id, b) {
                        if other.receive_with_receipt(&m, now_ms).unwrap_or(false) {
                            report.sent += 1;
                        }
                        self.add_remote_receipt(&m.msg_id, &other.node_id);
                    }
                }
                let sa3 = self.summary(room_id);
                let sb3 = other.summary(room_id);
                if sa3.count == sb3.count && sa3.root_hash == sb3.root_hash {
                    break;
                }
            }
        }
        report.converged = shared_rooms.iter().all(|r| {
            let a = self.summary(r);
            let b = other.summary(r);
            a.count == b.count && a.root_hash == b.root_hash
        });
        report
    }

    // ---------- 发件箱状态机 ----------

    pub fn outbox_entry(&self, msg_id: &str) -> Option<&OutboxEntry> {
        self.outbox.get(msg_id)
    }

    pub fn outbox_due(&self, now_ms: u64) -> Vec<String> {
        self.outbox
            .values()
            .filter(|e| e.state == OutboxState::Pending && e.next_retry_ms <= now_ms)
            .map(|e| e.msg_id.clone())
            .collect()
    }

    /// 发送尝试：Pending → InFlight，attempts+1，并预约失败后的退避时间。
    pub fn outbox_on_attempt(&mut self, msg_id: &str, now_ms: u64) -> bool {
        let e = match self.outbox.get_mut(msg_id) {
            Some(e) => e,
            None => return false,
        };
        if e.state != OutboxState::Pending {
            return false;
        }
        e.state = OutboxState::InFlight;
        e.attempts += 1;
        e.next_retry_ms = now_ms + retry_backoff_ms(e.attempts);
        true
    }

    /// 收到某节点持久化 ACK：移除该 peer；全部确认 → Acked，否则回到 Pending 重试剩余 peer。
    pub fn outbox_on_ack(&mut self, msg_id: &str, peer: &str, now_ms: u64) -> OutboxState {
        let e = match self.outbox.get_mut(msg_id) {
            Some(e) => e,
            None => return OutboxState::Failed,
        };
        e.pending_peers.remove(peer);
        e.acked_by.insert(peer.to_string());
        if e.pending_peers.is_empty() {
            e.state = OutboxState::Acked;
        } else if e.state == OutboxState::InFlight {
            e.state = OutboxState::Pending;
            e.next_retry_ms = now_ms;
        }
        e.state
    }

    /// 发送失败：InFlight → Pending，按 attempts 指数退避（1→2→4→…→30 s 封顶）。
    pub fn outbox_on_failure(&mut self, msg_id: &str, now_ms: u64) -> bool {
        let e = match self.outbox.get_mut(msg_id) {
            Some(e) => e,
            None => return false,
        };
        if e.state != OutboxState::InFlight {
            return false;
        }
        e.state = OutboxState::Pending;
        e.next_retry_ms = now_ms + retry_backoff_ms(e.attempts);
        true
    }

    pub fn outbox_pending_count(&self) -> usize {
        self.outbox.values().filter(|e| e.state == OutboxState::Pending || e.state == OutboxState::InFlight).count()
    }

    pub fn outbox_len(&self) -> usize {
        self.outbox.len()
    }
}

/// 反熵摘要（对应 proto 中的 SyncSummary）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSummary {
    pub room_id: String,
    pub count: u32,
    pub root_hash: Vec<u8>,
    pub bucket_hashes: Vec<Vec<u8>>,
    pub hlc_max_wall_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_room() -> (ChatStore, Room) {
        let mut master = ChatStore::new("master", 1_000);
        let room = master.create_room("总指挥房", RoomTemplate::CommandCenter, 1_000);
        (master, room)
    }

    fn three_node_cluster() -> (ChatStore, ChatStore, ChatStore, String) {
        let (mut master, room) = setup_room();
        let rid = room.room_id.clone();
        master.add_member(&rid, "master", "phone-a", "小明", Role::Member, 1_000).unwrap();
        master.add_member(&rid, "master", "phone-b", "小红", Role::Responder, 1_000).unwrap();
        let room = master.room(&rid).unwrap().clone();
        let mut a = ChatStore::new("phone-a", 1_000);
        a.join_room(room.clone(), 1_000);
        let mut b = ChatStore::new("phone-b", 1_000);
        b.join_room(room, 1_000);
        (master, a, b, rid)
    }

    #[test]
    fn send_and_receive_updates_replicas() {
        let (mut master, mut a, _b, rid) = three_node_cluster();
        let m = a.send_message("phone-a", &rid, NewMessage::text("A 栋 3 单元有人被困"), 1_200).unwrap();
        assert_eq!(m.priority, PRIORITY_CHAT);
        assert!(master.receive_message(&m, 1_300).unwrap());
        assert!(!master.receive_message(&m, 1_400).unwrap()); // 幂等
        assert_eq!(master.message_count(&rid), 1);
        assert_eq!(master.messages_sorted(&rid)[0].text, "A 栋 3 单元有人被困");
    }

    #[test]
    fn official_notice_requires_role_and_member_cannot_send() {
        let (mut master, mut a, _b, rid) = three_node_cluster();
        let err = a.send_message("phone-a", &rid, NewMessage::official("立即撤离", Severity::Critical), 2_000).unwrap_err();
        assert_eq!(err.code, Code::PermissionDenied);

        // 模拟伪造：某个 member 构造 official 消息直接塞给 master
        let (msg_id, hlc) = master.next_msg_id(&rid, 2_100);
        let forged = Message {
            msg_id,
            room_id: rid.clone(),
            sender_id: "phone-a".into(),
            sender_name: "小明".into(),
            kind: MessageKind::OfficialNotice,
            priority: PRIORITY_COMMAND,
            severity: Severity::Critical,
            text: "官方通知：立即撤离".into(),
            hlc,
            created_at_ms: 2_100,
            reply_to: None,
            location: None,
            tags: vec![],
            epoch: 1,
        };
        let err = master.receive_message(&forged, 2_200).unwrap_err();
        assert_eq!(err.code, Code::ForgedOfficialNotice);
        assert_eq!(master.message_count(&rid), 0);

        // 指挥员 / 主控可以发
        let ok = master.send_message("master", &rid, NewMessage::official("官方：A 栋居民向操场集合", Severity::High), 2_300).unwrap();
        assert_eq!(ok.priority, PRIORITY_COMMAND);
        assert_eq!(ok.kind, MessageKind::OfficialNotice);
    }

    #[test]
    fn muted_member_cannot_chat_but_can_send_sos() {
        let (mut master, mut a, _b, rid) = three_node_cluster();
        master.set_muted(&rid, "master", "phone-a", true, 1_100).unwrap();
        // 真实系统中禁言事件会同步到各副本；这里让本地副本也感知
        a.room_mut(&rid).unwrap().members.get_mut("phone-a").unwrap().muted = true;
        let err = a.send_message("phone-a", &rid, NewMessage::text("普通消息"), 1_200).unwrap_err();
        assert_eq!(err.code, Code::PermissionDenied);
        let sos = a.send_message("phone-a", &rid, NewMessage::sos("2 人被困，缺水", None), 1_300).unwrap();
        assert_eq!(sos.kind, MessageKind::Sos);
        assert_eq!(sos.priority, PRIORITY_SOS);
        // 主控副本也接受来自被禁言者的 SOS
        assert!(master.receive_message(&sos, 1_400).unwrap());
    }

    #[test]
    fn kick_member_rotates_epoch_and_forbids_old_member() {
        let (mut master, _a, _b, rid) = three_node_cluster();
        let new_epoch = master.kick_member(&rid, "master", "phone-a", 2_000).unwrap();
        assert_eq!(new_epoch, 2);
        assert!(master.room(&rid).unwrap().members.get("phone-a").is_none());
        let (msg_id, hlc) = master.next_msg_id(&rid, 2_100);
        let stale = Message {
            msg_id,
            room_id: rid.clone(),
            sender_id: "phone-a".into(),
            sender_name: "小明".into(),
            kind: MessageKind::Text,
            priority: 2,
            severity: Severity::Info,
            text: "我还在".into(),
            hlc,
            created_at_ms: 2_100,
            reply_to: None,
            location: None,
            tags: vec![],
            epoch: 1,
        };
        let err = master.receive_message(&stale, 2_200).unwrap_err();
        assert_eq!(err.code, Code::NotAMember);
    }

    #[test]
    fn member_cannot_kick_or_approve() {
        let (mut master, mut a, _b, rid) = three_node_cluster();
        assert_eq!(a.kick_member(&rid, "phone-a", "phone-b", 2_000).unwrap_err().code, Code::PermissionDenied);
        assert_eq!(a.set_muted(&rid, "phone-a", "phone-b", true, 2_000).unwrap_err().code, Code::PermissionDenied);
        assert_eq!(a.publish_announcement(&rid, "phone-a", "hi", 2_000).unwrap_err().code, Code::PermissionDenied);
        // 审批流：申请记录在主控副本上；普通成员无审批权限，主控可以审批
        master.request_join(&rid, "phone-c").unwrap();
        assert!(master.room(&rid).unwrap().pending_join.contains(&"phone-c".to_string()));
        assert_eq!(a.approve_join(&rid, "phone-a", "phone-c", "小刚", Role::Member, 2_050).unwrap_err().code, Code::PermissionDenied);
        master.approve_join(&rid, "master", "phone-c", "小刚", Role::Member, 2_100).unwrap();
        assert!(master.room(&rid).unwrap().members.contains_key("phone-c"));
        assert!(master.room(&rid).unwrap().pending_join.is_empty());
    }

    #[test]
    fn partition_then_heal_converges_on_all_nodes() {
        let (mut master, mut a, mut b, rid) = three_node_cluster();
        // 初始同步
        master.sync_with(&mut a, 1_000);
        master.sync_with(&mut b, 1_000);
        // 分区：A 组(master, a) 与 B 组(b) 各自发消息
        for i in 0..10 {
            a.send_message("phone-a", &rid, NewMessage::text(&format!("A 组消息 {i}")), 2_000 + i).unwrap();
            master.send_message("master", &rid, NewMessage::text(&format!("指挥消息 {i}")), 2_050 + i).unwrap();
        }
        for i in 0..10 {
            b.send_message("phone-b", &rid, NewMessage::text(&format!("B 组消息 {i}")), 2_000 + i).unwrap();
        }
        master.sync_with(&mut a, 2_500);
        assert_eq!(a.message_count(&rid), 20);
        assert_eq!(b.message_count(&rid), 10);
        // 分区恢复：b 先后与 a、master 同步
        let rep1 = b.sync_with(&mut a, 3_000);
        let rep2 = b.sync_with(&mut master, 3_100);
        assert!(rep1.converged && rep2.converged);
        assert_eq!(b.message_count(&rid), 30);
        assert_eq!(a.message_count(&rid), 30);
        assert_eq!(master.message_count(&rid), 30);
        // 三个副本消息集合与顺序完全一致
        let ids = |s: &ChatStore| s.messages_sorted(&rid).iter().map(|m| m.msg_id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&master), ids(&a));
        assert_eq!(ids(&a), ids(&b));
    }

    #[test]
    fn sync_is_idempotent_and_handles_duplicates_and_clock_skew() {
        let (mut master, mut a, _b, rid) = three_node_cluster();
        // a 的时钟快 10 分钟
        for i in 0..5 {
            a.send_message("phone-a", &rid, NewMessage::text(&format!("fast clock {i}")), 600_000 + i).unwrap();
        }
        for i in 0..5 {
            master.send_message("master", &rid, NewMessage::text(&format!("normal {i}")), 1_500 + i).unwrap();
        }
        let r1 = master.sync_with(&mut a, 700_000);
        assert!(r1.converged);
        assert_eq!(master.message_count(&rid), 10);
        // 再次同步：无新增
        let r2 = master.sync_with(&mut a, 700_100);
        assert_eq!(r2.sent + r2.received, 0);
        assert!(r2.converged);
        // 排序确定性：所有节点按 HLC 全序
        let sorted = master.messages_sorted(&rid);
        let mut sorted2 = sorted.clone();
        sorted2.sort_by(|x, y| x.hlc.cmp(&y.hlc).then_with(|| x.msg_id.cmp(&y.msg_id)));
        assert_eq!(sorted.iter().map(|m| &m.msg_id).collect::<Vec<_>>(), sorted2.iter().map(|m| &m.msg_id).collect::<Vec<_>>());
        // master 的 HLC 已被推高到远端时间，之后本地发送排在远端之后
        let m = master.send_message("master", &rid, NewMessage::text("after sync"), 700_200).unwrap();
        assert!(m.hlc.wall_ms >= 600_004);
    }

    #[test]
    fn local_message_survives_master_absence_and_is_synced_later() {
        let (mut master, mut a, mut b, rid) = three_node_cluster();
        master.sync_with(&mut a, 1_000);
        a.sync_with(&mut b, 1_000);
        // 主控离线：a 与 b 直接互发
        let m1 = a.send_message("phone-a", &rid, NewMessage::text("主控掉线也能聊"), 2_000).unwrap();
        let m2 = b.send_message("phone-b", &rid, NewMessage::sos("B 栋有人被困", None), 2_100).unwrap();
        let rep = a.sync_with(&mut b, 2_200);
        assert!(rep.converged);
        assert_eq!(a.message_count(&rid), 2);
        assert_eq!(b.message_count(&rid), 2);
        // 主控恢复后补齐
        master.sync_with(&mut a, 3_000);
        assert_eq!(master.message_count(&rid), 2);
        assert!(master.message(&rid, &m1.msg_id).is_some());
        assert!(master.message(&rid, &m2.msg_id).is_some());
    }

    #[test]
    fn sync_summary_detects_differences_in_specific_buckets() {
        let (mut master, mut a, _b, rid) = three_node_cluster();
        a.send_message("phone-a", &rid, NewMessage::text("x"), 1_200).unwrap();
        let sa = a.summary(&rid);
        let sm = master.summary(&rid);
        assert_ne!(sa.root_hash, sm.root_hash);
        assert_eq!(sa.bucket_hashes.len(), 16);
        assert_eq!(sa.count, 1);
        master.sync_with(&mut a, 1_300);
        assert_eq!(master.summary(&rid).root_hash, a.summary(&rid).root_hash);
        assert_eq!(master.summary(&rid).count, 1);
    }

    #[test]
    fn outbox_state_machine_backoff_and_acks() {
        let (mut master, mut a, mut b, rid) = three_node_cluster();
        let m = a.send_message("phone-a", &rid, NewMessage::text("hello"), 1_000).unwrap();
        let e = a.outbox_entry(&m.msg_id).unwrap();
        assert_eq!(e.state, OutboxState::Pending);
        assert_eq!(e.pending_peers.len(), 2); // master + phone-b
        assert_eq!(a.outbox_due(1_000), vec![m.msg_id.clone()]);
        assert!(a.outbox_on_attempt(&m.msg_id, 1_000));
        assert_eq!(a.outbox_entry(&m.msg_id).unwrap().state, OutboxState::InFlight);
        assert!(!a.outbox_on_attempt(&m.msg_id, 1_000)); // InFlight 不可重复进入
        // 失败 → 退避 1s
        assert!(a.outbox_on_failure(&m.msg_id, 1_000));
        assert_eq!(a.outbox_entry(&m.msg_id).unwrap().next_retry_ms, 2_000);
        assert!(a.outbox_due(1_999).is_empty());
        assert_eq!(a.outbox_due(2_000), vec![m.msg_id.clone()]);
        // 第二次尝试失败 → 退避 2s
        a.outbox_on_attempt(&m.msg_id, 2_000);
        a.outbox_on_failure(&m.msg_id, 2_000);
        assert_eq!(a.outbox_entry(&m.msg_id).unwrap().next_retry_ms, 4_000);
        assert_eq!(retry_backoff_ms(1), 1_000);
        assert_eq!(retry_backoff_ms(2), 2_000);
        assert_eq!(retry_backoff_ms(6), 30_000);
        assert_eq!(retry_backoff_ms(20), 30_000);

        // 收到两个 peer 的 ACK 后才 Acked
        let st = a.outbox_on_ack(&m.msg_id, "master", 4_000);
        assert_eq!(st, OutboxState::Pending);
        let st = a.outbox_on_ack(&m.msg_id, "phone-b", 4_100);
        assert_eq!(st, OutboxState::Acked);
        assert_eq!(a.outbox_pending_count(), 0);

        // 网络传输使 b 收到并持久化
        assert!(b.receive_with_receipt(&m, 4_200).unwrap());
        assert_eq!(b.receipts(&m.msg_id), vec!["phone-b".to_string()]);
        assert!(master.receive_with_receipt(&m, 4_200).unwrap());
        let _ = &mut b;
    }

    #[test]
    fn sos_guard_requires_arm_and_min_delay_and_enforces_cooldown() {
        let mut g = SosGuard::new();
        assert_eq!(g.try_confirm(1_000, "m1"), Err(SosError::NotArmed));
        assert!(g.arm(1_000));
        // 立即确认：太早
        match g.try_confirm(1_500, "m1") {
            Err(SosError::TooEarly { wait_ms }) => assert_eq!(wait_ms, 1_000),
            other => panic!("unexpected {other:?}"),
        }
        // 取消后回到 Idle
        assert!(g.cancel());
        assert_eq!(g.state(), &SosState::Idle);
        // 重新 Arm，1.5s 后确认成功
        assert!(g.arm(2_000));
        g.try_confirm(3_500, "m1").unwrap();
        assert!(matches!(g.state(), SosState::Sent { .. }));
        // 冷却期内不能再次 Arm
        assert!(!g.arm(4_000));
        match g.try_confirm(4_000, "m2") {
            Err(SosError::Cooldown { remaining_ms }) => assert_eq!(remaining_ms, 9_500),
            other => panic!("unexpected {other:?}"),
        }
        // 10s 冷却后恢复
        assert!(g.arm(13_500));
        // 超过 8s 未确认 → 过期
        match g.try_confirm(21_501, "m3") {
            Err(SosError::Expired) => {}
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(g.state(), &SosState::Idle);
    }

    #[test]
    fn message_ordering_is_deterministic_by_hlc_across_nodes() {
        let (mut master, mut a, mut b, rid) = three_node_cluster();
        // 同一毫秒并发发送
        let ma = a.send_message("phone-a", &rid, NewMessage::text("from a"), 5_000).unwrap();
        let mb = b.send_message("phone-b", &rid, NewMessage::text("from b"), 5_000).unwrap();
        let mm = master.send_message("master", &rid, NewMessage::text("from master"), 5_000).unwrap();
        master.receive_message(&ma, 5_100).unwrap();
        master.receive_message(&mb, 5_100).unwrap();
        a.receive_message(&mb, 5_100).unwrap();
        a.receive_message(&mm, 5_100).unwrap();
        b.receive_message(&ma, 5_100).unwrap();
        b.receive_message(&mm, 5_100).unwrap();
        let order = |s: &ChatStore| s.messages_sorted(&rid).iter().map(|m| m.msg_id.clone()).collect::<Vec<_>>();
        assert_eq!(order(&master), order(&a));
        assert_eq!(order(&a), order(&b));
        assert_eq!(order(&master).len(), 3);
    }
}
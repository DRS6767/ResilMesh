//! WSP-RM：带保留份额的加权严格优先级 QoS 调度器（设计文档 5.11 节）。
//!
//! 五级业务优先级（数值越小越优先）：
//! - P0 SOS：不设桶，永远最先出队；到达后在下一个帧边界抢占；
//! - P1 COMMAND：保底 15%·C，桶容量 max(4 KiB, 0.5 s·C)；
//! - P2 CHAT：live 12%·C + sync 3%·C；live 优先，live 有积压时 sync 最多占 P2 的 25%；
//! - P3 API：保底 10%·C，桶容量 max(8 KiB, 1 s·C)；
//! - P4 RPC：清道夫（上限 0.7·C），仅在 P0–P3 全空、`rpc_allowed`、高优排队延迟 EWMA < 40 ms 时发送。
//!
//! 低带宽（C < 256 kbps）退化为纯严格优先级：只发 P0 → P1 → P2（P3 仅允许 ≤ 2 KiB 小包），P4 完全暂停。

use resilmesh_core::constants::{PRIORITY_API, PRIORITY_CHAT, PRIORITY_COMMAND, PRIORITY_RPC, PRIORITY_SOS};
use std::collections::VecDeque;

pub const CLASS_COUNT: usize = 5;
pub const PAUSE_RPC_COOLDOWN_MS: u64 = 3_000;
pub const HIGH_DELAY_EWMA_LIMIT_MS: f64 = 40.0;
pub const HIGH_DELAY_P95_LIMIT_MS: f64 = 40.0;
const P2_WINDOW: usize = 12;
const P2_SYNC_MAX_IN_WINDOW: usize = 3;

/// 调度器配置（由链路容量 C 归一化派生）。
#[derive(Debug, Clone, Copy)]
pub struct QosConfig {
    /// 链路容量（bit/s）。
    pub link_bits_per_sec: f64,
    /// 链路容量（byte/s）。
    pub capacity_bytes_per_sec: f64,
    /// 低带宽阈值（byte/s），低于此值进入纯严格优先级模式。
    pub low_link_bytes_per_sec: f64,
    /// 各桶速率（byte/s）与容量（byte）。
    pub p1_rate: f64,
    pub p1_burst: f64,
    pub p2_live_rate: f64,
    pub p2_live_burst: f64,
    pub p2_sync_rate: f64,
    pub p2_sync_burst: f64,
    pub p3_rate: f64,
    pub p3_burst: f64,
    pub p4_rate: f64,
    pub p4_burst: f64,
}

impl QosConfig {
    pub fn from_link_bits(link_bits_per_sec: f64) -> Self {
        let c = link_bits_per_sec.max(0.0) / 8.0; // byte/s
        QosConfig {
            link_bits_per_sec,
            capacity_bytes_per_sec: c,
            low_link_bytes_per_sec: 256_000.0 / 8.0,
            p1_rate: 0.15 * c,
            p1_burst: (4.0 * 1024.0f64).max(0.5 * c),
            p2_live_rate: 0.12 * c,
            p2_live_burst: (8.0 * 1024.0f64).max(1.0 * c),
            p2_sync_rate: 0.03 * c,
            p2_sync_burst: (16.0 * 1024.0f64).max(2.0 * c),
            p3_rate: 0.10 * c,
            p3_burst: (8.0 * 1024.0f64).max(1.0 * c),
            p4_rate: 0.70 * c,
            p4_burst: (64.0 * 1024.0f64).max(0.5 * c),
        }
    }

    /// 是否进入低带宽纯严格优先级模式。
    pub fn strict_priority(&self) -> bool {
        self.capacity_bytes_per_sec < self.low_link_bytes_per_sec
    }

    /// RPC 帧大小自适应：`clamp(0.02 * C / 8, 4 KiB, 128 KiB)`（C 为 bit/s，目标发送时间 20 ms）。
    pub fn chunk_bytes(&self) -> u32 {
        (0.02 * self.link_bits_per_sec / 8.0).clamp(4096.0, 128.0 * 1024.0) as u32
    }
}

/// 入队数据包。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub id: u64,
    /// 0..4
    pub class: u8,
    /// 仅 P2 有效：true = sync（离线补发 / 反熵），false = live（实时聊天）。
    pub chat_sync: bool,
    pub size: u32,
    pub enqueued_ms: u64,
}

impl Packet {
    pub fn new(id: u64, class: u8, size: u32, enqueued_ms: u64) -> Self {
        Packet { id, class, chat_sync: false, size, enqueued_ms }
    }

    pub fn chat_live(id: u64, size: u32, enqueued_ms: u64) -> Self {
        Packet { id, class: PRIORITY_CHAT, chat_sync: false, size, enqueued_ms }
    }

    pub fn chat_sync(id: u64, size: u32, enqueued_ms: u64) -> Self {
        Packet { id, class: PRIORITY_CHAT, chat_sync: true, size, enqueued_ms }
    }
}

/// 出队决策。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendDecision {
    pub packet: Packet,
    pub class: u8,
    /// 该包是否借用了高优队列空闲的容量（work-conserving）。
    pub borrowed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpcGateEvent {
    Pause(&'static str),
    Resume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollOutcome {
    pub send: Option<SendDecision>,
    pub gate_event: Option<RpcGateEvent>,
}

#[derive(Debug, Clone, Default)]
pub struct SchedulerStats {
    pub sent_packets: [u64; CLASS_COUNT],
    pub sent_bytes: [u64; CLASS_COUNT],
    pub dropped_packets: [u64; CLASS_COUNT],
    pub dropped_bytes: [u64; CLASS_COUNT],
    pub pause_events: u64,
    pub paused_ms: u64,
    pub sent_rpc_when_paused: u64,
    pub total_delay_samples: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QueueKind {
    P0,
    P1,
    P2Live,
    P2Sync,
    P3,
    P4,
}

fn class_index_of_queue(kind: QueueKind) -> usize {
    match kind {
        QueueKind::P0 => PRIORITY_SOS as usize,
        QueueKind::P1 => PRIORITY_COMMAND as usize,
        QueueKind::P2Live | QueueKind::P2Sync => PRIORITY_CHAT as usize,
        QueueKind::P3 => PRIORITY_API as usize,
        QueueKind::P4 => PRIORITY_RPC as usize,
    }
}

/// 单链路 WSP-RM 调度器。所有方法接收显式 `now_ms`，便于确定性仿真与测试。
pub struct WspRmScheduler {
    pub config: QosConfig,
    p0: VecDeque<Packet>,
    p1: VecDeque<Packet>,
    p2_live: VecDeque<Packet>,
    p2_sync: VecDeque<Packet>,
    p3: VecDeque<Packet>,
    p4: VecDeque<Packet>,
    // 令牌桶（byte）
    tok_p1: f64,
    tok_p2_live: f64,
    tok_p2_sync: f64,
    tok_p3: f64,
    tok_p4: f64,
    last_refill_ms: u64,
    // P2 滑窗：true = sync
    p2_window: VecDeque<bool>,
    // 高优延迟样本 (ts_ms, delay_ms)
    delay_samples: VecDeque<(u64, f64)>,
    pub high_qdelay_ewma_ms: f64,
    // RPC 闸门
    pub rpc_allowed: bool,
    paused_at_ms: Option<u64>,
    pause_reason: Option<&'static str>,
    /// 外部注入的压力信号（内存压力 / 过热）。
    pub pressure: bool,
    pub stats: SchedulerStats,
}

impl WspRmScheduler {
    pub fn new(link_bits_per_sec: f64, start_ms: u64) -> Self {
        let config = QosConfig::from_link_bits(link_bits_per_sec);
        let strict = config.strict_priority();
        WspRmScheduler {
            p0: VecDeque::new(),
            p1: VecDeque::new(),
            p2_live: VecDeque::new(),
            p2_sync: VecDeque::new(),
            p3: VecDeque::new(),
            p4: VecDeque::new(),
            tok_p1: if strict { 0.0 } else { config.p1_burst },
            tok_p2_live: config.p2_live_burst,
            tok_p2_sync: config.p2_sync_burst,
            tok_p3: if strict { 0.0 } else { config.p3_burst },
            tok_p4: if strict { 0.0 } else { config.p4_burst },
            last_refill_ms: start_ms,
            config,
            p2_window: VecDeque::new(),
            delay_samples: VecDeque::new(),
            high_qdelay_ewma_ms: 0.0,
            rpc_allowed: !strict,
            paused_at_ms: if strict { Some(start_ms) } else { None },
            pause_reason: if strict { Some("low_bandwidth") } else { None },
            pressure: false,
            stats: SchedulerStats::default(),
        }
    }

    pub fn chunk_bytes(&self) -> u32 {
        self.config.chunk_bytes()
    }

    fn queue(&self, k: QueueKind) -> &VecDeque<Packet> {
        match k {
            QueueKind::P0 => &self.p0,
            QueueKind::P1 => &self.p1,
            QueueKind::P2Live => &self.p2_live,
            QueueKind::P2Sync => &self.p2_sync,
            QueueKind::P3 => &self.p3,
            QueueKind::P4 => &self.p4,
        }
    }

    fn queue_mut(&mut self, k: QueueKind) -> &mut VecDeque<Packet> {
        match k {
            QueueKind::P0 => &mut self.p0,
            QueueKind::P1 => &mut self.p1,
            QueueKind::P2Live => &mut self.p2_live,
            QueueKind::P2Sync => &mut self.p2_sync,
            QueueKind::P3 => &mut self.p3,
            QueueKind::P4 => &mut self.p4,
        }
    }

    fn queue_bytes(&self, k: QueueKind) -> usize {
        self.queue(k).iter().map(|p| p.size as usize).sum()
    }

    fn max_queue_bytes(class: u8) -> usize {
        match class {
            0 => 256 * 1024,
            1 => 512 * 1024,
            2 => 2 * 1024 * 1024,
            3 => 4 * 1024 * 1024,
            _ => 8 * 1024 * 1024,
        }
    }

    /// 入队。队列达到字节上限时拒绝（返回 false），计入丢弃统计。
    pub fn enqueue(&mut self, packet: Packet) -> bool {
        let kind = match packet.class {
            0 => QueueKind::P0,
            1 => QueueKind::P1,
            2 => {
                if packet.chat_sync {
                    QueueKind::P2Sync
                } else {
                    QueueKind::P2Live
                }
            }
            3 => QueueKind::P3,
            4 => QueueKind::P4,
            _ => return false,
        };
        let cap = Self::max_queue_bytes(packet.class);
        let cur = if packet.class == 2 {
            self.queue_bytes(QueueKind::P2Live) + self.queue_bytes(QueueKind::P2Sync)
        } else {
            self.queue_bytes(kind)
        };
        if cur + packet.size as usize > cap {
            let idx = class_index_of_queue(kind);
            self.stats.dropped_packets[idx] += 1;
            self.stats.dropped_bytes[idx] += packet.size as u64;
            return false;
        }
        self.queue_mut(kind).push_back(packet);
        true
    }

    /// 队列中的包数（P2 合并 live + sync）。
    pub fn queue_len(&self, class: u8) -> usize {
        match class {
            0 => self.p0.len(),
            1 => self.p1.len(),
            2 => self.p2_live.len() + self.p2_sync.len(),
            3 => self.p3.len(),
            4 => self.p4.len(),
            _ => 0,
        }
    }

    pub fn total_high_priority_len(&self) -> usize {
        self.p0.len() + self.p1.len() + self.p2_live.len() + self.p2_sync.len()
    }

    fn refill(&mut self, now_ms: u64) {
        if now_ms <= self.last_refill_ms {
            return;
        }
        let dt_s = (now_ms - self.last_refill_ms) as f64 / 1000.0;
        self.last_refill_ms = now_ms;
        let c = &self.config;
        if c.strict_priority() {
            // 低带宽：P1/P2 不再受限速桶（退化为纯严格优先级），P3/P4 不发
            self.tok_p1 = c.p1_burst;
            self.tok_p2_live = c.p2_live_burst;
            self.tok_p2_sync = c.p2_sync_burst;
            self.tok_p3 = 0.0;
            self.tok_p4 = 0.0;
            return;
        }
        self.tok_p1 = (self.tok_p1 + c.p1_rate * dt_s).min(c.p1_burst);
        self.tok_p2_live = (self.tok_p2_live + c.p2_live_rate * dt_s).min(c.p2_live_burst);
        self.tok_p2_sync = (self.tok_p2_sync + c.p2_sync_rate * dt_s).min(c.p2_sync_burst);
        // P3 桶仅在 P3 非空时补充（设计文档：仅在 P3 非空时补充）
        if !self.p3.is_empty() {
            self.tok_p3 = (self.tok_p3 + c.p3_rate * dt_s).min(c.p3_burst);
        }
        self.tok_p4 = (self.tok_p4 + c.p4_rate * dt_s).min(c.p4_burst);
    }

    fn prune_samples(&mut self, now_ms: u64) {
        while let Some((ts, _)) = self.delay_samples.front() {
            if now_ms.saturating_sub(*ts) > 10_000 {
                self.delay_samples.pop_front();
            } else {
                break;
            }
        }
    }

    /// 最近 10 s 内 P0–P2 排队延迟的 p95（无样本时为 0）。
    pub fn p95_high_delay_ms(&self) -> f64 {
        if self.delay_samples.is_empty() {
            return 0.0;
        }
        let mut v: Vec<f64> = self.delay_samples.iter().map(|(_, d)| *d).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let idx = ((v.len() as f64 * 0.95).ceil() as usize).saturating_sub(1).min(v.len() - 1);
        v[idx]
    }

    fn head_wait_ms(&self, k: QueueKind, now_ms: u64) -> u64 {
        self.queue(k).front().map(|p| now_ms.saturating_sub(p.enqueued_ms)).unwrap_or(0)
    }

    fn backlog_condition(&self, now_ms: u64) -> bool {
        if self.total_high_priority_len() > 5 {
            return true;
        }
        for k in [QueueKind::P0, QueueKind::P1, QueueKind::P2Live, QueueKind::P2Sync] {
            if self.head_wait_ms(k, now_ms) > 50 {
                return true;
            }
        }
        false
    }

    fn pause_trigger(&self, now_ms: u64) -> Option<&'static str> {
        if self.pressure {
            return Some("pressure");
        }
        if self.config.strict_priority() {
            return Some("low_bandwidth");
        }
        if self.backlog_condition(now_ms) {
            return Some("high_priority_backlog");
        }
        if self.high_qdelay_ewma_ms > HIGH_DELAY_EWMA_LIMIT_MS || self.p95_high_delay_ms() > HIGH_DELAY_P95_LIMIT_MS {
            return Some("high_priority_delay");
        }
        None
    }

    /// 更新 RPC 闸门（PAUSE_RPC / RESUME_RPC 触发条件）。返回状态变化事件。
    pub fn update_rpc_gate(&mut self, now_ms: u64) -> Option<RpcGateEvent> {
        let trigger = self.pause_trigger(now_ms);
        if self.rpc_allowed {
            if let Some(reason) = trigger {
                self.rpc_allowed = false;
                self.paused_at_ms = Some(now_ms);
                self.pause_reason = Some(reason);
                self.stats.pause_events += 1;
                return Some(RpcGateEvent::Pause(reason));
            }
            None
        } else {
            // 恢复条件：无触发条件 且 已暂停 ≥ 3 s
            let cooldown_ok = match self.paused_at_ms {
                Some(t) => now_ms.saturating_sub(t) >= PAUSE_RPC_COOLDOWN_MS,
                None => true,
            };
            if trigger.is_none() && cooldown_ok {
                self.rpc_allowed = true;
                self.paused_at_ms = None;
                self.pause_reason = None;
                return Some(RpcGateEvent::Resume);
            }
            None
        }
    }

    fn pick_p2(&mut self, now_ms: u64) -> Option<SendDecision> {
        let live_head = self.p2_live.front().cloned();
        let sync_head = self.p2_sync.front().cloned();
        // 1) live 优先
        if let Some(p) = &live_head {
            if self.tok_p2_live >= p.size as f64 {
                let p = self.p2_live.pop_front().unwrap();
                self.tok_p2_live -= p.size as f64;
                let window_has_room = !self.p2_window.contains(&true)
                    || self.p2_window.iter().filter(|x| **x).count() < P2_SYNC_MAX_IN_WINDOW;
                let _ = window_has_room;
                self.record_p2_window(false);
                return Some(SendDecision { class: PRIORITY_CHAT, packet: p, borrowed: false });
            }
        }
        // 2) sync：仅当 sync 桶足够，且（live 为空 或 P2 窗口允许 sync 占用 ≤ 25%）
        if let Some(p) = &sync_head {
            if self.tok_p2_sync >= p.size as f64 {
                let live_backlogged = !self.p2_live.is_empty();
                let window_allows = if live_backlogged {
                    if self.p2_window.len() < P2_WINDOW {
                        // 窗口未满：统计已有 sync 数量，仍按 25% 上限（至多 3 个）
                        self.p2_window.iter().filter(|x| **x).count() < P2_SYNC_MAX_IN_WINDOW
                    } else {
                        self.p2_window.iter().filter(|x| **x).count() < P2_SYNC_MAX_IN_WINDOW
                    }
                } else {
                    true
                };
                if window_allows {
                    let p = self.p2_sync.pop_front().unwrap();
                    self.tok_p2_sync -= p.size as f64;
                    self.record_p2_window(true);
                    let _ = now_ms;
                    return Some(SendDecision { class: PRIORITY_CHAT, packet: p, borrowed: false });
                }
            }
        }
        None
    }

    fn record_p2_window(&mut self, is_sync: bool) {
        self.p2_window.push_back(is_sync);
        while self.p2_window.len() > P2_WINDOW {
            self.p2_window.pop_front();
        }
    }

    fn record_delay(&mut self, class: u8, delay_ms: f64, now_ms: u64) {
        if self.delay_samples.len() > 4096 {
            self.delay_samples.pop_front();
        }
        self.delay_samples.push_back((now_ms, delay_ms));
        self.stats.total_delay_samples += 1;
        self.high_qdelay_ewma_ms = 0.8 * self.high_qdelay_ewma_ms + 0.2 * delay_ms;
        let idx = class as usize;
        if idx < CLASS_COUNT {
            // 调用方负责把 sent_* 统计写入；这里只做延迟记录
        }
    }

    fn finish_send(&mut self, mut decision: SendDecision, now_ms: u64) -> SendDecision {
        let idx = decision.class as usize;
        let delay = now_ms.saturating_sub(decision.packet.enqueued_ms) as f64;
        self.stats.sent_packets[idx] += 1;
        self.stats.sent_bytes[idx] += decision.packet.size as u64;
        if decision.class <= PRIORITY_CHAT {
            self.record_delay(decision.class, delay, now_ms);
        }
        if decision.class == PRIORITY_RPC && !self.rpc_allowed {
            self.stats.sent_rpc_when_paused += 1;
        }
        decision.borrowed = decision.class == PRIORITY_RPC && self.total_high_priority_len() == 0;
        decision
    }

    /// 调度一次：返回下一个可发送的包与 RPC 闸门事件。
    pub fn poll(&mut self, now_ms: u64) -> PollOutcome {
        self.refill(now_ms);
        self.prune_samples(now_ms);
        let gate_event = self.update_rpc_gate(now_ms);
        if !self.rpc_allowed {
            if let Some(t) = self.paused_at_ms {
                if now_ms > self.last_refill_ms {
                    self.stats.paused_ms += 0;
                }
                let _ = t;
            }
        }
        let decision = self.next_packet(now_ms).map(|d| self.finish_send(d, now_ms));
        PollOutcome { send: decision, gate_event }
    }

    fn next_packet(&mut self, now_ms: u64) -> Option<SendDecision> {
        // P0：不设桶，永远最先
        if let Some(p) = self.p0.pop_front() {
            return Some(SendDecision { class: PRIORITY_SOS, packet: p, borrowed: false });
        }
        let strict = self.config.strict_priority();

        // P1
        if let Some(p) = self.p1.front() {
            if !strict && self.tok_p1 < p.size as f64 {
                // 桶不足：跳过 P1（不阻塞更高空闲的 P2）
            } else {
                let p = self.p1.pop_front().unwrap();
                if !strict {
                    self.tok_p1 -= p.size as f64;
                }
                return Some(SendDecision { class: PRIORITY_COMMAND, packet: p, borrowed: false });
            }
        }

        // P2
        if let Some(d) = self.pick_p2(now_ms) {
            return Some(d);
        }

        if strict {
            // 低带宽纯严格优先级：P3 只允许 ≤ 2 KiB 小包，P4 不发
            if let Some(p) = self.p3.front() {
                if p.size <= 2048 {
                    let p = self.p3.pop_front().unwrap();
                    return Some(SendDecision { class: PRIORITY_API, packet: p, borrowed: false });
                }
            }
            return None;
        }

        // P3（要求高优延迟 EWMA < 40 ms；桶足够）
        let high_delay_ok = self.high_qdelay_ewma_ms < HIGH_DELAY_EWMA_LIMIT_MS;
        if high_delay_ok {
            if let Some(p) = self.p3.front() {
                if self.tok_p3 >= p.size as f64 {
                    let p = self.p3.pop_front().unwrap();
                    self.tok_p3 -= p.size as f64;
                    return Some(SendDecision { class: PRIORITY_API, packet: p, borrowed: false });
                }
            }
        }

        // P4（清道夫）：仅在 P0–P3 全空、rpc_allowed、桶足够、EWMA < 40
        let higher_empty = self.p1.is_empty()
            && self.p2_live.is_empty()
            && self.p2_sync.is_empty()
            && self.p3.is_empty()
            && self.p0.is_empty();
        if higher_empty && self.rpc_allowed && high_delay_ok {
            if let Some(p) = self.p4.front() {
                if self.tok_p4 >= p.size as f64 {
                    let p = self.p4.pop_front().unwrap();
                    self.tok_p4 -= p.size as f64;
                    return Some(SendDecision { class: PRIORITY_RPC, packet: p, borrowed: true });
                }
            }
        }
        None
    }

    /// 超时丢包：入队超过 TTL 仍未发送的帧被丢弃（P0 永不超时）。
    /// TTL：P1 60 s，P2 live 5 min，P2 sync 5 min，P3 60 s，P4 5 s。
    pub fn expire(&mut self, now_ms: u64) -> usize {
        let mut dropped = 0;
        let specs: [(QueueKind, u64); 5] = [
            (QueueKind::P1, 60_000),
            (QueueKind::P2Live, 300_000),
            (QueueKind::P2Sync, 300_000),
            (QueueKind::P3, 60_000),
            (QueueKind::P4, 5_000),
        ];
        for (kind, ttl) in specs {
            loop {
                let expired = match self.queue(kind).front() {
                    Some(p) => now_ms.saturating_sub(p.enqueued_ms) > ttl,
                    None => break,
                };
                if expired {
                    let p = self.queue_mut(kind).pop_front().unwrap();
                    let idx = class_index_of_queue(kind);
                    self.stats.dropped_packets[idx] += 1;
                    self.stats.dropped_bytes[idx] += p.size as u64;
                    dropped += 1;
                } else {
                    break;
                }
            }
        }
        dropped
    }

    pub fn pause_reason(&self) -> Option<&'static str> {
        self.pause_reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_bytes_clamped() {
        assert_eq!(QosConfig::from_link_bits(64_000.0).chunk_bytes(), 4096);
        assert_eq!(QosConfig::from_link_bits(1_000_000.0).chunk_bytes(), 4096);
        assert_eq!(QosConfig::from_link_bits(50_000_000.0).chunk_bytes(), 125_000);
        assert_eq!(QosConfig::from_link_bits(200_000_000.0).chunk_bytes(), 128 * 1024);
    }

    #[test]
    fn low_bandwidth_switches_to_strict_mode_and_pauses_rpc() {
        let mut s = WspRmScheduler::new(64_000.0, 0);
        assert!(s.config.strict_priority());
        assert!(!s.rpc_allowed);
        assert_eq!(s.pause_reason(), Some("low_bandwidth"));
        assert!(s.enqueue(Packet::new(1, PRIORITY_RPC, 4096, 0)));
        assert!(s.enqueue(Packet::chat_live(2, 200, 0)));
        assert!(s.enqueue(Packet::new(3, PRIORITY_API, 5000, 0))); // 大包不允许
        let out = s.poll(100);
        let d = out.send.unwrap();
        assert_eq!(d.class, PRIORITY_CHAT);
        assert_eq!(d.packet.id, 2);
        // 之后无包可发：P4 暂停、P3 大包不允许
        assert!(s.poll(200).send.is_none());
        assert_eq!(s.stats.sent_bytes[PRIORITY_RPC as usize], 0);
    }

    #[test]
    fn p0_is_strictly_first_and_preempts_rpc() {
        let mut s = WspRmScheduler::new(1_000_000.0, 0);
        for i in 0..20 {
            assert!(s.enqueue(Packet::new(i, PRIORITY_RPC, 4096, 0)));
        }
        assert!(s.enqueue(Packet::new(100, PRIORITY_COMMAND, 300, 0)));
        assert!(s.enqueue(Packet::new(101, PRIORITY_SOS, 200, 0)));
        let d = s.poll(10).send.unwrap();
        assert_eq!(d.class, PRIORITY_SOS);
        assert_eq!(d.packet.id, 101);
        let d2 = s.poll(11).send.unwrap();
        assert_eq!(d2.class, PRIORITY_COMMAND);
        let d3 = s.poll(12).send.unwrap();
        assert_eq!(d3.class, PRIORITY_RPC);
    }

    #[test]
    fn p1_before_p2_and_p2_live_before_sync() {
        let mut s = WspRmScheduler::new(5_000_000.0, 0);
        assert!(s.enqueue(Packet::new(1, PRIORITY_API, 500, 0)));
        assert!(s.enqueue(Packet::chat_sync(2, 500, 0)));
        assert!(s.enqueue(Packet::chat_live(3, 500, 0)));
        assert!(s.enqueue(Packet::new(4, PRIORITY_COMMAND, 500, 0)));
        let order: Vec<u8> = (0..4).map(|_| s.poll(10).send.unwrap().class).collect();
        assert_eq!(order, vec![PRIORITY_COMMAND, PRIORITY_CHAT, PRIORITY_CHAT, PRIORITY_API]);
        // 第 2 个 P2 必须是 live
        let mut s2 = WspRmScheduler::new(5_000_000.0, 0);
        assert!(s2.enqueue(Packet::chat_sync(1, 100, 0)));
        assert!(s2.enqueue(Packet::chat_live(2, 100, 0)));
        assert!(s2.enqueue(Packet::chat_sync(3, 100, 0)));
        let first = s2.poll(5).send.unwrap();
        assert_eq!(first.packet.id, 2);
    }

    #[test]
    fn sync_is_capped_when_live_backlogged() {
        // 400 kbps：live 到达速率远高于服务速率，始终积压；sync 只能在 P2 窗口内占 ≤ 25%
        let mut s = WspRmScheduler::new(400_000.0, 0);
        let mut sync_sent = 0u32;
        let mut live_sent = 0u32;
        for i in 0..1000u64 {
            let t = i * 5;
            assert!(s.enqueue(Packet::chat_live(10_000 + i, 1024, t)));
            assert!(s.enqueue(Packet::chat_sync(50_000 + i, 512, t)));
            if let Some(d) = s.poll(t).send {
                if d.packet.chat_sync {
                    sync_sent += 1;
                } else {
                    live_sent += 1;
                }
            }
        }
        assert!(live_sent > 0 && sync_sent > 0, "live={live_sent} sync={sync_sent}");
        assert!(
            sync_sent <= (live_sent + sync_sent) / 3 + 4,
            "sync share too high: sync={sync_sent} live={live_sent}"
        );
    }

    #[test]
    fn pause_triggered_by_high_priority_backlog_and_resumes_after_3s() {
        let mut s = WspRmScheduler::new(1_000_000.0, 0);
        assert!(s.rpc_allowed);
        for i in 0..6 {
            assert!(s.enqueue(Packet::new(i + 1, PRIORITY_COMMAND, 100, 0)));
        }
        let out = s.poll(10);
        assert_eq!(out.gate_event, Some(RpcGateEvent::Pause("high_priority_backlog")));
        assert!(!s.rpc_allowed);
        // 把 6 个包全部发完
        let mut now = 10;
        loop {
            now += 1;
            match s.poll(now).send {
                Some(d) => assert_eq!(d.class, PRIORITY_COMMAND),
                None => break,
            }
        }
        assert_eq!(s.total_high_priority_len(), 0);
        // 3 秒内仍保持暂停
        let out = s.poll(now + 100);
        assert_eq!(out.gate_event, None);
        assert!(!s.rpc_allowed);
        // 3 秒后恢复
        let out = s.poll(10 + PAUSE_RPC_COOLDOWN_MS + 1);
        assert_eq!(out.gate_event, Some(RpcGateEvent::Resume));
        assert!(s.rpc_allowed);
    }

    #[test]
    fn p4_blocked_while_higher_priority_present_and_when_paused() {
        let mut s = WspRmScheduler::new(1_000_000.0, 0);
        assert!(s.enqueue(Packet::new(1, PRIORITY_RPC, 4096, 0)));
        assert!(s.enqueue(Packet::chat_live(2, 200, 0)));
        let d = s.poll(5).send.unwrap();
        assert_eq!(d.class, PRIORITY_CHAT);
        // 仍有 RPC 包但 gate 被 P2 积压触发（>5 帧才触发；单个包不触发），下一轮应发送 RPC
        let d = s.poll(10).send.unwrap();
        assert_eq!(d.class, PRIORITY_RPC);
        // 注入压力信号 → 暂停，RPC 不再出队
        s.pressure = true;
        assert!(s.enqueue(Packet::new(2, PRIORITY_RPC, 4096, 0)));
        let out = s.poll(15);
        assert_eq!(out.gate_event, Some(RpcGateEvent::Pause("pressure")));
        assert!(out.send.is_none());
        assert_eq!(s.stats.sent_rpc_when_paused, 0);
    }

    #[test]
    fn p4_sustained_rate_limited_by_token_bucket() {
        let mut s = WspRmScheduler::new(1_000_000.0, 0); // 125 000 B/s, P4 最大 87 500 B/s
        for i in 0..400 {
            assert!(s.enqueue(Packet::new(i, PRIORITY_RPC, 4096, 0)));
        }
        let mut sent = 0u64;
        for t in (0..=5000).step_by(5) {
            if s.poll(t).send.is_some() {
                sent += 4096;
            }
        }
        // 5 秒内：初始 burst (64 KiB) + 0.7*125000*5 = 501 500 B；上限不应超过约 520 KB，也不应低于 350 KB
        assert!(sent >= 350_000, "sent={sent}");
        assert!(sent <= 525_000, "sent={sent}");
    }

    #[test]
    fn p3_and_ewma_gate() {
        let mut s = WspRmScheduler::new(10_000_000.0, 0);
        // 人为把 EWMA 抬高：发送一个等待很久的 P2 包
        assert!(s.enqueue(Packet::chat_live(1, 100, 0)));
        let _ = s.poll(1_000); // delay = 1000ms → ewma = 200ms
        assert!(s.high_qdelay_ewma_ms > 40.0);
        assert!(s.enqueue(Packet::new(2, PRIORITY_API, 1000, 1_000)));
        assert!(s.poll(1_001).send.is_none()); // 高优延迟过高，P3 被暂缓
        // 时间推进，EWMA 不会自动下降；用 0 延迟样本把 EWMA 拉回：发送新鲜 P2 包并等待 10s 清理样本
        for i in 0..40 {
            let t = 2_000 + i * 10;
            assert!(s.enqueue(Packet::chat_live(100 + i, 100, t)));
            let _ = s.poll(t);
        }
        assert!(s.high_qdelay_ewma_ms < 40.0, "ewma={}", s.high_qdelay_ewma_ms);
        let d = s.poll(2_500).send;
        assert_eq!(d.unwrap().class, PRIORITY_API);
    }

    #[test]
    fn expire_drops_old_packets_but_never_p0() {
        let mut s = WspRmScheduler::new(10_000_000.0, 0);
        assert!(s.enqueue(Packet::new(1, PRIORITY_RPC, 1000, 0)));
        assert!(s.enqueue(Packet::new(2, PRIORITY_SOS, 1000, 0)));
        assert!(s.enqueue(Packet::new(3, PRIORITY_COMMAND, 1000, 0)));
        // 先把 SOS 发掉，避免统计干扰
        assert_eq!(s.poll(10).send.unwrap().class, PRIORITY_SOS);
        let dropped = s.expire(10_000);
        assert_eq!(dropped, 1); // RPC 超时（>5s），P1 未超时
        assert_eq!(s.queue_len(PRIORITY_RPC), 0);
        assert_eq!(s.queue_len(PRIORITY_COMMAND), 1);
        let dropped2 = s.expire(70_000);
        assert_eq!(dropped2, 1); // P1 超过 60s
    }

    #[test]
    fn queue_cap_drops_excess_rpc() {
        let mut s = WspRmScheduler::new(1_000_000.0, 0);
        let mut accepted = 0;
        for i in 0..3000 {
            if s.enqueue(Packet::new(i, PRIORITY_RPC, 4096, 0)) {
                accepted += 1;
            }
        }
        assert_eq!(accepted, 2048); // 8 MiB / 4 KiB
        assert_eq!(s.stats.dropped_packets[PRIORITY_RPC as usize], 3000 - 2048);
    }
}
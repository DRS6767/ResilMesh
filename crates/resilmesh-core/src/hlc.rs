//! Hybrid Logical Clock（HLC）。
//!
//! 规则与设计文档 8.5 节一致：物理时间主导、逻辑计数器兜底、节点 ID 做最终平局裁决，
//! 因此在时钟偏移（±10 分钟）下仍能得到全序且不倒退。

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// 一次 HLC 时间戳。`Ord` 顺序 = (wall_ms, counter, node)。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hlc {
    /// 逻辑墙钟（自观测到的最大物理时间，毫秒）。
    pub wall_ms: u64,
    /// 同一毫秒 / 逻辑推进内的计数器。
    pub counter: u32,
    /// 节点 ID（平局裁决）。
    pub node: String,
}

impl Ord for Hlc {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.wall_ms, self.counter, &self.node).cmp(&(other.wall_ms, other.counter, &other.node))
    }
}

impl PartialOrd for Hlc {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Hlc {
    pub fn new(wall_ms: u64, counter: u32, node: impl Into<String>) -> Self {
        Hlc { wall_ms, counter, node: node.into() }
    }
}

/// 每节点一个 HLC 时钟。
#[derive(Debug, Clone)]
pub struct HlcClock {
    node: String,
    wall_ms: u64,
    counter: u32,
}

impl HlcClock {
    pub fn new(node: impl Into<String>, initial_wall_ms: u64) -> Self {
        HlcClock { node: node.into(), wall_ms: initial_wall_ms, counter: 0 }
    }

    pub fn node(&self) -> &str {
        &self.node
    }

    pub fn current(&self) -> Hlc {
        Hlc::new(self.wall_ms, self.counter, self.node.clone())
    }

    /// 本地事件 / 发送前调用：返回严格大于此前所有时间戳的 HLC。
    pub fn tick(&mut self, now_ms: u64) -> Hlc {
        if now_ms > self.wall_ms {
            self.wall_ms = now_ms;
            self.counter = 0;
        } else {
            self.counter = self.counter.saturating_add(1);
        }
        self.current()
    }

    /// 收到远端 HLC 时调用：先对齐，再给出可用于本地新事件的新时间戳。
    pub fn observe(&mut self, remote: &Hlc, now_ms: u64) -> Hlc {
        let prev_wall = self.wall_ms;
        let prev_counter = self.counter;
        let max_wall = prev_wall.max(remote.wall_ms).max(now_ms);
        let next_counter = if max_wall == prev_wall && max_wall == remote.wall_ms {
            prev_counter.max(remote.counter).saturating_add(1)
        } else if max_wall == prev_wall {
            prev_counter.saturating_add(1)
        } else if max_wall == remote.wall_ms {
            remote.counter.saturating_add(1)
        } else {
            0
        };
        self.wall_ms = max_wall;
        self.counter = next_counter;
        self.current()
    }

    /// 仅观察、不产生新事件（合并远端消息时更新本地时钟上界，避免之后本地 tick 落到远端之前）。
    pub fn update(&mut self, remote: &Hlc, now_ms: u64) {
        let _ = self.observe(remote, now_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_is_strictly_monotonic_even_with_clock_rollback() {
        let mut c = HlcClock::new("a", 1_000);
        let a = c.tick(1_000);
        let b = c.tick(1_000); // 同一毫秒
        let d = c.tick(900); // 时钟回拨
        let e = c.tick(1_500);
        assert!(a < b && b < d && d < e);
        assert_eq!(e.wall_ms, 1_500);
        assert_eq!(e.counter, 0);
    }

    #[test]
    fn observe_remote_with_large_clock_skew_orders_after_both() {
        let mut a = HlcClock::new("a", 10_000);
        let local = a.tick(10_000);
        // 远端时钟快 10 分钟
        let remote = Hlc::new(10_000 + 600_000, 7, "b");
        let after = a.observe(&remote, 10_000);
        assert!(after > local);
        assert!(after > remote);
        assert_eq!(after.wall_ms, remote.wall_ms);
        assert_eq!(after.counter, 8);
    }

    #[test]
    fn concurrent_events_are_ordered_by_node_id() {
        let mut a = HlcClock::new("node-a", 5_000);
        let mut b = HlcClock::new("node-b", 5_000);
        let ha = a.tick(5_000);
        let hb = b.tick(5_000);
        assert_eq!(ha.wall_ms, hb.wall_ms);
        assert_eq!(ha.counter, hb.counter);
        assert!(ha < hb); // 平局由 node 决定，"node-a" < "node-b"
    }

    #[test]
    fn update_advances_so_local_tick_is_after_remote_even_on_crash_recovery() {
        let mut a = HlcClock::new("a", 0);
        let remote = Hlc::new(50_000, 3, "z");
        a.update(&remote, 1_000);
        let t = a.tick(1_000);
        assert!(t > remote);
    }
}
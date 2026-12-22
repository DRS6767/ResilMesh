//! G-Set（只增集合）：聊天消息副本合并的 CRDT。
//!
//! 合并满足交换律、结合律、幂等律，因此在任意断网 / 分区 / 乱序 / 重复投递下，
//! 只要所有节点最终交换过全部元素，副本必然一致。

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GSet<T> {
    items: BTreeMap<String, T>,
}

impl<T> Default for GSet<T> {
    fn default() -> Self {
        GSet { items: BTreeMap::new() }
    }
}

impl<T: Clone> GSet<T> {
    pub fn new() -> Self {
        GSet { items: BTreeMap::new() }
    }

    pub fn from_items(items: impl IntoIterator<Item = (String, T)>) -> Self {
        let mut s = GSet::new();
        for (k, v) in items {
            s.items.insert(k, v);
        }
        s
    }

    /// 插入元素。返回 `true` 表示集合发生了变化。
    pub fn insert(&mut self, id: impl Into<String>, value: T) -> bool {
        let id = id.into();
        if self.items.contains_key(&id) {
            return false;
        }
        self.items.insert(id, value);
        true
    }

    /// 合并另一个副本。返回本次新增的元素个数。重复元素被忽略（幂等）。
    pub fn merge(&mut self, other: &GSet<T>) -> usize {
        let mut added = 0;
        for (k, v) in &other.items {
            if !self.items.contains_key(k) {
                self.items.insert(k.clone(), v.clone());
                added += 1;
            }
        }
        added
    }

    pub fn contains(&self, id: &str) -> bool {
        self.items.contains_key(id)
    }

    pub fn get(&self, id: &str) -> Option<&T> {
        self.items.get(id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// 按 id 排序遍历（确定性顺序，便于生成摘要 / 测试断言）。
    pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
        self.items.iter()
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.items.values()
    }

    pub fn ids(&self) -> Vec<String> {
        self.items.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gset(ids: &[&str]) -> GSet<String> {
        let mut g = GSet::new();
        for id in ids {
            g.insert(*id, format!("msg-{id}"));
        }
        g
    }

    #[test]
    fn insert_is_idempotent() {
        let mut g = gset(&["a", "b"]);
        assert!(!g.insert("a", "changed".into()));
        assert_eq!(g.get("a").unwrap(), "msg-a");
        assert_eq!(g.len(), 2);
    }

    #[test]
    fn merge_is_commutative_associative_idempotent() {
        let a = gset(&["1", "2"]);
        let b = gset(&["2", "3"]);
        let c = gset(&["1", "4"]);
        let mut ab = a.clone();
        let n = ab.merge(&b);
        assert_eq!(n, 1);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab.ids(), ba.ids());
        let mut abc = ab.clone();
        abc.merge(&c);
        let mut a_bc = a.clone();
        let mut bc = b.clone();
        bc.merge(&c);
        a_bc.merge(&bc);
        assert_eq!(abc.ids(), a_bc.ids());
        let before = abc.clone();
        assert_eq!(abc.merge(&before), 0);
    }

    #[test]
    fn concurrent_duplicates_do_not_duplicate() {
        let mut a = gset(&["x"]);
        let b = gset(&["x", "x", "y"]);
        a.merge(&b);
        assert_eq!(a.len(), 2);
    }
}
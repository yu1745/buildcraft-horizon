//! 一个已加载请求器拥有一个账本。重发同一交付号只读回首次结果。
use super::Pos;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Promise {
    pub robot: i64,
    pub pos: Pos,
    pub item: String,
    pub left: u32,
}
#[derive(Default)]
pub struct Ledger {
    next: u64,
    promises: BTreeMap<u64, Promise>,
    receipts: BTreeMap<(u64, u64), u32>,
}
pub trait Destination {
    fn available(&self, pos: Pos, robot: i64) -> bool;
    /// 返回实际收下数量。实现者须在同一事务内完成扣货和入库。
    fn transfer(&mut self, pos: Pos, robot: i64, item: &str, max: u32) -> u32;
}
impl Ledger {
    pub fn reserve(
        &mut self,
        d: &impl Destination,
        pos: Pos,
        robot: i64,
        item: &str,
        demand: u32,
        want: u32,
    ) -> Option<u64> {
        if robot <= 0 || robot == i64::MAX || item.is_empty() || !d.available(pos, robot) {
            return None;
        }
        let room = self
            .promises
            .values()
            .filter(|p| p.pos == pos && p.item == item)
            .fold(demand, |n, p| n.saturating_sub(p.left));
        let left = want.min(room);
        if left == 0 {
            return None;
        }
        self.next = self.next.checked_add(1)?;
        self.promises.insert(
            self.next,
            Promise {
                robot,
                pos,
                item: item.to_owned(),
                left,
            },
        );
        Some(self.next)
    }
    pub fn cancel(&mut self, id: u64, robot: i64) -> bool {
        if self.promises.get(&id).is_none_or(|p| p.robot != robot) {
            return false;
        }
        self.promises.remove(&id);
        self.receipts
            .retain(|(reservation, _), _| *reservation != id);
        true
    }
    pub fn deliver(
        &mut self,
        d: &mut impl Destination,
        pos: Pos,
        robot: i64,
        id: u64,
        delivery: u64,
    ) -> Option<u32> {
        let promise = self.promises.get_mut(&id)?;
        if promise.pos != pos || promise.robot != robot || !d.available(pos, robot) {
            return None;
        }
        if let Some(n) = self.receipts.get(&(id, delivery)) {
            return Some(*n);
        }
        if promise.left == 0 {
            return None;
        }
        let n = d.transfer(pos, robot, &promise.item, promise.left);
        if n > promise.left || n == 0 {
            return None;
        }
        promise.left -= n;
        self.receipts.insert((id, delivery), n);
        Some(n)
    }
}

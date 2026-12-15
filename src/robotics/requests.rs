//! WP28 的请求器提供目的地和准入判断，物品从同维度已到达的机器人货舱转出。
use super::ai::{Pos, request::Destination};
use mod_api::*;
pub struct Receiver<'a> {
    pub host: &'a mut dyn ServerHost,
    pub level: LevelRef,
    pub side: Option<Direction>,
    pub allowed: fn(Pos, i64) -> bool,
}
impl Destination for Receiver<'_> {
    fn available(&self, pos: Pos, robot: i64) -> bool {
        self.level.is_loaded(&*self.host, pos) && (self.allowed)(pos, robot)
    }
    fn transfer(&mut self, pos: Pos, robot: i64, item: &str, max: u32) -> u32 {
        if !self.available(pos, robot) || max == 0 {
            return 0;
        }
        let Some(dim) = self.level.dimension().id(&*self.host) else {
            return 0;
        };
        let Some(e) = super::entity::loaded_in(&dim, robot) else {
            return 0;
        };
        let Some(at) = e.position(&*self.host) else {
            return 0;
        };
        if (0..3).any(|i| (at[i] - f64::from(pos[i]) - 0.5).abs() > 1.5) {
            return 0;
        }
        let Some(dst) = self.level.capability(self.host, &ITEMS, pos, self.side) else {
            return 0;
        };
        let Some(src) = e.capability(self.host, &ENTITY_ITEMS, ()) else {
            return 0;
        };
        for slot in 0..super::core::CARGO_SLOTS {
            let Some(r) = src.resource(self.host, slot) else {
                continue;
            };
            if r.as_stack().item().id(&*self.host) != item {
                continue;
            }
            let want = max.min(src.amount(self.host, slot));
            return self
                .host
                .transaction(|h, tx| {
                    let n = dst.insert_any(h, tx, &r, want);
                    if n == 0 || src.extract(h, tx, slot, &r, n) != n {
                        return Err(());
                    }
                    Ok(n)
                })
                .unwrap_or(0);
        }
        0
    }
}

/// 供 WP28 的请求器注册。返回邻接机器当前最高优先级请求及实际所需堆数。
/// 数量放在 ItemStack.count 中，回调只查询，交付仍走库存事务。
pub type Provider = fn(&mut dyn ServerHost, LevelRef, Pos) -> Option<(i32, ItemStack)>;
static PROVIDERS: std::sync::Mutex<Vec<Provider>> = std::sync::Mutex::new(Vec::new());
pub fn register_provider(provider: Provider) {
    let mut list = PROVIDERS.lock().unwrap();
    if !list.iter().any(|&p| std::ptr::fn_addr_eq(p, provider)) {
        list.push(provider);
    }
}
pub fn machine(h: &mut dyn ServerHost, l: LevelRef, pos: Pos) -> Option<(Pos, ItemStack)> {
    let providers = PROVIDERS.lock().unwrap().clone();
    if providers.is_empty() {
        return None;
    }
    let mut best = None;
    for d in crate::util::NORMAL {
        let p = std::array::from_fn(|i| pos[i] + d[i]);
        if !l.is_loaded(&*h, p) {
            continue;
        }
        for provider in &providers {
            if let Some((priority, stack)) = provider(h, l, p)
                && best.as_ref().is_none_or(|(v, _, _)| priority > *v)
            {
                best = Some((priority, p, stack));
            }
        }
    }
    best.map(|(_, p, s)| (p, s))
}

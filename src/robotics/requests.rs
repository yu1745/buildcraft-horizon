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

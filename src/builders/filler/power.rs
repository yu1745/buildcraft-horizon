use super::{Pos, builder};
use crate::{builders::task, energy::MjHandler, util::long};
use mod_api::*;

/// 供电发生在机器刻之外。用方块实体的可回滚附件暂存已交付的 MJ，避免
/// merge_data 重载截断库存。机器刻一次取空并计入电池，卸载时由宿主保存。
static FILLER_INPUT: AttachmentType<i64> = AttachmentType {
    namespace: "buildcraftbuilders",
    name: "filler_input",
    default: i64::default,
    codec: Some(AttachmentCodec {
        encode: |v| Ok(Compound::from([("received".into(), Tag::Long(*v))])),
        decode: |n| Ok(long(n, "received").clamp(0, task::BATTERY_CAPACITY)),
    }),
    copy_on_death: false,
    sync: false,
};

struct FillerPower(BlockSide);
impl FillerPower {
    fn pending(&self, host: &mut dyn ServerHost) -> Option<i64> {
        Some(
            FILLER_INPUT
                .get_existing(host, Holder::BlockEntity(self.0.pos))
                .ok()?
                .unwrap_or(0),
        )
    }
}
impl MjHandler for FillerPower {
    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        task::BATTERY_CAPACITY
    }
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        host.block_entity(self.0.level, self.0.pos)
            .and_then(|e| e.data(host))
            .map_or(0, |n| builder::filler_stored(&n))
            + self.pending(host).unwrap_or_default()
    }
    fn requested(&self, host: &mut dyn ServerHost) -> i64 {
        let Some(n) = host
            .block_entity(self.0.level, self.0.pos)
            .and_then(|e| e.data(host))
        else {
            return 0;
        };
        // 给取消任务的退款留空间。超远任务累计预扣可能超过电池，至少保留一刻工作量。
        let reserve =
            builder::filler_reserved(&n).min(task::BATTERY_CAPACITY - task::MAX_WORK_PER_TICK);
        (task::BATTERY_CAPACITY
            - builder::filler_stored(&n)
            - reserve
            - self.pending(host).unwrap_or(task::BATTERY_CAPACITY))
        .max(0)
    }
    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let accepted = micro.clamp(0, self.requested(host));
        if accepted == 0 {
            return 0;
        }
        let Some(pending) = self.pending(host) else {
            return 0;
        };
        if FILLER_INPUT
            .set(host, Holder::BlockEntity(self.0.pos), pending + accepted)
            .is_err()
        {
            return 0;
        }
        accepted
    }
}

pub(super) fn register(r: &mut dyn Registrar, block: BlockKey) {
    r.block_capability(&crate::energy::MJ, &block, |_host, at, _state, _| {
        Some(Box::new(FillerPower(at)) as Box<dyn MjHandler>)
    });
}

pub(super) fn settle(host: &mut dyn ServerHost, at: Pos, n: &mut Compound) -> bool {
    let holder = Holder::BlockEntity(at);
    let Ok(Some(value)) = FILLER_INPUT.get_existing(host, holder) else {
        return false;
    };
    let amount = value.min(task::BATTERY_CAPACITY - builder::filler_stored(n));
    if amount <= 0 || FILLER_INPUT.set(host, holder, value - amount).is_err() {
        return false;
    }
    builder::credit_filler(n, amount);
    true
}

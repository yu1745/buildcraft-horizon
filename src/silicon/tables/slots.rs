//! 外部管道与漏斗的插入规则。探测候选物品只在临时栈上进行。
use super::*;

struct Checked {
    inner: Box<dyn ResourceHandler<ItemResource>>,
    kind: usize,
}
impl Checked {
    fn accepts(&self, host: &mut dyn ServerHost, resource: &ItemResource) -> bool {
        let Some(stack) = resource.to_stack(1) else {
            return false;
        };
        if self.kind == 3 {
            return is_board(&stack);
        }
        host.transaction(|host, tx| {
            let place = host
                .scratch_stack(tx, stack)
                .map_err(|_| false)?
                .ok_or(false)?;
            let cap = place.capability(host, &ITEM_ENERGY).ok_or(false)?;
            let capacity = cap.capacity(host);
            let accepted =
                capacity > 0 && (cap.amount(host) >= capacity || cap.insert(host, tx, 1) == 1);
            // 临时栈与试充都回滚。
            Err::<(), bool>(accepted)
        })
        .err()
        .unwrap_or(false)
    }
}
impl ResourceHandler<ItemResource> for Checked {
    fn size(&self, h: &mut dyn ServerHost) -> usize {
        self.inner.size(h)
    }
    fn resource(&self, h: &mut dyn ServerHost, i: usize) -> Option<ItemResource> {
        self.inner.resource(h, i)
    }
    fn amount(&self, h: &mut dyn ServerHost, i: usize) -> u32 {
        self.inner.amount(h, i)
    }
    fn capacity(&self, h: &mut dyn ServerHost, i: usize, r: &ItemResource) -> u32 {
        self.inner.capacity(h, i, r)
    }
    fn is_valid(&self, h: &mut dyn ServerHost, i: usize, r: &ItemResource) -> bool {
        self.inner.is_valid(h, i, r) && self.accepts(h, r)
    }
    fn extract(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        i: usize,
        r: &ItemResource,
        n: u32,
    ) -> u32 {
        self.inner.extract(h, tx, i, r, n)
    }
    fn insert(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        i: usize,
        r: &ItemResource,
        n: u32,
    ) -> u32 {
        if self.accepts(h, r) {
            self.inner.insert(h, tx, i, r, n)
        } else {
            0
        }
    }
    fn insert_any(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        r: &ItemResource,
        n: u32,
    ) -> u32 {
        if self.accepts(h, r) {
            self.inner.insert_any(h, tx, r, n)
        } else {
            0
        }
    }
}
pub(super) fn expose(r: &mut dyn Registrar, key: &BlockEntityTypeKey, kind: usize) {
    let layout = LAYOUTS[kind];
    if kind == 0 || kind == 3 {
        r.block_entity_capability_before_game(&ITEMS, key, move |_, at| {
            Some(Box::new(Checked {
                inner: host::checked_items(at, layout),
                kind,
            }) as Box<dyn ResourceHandler<ItemResource>>)
        })
    } else {
        host::expose(r, key, layout)
    }
}

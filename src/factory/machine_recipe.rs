//! 服务端重载后，活跃计划只再问一次宿主。客户端目录只包含本菜单所选的结果。
//! 流体机器共用 WP17 的查询表，不重复解析两份配方。
use super::recipe::json;
use crate::{
    gui::items,
    inventory::{
        craft::{Assembled, Blacklist, Grid},
        craft_host,
    },
};
use mod_api::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock, Mutex},
};
static DENY: LazyLock<Mutex<Blacklist>> = LazyLock::new(Default::default);
struct Rules;
impl ServerReloadListener for Rules {
    fn prepare(
        &self,
        c: &ServerReloadContext,
    ) -> Result<Box<dyn ReloadApply>, ReloadResourceError> {
        let mut rules: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut failed = false;
        for id in c.list() {
            let path = id.to_string();
            let Some((machine, _)) = path.split_once(':').and_then(|(_, p)| p.split_once('/'))
            else {
                continue;
            };
            let Some(j) = c
                .read(id)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .and_then(|s| json::parse(s).ok())
            else {
                failed = true;
                continue;
            };
            if let Some(key) = j
                .get("recipe")
                .and_then(|v| v.string())
                .filter(|s| Identifier::parse(s).is_ok())
            {
                rules.entry(machine.into()).or_default().insert(key.into());
            } else if !["enabled", "allow", "action"]
                .iter()
                .any(|k| j.get(k).is_some())
            {
                failed = true;
            }
        }
        Ok(<dyn ReloadApply>::new(move || {
            let mut b = DENY.lock().unwrap();
            if failed {
                b.merge_fail_closed(rules)
            } else {
                b.publish(rules)
            }
        }))
    }
}
pub fn register(e: &mut AddServerReloadListenersEvent<'_>) {
    if let (Ok(id), Ok(c)) = (
        Identifier::parse("buildcraftfactory:machine_deny"),
        FileToIdConverter::json("blacklist_recipes"),
    ) {
        let _ = e.listeners.add_listener(id, c, Arc::new(Rules));
    }
}
pub fn lookup(
    h: &dyn ServerHost,
    l: LevelRef,
    cells: &[Option<ItemStack>],
) -> Option<Assembled<ItemStack>> {
    let g = Grid::trim(3, 3, cells);
    let a = craft_host::for_grid(h, l, g.width as u32, g.height as u32, g.cells).ok()??;
    (!DENY.lock().unwrap().is_denied("auto_workbench", &a.recipe)).then_some(a)
}
pub fn preview(h: &dyn ClientHost, data: &[i32]) -> Option<ItemStack> {
    items::read(h, data.get(18..20))
}

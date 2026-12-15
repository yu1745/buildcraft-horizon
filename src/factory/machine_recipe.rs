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
            let Some((machine, name)) = path.split_once(':').and_then(|(_, p)| p.split_once('/'))
            else {
                failed = true;
                continue;
            };
            if name.is_empty()
                || !matches!(
                    machine,
                    "distiller"
                        | "heat_exchanger"
                        | "assembly_table"
                        | "integration_table"
                        | "programming_table"
                        | "auto_workbench"
                        | "advanced_crafting_table"
                )
            {
                failed = true;
                continue;
            }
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
            } else if j.get("recipe").is_some()
                || !["enabled", "allow", "action"]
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
/// 供调用方检查缓存是否需要丢弃。失败时并入禁令也算新一代。
pub fn generation() -> u64 {
    DENY.lock().unwrap().generation()
}
pub fn denied(machine: &str, id: &str) -> bool {
    DENY.lock().unwrap().is_denied(machine, id)
}

/// 复用 WP17 的快照，结果的生命期绑定在调用者持有的快照上。
#[allow(dead_code)]
pub struct Refinery(Arc<super::recipe::RecipeSet>);
#[allow(dead_code)]
impl Refinery {
    pub fn snapshot(h: &mut dyn ServerHost) -> Self {
        Self(super::recipe_host::recipes(h))
    }
    pub fn distill(&self, fluid: &str) -> Option<&super::recipe::DistillRecipe> {
        self.0
            .find_distill(fluid)
            .filter(|r| !denied("distiller", &r.id))
    }
    pub fn heating(&self, fluid: &str) -> Option<&super::recipe::HeatRecipe> {
        self.0
            .find_heating(fluid)
            .filter(|r| !denied("heat_exchanger", &r.id))
    }
    pub fn cooling(&self, fluid: &str) -> Option<&super::recipe::HeatRecipe> {
        self.0
            .find_cooling(fluid)
            .filter(|r| !denied("heat_exchanger", &r.id))
    }
}
pub fn lookup(
    h: &dyn ServerHost,
    l: LevelRef,
    cells: &[Option<ItemStack>],
) -> Option<Assembled<ItemStack>> {
    let g = Grid::trim(3, 3, cells);
    let a = craft_host::for_grid(h, l, g.width as u32, g.height as u32, g.cells).ok()??;
    (!denied("auto_workbench", &a.recipe)).then_some(a)
}
pub fn preview(h: &dyn ClientHost, data: &[i32]) -> Option<ItemStack> {
    items::read(h, data.get(18..20))
}

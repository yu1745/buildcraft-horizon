//! 管内语句沿用 WP04 的注册表、可选组与覆盖判断。能力读写由 ServerWorld 提供。
use super::st::*;
use std::sync::{LazyLock, Once};
use crate::core::items::DYES;

const COLOUR: usize = 31;
const PRESET: usize = COLOUR + DYES.len();
const PRESETS: [&str; 4] = ["red", "green", "blue", "yellow"];
const KINDS: [&str; 4] = ["iron_power", "diamond_power", "iron_fe", "diamond_fe"];

struct Entry {
    index: usize,
    id: String,
    icon: String,
}
static ENTRIES: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let mut out = vec![];
    for (id, name) in [
        ("pipe_contains_items", "containsitems"),
        ("pipe_contains_fluids", "containsfluids"),
        ("powerRequested", "requestsenergy"),
    ] {
        out.push(Entry {
            index: out.len(),
            id: format!("buildcraft:{id}"),
            icon: format!("buildcrafttransport:gui/triggers/trigger_pipecontents_{name}"),
        })
    }
    for suffix in ["iron", "diamond", "iron_fe", "diamond_fe"] {
        let pre = if suffix.ends_with("_fe") { "fe_" } else { "" };
        for (shift, image) in [256, 128, 64, 16, 8, 2, 0].into_iter().enumerate() {
            out.push(Entry {
                index: out.len(),
                id: format!("buildcraft:pipe.power_limit.{suffix}_s{shift}"),
                icon: format!("buildcrafttransport:gui/triggers/trigger_{pre}limiter_m{image}"),
            });
        }
    }
    for dye in DYES {
        out.push(Entry {
            index: out.len(),
            id: format!("buildcraft:pipe.color.{dye}"),
            icon: format!("buildcraftcore:gui/items/paintbrush/{dye}"),
        });
    }
    for dye in PRESETS {
        out.push(Entry {
            index: out.len(),
            id: format!("buildcraft:extraction.preset.{dye}"),
            icon: format!("buildcrafttransport:gui/triggers/extraction_preset_{dye}"),
        });
    }
    out
});
static ALL: LazyLock<Vec<&'static dyn Statement>> =
    LazyLock::new(|| ENTRIES.iter().map(|e| e as &dyn Statement).collect());
pub fn register() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        for &s in ALL.iter() {
            register_statement(s)
        }
    });
}
pub fn choices(kind: &str, out: &mut Vec<Wrapper>) {
    let index = if kind.ends_with("_item") {
        0
    } else if kind.ends_with("_fluid") {
        1
    } else if kind.ends_with("_power") || kind.ends_with("_fe") {
        2
    } else {
        return;
    };
    let mut add = |i: usize| out.extend(Wrapper::wrap(ALL[i], None));
    add(index);
    match kind {
        "lapis_item" | "daizuli_item" => (COLOUR..PRESET).for_each(&mut add),
        "emzuli_item" => (PRESET..ALL.len()).for_each(&mut add),
        _ => {}
    }
    if let Some(n) = KINDS.iter().position(|k| *k == kind) {
        for i in 0..7 {
            add(3 + n * 7 + i)
        }
    }
}
impl Statement for Entry {
    fn id(&self) -> &'static str {
        &ENTRIES[self.index].id
    }
    fn class(&self) -> StatementClass {
        if self.index < 3 {
            StatementClass::Trigger
        } else {
            StatementClass::Action
        }
    }
    fn scope(&self) -> Scope {
        Scope::Internal
    }
    fn max_parameters(&self) -> usize {
        usize::from(self.index < 2)
    }
    fn description_key(&self) -> &'static str {
        match self.index {
            0 => "gate.trigger.pipe.containsItems",
            1 => "gate.trigger.pipe.containsFluids",
            2 => "gate.trigger.pipe.requestsEnergy",
            3..=16 => "gate.action.pipe.power_limit",
            17..COLOUR => "gate.action.pipe.fe_limit",
            COLOUR..PRESET => "gate.action.pipe.item.color",
            _ => "gate.action.extraction",
        }
    }
    fn description_arg(&self) -> Option<&'static str> {
        match self.index {
            COLOUR..PRESET => Some(DYES[self.index - COLOUR]),
            PRESET.. => Some(PRESETS[self.index - PRESET]),
            _ => None,
        }
    }
    fn icon(&self) -> &'static str {
        &ENTRIES[self.index].icon
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        if self.index < 3 {
            return &ALL[self.index..=self.index];
        }
        match self.index {
            COLOUR..PRESET => &ALL[COLOUR..PRESET],
            PRESET.. => &ALL[PRESET..],
            _ => {
                let start = 3 + (self.index - 3) / 7 * 7;
                &ALL[start..start + 7]
            }
        }
    }
    fn create_parameter(&self, i: usize) -> Option<Parameter> {
        (i < self.max_parameters()).then(|| Parameter::Stack(StackParam::empty()))
    }
    fn is_active(&self, w: &mut dyn World, _: StmtCtx, p: &[Option<Parameter>]) -> bool {
        let filter = p
            .first()
            .and_then(Option::as_ref)
            .and_then(Parameter::item_stack);
        match self.index {
            0 => w.pipe_has_item(filter.as_ref()),
            1 => {
                let f = filter.and_then(|s| w.contained_fluid(&s));
                w.pipe_has_fluid(f.as_ref())
            }
            2 => w.pipe_requests_power(),
            _ => false,
        }
    }
    fn activate(&self, w: &mut dyn World, _: StmtCtx, _: &[Option<Parameter>]) {
        match self.index {
            3..COLOUR => {
                let i = self.index - 3;
                w.pipe_limit(KINDS[i / 7], (i % 7) as u8);
            }
            COLOUR..PRESET => w.pipe_colour((self.index - COLOUR) as u8),
            PRESET.. => w.pipe_preset(self.index - PRESET),
            _ => {}
        }
    }
}

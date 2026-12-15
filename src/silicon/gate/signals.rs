//! 线色内部用 DyeColor 的 0..15，调用 WP08 时再转成 1..16。
use super::st::*;
use std::sync::{LazyLock, Once};
const INPUT: &str = "buildcraft:pipeWireTrigger";
const OUTPUT: &str = "buildcraft:pipeWireAction";
const COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
struct Signal {
    index: usize,
    id: String,
    icon: String,
}
static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
    (0..48)
        .map(|index| {
            let colour = COLOURS[if index < 32 { index / 2 } else { index - 32 }];
            let state = if index < 32 && index % 2 != 0 {
                "inactive"
            } else {
                "active"
            };
            Signal {
                index,
                id: if index < 32 {
                    format!("buildcraft:pipe.wire.input.{colour}.{state}")
                } else {
                    format!("buildcraft:pipe.wire.output.{colour}")
                },
                icon: format!(
                    "buildcrafttransport:gui/triggers/trigger_pipesignal_{colour}_{state}"
                ),
            }
        })
        .collect()
});
static ALL: LazyLock<Vec<&'static dyn Statement>> =
    LazyLock::new(|| SIGNALS.iter().map(|s| s as &dyn Statement).collect());
fn colour(p: &Parameter) -> Option<(u8, bool)> {
    let Parameter::Custom { data, .. } = p else {
        return None;
    };
    let id = data.get_byte("color")? as u8;
    (id < 16).then(|| (id, data.get_byte("active") == Some(1)))
}
fn param(trigger: bool, entry: Option<(u8, bool)>) -> Parameter {
    let mut data = Nbt::compound();
    if let Some((c, on)) = entry {
        data.put("color", Nbt::Byte(c as i8));
        if trigger {
            data.put("active", Nbt::Byte(on as i8))
        }
    }
    Parameter::Custom {
        kind: if trigger { INPUT } else { OUTPUT }.into(),
        data,
    }
}
fn possible(p: &Parameter) -> Vec<Parameter> {
    let trigger = p.kind() == INPUT;
    let mut out = vec![param(trigger, None)];
    for c in 0..16 {
        out.push(param(trigger, Some((c, true))));
        if trigger {
            out.push(param(true, Some((c, false))))
        }
    }
    out
}
pub fn register() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        for &s in ALL.iter() {
            register_statement(s)
        }
        for kind in [INPUT, OUTPUT] {
            register_parameter_sprite(kind, |p| {
                let (c, on) = colour(p)?;
                Some(
                    SIGNALS[2 * c as usize + usize::from(!on && p.kind() == INPUT)]
                        .icon
                        .clone(),
                )
            });
            register_parameter(
                kind,
                ParameterType {
                    read: |n| {
                        let c = n.get_byte("color").map(|v| v as u8).filter(|v| *v < 16);
                        Some(param(
                            n.get_str("kind")? == INPUT,
                            c.map(|v| (v, n.get_byte("active") == Some(1))),
                        ))
                    },
                    write: |_, _| {},
                    on_click: |_, _, _, _| None,
                    possible,
                    possible_ordered: |_| false,
                    rotate_left: Clone::clone,
                    draw_type: |_| DrawType::SpriteOnly,
                },
            );
        }
    });
}
pub fn choices(wires: &[u8; 8], out: &mut Vec<Wrapper>) {
    for c in 0..16 {
        if !wires.contains(&(c as u8 + 1)) {
            continue;
        }
        for index in [2 * c, 2 * c + 1, 32 + c] {
            out.extend(Wrapper::wrap(ALL[index], None))
        }
    }
}
fn matches(mask: u16, base: (u8, bool), params: &[Option<Parameter>]) -> bool {
    std::iter::once(base)
        .chain(params.iter().flatten().filter_map(colour))
        .all(|(c, on)| (mask & (1 << c) != 0) == on)
}
fn emitted(c: u8, params: &[Option<Parameter>]) -> u16 {
    params
        .iter()
        .flatten()
        .filter_map(colour)
        .fold(1 << c, |mask, (c, _)| mask | 1 << c)
}
impl Statement for Signal {
    fn id(&self) -> &'static str {
        &SIGNALS[self.index].id
    }
    fn class(&self) -> StatementClass {
        if self.index < 32 {
            StatementClass::Trigger
        } else {
            StatementClass::Action
        }
    }
    fn scope(&self) -> Scope {
        Scope::Internal
    }
    fn max_parameters(&self) -> usize {
        3
    }
    fn description_key(&self) -> &'static str {
        if self.index >= 32 {
            "gate.action.pipe.wire"
        } else if self.index % 2 == 0 {
            "gate.trigger.pipe.wire.active"
        } else {
            "gate.trigger.pipe.wire.inactive"
        }
    }
    fn icon(&self) -> &'static str {
        &SIGNALS[self.index].icon
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        if self.index < 32 {
            &ALL[..32]
        } else {
            &ALL[32..]
        }
    }
    fn create_parameter(&self, i: usize) -> Option<Parameter> {
        (i < 3).then(|| param(self.index < 32, None))
    }
    fn is_active(&self, w: &mut dyn World, _: StmtCtx, p: &[Option<Parameter>]) -> bool {
        self.index < 32
            && matches(
                w.pipe_signals(),
                ((self.index / 2) as u8, self.index % 2 == 0),
                p,
            )
    }
    fn activate(&self, w: &mut dyn World, _: StmtCtx, p: &[Option<Parameter>]) {
        if self.index >= 32 {
            w.emit_signals(emitted((self.index - 32) as u8, p))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_colours_and_parameters() {
        register();
        for c in 0..16 {
            let other = (c + 3) % 16;
            let p = param(false, Some((other, true)));
            assert_eq!(read_parameter(&write_parameter(&p)), Some(p.clone()));
            let mask = emitted(c, &[Some(p)]);
            assert_eq!(mask, (1 << c) | (1 << other));
            for expected in [false, true] {
                let filter = param(true, Some((other, expected)));
                assert_eq!(
                    read_parameter(&write_parameter(&filter)),
                    Some(filter.clone())
                );
                assert_eq!(matches(mask, (c, true), &[Some(filter)]), expected);
                assert!(!matches(mask, (c, false), &[]));
            }
        }
        let mut list = vec![];
        choices(&[1, 16, 1, 0, 0, 0, 0, 0], &mut list);
        assert_eq!(list.len(), 6);
        assert_eq!(list[5].id(), "buildcraft:pipe.wire.output.black");
    }
}

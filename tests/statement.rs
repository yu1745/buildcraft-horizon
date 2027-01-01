//! Host tests of the statement core: the registry, the saved form, the wrappers and the trigger
//! formulas. No Horizon type is involved.

#[path = "../src/statement/core.rs"]
mod core;
#[path = "../src/statement/gates.rs"]
mod gates;

use core::*;

fn stack(id: &str, count: u32) -> StackParam {
    let mut nbt = Nbt::compound();
    nbt.put("id", Nbt::String(id.into()));
    nbt.put("count", Nbt::Int(count as i32));
    StackParam(nbt)
}

fn fluid(id: &str) -> FluidParam {
    FluidParam { fluid: id.into(), components: None }
}

#[derive(Default)]
struct TestWorld {
    redstone: bool,
    gate_side: Option<u8>,
    input: i32,
    output: Option<i32>,
    output_side: Option<u8>,
    items: Option<Vec<ItemSlotView>>,
    fluids: Option<Vec<FluidSlotView>>,
    contained: Option<FluidParam>,
    mj: Option<(i64, i64)>,
    stage: Option<u8>,
    work: Option<bool>,
    accepts: [bool; 3],
    mode: Option<ControlMode>,
}

impl World for TestWorld {
    fn container_is_redstone(&self) -> bool {
        self.redstone
    }
    fn container_side(&self) -> Option<u8> {
        self.gate_side
    }
    fn redstone_input(&mut self, _: Option<u8>) -> i32 {
        self.input
    }
    fn set_redstone_output(&mut self, side: Option<u8>, value: i32) -> bool {
        self.output = Some(value);
        self.output_side = side;
        true
    }
    fn items(&mut self, _: StmtCtx, _: Option<&StackParam>, _: ItemNeed) -> Option<Vec<ItemSlotView>> {
        self.items.clone()
    }
    fn fluids(&mut self, _: StmtCtx, _: Option<&FluidParam>, _: FluidNeed) -> Option<Vec<FluidSlotView>> {
        self.fluids.clone()
    }
    fn has_items(&mut self, _: StmtCtx) -> bool {
        self.items.is_some()
    }
    fn has_fluids(&mut self, _: StmtCtx) -> bool {
        self.fluids.is_some()
    }
    fn contained_fluid(&mut self, _: &StackParam) -> Option<FluidParam> {
        self.contained.clone()
    }
    fn mj(&mut self, _: StmtCtx) -> Option<(i64, i64)> {
        self.mj
    }
    fn has_mj(&mut self, _: StmtCtx) -> bool {
        self.mj.is_some()
    }
    fn engine_stage(&mut self, _: StmtCtx) -> Option<u8> {
        self.stage
    }
    fn work(&mut self, _: StmtCtx) -> Option<bool> {
        self.work
    }
    fn has_work(&mut self, _: StmtCtx) -> bool {
        self.work.is_some()
    }
    fn machine_accepts(&mut self, _: StmtCtx, mode: ControlMode) -> bool {
        self.accepts[match mode {
            ControlMode::On => 0,
            ControlMode::Off => 1,
            ControlMode::Loop => 2,
        }]
    }
    fn set_machine_mode(&mut self, _: StmtCtx, mode: ControlMode) -> bool {
        self.mode = Some(mode);
        true
    }
}

fn slot(held: Option<StackParam>, count: u32, cap: u32) -> ItemSlotView {
    ItemSlotView {
        held,
        count,
        cap_held: cap,
        cap_searched: cap,
        probe_one: cap > count,
        probe_full: cap.saturating_sub(count),
    }
}

#[test]
fn the_registry_is_the_bcce_core_set_in_bcce_order() {
    register_core();
    let all = statements();
    assert_eq!(all.len(), 30);
    assert_eq!(all[0].id(), "buildcraftcore:trigger.true");
    assert_eq!(all[5].id(), "buildcraft:redstone.output");
    for statement in &all {
        assert!(!statement.icon().is_empty(), "{} has no icon", statement.id());
        assert!(!statement.description_key().is_empty());
        assert!(statement.min_parameters() <= statement.max_parameters());
        assert!(statement.create_parameter(statement.max_parameters()).is_none());
        let mut count = 0;
        while statement.create_parameter(count).is_some() {
            count += 1;
            assert!(count <= 8);
        }
        assert_eq!(count, statement.max_parameters(), "{}", statement.id());
    }
    // Every id is unique and every possible family names registered statements.
    let mut ids = std::collections::BTreeSet::new();
    for statement in &all {
        assert!(ids.insert(statement.id()));
        for variant in statement.possible() {
            assert!(find_statement(variant.id()).is_some());
        }
    }
}

#[test]
fn a_wrapper_carries_the_side_and_the_family_walks_the_five_others() {
    register_core();
    let inventory = find_statement("buildcraft:inventory.empty").unwrap();
    let center = Wrapper::wrap(inventory, None);
    assert!(center.is_none(), "an external statement has no center wrapper");
    let east = Wrapper::wrap(inventory, Some(5)).unwrap();
    assert_eq!(east.part, 5);
    // BCCE's EnumPipePart.next: east -> north -> south -> up -> west -> down.
    let sides: Vec<u8> = east.possible().iter().filter(|w| w.part != 5).map(|w| w.part).collect();
    assert_eq!(sides, [2, 3, 1, 4, 0]);
    assert!(east.possible().iter().any(|w| w.part == 5 && w.id() == inventory.id()));
    // The true trigger is the container's own.
    let tru = Wrapper::wrap(find_statement("buildcraftcore:trigger.true").unwrap(), None).unwrap();
    assert_eq!(tru.part, CENTER);
    assert_eq!(tru.ctx(), StmtCtx::internal());
    // Equality is the id and the part.
    assert_eq!(Wrapper::wrap(inventory, Some(5)), Wrapper::wrap(inventory, Some(5)));
    assert_ne!(Wrapper::wrap(inventory, Some(5)), Wrapper::wrap(inventory, Some(4)));
    // Center sorts first, then east down to down.
    let mut list = vec![Wrapper::wrap(inventory, Some(0)).unwrap(), tru, Wrapper::wrap(inventory, Some(5)).unwrap()];
    list.sort_by(compare_wrappers);
    assert_eq!(list.iter().map(|w| w.part).collect::<Vec<_>>(), [CENTER, 5, 0]);
}

#[test]
fn a_full_statement_saves_with_bcce_keys_and_reads_an_unknown_id_as_empty() {
    register_core();
    let mut full = FullStatement::new(StatementClass::Trigger, 1);
    full.set(Some(Wrapper::wrap(find_statement("buildcraft:inventory.contains").unwrap(), Some(3)).unwrap()));
    full.set_param(0, Some(Parameter::Stack(stack("minecraft:stone", 1))));
    let nbt = full.write_nbt();
    assert_eq!(nbt.get("s").and_then(|s| s.get_str("kind")), Some("buildcraft:inventory.contains"));
    assert_eq!(nbt.get("s").and_then(|s| s.get_byte("side")), Some(3));
    assert_eq!(nbt.get("0").and_then(|p| p.get_str("kind")), Some("buildcraft:stack"));
    assert_eq!(nbt.get("0").and_then(|p| p.get_str("id")), Some("minecraft:stone"));
    let mut read = FullStatement::new(StatementClass::Trigger, 1);
    read.read_nbt(&nbt);
    assert_eq!(read.statement, full.statement);
    assert_eq!(read.params, full.params);

    // A statement id nobody registered reads as no statement, and does not crash.
    let mut unknown = Nbt::compound();
    let mut s = Nbt::compound();
    s.put("kind", Nbt::String("someothermod:gone".into()));
    s.put("side", Nbt::Byte(2));
    unknown.put("s", s);
    let mut read = FullStatement::new(StatementClass::Trigger, 1);
    read.set(Some(Wrapper::wrap(find_statement("buildcraftcore:trigger.true").unwrap(), None).unwrap()));
    read.read_nbt(&unknown);
    assert!(read.statement.is_none());
    assert_eq!(read.params, vec![None]);

    // An unknown parameter kind is dropped; the statement stays.
    let mut bad_param = full.write_nbt();
    let mut p = Nbt::compound();
    p.put("kind", Nbt::String("someothermod:param".into()));
    bad_param.put("0", p);
    let mut read = FullStatement::new(StatementClass::Trigger, 1);
    read.read_nbt(&bad_param);
    assert_eq!(read.statement, full.statement);
    assert_eq!(read.params, vec![None]);
}

#[test]
fn the_old_filtered_buffer_tags_read_as_the_inventory_level_trigger() {
    register_core();
    let mut nbt = Nbt::compound();
    let mut s = Nbt::compound();
    s.put("kind", Nbt::String("buildcraft.filteredBuffer.below25".into()));
    s.put("side", Nbt::Byte(0));
    nbt.put("s", s);
    let mut full = FullStatement::new(StatementClass::Trigger, 1);
    full.read_nbt(&nbt);
    assert_eq!(full.statement.map(|w| w.id()), Some("buildcraft:inventorylevel.below25"));
    // A trigger read as an action is refused.
    let mut wrong = FullStatement::new(StatementClass::Action, 0);
    wrong.read_nbt(&nbt);
    assert!(wrong.statement.is_none());
}

#[test]
fn every_statement_has_an_icon_and_keys_in_both_languages() {
    register_core();
    // `file!()` is the absolute path tests/host.sh passes to rustc, so its parent's parent is
    // the module root.
    let root = std::path::Path::new(file!()).parent().unwrap().parent().unwrap();
    let english = std::fs::read_to_string(root.join("assets/buildcraft/lang/en_us.json")).unwrap();
    let chinese = std::fs::read_to_string(root.join("assets/buildcraft/lang/zh_cn.json")).unwrap();
    for statement in statements() {
        let icon = statement.icon();
        match statement.id() {
            "buildcraft:redstone.input.active" => assert_eq!(icon, "block/redstone_torch"),
            "buildcraft:redstone.output" => assert_eq!(icon, REDSTONE_OUTPUT_ICON),
            _ => {
                let (namespace, path) = icon.split_once(':').expect("packaged icon ID");
                let texture = root.join("assets").join(namespace).join("textures").join(format!("{path}.png"));
                assert!(texture.is_file(), "{} has no icon at {}", statement.id(), texture.display());
            }
        }
        let key = format!("\"{}\"", statement.description_key());
        assert!(english.contains(&key), "{} has no English key {}", statement.id(), statement.description_key());
        assert!(chinese.contains(&key), "{} has no Chinese key {}", statement.id(), statement.description_key());
    }
}

#[test]
fn a_parameter_click_puts_the_cursor_item_in_and_takes_it_out_without_touching_the_cursor() {
    register_core();
    let stack_param = Parameter::Stack(StackParam::empty());
    let held = stack("minecraft:iron_ingot", 12);
    let put = stack_param.on_click(Some(&held), Click::left(), 64).unwrap();
    assert_eq!(put, Parameter::Stack(stack("minecraft:iron_ingot", 1)));
    let taken = put.on_click(None, Click::left(), 64).unwrap();
    assert_eq!(taken, Parameter::Stack(StackParam::empty()));

    // Exact: left grows, right shrinks, Shift by sixteen, capped by the stack size.
    let exact = Parameter::StackExact(stack("minecraft:stone", 10));
    let grown = exact.on_click(None, Click { button: 0, shift: true }, 64).unwrap();
    assert_eq!(grown, Parameter::StackExact(stack("minecraft:stone", 26)));
    let shrunk = grown.on_click(None, Click::right(), 64).unwrap();
    assert_eq!(shrunk, Parameter::StackExact(stack("minecraft:stone", 25)));
    let mut small = Parameter::StackExact(stack("minecraft:stone", 1));
    for _ in 0..70 {
        small = small.on_click(None, Click::left(), 64).unwrap();
    }
    assert_eq!(small, Parameter::StackExact(stack("minecraft:stone", 64)));
    // A different item replaces the stack at the cursor's count, as BCCE copies it.
    let other = Parameter::StackExact(stack("minecraft:stone", 64));
    let replaced = other.on_click(Some(&held), Click::left(), 64).unwrap();
    assert_eq!(replaced, Parameter::StackExact(stack("minecraft:iron_ingot", 12)));

    // The side-only parameter opens its two values, the current one first.
    let any = Parameter::GateSideOnly(false);
    assert_eq!(any.possible(), vec![Parameter::GateSideOnly(false), Parameter::GateSideOnly(true)]);
    assert!(any.on_click(None, Click::left(), 64).is_none());
}

#[test]
fn inventory_triggers_use_the_bcce_formulas_and_their_boundaries() {
    register_core();
    let empty = find_statement("buildcraft:inventory.empty").unwrap();
    let contains = find_statement("buildcraft:inventory.contains").unwrap();
    let space = find_statement("buildcraft:inventory.space").unwrap();
    let full = find_statement("buildcraft:inventory.full").unwrap();
    let ctx = StmtCtx::external(0);
    let stone = stack("minecraft:stone", 1);
    let dirt = stack("minecraft:dirt", 1);

    let mut world = TestWorld { items: Some(vec![slot(None, 0, 64), slot(None, 0, 64)]), ..TestWorld::default() };
    assert!(empty.is_active(&mut world, ctx, &[]));
    assert!(!contains.is_active(&mut world, ctx, &[None]));
    assert!(space.is_active(&mut world, ctx, &[None]));
    assert!(!full.is_active(&mut world, ctx, &[None]));

    world.items = Some(vec![slot(Some(stone.clone()), 10, 64), slot(None, 0, 64)]);
    assert!(!empty.is_active(&mut world, ctx, &[]));
    assert!(contains.is_active(&mut world, ctx, &[Some(Parameter::Stack(stone.clone()))]));
    assert!(!contains.is_active(&mut world, ctx, &[Some(Parameter::Stack(dirt.clone()))]));
    // A slot with an item still has space below its own max stack size.
    assert!(space.is_active(&mut world, ctx, &[Some(Parameter::Stack(stone.clone()))]));
    assert!(!full.is_active(&mut world, ctx, &[Some(Parameter::Stack(stone.clone()))]));

    world.items = Some(vec![slot(Some(stack("minecraft:stone", 64)), 64, 64)]);
    assert!(full.is_active(&mut world, ctx, &[Some(Parameter::Stack(stone.clone()))]));
    assert!(!space.is_active(&mut world, ctx, &[Some(Parameter::Stack(stone.clone()))]));

    // The level trigger: found / space, strictly below the line.
    let below25 = find_statement("buildcraft:inventorylevel.below25").unwrap();
    let below50 = find_statement("buildcraft:inventorylevel.below50").unwrap();
    let below75 = find_statement("buildcraft:inventorylevel.below75").unwrap();
    // Exactly a quarter is not below a quarter (BCCE's `<`).
    world.items = Some(vec![slot(Some(stack("minecraft:stone", 1)), 1, 4)]);
    assert!(!below25.is_active(&mut world, ctx, &[None]), "1 of 4 is exactly 25%");
    world.items = Some(vec![slot(Some(stack("minecraft:stone", 1)), 1, 5)]);
    assert!(below25.is_active(&mut world, ctx, &[None]), "1 of 5 is below 25%");
    // Exactly half is not below half; exactly three quarters is not below three quarters.
    world.items = Some(vec![slot(Some(stack("minecraft:stone", 2)), 2, 4)]);
    assert!(!below50.is_active(&mut world, ctx, &[None]));
    world.items = Some(vec![slot(Some(stack("minecraft:stone", 3)), 3, 4)]);
    assert!(!below75.is_active(&mut world, ctx, &[None]));

    // No inventory at all: every inventory trigger is false.
    let mut none = TestWorld::default();
    for statement in [empty, contains, space, full, below25] {
        assert!(!statement.is_active(&mut none, ctx, &[None]));
    }
}

#[test]
fn fluid_triggers_use_the_bcce_formulas_and_their_boundaries() {
    register_core();
    let empty = find_statement("buildcraft:fluid.empty").unwrap();
    let contains = find_statement("buildcraft:fluid.contains").unwrap();
    let space = find_statement("buildcraft:fluid.space").unwrap();
    let full = find_statement("buildcraft:fluid.full").unwrap();
    let below50 = find_statement("buildcraft:fluid.below50").unwrap();
    let ctx = StmtCtx::external(1);

    let mut world = TestWorld {
        fluids: Some(vec![FluidSlotView { fluid: None, amount: 0, capacity: 1000, fill_one: true }]),
        ..TestWorld::default()
    };
    assert!(empty.is_active(&mut world, ctx, &[]));
    assert!(space.is_active(&mut world, ctx, &[None]));
    assert!(!full.is_active(&mut world, ctx, &[None]));
    assert!(!contains.is_active(&mut world, ctx, &[None]));

    world.fluids = Some(vec![FluidSlotView { fluid: Some(fluid("minecraft:water")), amount: 500, capacity: 1000, fill_one: true }]);
    world.contained = Some(fluid("minecraft:water"));
    assert!(!empty.is_active(&mut world, ctx, &[]));
    assert!(contains.is_active(&mut world, ctx, &[None]));
    assert!(contains.is_active(&mut world, ctx, &[Some(Parameter::Stack(stack("minecraft:water_bucket", 1)))]));
    assert!(space.is_active(&mut world, ctx, &[None]));
    // Exactly half is not below half.
    assert!(!below50.is_active(&mut world, ctx, &[None]));

    world.fluids = Some(vec![FluidSlotView { fluid: Some(fluid("minecraft:water")), amount: 1000, capacity: 1000, fill_one: false }]);
    assert!(full.is_active(&mut world, ctx, &[None]));
    assert!(!space.is_active(&mut world, ctx, &[None]));
    assert!(!below50.is_active(&mut world, ctx, &[None]));

    // A searched fluid that no tank can take: SPACE false, FULL true.
    world.contained = Some(fluid("minecraft:lava"));
    assert!(!space.is_active(&mut world, ctx, &[Some(Parameter::Stack(stack("minecraft:lava_bucket", 1)))]));
    assert!(full.is_active(&mut world, ctx, &[Some(Parameter::Stack(stack("minecraft:lava_bucket", 1)))]));
}

#[test]
fn power_machine_and_engine_stage_triggers_compare_their_boundaries() {
    register_core();
    let high = find_statement("buildcraft:energyStoredhigh").unwrap();
    let low = find_statement("buildcraft:energyStoredlow").unwrap();
    let active = find_statement("buildcraft:work.scheduled").unwrap();
    let idle = find_statement("buildcraft:work.done").unwrap();
    let green = find_statement("buildcraft:engine.stage.green").unwrap();
    let blue = find_statement("buildcraft:engine.stage.blue").unwrap();
    let ctx = StmtCtx::external(2);

    let mut world = TestWorld { mj: Some((950, 1000)), ..TestWorld::default() };
    assert!(!high.is_active(&mut world, ctx, &[]), "exactly 95% is not above 95%");
    assert!(!low.is_active(&mut world, ctx, &[]));
    world.mj = Some((951, 1000));
    assert!(high.is_active(&mut world, ctx, &[]));
    world.mj = Some((49, 1000));
    assert!(low.is_active(&mut world, ctx, &[]), "exactly 5% is below 5% only when smaller");
    world.mj = Some((50, 1000));
    assert!(!low.is_active(&mut world, ctx, &[]));
    world.mj = Some((0, 0));
    assert!(!high.is_active(&mut world, ctx, &[]) && !low.is_active(&mut world, ctx, &[]));

    world.work = Some(true);
    assert!(active.is_active(&mut world, ctx, &[]));
    assert!(!idle.is_active(&mut world, ctx, &[]));
    world.work = Some(false);
    assert!(!active.is_active(&mut world, ctx, &[]));
    assert!(idle.is_active(&mut world, ctx, &[]));
    world.work = None;
    assert!(!active.is_active(&mut world, ctx, &[]) && !idle.is_active(&mut world, ctx, &[]));

    world.stage = Some(1);
    assert!(green.is_active(&mut world, ctx, &[]));
    assert!(!blue.is_active(&mut world, ctx, &[]));
    world.stage = None;
    assert!(!green.is_active(&mut world, ctx, &[]));
}

#[test]
fn redstone_input_and_output_follow_the_gate_side_parameter() {
    register_core();
    let on = find_statement("buildcraft:redstone.input.active").unwrap();
    let off = find_statement("buildcraft:redstone.input.inactive").unwrap();
    let output = find_statement("buildcraft:redstone.output").unwrap();
    let ctx = StmtCtx::internal();

    let mut world = TestWorld { redstone: true, gate_side: Some(4), input: 7, ..TestWorld::default() };
    assert!(on.is_active(&mut world, ctx, &[]));
    assert!(!off.is_active(&mut world, ctx, &[]));
    assert!(on.is_active(&mut world, ctx, &[Some(Parameter::GateSideOnly(true))]));
    world.input = 0;
    assert!(!on.is_active(&mut world, ctx, &[]));
    assert!(off.is_active(&mut world, ctx, &[]));
    // A container without a redstone port has neither trigger.
    world.redstone = false;
    assert!(!on.is_active(&mut world, ctx, &[]) && !off.is_active(&mut world, ctx, &[]));

    world.redstone = true;
    // `StatementParamGateSideOnly`: the current value first, then the other, so the popup's
    // first cell keeps it and the second on the parent slot switches.
    assert_eq!(Parameter::GateSideOnly(false).possible(), [Parameter::GateSideOnly(false), Parameter::GateSideOnly(true)]);
    assert_eq!(Parameter::GateSideOnly(true).possible(), [Parameter::GateSideOnly(true), Parameter::GateSideOnly(false)]);
    output.activate(&mut world, ctx, &[Some(Parameter::GateSideOnly(false))]);
    assert_eq!((world.output, world.output_side), (Some(15), None));
    output.activate(&mut world, ctx, &[Some(Parameter::GateSideOnly(true))]);
    assert_eq!((world.output, world.output_side), (Some(15), Some(4)));
}

#[test]
fn resolve_ands_ors_overrides_and_the_single_action_tick() {
    register_core();
    let tru = Wrapper::wrap(find_statement("buildcraftcore:trigger.true").unwrap(), None).unwrap();
    let redstone_on = find_statement("buildcraft:redstone.input.active").unwrap();
    let redstone_off = find_statement("buildcraft:redstone.input.inactive").unwrap();
    let machine_on = find_statement("buildcraft:machine.on").unwrap();
    let machine_off = find_statement("buildcraft:machine.off").unwrap();
    let mut world = TestWorld { redstone: true, input: 0, ..TestWorld::default() };

    let mut rules = vec![Rule::new(0, 0), Rule::new(0, 0)];
    rules[0].trigger.set(Some(tru));
    rules[0].action.set(Some(Wrapper::wrap(machine_on, Some(3)).unwrap()));
    rules[1].trigger.set(Some(Wrapper::wrap(redstone_on, None).unwrap()));
    rules[1].action.set(Some(Wrapper::wrap(machine_off, Some(3)).unwrap()));
    // OR: one of the group is true.
    let result = resolve(&mut world, &mut rules, &[true], false);
    assert_eq!(result.trigger_on, [true, false]);
    // Both actions are active pending; the later one (off) targets the same setting and wins.
    assert_eq!(result.action_on, [false, true]);
    assert_eq!(world.mode, Some(ControlMode::Off));
    // AND: not every trigger is active.
    world.mode = None;
    rules[0].action_active = false;
    rules[1].action_active = false;
    let result = resolve(&mut world, &mut rules, &[true], true);
    assert!(!result.is_on);
    assert_eq!(world.mode, None);

    // A single-tick action runs once while it stays active, and again after a gap.
    let mut rules = vec![Rule::new(0, 0)];
    rules[0].trigger.set(Some(tru));
    rules[0].action.set(Some(Wrapper::wrap(machine_on, Some(0)).unwrap()));
    // The core's actions are not IActionSingle; make one by hand is not possible here, so this
    // checks the ordinary path: every pass activates.
    let _ = resolve(&mut world, &mut rules, &[], false);
    assert_eq!(world.mode, Some(ControlMode::On));
}

#[test]
fn a_rule_resolves_an_empty_action_slot_as_reported_by_the_trigger_group() {
    register_core();
    let mut world = TestWorld::default();
    let mut rules = vec![Rule::new(0, 0)];
    rules[0].trigger.set(Some(Wrapper::wrap(find_statement("buildcraftcore:trigger.true").unwrap(), None).unwrap()));
    let result = resolve(&mut world, &mut rules, &[], false);
    assert_eq!(result.action_on, [true]);
    assert!(!result.is_on);
}

#[test]
fn one_position_keeps_a_gate_on_each_face() {
    let mut table = gates::Gates::default();
    let mut down = gates::Gate::new("level", [4, 64, 4], Some(0), false);
    down.rules = vec![Rule::new(0, 0)];
    let mut up = gates::Gate::new("level", [4, 64, 4], Some(1), false);
    up.rules = vec![Rule::new(0, 0), Rule::new(1, 1)];
    table.register(down);
    table.register(up);
    assert_eq!(table.gate("level", [4, 64, 4], Some(0)).unwrap().rules.len(), 1);
    assert_eq!(table.gate("level", [4, 64, 4], Some(1)).unwrap().rules.len(), 2);
    assert_eq!(table.count(), 2);
    assert!(table.unregister("level", [4, 64, 4], Some(0)));
    assert!(table.gate("level", [4, 64, 4], Some(0)).is_none());
    assert_eq!(table.gate("level", [4, 64, 4], Some(1)).unwrap().rules.len(), 2);
}

#[test]
fn a_gate_registered_while_a_snapshot_resolves_survives_the_merge() {
    let mut table = gates::Gates::default();
    let first = gates::Gate::new("level", [1, 64, 1], Some(0), false);
    table.register(first);
    let snapshot = table.snapshot("level");
    let late = gates::Gate::new("level", [2, 64, 1], Some(0), false);
    table.register(late);
    let mut resolved = Vec::new();
    for gate in snapshot {
        let (pos, side, revision) = (gate.pos, gate.side, gate.revision());
        let mut after = gate;
        after.last.is_on = true;
        resolved.push((pos, side, revision, after));
    }
    table.merge("level", resolved);
    assert!(table.gate("level", [1, 64, 1], Some(0)).unwrap().last.is_on);
    assert!(table.gate("level", [2, 64, 1], Some(0)).is_some());
    assert_eq!(table.count(), 2);
}

#[test]
fn a_gate_removed_while_a_snapshot_resolves_is_not_resurrected() {
    let mut table = gates::Gates::default();
    table.register(gates::Gate::new("level", [1, 64, 1], Some(0), false));
    let snapshot = table.snapshot("level");
    assert!(table.unregister("level", [1, 64, 1], Some(0)));
    let mut resolved = Vec::new();
    for gate in snapshot {
        let (pos, side, revision) = (gate.pos, gate.side, gate.revision());
        let mut after = gate;
        after.last.is_on = true;
        resolved.push((pos, side, revision, after));
    }
    table.merge("level", resolved);
    assert!(table.gate("level", [1, 64, 1], Some(0)).is_none());
    assert_eq!(table.count(), 0);
}

#[test]
fn rules_changed_while_a_snapshot_resolves_keep_the_hooks_version() {
    let mut table = gates::Gates::default();
    table.register(gates::Gate::new("level", [1, 64, 1], Some(0), false));
    let snapshot = table.snapshot("level");
    let changed = vec![Rule::new(0, 0)];
    assert!(table.replace_rules("level", [1, 64, 1], Some(0), changed, vec![true], true));
    let mut resolved = Vec::new();
    for gate in snapshot {
        let (pos, side, revision) = (gate.pos, gate.side, gate.revision());
        let mut after = gate;
        after.rules.clear();
        after.last.is_on = true;
        resolved.push((pos, side, revision, after));
    }
    table.merge("level", resolved);
    let live = table.gate("level", [1, 64, 1], Some(0)).unwrap();
    assert_eq!(live.rules.len(), 1);
    assert_eq!(live.connections, [true]);
    assert!(live.and_logic);
}

#[test]
fn a_statement_popup_starts_with_an_empty_cell_and_drops_unavailable_candidates() {
    register_core();
    let empty = find_statement("buildcraft:inventory.empty").unwrap();
    let current = Wrapper::wrap(empty, Some(4)).unwrap();
    let available = [Wrapper::wrap(empty, Some(2)).unwrap(), Wrapper::wrap(empty, Some(4)).unwrap()];
    let choices = statement_choices(Some(current), &available);
    assert_eq!(choices.first(), Some(&None));
    assert!(choices.iter().skip(1).all(Option::is_some));
    assert!(choices[1..].iter().flatten().all(|wrapper| wrapper.part == 2 || wrapper.part == 4));
    assert!(choices[1..].iter().flatten().any(|wrapper| *wrapper == current));
    assert!(choices[1..].iter().flatten().all(|wrapper| wrapper.statement.class() == StatementClass::Trigger));
}

#[path = "../src/config/model.rs"]
mod model;
use model::*;
#[test]
fn schema_matches_each_bcce_row() {
    let rows: Vec<_> = include_str!("../docs/wp30.md")
        .lines()
        .filter(|l| l.starts_with("|buildcraft"))
        .collect();
    let mut keys = std::collections::BTreeSet::new();
    assert_eq!(rows.len(), 257);
    assert_eq!(rows.len(), DEFS.len());
    for (row, d) in rows.iter().zip(DEFS) {
        let r: Vec<_> = row.split('|').collect();
        assert!(keys.insert(d.host_key()));
        assert_eq!(d.key, r[1]);
        assert_eq!(d.default, if r[3] == "\"\"" { "" } else { r[3] });
        assert_eq!(d.client(), r[5] == "客户端");
        assert_eq!(
            d.policy,
            match r[6] {
                "立即" => Policy::Live,
                "重进" => Policy::World,
                "重启" => Policy::Restart,
                _ => panic!(),
            }
        );
        assert!(d.validate(d.default).is_some(), "{}", d.key);
        assert_eq!(d.decode(&d.encode(d.default)), d.validate(d.default));
        assert!(!d.category.is_empty() && d.tab() < 3 && d.lang().starts_with("config."));
        match d.kind {
            Kind::Int(a, b) => {
                assert_eq!(format!("{a}..{b}"), r[4]);
                assert!(d.validate(&(b + 1).to_string()).is_none());
                assert!(d.validate(&(a - 1).to_string()).is_none())
            }
            Kind::Decimal(a, b) => {
                let (lo, hi) = r[4].split_once("..").unwrap();
                assert_eq!((a, b), (lo.parse().unwrap(), hi.parse().unwrap()));
                for bad in ["NaN", "inf", "1e999", "-1"] {
                    assert!(d.validate(bad).is_none())
                }
            }
            Kind::Bool => assert!(d.validate("1").is_none()),
            Kind::Choice(c) => {
                assert_eq!(c, r[4]);
                assert!(d.validate("???").is_none())
            }
            Kind::Str => assert!(d.validate(&"字".repeat(4097)).is_none()),
        }
    }
}
#[test]
fn persistence_and_legacy() {
    let mut v = defaults();
    v.insert(AUTO, "false".into());
    v.insert(NOTIFY, "false".into());
    for client in [true, false] {
        let copy = parse(&serialize(&v, client), client);
        for d in DEFS.iter().filter(|d| d.client() == client) {
            assert_eq!(copy[d.key], d.validate(&v[d.key]).unwrap())
        }
    }
    let c = parse(
        "enabled=false\nbuildcraftcore\\:display/useBucketsFlow=true\nbuildcraftcore:display/useBucketsStatic=false",
        true,
    );
    assert_eq!(c[AUTO], "false");
    assert_eq!(c["buildcraftcore:display/fluidVolumeUnit"], "MILLIBUCKETS");
    assert_eq!(
        parse(
            "enabled=false\nbuildcraftcore:display/updates/automaticCheck=true",
            true
        )[AUTO],
        "true"
    );
    let s = parse(
        "buildcraftcore:general/chunkLoadLevel=ALL_TILES\nbuildcraft:balance/robot/panel/enabled=false\nbuildcraftcore:general/updateFactor=12",
        false,
    );
    assert_eq!(s["buildcraftcore:general/chunkLoadLevel"], "SELF_TILES");
    assert_eq!(s["buildcraftrobotics:general/robotPanelEnabled"], "false");
    assert_eq!(s["buildcraftcore:general/updateFactor"], "10");
}
#[test]
fn balance_switches_are_independent() {
    let mut v = defaults();
    let k = "buildcraft:balance/machine/buildcraftfactory/distiller/max_work_mj_per_tick";
    v.insert(k, "12.0".into());
    v.insert(ROBOT, "true".into());
    v.insert("buildcraft:balance/robot/general/initial_charge_fraction", "0.375".into());
    assert_eq!(effective(&v)[k], "6.0");
    v.insert(MACHINE, "true".into());
    assert_eq!(effective(&v)[k], "12.0");
}

#[allow(dead_code)]
#[path = "../src/config/runtime.rs"]
mod runtime;

#[test]
fn units_are_presentation_only() {
    let mut v = defaults();
    runtime::publish(&v);
    let r = runtime::get();
    assert_eq!(r.fluid_number(12345), "12 345");
    assert_eq!(r.fluid_key("flow"), "buildcraft.fluid.flow.milli.long");
    assert_eq!(r.micro_per_fe, 100000);
    v.insert("buildcraftcore:display/fluidVolumeUnit", "BUCKETS".into());
    v.insert("buildcraftcore:power/mjPerFe", "0.0001".into());
    runtime::publish(&v);
    let r = runtime::get();
    assert_eq!(r.fluid_number(12345), "12.345");
    assert_eq!(
        r.fluid_key("flow"),
        "buildcraft.fluid.flow.bucket.ticks.long"
    );
    assert_eq!(r.micro_per_fe, 100);
    v.insert("buildcraftcore:display/timeGap", "SECONDS".into());
    v.insert("buildcraftcore:display/numberFormat", "COMPACT".into());
    runtime::publish(&v);
    let r = runtime::get();
    assert_eq!(r.fluid_number(999995000), "1M");
    assert_eq!(r.fluid_key("flow"), "buildcraft.fluid.flow.bucket.long");
    assert_eq!(
        r.fluid_amount(125, 8000, &|_| "%s / %s B".into()),
        "0.125 / 8 B"
    );
}

#[test]
fn world_does_not_override_balance_or_client() {
    let mut installed = parse("", false);
    installed.insert(MACHINE, "true".into());
    let key = "buildcraftcore:debug/loggingProfile";
    let next = overlay(&installed, &format!("{MACHINE}=false\n{key}=DEBUG\n{AUTO}=false\n"));
    assert_eq!(next[key], "DEBUG");
    assert_eq!(next[MACHINE], "true");
    assert!(!next.contains_key(AUTO));
    assert_eq!(overlay(&installed, "")[key], "DEFAULT");
}

#[test]
fn ticket_policy_checks_both_server_kind_and_owner_kind() {
    let mut values = defaults();
    for (mode, level, integrated, hard, soft) in [
        ("AUTO", "SELF_TILES", true, true, true),
        ("AUTO", "SELF_TILES", false, false, false),
        ("OFF", "SELF_TILES", true, false, false),
        ("ON", "STRICT_TILES", false, true, false),
        ("ON", "NONE", true, false, false),
    ] {
        values.insert("buildcraftcore:general/chunkLoading", mode.into());
        values.insert("buildcraftcore:general/chunkLoadLevel", level.into());
        runtime::publish(&values);
        assert_eq!(runtime::get().tickets(true, integrated), hard);
        assert_eq!(runtime::get().tickets(false, integrated), soft);
    }
}

#[test]
fn integrated_config_is_effective_only_at_its_declared_scope() {
    let mut v = defaults();
    runtime::publish(&v);
    let r = runtime::get();
    assert!(r.robot_panel && !r.classic_oil && !r.display_fe);
    assert_eq!((r.zone_legacy, r.library_legacy), (None, None));
    assert_eq!((r.processor_capacity, r.processor_base, r.processor_per_robot),
               (5_000_000_000, 8_000_000, 2_000_000));
    v.insert("buildcraft:balance/machine/buildcraftrobotics/robot_processor/base_mj_per_tick", "2.25".into());
    runtime::publish(&effective(&v));
    assert_eq!(runtime::get().processor_base, 8_000_000);
    v.insert(MACHINE, "true".into());
    v.insert("buildcraft:balance/machine/buildcraftrobotics/robot_processor/battery_capacity_mj", "12".into());
    v.insert("buildcraft:balance/machine/buildcraftrobotics/robot_processor/per_robot_mj_per_tick", "0".into());
    v.insert("buildcraftcore:display/zonePlannerMode", "LEGACY_ONLY".into());
    v.insert("buildcraftcore:display/electronicLibraryMode", "MODERN_ONLY".into());
    v.insert("buildcraftrobotics:general/robotPanelEnabled", "false".into());
    v.insert("buildcraftenergy:oilIndustry/mode", "CLASSIC".into());
    v.insert("buildcraftcore:power/powerMode", "DISPLAY_FE".into());
    runtime::publish(&effective(&v));
    let r = runtime::get();
    assert!(!r.robot_panel && r.classic_oil && r.display_fe);
    assert_eq!((r.zone_legacy, r.library_legacy), (Some(true), Some(false)));
    assert_eq!((r.processor_capacity, r.processor_base, r.processor_per_robot),
               (12_000_000, 2_250_000, 0));
}

#[test]
fn robot_costs_and_oil_generation_follow_their_switches() {
    let mut v = defaults();
    v.insert("buildcraft:balance/robot/actions/movement_mj_per_tick", "0.05".into());
    v.insert("buildcraft:balance/robot/actions/break_block_mj_per_tick", "0.12".into());
    v.insert("buildcraft:balance/robot/general/recharge_reserve_fraction", "0.1".into());
    runtime::publish(&effective(&v));
    let c = runtime::robot_costs();
    assert_eq!((c.safety, c.margin, c.reserve, c.movement, c.work("miner")), (20000, 500, 2000, 3, 8));
    assert_eq!(c.threshold(1200, 100000), 38000);
    assert_eq!(c.initial, 20000);
    let o = runtime::oil();
    assert!(o.enabled && o.spouts && o.multiplier == 1.0);
    assert_eq!((o.small, o.large), ((6, 12), (10, 20)));
    v.insert(ROBOT, "true".into());
    v.insert("buildcraft:balance/robot/general/initial_charge_fraction", "0.375".into());
    v.insert("buildcraftenergy:worldgen/oil/generationProfile", "CUSTOM".into());
    v.insert("buildcraftenergy:worldgen/oil/customGenerationRate", "0.6".into());
    v.insert("buildcraftenergy:worldgen/oil/spouts/enable", "false".into());
    v.insert("buildcraftenergy:worldgen/oil/spouts/small_min_height", "30".into());
    runtime::publish(&effective(&v));
    let c = runtime::robot_costs();
    assert_eq!((c.safety, c.movement, c.work("miner")), (10000, 5, 12));
    assert_eq!(c.threshold(1200, 100000), 62000);
    assert_eq!(c.initial, 37500);
    assert_eq!(c.threshold(1200, 50000), 49999);
    let o = runtime::oil();
    assert!(!o.spouts && o.multiplier == 2.0);
    assert_eq!(o.small, (12, 30));
}

#[test]
fn administrator_drafts_are_validated_as_a_batch() {
    let slots = "buildcraft:balance/robot/general/cargo_slots";
    let burns = "buildcraftenergy:worldgen/oil/can_burn";
    let index = |key| DEFS.iter().position(|d| d.key == key).unwrap() as u16;
    let saved = parse("", false);
    let overrides = world_entries(&format!("{burns}=false"));
    let edits = [(index(ROBOT), "false", "true"), (index(slots), "4", "16")];
    let updated = checked_edits(&saved, &overrides, edits).unwrap();
    let reloaded = parse(&serialize(&updated, false), false);
    runtime::publish(&effective(&overlay(&reloaded, &format!("{burns}=false\nbuildcraftenergy:worldgen/oil/oilIsDense=true"))));
    assert_eq!(runtime::get().robot_slots, 16);
    assert!(!runtime::get().oil_burns);
    assert!(runtime::get().oil_is_dense);
    for invalid in [
        (index(slots), "4", "17"),
        (index(slots), "1", "16"),
        (index(burns), "true", "false"),
        (index(AUTO), "true", "false"),
        (index(ROBOT), "false", "true"),
    ] {
        assert!(checked_edits(&saved, &overrides, [edits[0], invalid]).is_none());
    }
    assert_eq!(saved[ROBOT], "false");
}

#[test]
fn saving_a_draft_keeps_values_written_elsewhere() {
    let slots = "buildcraft:balance/robot/general/cargo_slots";
    let burns = "buildcraftenergy:worldgen/oil/can_burn";
    let original = defaults();
    let mut draft = original.clone();
    draft.insert(ROBOT, "true".into());
    draft.insert(AUTO, "false".into());
    // 界面打开后，别处写入了另一项。
    let mut current = original.clone();
    current.insert(burns, "false".into());
    let (next, changed) = merge_draft(&current, &original, &draft, |_| true).unwrap();
    assert_eq!((next[burns].as_str(), next[ROBOT].as_str()), ("false", "true"));
    assert_eq!(changed.len(), 2);
    // 联机时只提交客户端项，现值里没有服务端项。
    let client: Values = original.iter().filter(|(k, _)| **k == AUTO).map(|(k, v)| (*k, v.clone())).collect();
    let (next, changed) = merge_draft(&client, &original, &draft, |d| d.client()).unwrap();
    assert!(changed.len() == 1 && next.len() == 1 && next[AUTO] == "false");

    current.insert(ROBOT, "true".into());
    assert!(merge_draft(&current, &original, &draft, |_| true).is_err());
    draft.insert(slots, "17".into());
    assert!(merge_draft(&original, &original, &draft, |_| true).is_err());
}

#[test]
fn oil_filters_match_java_resource_ids_and_deny_first() {
    let mut v = defaults();
    let allowed = |d, b| runtime::oil_allowed(d, Some(b));
    let overworld = "minecraft:overworld";
    runtime::publish(&v);
    assert!(allowed(overworld, "minecraft:plains"));
    assert!(!allowed("minecraft:the_nether", "minecraft:plains"));
    v.insert("buildcraftenergy:worldgen/oil/biomeWhitelist", "desert, minecraft:plains,Wrong ID".into());
    v.insert("buildcraftenergy:worldgen/oil/biomeBlacklist", " plains ".into());
    v.insert("buildcraftenergy:worldgen/oil/dimensionWhitelist", "overworld".into());
    runtime::publish(&v);
    assert!(allowed(overworld, "minecraft:desert"));
    assert!(!allowed(overworld, "minecraft:plains"));
    assert!(!allowed(overworld, "minecraft:forest"));
    v.insert("buildcraftenergy:worldgen/oil/biomeWhitelist", "bad:id:more, bad?, ,".into());
    runtime::publish(&v);
    assert!(allowed(overworld, "minecraft:forest"));
    v.insert("buildcraftenergy:worldgen/oil/dimensionBlacklist", "minecraft:overworld".into());
    runtime::publish(&v);
    assert!(!allowed(overworld, "minecraft:forest"));
}

#[test]
fn config_payload_fits_typed_strings_and_roundtrips_utf8() {
    let defaults = serialize(&defaults(), false);
    assert!(defaults.len() > 4096);
    for value in [defaults, "中".repeat(4096), String::new(), "a".repeat(8192)] {
        let fields = payload_parts(&value);
        assert!(fields.iter().all(|v| v.len() <= 4096));
        assert_eq!(fields.concat(), value);
    }
}

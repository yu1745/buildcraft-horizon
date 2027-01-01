//! Bakes BuildCraft's BC8 variable models to vanilla block models, the offline route of
//! `docs/architecture.md`. A host program, not part of the mod: it compiles the expression interpreter,
//! the model evaluator and the bake that the host tests run (`tests/models.rs` pulls the same
//! files in by `#[path]`), so what the game shows is what the tests measure.
//!
//!   tools/bake_bcmodels OUT_DIR NAMESPACE [engine|gate|all]
//!
//! writes `OUT_DIR/assets/<namespace>/models/block/...` and `blockstates/...`. The models name
//! their textures `<namespace>:block/engine/<name>` for an engine and `<namespace>:block/<name>`
//! for a gate; the importer that calls the tool copies the textures there, or renames the
//! references to BCCE's own sprites, as tools/import-slice1 does for the engines.
#![allow(dead_code)]

#[path = "../tests/models.rs"]
mod models;

use std::path::PathBuf;

const USAGE: &str = "usage: bake_bcmodels OUT_DIR NAMESPACE [engine|gate|all]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !(3..=4).contains(&args.len()) {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[0]);
    let namespace = &args[1];
    let which = args.get(2).map_or("all", String::as_str);
    if !matches!(which, "engine" | "gate" | "all") {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    if which == "engine" || which == "all" {
        let states = models::bake_engine(&out, namespace);
        println!("engine: {states} states, {} shell models", states / 6);
    }
    if which == "gate" || which == "all" {
        let (states, quads, leds) = models::bake_gate(&out, namespace);
        println!("gate: {states} states, {states} models, {quads} quads, {} led colours", leds.len());
    }
}

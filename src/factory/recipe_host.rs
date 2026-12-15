//! Runtime loading of the converted distiller and heat-exchanger recipes.
//!
//! The data files live under `data/buildcraftfactory/refinery/recipe/`; the server reads the
//! winning bytes through `Host::resource` and parses them with the pure parser in
//! `factory::recipe`. Disabled entries (classic oil industry, missing forestry fluids) stay in
//! the table with their reason.

use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use crate::factory::recipe::{self, Industry, RecipeSet};

pub use crate::factory::recipe::RecipeSet as Set;

static RECIPES: LazyLock<Mutex<Option<Arc<RecipeSet>>>> = LazyLock::new(|| Mutex::new(None));

fn resource_text(host: &dyn Host, path: &str) -> Option<String> {
    let id = Identifier::parse(path).ok()?;
    let bytes = host.resource(PackType::ServerData, &id)?;
    String::from_utf8(bytes).ok()
}

fn load(host: &mut dyn ServerHost) -> Arc<RecipeSet> {
    let industry = if crate::config::get().classic_oil { Industry::Classic } else { Industry::Modern };
    let mut distiller = Vec::new();
    match resource_text(host, "buildcraftfactory:refinery/recipe/distiller.json") {
        Some(text) => match recipe::parse_distiller(&text, industry, |fluid| host.fluid_key(fluid).is_some()) {
            Ok(list) => distiller = list,
            Err(error) => {
                let _ = host.messages().console_log(
                    "buildcraft",
                    ConsoleLevel::Error,
                    &format!("buildcraftfactory: distiller recipes did not parse: {error}"),
                );
            }
        },
        None => {
            let _ = host.messages().console_log(
                "buildcraft",
                ConsoleLevel::Error,
                "buildcraftfactory: distiller recipe data is missing",
            );
        }
    }
    let mut heat = Vec::new();
    match resource_text(host, "buildcraftfactory:refinery/recipe/heat_exchange.json") {
        Some(text) => match recipe::parse_heat_exchange(&text, industry, |fluid| host.fluid_key(fluid).is_some()) {
            Ok(list) => heat = list,
            Err(error) => {
                let _ = host.messages().console_log(
                    "buildcraft",
                    ConsoleLevel::Error,
                    &format!("buildcraftfactory: heat exchanger recipes did not parse: {error}"),
                );
            }
        },
        None => {
            let _ = host.messages().console_log(
                "buildcraft",
                ConsoleLevel::Error,
                "buildcraftfactory: heat exchanger recipe data is missing",
            );
        }
    }
    let set = RecipeSet::new(distiller, heat);
    let _ = host.messages().console_log(
        "buildcraft",
        ConsoleLevel::Info,
        &format!(
            "buildcraftfactory: recipes distiller={} disabled={} heat={} disabled={}",
            set.distiller.len(),
            set.disabled_distill().count(),
            set.heat.len(),
            set.disabled_heat().count()
        ),
    );
    Arc::new(set)
}

/// The recipe table, loaded on first use from the selected server data packs.
pub fn recipes(host: &mut dyn ServerHost) -> Arc<RecipeSet> {
    if let Some(set) = RECIPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_ref() {
        return Arc::clone(set);
    }
    let set = load(host);
    *RECIPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::clone(&set));
    set
}

/// Forget the loaded table (a server reload or a new world).
pub fn reset() {
    *RECIPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

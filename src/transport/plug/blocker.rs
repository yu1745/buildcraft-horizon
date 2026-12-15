//! The pipe blocker (`buildcrafttransport:plug_blocker`): BCCE's `PluggableBlocker`, the simplest
//! pluggable BCCE has and the first one on a pipe here. It stands on a face and blocks it: the
//! pipe does not connect through it.

use std::sync::OnceLock;

use mod_api::*;

use super::{geom, Pluggable};

/// As BCCE's `PluggableDefinition.identifier` spells it.
pub const ID: &str = "buildcrafttransport:blocker";
/// Its item (`BCTransportItems.plugBlocker`).
pub const ITEM: &str = "buildcrafttransport:plug_blocker";
/// Its model, written for the west face (`models/plugs/blocker.json`).
pub const MODEL: &str = "buildcrafttransport:plugs/blocker";

pub struct Blocker {
    /// Set when the mod registers.
    pub item: OnceLock<ItemKey>,
}

pub static BLOCKER: Blocker = Blocker { item: OnceLock::new() };

impl Pluggable for Blocker {
    fn id(&self) -> &'static str {
        ID
    }

    fn item(&self) -> Option<ItemKey> {
        self.item.get().copied()
    }

    /// `BOXES`: 4 to 12 across, 2 to 4 deep from the face.
    fn bounding_box(&self, side: usize) -> geom::Box16 {
        geom::side_box(side, [4; 3], [12; 3], 2, 4)
    }

    fn placed(&self, host: &mut dyn ServerHost, player: PlayerRef, joined: bool, _: &Compound) {
        if joined {
            crate::energy::advance::grant_player(host, player, "buildcrafttransport:plugging_the_gap");
        }
    }

    fn blocking(&self) -> bool {
        true
    }

    fn models(&self) -> &'static [&'static str] {
        &[MODEL]
    }

    fn register(&self, registrar: &mut dyn Registrar) {
        let _ = self.item.set(registrar.item_key(ITEM));
    }
}

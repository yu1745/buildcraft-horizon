//! The volume box add-on registry (BCCE's `AddonsRegistry`, `Addon`, `ItemAddon`).
//!
//! An add-on is a small piece of state mounted on one of a box's eight corners. Package 23 owns
//! the real ones (the filler planner); this file only provides the registry and a test add-on,
//! `buildcraftcore:test_addon`, which the debug command `/bc volume addon` mounts.
//!
//! The interface is deliberately host-free: an add-on saves and loads raw NBT bytes, and its
//! callbacks are told when it is mounted, removed, or the box resized. Package 23 can add a
//! richer context later without changing the saved form.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

/// One mounted add-on.
pub trait Addon: Send + Sync {
    /// BCCE's registry name, e.g. `buildcraftcore:test_addon`.
    fn kind(&self) -> &'static str;
    fn clone_box(&self) -> Box<dyn Addon>;
    /// `ISingleAddon`: at most one of this type per box.
    fn single(&self) -> bool {
        false
    }
    /// The network-NBT bytes of this add-on's state.
    fn save(&self) -> Vec<u8>;
    /// Read the bytes `save` wrote; false refuses a malformed value.
    fn load(&mut self, bytes: &[u8]) -> bool;
    fn on_added(&mut self) {}
    fn on_removed(&mut self) {}
    fn on_resized(&mut self) {}
    fn on_right_click(&mut self) {}
}

impl Clone for Box<dyn Addon> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

type Factory = fn() -> Box<dyn Addon>;

static REGISTRY: LazyLock<Mutex<BTreeMap<&'static str, Factory>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// `AddonsRegistry.register`.
pub fn register(name: &'static str, factory: Factory) {
    if let Ok(mut registry) = REGISTRY.lock() {
        registry.entry(name).or_insert(factory);
    }
}

pub fn create(name: &str) -> Option<Box<dyn Addon>> {
    REGISTRY.lock().ok()?.get(name).map(|factory| factory())
}

pub fn name_of(addon: &dyn Addon) -> &'static str {
    addon.kind()
}

/// A minimal add-on that persists a number and counts right clicks. It is not in any creative
/// tab, has no item and no recipe: `/bc volume addon` mounts it, and `/bc volume click` fires it.
#[derive(Clone, Debug, Default)]
pub struct TestAddon {
    pub value: i32,
    pub clicks: i32,
}

impl Addon for TestAddon {
    fn kind(&self) -> &'static str {
        "buildcraftcore:test_addon"
    }

    fn clone_box(&self) -> Box<dyn Addon> {
        Box::new(self.clone())
    }

    fn single(&self) -> bool {
        true
    }

    fn save(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(8);
        bytes.extend_from_slice(&self.value.to_le_bytes());
        bytes.extend_from_slice(&self.clicks.to_le_bytes());
        bytes
    }

    fn load(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() != 8 {
            return false;
        }
        self.value = i32::from_le_bytes(bytes[0..4].try_into().unwrap());
        self.clicks = i32::from_le_bytes(bytes[4..8].try_into().unwrap());
        true
    }

    fn on_right_click(&mut self) {
        self.clicks += 1;
    }
}

pub fn register_test_addon() {
    register("buildcraftcore:test_addon", || Box::new(TestAddon::default()));
}

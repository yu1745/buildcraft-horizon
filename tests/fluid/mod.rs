//! The pure fluid modules, as the host tests compile them: those of `src/fluid/` that name no
//! Horizon type. The host half (`store`, `render`, `declare`, `items`, `util`, `gui`, `debug`)
//! needs the game.

#![allow(dead_code)]

#[path = "../../src/fluid/table.rs"]
pub mod table;
#[path = "../../src/fluid/drops.rs"]
pub mod drops;
#[path = "../../src/fluid/geom.rs"]
pub mod geom;
#[path = "../../src/fluid/smoothing.rs"]
pub mod smoothing;
#[path = "../../src/fluid/tank.rs"]
pub mod tank;

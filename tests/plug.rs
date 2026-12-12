//! Host tests of a pipe holder's parts: the geometry and which part a ray meets, the wires and
//! their systems. No Horizon type is involved. The tests are in the modules themselves; this is
//! the crate root `rustc --test` is given.

#[path = "../src/transport/plug/geom.rs"]
mod geom;
#[path = "../src/transport/plug/wire.rs"]
mod wire;

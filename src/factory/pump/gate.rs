use super::*;
pub(super) const GATE: &str = "buildcraftfactory:flood_gate";
pub(super) fn step(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: Pos,
    j: &mut Job,
    s: &mut State,
    time: i64,
) {
    let Some(mut held) = stack(h, p) else { return };
    if held.amount < 1000 || l.has_neighbor_signal(h, p) {
        return;
    }
    let Some(&(_, f)) = FLUIDS_BY_BLOCK
        .get()
        .unwrap()
        .iter()
        .find(|(_, id)| *id == held.fluid.0)
    else {
        return;
    };
    let gas = crate::fluid::table::is_gas(f);
    let Some(q) = j.fill.next(p, f, s.closed, gas, &|q| cell(h, l, q)) else {
        return;
    };
    if !set(h, l, q, f) {
        return;
    }
    held.amount -= 1000;
    let mut now = store::Stored::default();
    if held.amount > 0 {
        now.tanks.push(("tank".into(), Some(held)));
    }
    store::produced(h, p, now);
    grant(
        h,
        l,
        p,
        &mut j.awarded,
        4,
        "buildcraftfactory:flooding_the_world",
    );
    s.finish();
    j.record(time, q);
    j.fill.reset();
}
pub(super) fn draw(e: &mut BlockEntitySubmitEvent<'_>) {
    let mask = crate::util::int(&e.entity.nbt, "Closed");
    let faces = std::array::from_fn(|i| {
        (mask & (1 << i) != 0).then(|| CubeFace::new("buildcraftfactory:blocks/flood_gate/top"))
    });
    let _ = e.draw.cube([-0.01; 3], [16.01; 3], faces, 0xffffff);
    e.draw.keep();
}

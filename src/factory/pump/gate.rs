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
    let Some(held) = stack(h, p) else { return };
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
    // 宿主桶放置与扣液在同一事务中进行，覆盖下界蒸发和放置失败。
    let Some(source) = l.capability(h, &FLUIDS, p, None) else {
        return;
    };
    if fluid_util::try_place_fluid(h, &source, None, l, q, false).is_none() {
        return;
    }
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

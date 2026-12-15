//! 采矿井的垂直游标。独立水可穿过，障碍物及其下方不再搜索。
use super::logic::{Cell, P, WATER};
pub enum Layer {
    Skip,
    Stop,
    Mine(i64),
}
pub fn classify(cell: Cell, hardness: f32, allowed: bool) -> Layer {
    match cell {
        Cell::Tube | Cell::Air | Cell::Flow(WATER) | Cell::Source(WATER) => Layer::Skip,
        Cell::Missing | Cell::Flow(_) | Cell::Source(_) => Layer::Stop,
        _ if !allowed || hardness < 0. => Layer::Stop,
        _ => Layer::Mine((32_000_000_f64 * f64::from(hardness + 1.)).floor() as i64),
    }
}
pub fn target(p: P, bottom: i32, read: impl Fn(P) -> Layer) -> Option<P> {
    for y in (bottom.max(p[1] - 256)..p[1]).rev() {
        let q = [p[0], y, p[2]];
        match read(q) {
            Layer::Skip => continue,
            Layer::Stop => break,
            Layer::Mine(_) => return Some(q),
        }
    }
    None
}

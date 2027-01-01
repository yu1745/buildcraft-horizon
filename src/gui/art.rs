//! Draw the installed game's slot sprite at the positions of the standard slots in a panel.
use std::collections::BTreeMap;
use std::sync::LazyLock;

use mod_api::DrawContext;

struct Row {
    x: f32,
    y: f32,
    count: usize,
}

static SLOTS: LazyLock<BTreeMap<&'static str, Vec<Row>>> = LazyLock::new(|| {
    include_str!("panel_slots.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (sprite, rows) = line.split_once(' ').expect("panel name and rows");
            let rows = rows.split_whitespace().map(|row| {
                let [x, y, count] = row.split(',').collect::<Vec<_>>().try_into().expect("slot row");
                Row {
                    x: x.parse().expect("first slot x"),
                    y: y.parse().expect("first slot y"),
                    count: count.parse().expect("number of slots"),
                }
            }).collect();
            (sprite, rows)
        })
        .collect()
});

pub fn sprite(
    draw: &mut dyn DrawContext,
    name: &str,
    src: [f32; 4],
    dst: [f32; 4],
    tint: Option<u32>,
) -> bool {
    if !draw.sprite(name, src, dst, tint) {
        return false;
    }
    let [sx, sy, sw, sh] = src;
    if let Some(rows) = SLOTS.get(name).filter(|_| sw > 0.0 && sh > 0.0) {
        let scale_x = dst[2] / sw;
        let scale_y = dst[3] / sh;
        for row in rows {
            let top = sy.max(row.y);
            let bottom = (sy + sh).min(row.y + 18.0);
            if top >= bottom {
                continue;
            }
            for column in 0..row.count {
                let x = row.x + column as f32 * 18.0;
                let left = sx.max(x);
                let right = (sx + sw).min(x + 18.0);
                if left >= right {
                    continue;
                }
                let w = right - left;
                let h = bottom - top;
                draw.sprite(
                    "container/slot",
                    [left - x, top - row.y, w, h],
                    [
                        dst[0] + (left - sx) * scale_x,
                        dst[1] + (top - sy) * scale_y,
                        w * scale_x,
                        h * scale_y,
                    ],
                    tint,
                );
            }
        }
    }
    true
}

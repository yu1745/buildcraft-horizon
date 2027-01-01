//! 填充器及角落规划器共用的图案编辑器。
use super::{
    pattern::{NAMES, Pattern},
    *,
};
use crate::gui::frame::Tip;
pub fn edit(mut p: Pattern, id: Id, click: Click) -> Option<Pattern> {
    let [a, b, c] = p.limits();
    let cycle = |v: u8, n: u8| (v + if click.right { n - 1 } else { 1 }) % n;
    match id.0 {
        1 => {
            p.kind = cycle(p.kind, NAMES.len() as u8);
            p.a = 0;
            p.b = if (11..=18).contains(&p.kind) { 2 } else { 0 };
            p.c = 0;
        }
        2 if a > 1 => p.a = cycle(p.a, a),
        3 if b > 1 => p.b = cycle(p.b, b),
        9 if c > 1 => p.c = cycle(p.c, c),
        4 => p.inverted = !p.inverted,
        _ => return None,
    }
    Some(p)
}
pub fn icon(ui: &mut Ui<'_>, id: u16, x: f32, y: f32, u: f32, v: f32, tip: &str) {
    let r = Rect::new(x, y, 16., 16.);
    ui.hotspot(Id(id), r);
    ui.sprite(r, "buildcraftbuilders:gui/filler_buttons", [u, v, 16., 16.]);
    ui.tip(r, Tip::text(tip));
}
pub fn draw(ui: &mut Ui<'_>, p: Pattern) {
    let r = Rect::new(12., 32., 32., 32.);
    // 固定命中区。切换图案与下一次点击之间，客户端显示的可能仍是上次数据。
    // 服务端用当前图案验证参数，未使用的按钮不会改变状态。
    ui.ghost(Id(1), r, None);
    for (i, id) in [2, 3, 9].into_iter().enumerate() {
        ui.ghost(
            Id(id),
            Rect::new(54. + 18. * i as f32, 40., 16., 16.),
            None,
        );
    }
    let name = NAMES[p.kind as usize];
    if p.kind != 0 {
        ui.sprite(
            r,
            &format!("buildcraftbuilders:gui/wp23/{name}"),
            [0., 0., 16., 16.],
        );
    }
    ui.tip(
        r,
        Tip::text(format!("{} ◀ / ▶", ui.tr(&format!("fillerpattern.{name}")))),
    );
    let hollow = ["filled_inner", "filled_outer", "hollow"];
    let rotate = ["rotation_0", "rotation_1", "rotation_2", "rotation_3"];
    let params = match p.kind {
        7 | 8 => vec![hollow[p.a as usize]],
        9 | 10 => vec![
            ["stairs_ascend", "stairs_descend"][p.a as usize],
            if p.kind == 9 {
                [
                    "center_4", "center_0", "center_1", "center_2", "center_5", "center_8",
                    "center_7", "center_6", "center_3",
                ][p.b as usize]
            } else {
                ["arrow_right", "arrow_down", "arrow_left", "arrow_up"][p.b as usize]
            },
        ],
        11..=18 => {
            let mut params = vec![["axis_y", "axis_x", "axis_z"][p.a as usize], hollow[p.b as usize]];
            if p.limits()[2] > 1 { params.push(rotate[p.c as usize]); }
            params
        }
        19..=21 => {
            let mut params = vec![hollow[p.a as usize], [
                "face_down", "face_up", "face_north", "face_south", "face_west", "face_east",
            ][p.b as usize]];
            if p.limits()[2] > 1 { params.push(rotate[p.c as usize]); }
            params
        }
        _ => vec![],
    };
    for i in params.len()..4 {
        let r = Rect::new(53. + 18. * i as f32, 39., 18., 18.);
        for u in [0., 18.] {
            ui.sprite(r, "buildcraftlib:gui/misc_slots", [u, 0., 18., 18.]);
        }
    }
    for (i, key) in params.into_iter().enumerate() {
        let r = Rect::new(54. + 18. * i as f32, 40., 16., 16.);

        ui.sprite(
            r,
            &format!("buildcraftbuilders:gui/wp23/{key}"),
            [0., 0., 16., 16.],
        );
        let tip = match key {
            "filled_inner" => ui.tr("fillerpattern.parameter.filled"),
            "filled_outer" => ui.tr("fillerpattern.parameter.filled_outer"),
            "hollow" => ui.tr("fillerpattern.parameter.hollow"),
            key if key.starts_with("axis_") => ui.tr(&format!("buildcraft.param.axis.{}", &key[5..])),
            key if key.starts_with("face_") => ui.tr(&format!("buildcraft.param.facing.{}", &key[5..])),
            key if key.starts_with("rotation_") => ui.tr(&format!("buildcraft.param.rotation.{}", &key[9..])),
            _ => key.replace('_', " "),
        };
        ui.tip(r, Tip::text(tip));
    }
    icon(
        ui,
        4,
        152.,
        40.,
        if p.inverted { 16. } else { 0. },
        32.,
        &ui.tr(if p.inverted {
            "tip.filler.invert.on"
        } else {
            "tip.filler.invert.off"
        }),
    );
}

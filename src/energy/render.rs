//! The moving parts of an engine on the client: `RenderEngine_BC8.render` with its geometry, in the
//! engine's own frame (pointing up, texels from the block's centre), turned to the engine's facing
//! by `piston::facing_matrix`. The shell (base plate and trunk) is the block's static model.

use mod_api::*;

use crate::energy::piston::facing_matrix;

/// The stages' columns of `trunk_light`, in texels: blue, green, yellow, red, overheated.
const STAGE_UV: [f32; 5] = [0.0, 2.0, 4.0, 6.0, 8.0];
const CHAMBER: &str = "buildcraftlib:blocks/engine/chamber_base";
const LIGHT: &str = "buildcraftcore:blocks/engine/trunk_light";
const FULL_BRIGHT: u32 = 0xf0_00_f0;
/// BCCE draws the moving plate at 0.8 brightness and the lit strips at full light.
const PLATE: u32 = 0xcc_cc_cc;
const WHITE: u32 = 0xff_ff_ff;

/// The textures of each engine type: the back (and, as the plate's top and bottom, the front), and
/// the sides of the moving plate.
pub fn textures(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "wood" => ("buildcraftcore:blocks/engine/wood/back", "buildcraftcore:blocks/engine/wood/side"),
        "creative" => ("buildcraftcore:blocks/engine/creative/back", "buildcraftcore:blocks/engine/creative/side"),
        "iron" => ("buildcraftenergy:blocks/engine/iron/back", "buildcraftenergy:blocks/engine/iron/side"),
        "fe" => ("buildcraftenergy:blocks/engine/fe/back", "buildcraftenergy:blocks/engine/fe/side"),
        _ => ("buildcraftenergy:blocks/engine/stone/back", "buildcraftenergy:blocks/engine/stone/side"),
    }
}

/// A quarter turn about +Y: north goes to west, as `matrix.mulPose(Axis.YP.rotationDegrees(90))` does.
fn quarter_y(turns: usize) -> [[f32; 3]; 3] {
    match turns % 4 {
        1 => [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
        2 => [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
        3 => [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

fn multiply(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    std::array::from_fn(|row| std::array::from_fn(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum()))
}

/// One quad of `RenderEngine_BC8`: corners in texels round the block's centre, each with its texel
/// of the sprite. Given to the game corner by corner, after `matrix` turned it about the centre.
fn engine_quad(
    draw: &mut dyn BlockEntityDrawContext,
    name: &str,
    matrix: [[f32; 3]; 3],
    corners: [[f32; 3]; 4],
    texels: [[f32; 2]; 4],
    tint: u32,
) -> bool {
    for start in 0..4 {
        let at = |index: usize| (index + start) % 4;
        let same = |a: f32, b: f32| (a - b).abs() < 0.01;
        if !(same(texels[at(0)][0], texels[at(1)][0])
            && same(texels[at(1)][1], texels[at(2)][1])
            && same(texels[at(2)][0], texels[at(3)][0])
            && same(texels[at(3)][1], texels[at(0)][1]))
        {
            continue;
        }
        // The game takes a quad's corners round it from its top left one.
        let turned = std::array::from_fn(|vertex| {
            std::array::from_fn(|axis| {
                (matrix[axis][0] * corners[at(vertex)][0]
                    + matrix[axis][1] * corners[at(vertex)][1]
                    + matrix[axis][2] * corners[at(vertex)][2])
                    / 16.0
                    + 0.5
            })
        });
        return draw.quad(
            name,
            turned,
            [texels[at(0)][0], texels[at(0)][1], texels[at(2)][0], texels[at(2)][1]],
            tint,
        );
    }
    false
}

/// The moving plate, the chamber walls it uncovers and the two lit strips on each side of the
/// trunk. `offset` is `getRenderProgress` (0 at the bottom, near 1 at the top) and `stage` the heat
/// stage, which picks the strips' column.
pub fn draw_moving(draw: &mut dyn BlockEntityDrawContext, kind: &str, facing: usize, stage: usize, progress: f32) -> usize {
    let (front, side) = textures(kind);
    let facing = facing_matrix(facing);
    let travel = progress * 8.0;
    let mut drawn = 0;
    // renderMovingBack: the plate's underside at 4 texels up, rising half a block, and its top.
    let low = -4.0 + travel;
    let top = travel - 0.016;
    let whole = [[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0]];
    drawn += usize::from(engine_quad(
        draw,
        front,
        facing,
        [[-8.0, low, -8.0], [8.0, low, -8.0], [8.0, low, 8.0], [-8.0, low, 8.0]],
        whole,
        PLATE,
    ));
    drawn += usize::from(engine_quad(
        draw,
        front,
        facing,
        [[-8.0, top, 8.0], [8.0, top, 8.0], [8.0, top, -8.0], [-8.0, top, -8.0]],
        whole,
        PLATE,
    ));
    let light = draw.light();
    for turn in 0..4 {
        let matrix = multiply(facing, quarter_y(turn));
        draw.set_light(light);
        // renderMovingSide: the plate's side, the top 4 texels of the side texture.
        drawn += usize::from(engine_quad(
            draw,
            side,
            matrix,
            [[-8.0, top, -8.0], [8.0, top, -8.0], [8.0, low, -8.0], [-8.0, low, -8.0]],
            [[0.0, 0.0], [16.0, 0.0], [16.0, 4.0], [0.0, 4.0]],
            PLATE,
        ));
        // renderChamber: the trunk's wall from the base to the plate, the chamber texture in it.
        drawn += usize::from(engine_quad(
            draw,
            CHAMBER,
            matrix,
            [[-5.0, low, -5.0], [5.0, low, -5.0], [5.0, -4.0, -5.0], [-5.0, -4.0, -5.0]],
            [[3.0, 0.0], [13.0, 0.0], [13.0, 8.0], [3.0, 8.0]],
            WHITE,
        ));
        // renderLight: two strips beside the trunk, full bright, shortening as the plate rises.
        draw.set_light(FULL_BRIGHT);
        let u0 = STAGE_UV[if stage >= 5 { 0 } else { stage }];
        let bottom = travel * 0.75;
        let v1 = 10.0 - (travel / 16.0) * 12.0;
        for (x0, x1) in [(-4.0, -2.0), (2.0, 4.0)] {
            drawn += usize::from(engine_quad(
                draw,
                LIGHT,
                matrix,
                [[x0, 6.001, -4.001], [x1, 6.001, -4.001], [x1, bottom, -4.001], [x0, bottom, -4.001]],
                [[u0, 4.0], [u0 + 2.0, 4.0], [u0 + 2.0, v1], [u0, v1]],
                WHITE,
            ));
        }
    }
    draw.set_light(light);
    drawn
}

/// `RenderDynamoMJ`: the 12 by 12 moving head, the chamber walls and the lit strips, in the
/// dynamo's own frame. The shell (base plate and trunk) is the block's static model. `progress`
/// is `getRenderProgress` (0 to 1 over one double stroke).
pub fn draw_dynamo(draw: &mut dyn BlockEntityDrawContext, facing: usize, stage: usize, progress: f32) -> usize {
    let front = "buildcraftenergy:blocks/mj_dynamo/front";
    let facing = facing_matrix(facing);
    let offset = progress * 0.5;
    let travel = offset * 16.0;
    let mut drawn = 0;
    let whole = [[0.0, 0.0], [12.0, 0.0], [12.0, 12.0], [0.0, 12.0]];
    let low = -4.0 + travel;
    let top = travel - 0.016;
    // The head's underside and its top, 12 by 12.
    drawn += usize::from(engine_quad(
        draw,
        front,
        facing,
        [[-6.0, low, -6.0], [6.0, low, -6.0], [6.0, low, 6.0], [-6.0, low, 6.0]],
        whole,
        WHITE,
    ));
    drawn += usize::from(engine_quad(
        draw,
        front,
        facing,
        [[-6.0, top, 6.0], [6.0, top, 6.0], [6.0, top, -6.0], [-6.0, top, -6.0]],
        whole,
        WHITE,
    ));
    let light = draw.light();
    for turn in 0..4 {
        let matrix = multiply(facing, quarter_y(turn));
        draw.set_light(light);
        // The head's sides use the bottom four rows of the front texture.
        drawn += usize::from(engine_quad(
            draw,
            front,
            matrix,
            [[-6.0, top, -6.0], [6.0, top, -6.0], [6.0, low, -6.0], [-6.0, low, -6.0]],
            [[0.0, 12.0], [12.0, 12.0], [12.0, 16.0], [0.0, 16.0]],
            WHITE,
        ));
        // The chamber wall the head uncovers: 10 wide, from the base up to the head.
        if offset > 0.0001 {
            drawn += usize::from(engine_quad(
                draw,
                CHAMBER,
                matrix,
                [[-5.0, -4.0 + travel, -5.0], [5.0, -4.0 + travel, -5.0], [5.0, -4.0, -5.0], [-5.0, -4.0, -5.0]],
                [[3.0, 0.0], [13.0, 0.0], [13.0, travel], [3.0, travel]],
                WHITE,
            ));
        }
        // The two lit strips beside the trunk, full bright, shortening as the head rises.
        draw.set_light(FULL_BRIGHT);
        let u0 = STAGE_UV[if stage >= 5 { 0 } else { stage }];
        let bottom = offset * 6.0;
        let v1 = 10.0 - offset * 12.0;
        for (x0, x1) in [(-4.0, -2.0), (2.0, 4.0)] {
            drawn += usize::from(engine_quad(
                draw,
                LIGHT,
                matrix,
                [[x0, 6.001, -4.001], [x1, 6.001, -4.001], [x1, bottom, -4.001], [x0, bottom, -4.001]],
                [[u0, 4.0], [u0 + 2.0, 4.0], [u0 + 2.0, v1], [u0, v1]],
                WHITE,
            ));
        }
    }
    draw.set_light(light);
    drawn
}

//! 俯视投影。每列取替换后的最高非空气方块，北在上。大图在两个轴上等距取样。
pub const WIDTH: usize = 10;
pub const HEIGHT: usize = 5;
pub const CELLS: usize = WIDTH * HEIGHT;
pub fn project(size: [i32; 3], mut cell: impl FnMut([i32; 3]) -> i32) -> [i32; CELLS] {
    let [x, y, z] = size;
    let mut out = [0; CELLS];
    if x <= 0 || y <= 0 || z <= 0 {
        return out;
    }
    let w = x.min(WIDTH as i32);
    let h = z.min(HEIGHT as i32);
    for j in 0..h {
        for i in 0..w {
            for k in (0..y).rev() {
                let v = cell([
                    i * (x - 1) / (w - 1).max(1),
                    k,
                    j * (z - 1) / (h - 1).max(1),
                ]);
                if v != 0 {
                    out[j as usize * WIDTH + i as usize] = v;
                    break;
                }
            }
        }
    }
    out
}
pub fn matches(source: &str, world: &str, target: &str) -> bool {
    source != "minecraft:air" && source != target && world.split('[').next() == Some(source)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection() {
        let a = project([4, 3, 2], |p| match p {
            [1, 2, 0] => 9,
            [1, 0, 0] => 3,
            [3, 1, 1] => 5,
            _ => 0,
        });
        assert_eq!(a[1], 9);
        assert_eq!(a[13], 5);
        assert_eq!(a.iter().filter(|v| **v != 0).count(), 2);
        let b = project([19, 2, 12], |[x, y, z]| x + 100 * y + 1000 * z);
        assert_eq!(b[49], 11118);
    }
    #[test]
    fn filter() {
        assert!(matches(
            "minecraft:oak_log",
            "minecraft:oak_log[axis=z]",
            "minecraft:stone"
        ));
        assert!(!matches(
            "minecraft:oak_log",
            "minecraft:oak_wood",
            "minecraft:stone"
        ));
        assert!(!matches(
            "minecraft:air",
            "minecraft:air",
            "minecraft:stone"
        ));
        assert!(!matches(
            "minecraft:stone",
            "minecraft:stone",
            "minecraft:stone"
        ));
    }
}

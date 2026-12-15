//! 生成固定种子逐区块对照表。103 只读表，不需要 Rust 工具链。
//! 每行四个候选（普通、沙漠、深冷海、深海），另附可选开湖结果。
#[path = "../src/worldgen/oil/oilgen.rs"]
mod g;
use g::*;

fn main() {
    let seed = 25890;
    for cx in -32..32 {
        for cz in -32..32 {
            let mut rng = chunk_random(seed, cx, cz, MAGIC);
            let x = 16 * cx + 8 + rng.next_int(16);
            let z = 16 * cz + 8 + rng.next_int(16);
            print!("{cx} {cz} {x} {z}");
            for excessive in [
                None,
                Some((0.001, 0.7)),
                Some((0.0005, 0.7)),
                Some((0.0005, 0.9)),
            ] {
                for lakes in [false, true] {
                    let settings = Settings {
                        excessive,
                        lakes,
                        biome_bonus: if lakes { 3.0 } else { 1.0 },
                        ..Settings::default()
                    };
                    let b = bonus(&settings, seed, x, z);
                    let mut r = rng.clone();
                    let kind = decide(&settings, || r.next_double(), b);
                    let code = match kind {
                        None => '-',
                        Some(Kind::Large) => 'L',
                        Some(Kind::Medium) => 'M',
                        Some(Kind::Lake) => 'P',
                    };
                    print!(" {code}{}", if b > 1.0 { 30 } else { 1 });
                }
            }
            println!();
        }
    }
}

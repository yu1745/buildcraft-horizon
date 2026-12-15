//! 普通透镜先染色，邻管滤镜再判断染过的颜色。空色和白色不同。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lens {
    pub colour: Option<u8>,
    pub filter: bool,
}
impl Lens {
    pub fn from_damage(n: i32) -> Self {
        Self {
            colour: (n < 32).then_some((n & 15) as u8),
            filter: (16..32).contains(&n) || n == 33,
        }
    }
    pub fn paint(self, colour: Option<u8>) -> Option<u8> {
        if self.filter { colour } else { self.colour }
    }
    fn priority(self, c: Option<u8>) -> Option<i8> {
        if !self.filter {
            Some(0)
        } else if c == self.colour {
            Some(1)
        } else if c.is_none() {
            Some(-1)
        } else {
            None
        }
    }
}
pub fn crossing(
    mut c: Option<u8>,
    here: Option<Lens>,
    there: Option<Lens>,
) -> Option<(Option<u8>, i8)> {
    let mut score = 0;
    for lens in [here, there].into_iter().flatten() {
        score += lens.priority(c)?;
        c = lens.paint(c);
    }
    Some((c, score))
}
pub fn exits(
    mask: u8,
    colour: Option<u8>,
    mut at: impl FnMut(u8) -> (Option<Lens>, Option<Lens>),
) -> u8 {
    let mut keep = 0;
    let mut best = i8::MIN;
    for side in 0..6 {
        if mask & (1 << side) == 0 {
            continue;
        }
        let (here, there) = at(side);
        if let Some((_, score)) = crossing(colour, here, there) {
            if score > best {
                best = score;
                keep = 0
            }
            if score == best {
                keep |= 1 << side
            }
        }
    }
    keep
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variants() {
        for n in 0..34 {
            let l = Lens::from_damage(n);
            assert_eq!(l.colour, if n < 32 { Some((n % 16) as u8) } else { None });
            assert_eq!(l.filter, matches!(n, 16..=31 | 33));
        }
    }
    #[test]
    fn order_and_scores() {
        let lens = |n| Some(Lens::from_damage(n));
        assert_eq!(crossing(Some(4), lens(14), lens(30)), Some((Some(14), 1)));
        assert_eq!(crossing(Some(4), lens(30), lens(14)), None);
        assert_eq!(crossing(Some(4), lens(32), lens(33)), Some((None, 1)));
        let faces = |s| match s {
            1 => (lens(30), None),
            4 => (None, lens(22)),
            _ => (None, None),
        };
        assert_eq!(exits(0b110010, Some(14), faces), 2);
        assert_eq!(exits(0b110010, None, faces), 32);
        assert_eq!(exits(0b010010, None, faces), 18);
        assert_eq!(exits(0b010010, Some(1), faces), 0);
    }
}

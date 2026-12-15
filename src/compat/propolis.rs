//! Forestry 的默认规则关闭。普通物品用样本模拟显隐物种。
pub const CLOSED: u8 = 0;
pub const ANYTHING: u8 = 1;
pub const ITEM: u8 = 2;
pub const SAMPLE: u8 = 3;

pub const RULE_COUNT: u16 = 18;
#[derive(Default, Debug)]
pub struct Individual {
    pub stage: String,
    pub species: [String; 2],
    pub rain: [bool; 2],
    pub cave: [bool; 2],
    pub metaturnal: bool,
    pub active_at_15000: bool,
}
impl Individual {
    fn accepts(&self, rule: u8) -> bool {
        let bee = matches!(self.stage.as_str(), "queen" | "princess" | "drone");
        let tree = matches!(self.stage.as_str(), "sapling" | "pollen");
        match rule {
            4 => bee,
            5 => tree,
            6 => self.stage == "drone",
            7 => self.stage == "princess",
            8 => self.stage == "queen",
            9 => self.stage == "sapling",
            10 => self.stage == "pollen",
            11 => bee && self.species[0] == self.species[1],
            12 => bee && self.metaturnal,
            13 => bee && self.active_at_15000,
            14 => bee && self.rain[0],
            15 => bee && self.rain == [true, true],
            16 => bee && self.cave[0],
            17 => bee && self.cave == [true, true],
            _ => false,
        }
    }
}

pub fn route<S>(
    allowed: u8,
    rules: &[u8; 6],
    filters: &[[Option<S>; 9]; 6],
    same: impl Fn(&S) -> bool,
    individual: impl FnOnce() -> Option<Individual>,
    sample: impl Fn(&S) -> Option<Individual>,
) -> u8 {
    // 仅在有物种限制或基因条件时解析物品组件，最多解析一次。
    let individual = std::cell::LazyCell::new(individual);
    let (mut preferred, mut fallback) = (0, 0);
    for (face, rule) in rules.iter().enumerate() {
        let bit = 1 << face;
        if allowed & bit == 0 {
            continue;
        }
        if *rule == CLOSED {
            continue;
        }
        if *rule == ITEM {
            preferred |= bit;
            continue;
        }
        let slots = &filters[face][..6];
        let any = slots.iter().any(Option::is_some);
        if *rule == SAMPLE {
            if slots
                .chunks_exact(2)
                .any(|pair| pair.iter().any(Option::is_some) && pair.iter().flatten().all(&same))
            {
                preferred |= bit;
            }
            continue;
        }
        if *rule != ANYTHING && !individual.as_ref().is_some_and(|g| g.accepts(*rule)) {
            continue;
        }
        if any
            && !individual.as_ref().is_some_and(|g| {
                slots.chunks_exact(2).any(|pair| {
                    pair.iter().any(Option::is_some)
                        && pair.iter().enumerate().all(|(i, f)| {
                            f.as_ref().is_none_or(|f| {
                                sample(f).is_some_and(|other| other.species[i] == g.species[i])
                            })
                        })
                })
            })
        {
            continue;
        }
        if *rule == ANYTHING {
            fallback |= bit;
        } else {
            preferred |= bit;
        }
    }
    if preferred == 0 { fallback } else { preferred }
}

#[cfg(test)]
#[test]
fn priority_and_pairs() {
    let mut filters = [[None; 9]; 6];
    filters[4][1] = Some(8);
    filters[4][2] = Some(3);
    filters[4][3] = Some(1);
    let rules = [CLOSED, ANYTHING, ITEM, CLOSED, SAMPLE, ANYTHING];
    assert_eq!(
        route(63, &rules, &filters, |x| *x == 8, || None, |_| None),
        20
    );
    assert_eq!(
        route(59, &rules, &filters, |x| *x == 3, || None, |_| None),
        34
    );
    assert_eq!(route(24, &rules, &filters, |_| false, || None, |_| None), 0);
}

#[test]
fn bee_tree_and_alleles() {
    let bee = Individual {
        stage: "drone".into(),
        species: ["A".into(), "B".into()],
        rain: [true, false],
        cave: [true, true],
        active_at_15000: true,
        ..Default::default()
    };
    for i in 4..RULE_COUNT {
        assert_eq!(bee.accepts(i as u8), matches!(i, 4 | 6 | 13 | 14 | 16 | 17));
    }
    let tree = Individual {
        stage: "pollen".into(),
        ..Default::default()
    };
    assert!(tree.accepts(5) && tree.accepts(10) && !tree.accepts(9) && !tree.accepts(4));
    let mut filters = [[None; 9]; 6];
    filters[3][0] = Some("A");
    filters[3][1] = Some("C");
    let run = |f: &[[Option<&str>; 9]; 6]| {
        route(
            63,
            &[1, 0, 0, 6, 0, 0],
            f,
            |_| false,
            || {
                Some(Individual {
                    stage: "drone".into(),
                    species: ["A".into(), "B".into()],
                    ..Default::default()
                })
            },
            |s| {
                Some(Individual {
                    species: [s.to_string(), s.to_string()],
                    ..Default::default()
                })
            },
        )
    };
    assert_eq!(run(&filters), 1);
    filters[3][3] = Some("B");
    assert_eq!(run(&filters), 8);
}

#[test]
fn ordinary_route_needs_no_genome() {
    let rules = [ANYTHING; 6];
    let filters = [[None::<u8>; 9]; 6];
    assert_eq!(
        route(
            0b101001,
            &rules,
            &filters,
            |_| false,
            || panic!("无物种条件"),
            |_| unreachable!()
        ),
        0b101001
    );
}

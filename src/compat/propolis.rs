//! Forestry 的默认规则关闭。普通物品用样本模拟显隐物种。
pub const CLOSED: u8 = 0;
pub const ANYTHING: u8 = 1;
pub const ITEM: u8 = 2;
pub const SAMPLE: u8 = 3;

pub fn route<S>(
    allowed: u8,
    rules: &[u8; 6],
    filters: &[[Option<S>; 9]; 6],
    same: impl Fn(&S) -> bool,
) -> u8 {
    let (mut preferred, mut fallback) = (0, 0);
    for (face, rule) in rules.iter().enumerate() {
        let bit = 1 << face;
        if allowed & bit == 0 {
            continue;
        }
        match *rule {
            ANYTHING => fallback |= bit,
            ITEM => preferred |= bit,
            SAMPLE
                if filters[face][..6].chunks_exact(2).any(|pair| {
                    pair.iter().any(Option::is_some) && pair.iter().flatten().all(&same)
                }) =>
            {
                preferred |= bit
            }
            _ => {}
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
    assert_eq!(route(63, &rules, &filters, |x| *x == 8), 20);
    assert_eq!(route(59, &rules, &filters, |x| *x == 3), 34);
    assert_eq!(route(24, &rules, &filters, |_| false), 0);
}

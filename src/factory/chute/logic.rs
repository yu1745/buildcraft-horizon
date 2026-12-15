//! 滑槽只在吸取时花费 MJ。输出与本刻是否吸到物品无关。
use crate::inventory::stack::Stack;
pub fn pickup(progress: &mut i32, power: &mut i64, up: bool) -> bool {
    if up {
        *progress += 1000
    }
    let paid = (*power).min(i64::from((100_000 - *progress).max(0)));
    *progress += paid as i32;
    *power -= paid;
    if *progress >= 100_000 {
        *progress = 0;
        true
    } else {
        false
    }
}
pub fn next<S: Stack>(items: &[Option<S>], filter: Option<&S>) -> Option<usize> {
    items.iter().position(|v| {
        v.as_ref()
            .is_some_and(|s| filter.is_none_or(|f| s.same_item(f)))
    })
}
pub fn order(mask: u8, mut seed: u64) -> Vec<usize> {
    let mut sides: Vec<_> = (0..6).filter(|i| mask & (1 << i) != 0).collect();
    for i in (1..sides.len()).rev() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        sides.swap(i, ((seed >> 32) as usize) % (i + 1));
    }
    sides
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::stack::fixture::TestStack as S;
    #[test]
    fn gravity() {
        let (mut p, mut e) = (0, 0);
        for tick in 1..=201 {
            assert_eq!(pickup(&mut p, &mut e, true), tick % 100 == 0);
        }
        assert_eq!(p, 1000);
    }
    #[test]
    fn credit() {
        let (mut p, mut e) = (4000, 300000);
        assert!(pickup(&mut p, &mut e, false));
        assert_eq!((p, e), (0, 204000));
        assert!(pickup(&mut p, &mut e, true));
        assert_eq!((p, e), (0, 105000));
    }
    #[test]
    fn sides() {
        let mut list = order(0b110101, 443);
        list.sort();
        assert_eq!(list, [0, 2, 4, 5]);
    }
    #[test]
    fn filter() {
        let items = [
            Some(S::new(1, 3)),
            None,
            Some(S::with_data(1, 2, 7)),
            Some(S::new(2, 1)),
        ];
        assert_eq!(next(&items, Some(&S::with_data(1, 1, 7))), Some(2));
        assert_eq!(next(&items, None), Some(0));
        assert_eq!(next(&items, Some(&S::new(7, 1))), None);
    }
}

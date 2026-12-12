//! Help: which control the help ledger explains. A menu marks its controls with a rectangle, a
//! colour and two language keys (`ElementHelpInfo`); while the help ledger is open every marked
//! rectangle is outlined, the one explained more strongly.

use crate::gui::pos::Rect;

/// One control's help: where it is on the panel, the colour it is outlined in, and the keys of
/// its title and its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Help {
    pub rect: Rect,
    /// 0xRRGGBB, as `ElementHelpInfo`'s colour (its alpha is ignored).
    pub colour: u32,
    pub title: &'static str,
    pub text: &'static str,
}

impl Help {
    pub const fn new(rect: Rect, colour: u32, title: &'static str, text: &'static str) -> Self {
        Self { rect, colour, title, text }
    }
}

/// The control at `at`, the smallest of the nested ones (`LedgerHelp.drawForeground`).
pub fn at(helps: &[Help], at: [f32; 2]) -> Option<usize> {
    helps
        .iter()
        .enumerate()
        .filter(|(_, help)| help.rect.contains(at))
        .min_by(|(_, first), (_, second)| (first.rect.w * first.rect.h).total_cmp(&(second.rect.w * second.rect.h)))
        .map(|(index, _)| index)
}

/// Whether `a` and `b` are the same control (`sameTarget`): same title and same rectangle.
pub fn same_target(a: &Help, b: &Help) -> bool {
    a.title == b.title && a.rect == b.rect
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAME: Help = Help::new(Rect::new(79.0, 23.0, 18.0, 18.0), 0x1f, "flame", "hot");
    const FUEL: Help = Help::new(Rect::new(78.0, 39.0, 20.0, 20.0), 0x3333, "fuel", "burns");

    #[test]
    fn the_smallest_control_under_the_pointer_is_explained() {
        let helps = [Help::new(Rect::size(176.0, 166.0), 0, "all", "the panel"), FLAME, FUEL];
        assert_eq!(at(&helps, [80.0, 24.0]), Some(1));
        assert_eq!(at(&helps, [80.0, 45.0]), Some(2));
        assert_eq!(at(&helps, [150.0, 150.0]), Some(0));
        assert_eq!(at(&helps, [200.0, 45.0]), None);
        assert_eq!(at(&[], [0.0, 0.0]), None);
        // Equal areas: the first of them.
        let even = [Help::new(Rect::at(0.0, 0.0), 0, "a", "a"), Help::new(Rect::at(0.0, 0.0), 0, "b", "b")];
        assert_eq!(at(&even, [5.0, 5.0]), Some(0));
    }

    #[test]
    fn a_control_is_known_again_by_its_title_and_rectangle() {
        assert!(same_target(&FLAME, &FLAME));
        assert!(same_target(&FLAME, &Help { text: "other", colour: 0xff, ..FLAME }));
        assert!(!same_target(&FLAME, &Help { title: "other", ..FLAME }));
        assert!(!same_target(&FLAME, &Help { rect: Rect::at(0.0, 0.0), ..FLAME }));
    }
}

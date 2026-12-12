//! Host tests of the GUI framework's arithmetic: where things are on a menu, how a press becomes
//! the number the server gets, where BCCE's button sprites have their states, a scrollbar's
//! offsets and thumb, which control the help ledger explains and how its text is wrapped, and
//! how a name travels over data slots. No Horizon type is involved; the tests are in the five
//! modules themselves.

// Only what the tests reach is used here; in the mod every one of these is.
#![allow(dead_code)]

// The five sources name each other `crate::gui::…`, so they are included from this module,
// which the crate root (`tests/gui.rs`) calls `gui`.
#[path = "../../src/gui/pos.rs"]
pub mod pos;
#[path = "../../src/gui/widget.rs"]
pub mod widget;
#[path = "../../src/gui/scroll.rs"]
pub mod scroll;
#[path = "../../src/gui/help.rs"]
pub mod help;
#[path = "../../src/gui/data.rs"]
pub mod data;

use widget::{Click, Id, decode, encode};

/// Every control of a menu has its own number on the server, whatever the press: a menu with
/// the most controls it can have loses none of them.
#[test]
fn every_control_of_a_menu_is_told_apart() {
    let mut seen = std::collections::BTreeSet::new();
    for number in 1..=Id::MAX {
        let id = Id(number);
        for click in [Click::LEFT, Click { right: true, ..Click::LEFT }, Click { middle: true, ..Click::LEFT }, Click { shift: true, ..Click::LEFT }] {
            let coded = encode(id, click);
            assert_eq!(decode(coded), Some((id, click)));
            assert!(seen.insert(coded), "{coded:?} twice");
        }
    }
    assert_eq!(seen.len(), usize::from(Id::MAX) * 4);
    // One more than the menu has room for presses nothing on the server.
    assert_eq!(decode(encode(Id(Id::MAX + 1), Click::LEFT)), None);
}

/// A scrollbar's numbers for the two lists of the debug menu, as the client draws them.
#[test]
fn the_debug_menus_lists_scroll_as_written() {
    use scroll::Scroll;
    // Three rows of twelve with a thumb 12 high travelling 20.
    let list = Scroll::new(12, 3, 20.0, 12.0);
    assert_eq!((list.max_offset(), list.travel, list.thumb), (9, 20.0, 12.0));
    assert_eq!((0..=9).map(|offset| list.thumb_top(offset)).collect::<Vec<_>>(), [0.0, 2.0, 4.0, 7.0, 9.0, 11.0, 13.0, 16.0, 18.0, 20.0]);
    // Forty rows in a window 36 high: three shown. Three fortieths of the track is under the
    // twelve a thumb is at least, so the thumb is twelve and travels 24.
    let share = Scroll::proportional(40, 3, 36.0, 12.0);
    assert_eq!((share.thumb, share.travel, share.max_offset()), (12.0, 24.0, 37));
    assert_eq!((share.thumb_top(0), share.thumb_top(37)), (0.0, 24.0));
}

//! A scrollbar's arithmetic, without the game: BCCE's robot processor and zone planner scroll
//! a list with the wheel and drag a thumb of fixed height along a track of fixed travel
//! (`GuiRobotProcessor.scrollTo`, `scrollBy`).

use crate::gui::pos::Rect;

/// How far a list can scroll and where its thumb is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroll {
    /// How many rows (or lines, items) the list has.
    pub content: i32,
    /// How many of them are shown at once.
    pub visible: i32,
    /// How far the thumb's top travels from the top of the track to the bottom.
    pub travel: f32,
    /// How high the thumb is.
    pub thumb: f32,
    /// Whether the thumb is a share of the track (the electronic library's) or of a fixed height
    /// (the robot processor's).
    pub proportional: bool,
}

impl Scroll {
    /// A thumb of a fixed height (`thumb`) that travels `travel` down its track: the robot
    /// processor's (`GuiRobotProcessor`).
    pub const fn new(content: i32, visible: i32, travel: f32, thumb: f32) -> Self {
        Self { content, visible, travel, thumb, proportional: false }
    }

    /// A thumb that stands for the share of the list that is shown: the whole `track` when all of
    /// it fits, else `track * visible / content`, never less than `min` high
    /// (`GuiElectronicLibrary.scrollbarThumbHeight`).
    pub fn proportional(content: i32, visible: i32, track: f32, min: f32) -> Self {
        let thumb = if content <= visible {
            track
        } else {
            (track * visible as f32 / content as f32).round().max(min)
        };
        Self { content, visible, travel: (track - thumb).max(0.0), thumb, proportional: true }
    }

    /// The last offset that shows a full window: nothing to scroll gives 0.
    pub fn max_offset(&self) -> i32 {
        (self.content - self.visible).max(0)
    }

    /// Whether the list has more than one window to show.
    pub fn scrollable(&self) -> bool {
        self.max_offset() > 0
    }

    pub fn clamp(&self, offset: i32) -> i32 {
        offset.clamp(0, self.max_offset())
    }

    /// A wheel turned by `delta_y`: up (`delta_y > 0`) is a row back, down a row on
    /// (`scrollBy(deltaY > 0 ? -1 : 1)`).
    pub fn wheel(&self, offset: i32, delta_y: f64) -> i32 {
        let step = if delta_y > 0.0 { -1 } else { 1 };
        self.clamp(offset + step)
    }

    /// Where a press at `y` (from the track's top) scrolls to: the thumb's centre follows the
    /// pointer (`scrollTo`): half the thumb is taken off, the rest is how far along the track.
    pub fn at(&self, y: f32) -> i32 {
        self.at_offset(y, self.thumb / 2.0)
    }

    /// Where the pointer at `y` (from the track's top) drags the thumb to when it holds the thumb
    /// `grab` below its top (`GuiElectronicLibrary.scrollFromMouse`): a thumb of a fixed height
    /// always follows by its centre.
    pub fn at_offset(&self, y: f32, grab: f32) -> i32 {
        let max = self.max_offset();
        if max == 0 {
            return 0;
        }
        let held = if self.proportional { grab } else { self.thumb / 2.0 };
        let fraction = ((y - held) / self.travel).clamp(0.0, 1.0);
        (f64::from(fraction) * f64::from(max)).round() as i32
    }

    /// How far down the track the thumb's top is at `offset`: a fraction of the travel, rounded
    /// as BCCE rounds it.
    pub fn thumb_top(&self, offset: i32) -> f32 {
        let max = self.max_offset();
        if max == 0 {
            return 0.0;
        }
        let top = f64::from(self.clamp(offset)) / f64::from(max) * f64::from(self.travel);
        // A thumb of a fixed height is drawn on whole pixels, as the robot processor places it.
        if self.proportional { top as f32 } else { top.round() as f32 }
    }

    /// The thumb's rectangle on `track`.
    pub fn thumb_rect(&self, track: Rect, offset: i32) -> Rect {
        Rect::new(track.x, track.y + self.thumb_top(offset), track.w, self.thumb)
    }
}

/// The thumb's look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thumb {
    /// A light grey thumb of `scroll.thumb` high on a dark track, as the game's own lists draw.
    Plain,
    /// A thumb and track in these colours (0xAARRGGBB): the electronic library's dark grey track
    /// and lighter thumb (`GuiElectronicLibrary.drawScrollbar`).
    Colours { track: u32, thumb: u32 },
    /// A compact game button used as a scroll thumb.
    Button { size: f32 },
    /// A sprite: `[x, y, w, h]` in the sheet's pixels, `size` wide and high on screen (BCCE's
    /// robot processor draws the 5 by 12 thumb at (507, 0) of its panel).
    Sprite { sheet: &'static str, enabled: [f32; 4], disabled: [f32; 4], size: f32 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_scrolls_no_further_than_its_last_window() {
        let scroll = Scroll::new(12, 7, 93.0, 12.0);
        assert_eq!(scroll.max_offset(), 5);
        assert!(scroll.scrollable());
        assert_eq!(scroll.clamp(-3), 0);
        assert_eq!(scroll.clamp(9), 5);
        assert_eq!(scroll.wheel(2, 1.0), 1);
        assert_eq!(scroll.wheel(2, -1.0), 3);
        assert_eq!(scroll.wheel(5, -1.0), 5);
        // A list that fits does not scroll, wherever the pointer is.
        let still = Scroll::new(3, 7, 93.0, 12.0);
        assert!(!still.scrollable());
        assert_eq!(still.at(50.0), 0);
        assert_eq!(still.thumb_rect(Rect::at(0.0, 0.0), 4), Rect::new(0.0, 0.0, 18.0, 12.0));
    }

    #[test]
    fn the_thumb_follows_the_pointer_and_the_offset_round_trips() {
        let scroll = Scroll::new(12, 7, 93.0, 12.0);
        // Pressed at the thumb's half height: the top. At the end of the travel: the last offset.
        assert_eq!(scroll.at(6.0), 0);
        assert_eq!(scroll.at(0.0), 0);
        assert_eq!(scroll.at(99.0), 5);
        assert_eq!(scroll.at(6.0 + 93.0), 5);
        for offset in 0..=5 {
            let top = scroll.thumb_top(offset);
            assert_eq!(top, (offset as f64 / 5.0 * 93.0).round() as f32);
            assert_eq!(scroll.at(top + scroll.thumb / 2.0), offset, "thumb at {top}");
        }
        assert_eq!(scroll.thumb_top(-1), 0.0);
        assert_eq!(scroll.thumb_top(99), 93.0);
    }

    #[test]
    fn a_thumb_that_shows_the_share_shrinks_with_the_list_and_keeps_its_grab() {
        // The electronic library: a track 100 high, 40 rows of which 5 are shown: the thumb is
        // 100 * 5 / 40, rounded, and never under 12.
        let scroll = Scroll::proportional(40, 5, 100.0, 12.0);
        assert!(scroll.proportional);
        assert_eq!(scroll.thumb, 13.0);
        assert_eq!((scroll.travel, scroll.max_offset()), (87.0, 35));
        // 58 * 5 / 40 is 7, under the least a thumb may be: the thumb of the debug menu's list.
        assert_eq!(Scroll::proportional(40, 5, 58.0, 12.0).thumb, 12.0);
        // It fills the track when everything fits, and then nothing scrolls.
        assert_eq!(Scroll::proportional(5, 5, 100.0, 12.0).thumb, 100.0);
        assert!(!Scroll::proportional(5, 5, 100.0, 12.0).scrollable());
        assert_eq!(Scroll::proportional(400, 5, 100.0, 12.0).thumb, 12.0);
        // Top = travel * offset / max, not rounded.
        let top = scroll.thumb_top(35);
        assert_eq!(top, 100.0 - scroll.thumb);
        assert!((scroll.thumb_top(7) - (100.0 - scroll.thumb) / 5.0).abs() < 1e-4);
        // Grabbed 3 below its top and dragged to the track's end: the last offset.
        assert_eq!(scroll.at_offset(100.0, 3.0), 35);
        assert_eq!(scroll.at_offset(0.0, 3.0), 0);
        // A thumb of a fixed height follows by its centre whatever the grab.
        let fixed = Scroll::new(12, 3, 20.0, 12.0);
        assert_eq!(fixed.at_offset(20.0, 3.0), fixed.at(20.0));
        assert_eq!(fixed.at_offset(0.0, 3.0), fixed.at(0.0));
    }
}

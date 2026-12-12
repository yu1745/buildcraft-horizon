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
}

impl Scroll {
    pub const fn new(content: i32, visible: i32, travel: f32, thumb: f32) -> Self {
        Self { content, visible, travel, thumb }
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
        let max = self.max_offset();
        if max == 0 {
            return 0;
        }
        let fraction = ((y - self.thumb / 2.0) / self.travel).clamp(0.0, 1.0);
        (f64::from(fraction) * f64::from(max)).round() as i32
    }

    /// How far down the track the thumb's top is at `offset`: a fraction of the travel, rounded
    /// as BCCE rounds it.
    pub fn thumb_top(&self, offset: i32) -> f32 {
        let max = self.max_offset();
        if max == 0 {
            return 0.0;
        }
        (f64::from(self.clamp(offset)) / f64::from(max) * f64::from(self.travel)).round() as f32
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
}

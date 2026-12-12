//! Help: which control the help ledger explains. A menu marks its controls with a rectangle, a
//! colour, the key of a title and the keys of a text (`ElementHelpInfo`); while the help ledger is
//! open every marked rectangle is outlined, the one explained more strongly, and the ledger shows
//! that control's title and its text, wrapped (`crate::gui::frame::Ui::help_ledger`).

use crate::gui::pos::Rect;

/// One control's help: where it is on the panel, the colour it is outlined in, the key of its
/// title and the keys of its lines of text.
#[derive(Clone, Debug, PartialEq)]
pub struct Help {
    pub rect: Rect,
    /// 0xRRGGBB, as `ElementHelpInfo`'s colour (its alpha is ignored).
    pub colour: u32,
    /// The key of its title; the title itself when `pre_translated`.
    pub title: String,
    /// The keys of its lines of text, in order; the lines themselves when `pre_translated`. One
    /// may hold a line break (`\n`).
    pub text: Vec<String>,
    /// `ElementHelpInfo.preTranslated`: the title and the lines are already words (a value read
    /// from the machine), not keys.
    pub pre_translated: bool,
}

impl Help {
    /// With one line of text: most controls'.
    pub fn new(rect: Rect, colour: u32, title: &str, text: &str) -> Self {
        Self::many(rect, colour, title, &[text])
    }

    /// With several lines, each its own key (`GuiGate`'s trigger has two).
    pub fn many(rect: Rect, colour: u32, title: &str, text: &[&str]) -> Self {
        Self { rect, colour, title: title.to_owned(), text: text.iter().map(|key| (*key).to_owned()).collect(), pre_translated: false }
    }

    /// `ElementHelpInfo.preTranslated`: a title and lines the menu translated itself (the FE
    /// engine's battery shows a conversion it read from the machine).
    pub fn pre_translated(rect: Rect, colour: u32, title: String, text: Vec<String>) -> Self {
        Self { rect, colour, title, text, pre_translated: true }
    }

    /// `contentSignature`: what the ledger compares to know that what it explains changed while
    /// the pointer stayed on it (a help made anew each frame).
    pub fn signature(&self) -> String {
        let mut signature = format!("{}\0{}", self.title, self.pre_translated);
        for line in &self.text {
            signature.push('\0');
            signature.push_str(line);
        }
        signature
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

/// Whether `a` and `b` are the same control (`LedgerHelp.sameTarget`): same title and same
/// rectangle.
pub fn same_target(a: &Help, b: &Help) -> bool {
    a.title == b.title && a.rect == b.rect
}

/// `ElementHelpInfo.resolve`: `key` as the language has it. A key the language has not is shown as
/// words (`humanizeMissingKey`): its last part, underscores and dashes as spaces, the first letter
/// a capital. A text that is no key (it has a space, or no dot) is shown as it is.
pub fn resolve(key: &str, pre_translated: bool, tr: &dyn Fn(&str) -> String) -> String {
    if pre_translated {
        return key.to_owned();
    }
    let localized = tr(key);
    if localized != key {
        return localized;
    }
    if !key.contains('.') || key.contains(' ') {
        return key.to_owned();
    }
    let tail = key.rsplit_once('.').map_or(key, |(_, tail)| tail);
    if tail.is_empty() {
        return key.to_owned();
    }
    let words: String = tail.chars().map(|character| if character == '_' || character == '-' { ' ' } else { character }).collect();
    let mut characters = words.chars();
    characters.next().map_or_else(String::new, |first| first.to_uppercase().chain(characters).collect())
}

/// The longest start of `text`, by characters, no wider than `width` (`Font.plainSubstrByWidth`):
/// nothing when the first character is too wide.
fn fitting<'t>(text: &'t str, width: f32, text_width: &mut dyn FnMut(&str) -> f32) -> &'t str {
    let mut end = 0;
    for (at, character) in text.char_indices() {
        let until = at + character.len_utf8();
        if text_width(&text[..until]) > width {
            break;
        }
        end = until;
    }
    &text[..end]
}

/// `ElementHelpInfo.wrap`: `text` broken into lines no wider than `width`. A line is cut at the
/// last space of the longest part that fits, so a word moves to the next line when the space after
/// it does not fit; a word too wide for a line is cut where the line ends, which is how a Chinese
/// sentence, that has no spaces, is broken.
pub fn wrap(text: &str, width: f32, text_width: &mut dyn FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut remaining = text;
    while text_width(remaining) > width {
        let mut start = fitting(remaining, width, text_width);
        if let Some(space) = start.rfind(' ')
            && space > 0
        {
            start = &start[..space];
        }
        let end = if start.is_empty() { remaining.chars().next().map_or(0, |character| character.len_utf8()) } else { start.len() };
        lines.push(remaining[..end].to_owned());
        remaining = remaining[end..].trim_start();
    }
    lines.push(remaining.to_owned());
    lines
}

/// The lines a help's text takes in the ledger (`ElementHelpInfo.addGuiElements`): every key
/// resolved and cut at its line breaks, each part wrapped to `width` (never under 10). An empty
/// part is an empty line: a gap of one row.
pub fn lines(text: &[String], pre_translated: bool, width: f32, tr: &dyn Fn(&str) -> String, text_width: &mut dyn FnMut(&str) -> f32) -> Vec<String> {
    let width = width.max(10.0);
    let mut lines = Vec::new();
    for key in text {
        for part in resolve(key, pre_translated, tr).split('\n') {
            if part.is_empty() {
                lines.push(String::new());
            } else {
                lines.extend(wrap(part, width, text_width));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flame() -> Help {
        Help::new(Rect::new(79.0, 23.0, 18.0, 18.0), 0x1f, "flame", "hot")
    }

    fn fuel() -> Help {
        Help::new(Rect::new(78.0, 39.0, 20.0, 20.0), 0x3333, "fuel", "burns")
    }

    #[test]
    fn the_smallest_control_under_the_pointer_is_explained() {
        let helps = [Help::new(Rect::size(176.0, 166.0), 0, "all", "the panel"), flame(), fuel()];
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
        let flame = flame();
        assert!(same_target(&flame, &flame));
        assert!(same_target(&flame, &Help { text: vec!["other".to_owned()], colour: 0xff, ..flame.clone() }));
        assert!(!same_target(&flame, &Help { title: "other".to_owned(), ..flame.clone() }));
        assert!(!same_target(&flame, &Help { rect: Rect::at(0.0, 0.0), ..flame.clone() }));
        // What it says is another matter: the ledger reads a changed text again.
        assert_eq!(flame.signature(), "flame\0false\0hot");
        let both = Help::many(Rect::at(0.0, 0.0), 0, "trigger", &["first", "second"]);
        assert_eq!((both.text.len(), both.signature()), (2, "trigger\0false\0first\0second".to_owned()));
        let read = Help::pre_translated(Rect::at(0.0, 0.0), 0, "Battery".to_owned(), vec!["10 FE".to_owned()]);
        assert_eq!(read.signature(), "Battery\0true\010 FE");
    }

    /// Every character as wide as every other: the arithmetic is all that is under test.
    fn wide(character: f32) -> impl FnMut(&str) -> f32 {
        move |text| text.chars().count() as f32 * character
    }

    #[test]
    fn a_key_the_language_has_not_is_shown_as_words() {
        let translated = |key: &str| match key {
            "gui.power" => "Power".to_owned(),
            "a.b" => "B!".to_owned(),
            other => other.to_owned(),
        };
        assert_eq!(resolve("gui.power", false, &translated), "Power");
        assert_eq!(resolve("a.b", false, &translated), "B!");
        assert_eq!(resolve("buildcraft.help.stone_engine.fuel", false, &translated), "Fuel");
        assert_eq!(resolve("buildcraft.help.some_words-here", false, &translated), "Some words here");
        assert_eq!(resolve("a.", false, &translated), "a.");
        assert_eq!(resolve("nowords", false, &translated), "nowords");
        assert_eq!(resolve("Hello there.", false, &translated), "Hello there.");
        assert_eq!(resolve("buildcraft.help.x", true, &translated), "buildcraft.help.x");
    }

    #[test]
    fn text_is_cut_at_the_last_space_of_what_fits() {
        // Thirteen characters of 6: 78 wide. 60 takes the first ten, "one two th", which is cut
        // at its last space.
        assert_eq!(wrap("one two three", 60.0, &mut wide(6.0)), ["one two", "three"]);
        // The eight characters "one two " fit in 48 exactly: cut at the same place.
        assert_eq!(wrap("one two three", 48.0, &mut wide(6.0)), ["one two", "three"]);
        // 42 takes "one two" with no room for the space after it: cut at its first space.
        assert_eq!(wrap("one two three", 42.0, &mut wide(6.0)), ["one", "two", "three"]);
        assert_eq!(wrap("one two three", 100.0, &mut wide(6.0)), ["one two three"]);
        assert_eq!(wrap("", 10.0, &mut wide(6.0)), [""]);
    }

    #[test]
    fn a_word_too_wide_is_cut_where_the_line_ends() {
        // No space at all: three characters to a line, the last line the rest.
        assert_eq!(wrap("abcdefgh", 18.0, &mut wide(6.0)), ["abc", "def", "gh"]);
        // A Chinese sentence, as the zh_cn help is written.
        assert_eq!(wrap("可以燃烧熔炉能烧的物品", 36.0, &mut wide(9.0)), ["可以燃烧", "熔炉能烧", "的物品"]);
        // A word that does not fit is cut, and what follows it starts the next line.
        assert_eq!(wrap("abcdef gh", 18.0, &mut wide(6.0)), ["abc", "def", "gh"]);
        // A first character wider than the line still goes out on its own, and the last of them
        // leaves an empty line behind, as the last line of any text is what is left.
        assert_eq!(wrap("abcd", 5.0, &mut wide(6.0)), ["a", "b", "c", "d", ""]);
        assert_eq!(wrap("ab   cd", 12.0, &mut wide(1.0)), ["ab   cd"]);
        // A line is cut at its last space and keeps the ones before it; those after it are dropped.
        assert_eq!(wrap("ab   cd", 5.0, &mut wide(1.0)), ["ab  ", "cd"]);
    }

    #[test]
    fn a_helps_text_is_its_keys_cut_at_line_breaks_and_wrapped() {
        let translated = |key: &str| if key == "a" { "one\ntwo".to_owned() } else { key.to_owned() };
        assert_eq!(lines(&["a".to_owned(), "three".to_owned()], false, 150.0, &translated, &mut wide(6.0)), ["one", "two", "three"]);
        // A line break at the end makes an empty line: a gap of one row in the ledger.
        assert_eq!(lines(&["one two\n".to_owned()], true, 150.0, &translated, &mut wide(6.0)), ["one two", ""]);
        // Never wrapped narrower than 10: eight characters of one fit whole in a line of 6.
        assert_eq!(lines(&["abcdefgh".to_owned()], true, 6.0, &translated, &mut wide(1.0)), ["abcdefgh"]);
        assert!(lines(&[], false, 150.0, &translated, &mut wide(6.0)).is_empty());
    }
}

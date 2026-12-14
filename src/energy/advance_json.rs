//! The pure half of [`super::advance`]: the player-progress JSON an advancement award writes.
//! Host independent, so the merge rules can be tested with `rustc --test`.

#[path = "../models/json.rs"]
mod json;

use json::Json;

/// The date the game's own progress writer spells `YYYY-MM-DD HH:MM:SS +0000`.
pub const DATE: &str = "1970-01-01 00:00:00 +0000";

/// `advancement`'s progress entry with `code_trigger` awarded. `None` when the text does not
/// parse, when the advancement already has `code_trigger`, or when the entry is not an object:
/// the caller writes nothing then. Any other criterion of the same entry, and every other
/// advancement, is kept as it was.
pub fn award(text: &str, advancement: &str) -> Option<String> {
    let Json::Object(mut root) = json::parse(text).ok()? else { return None };
    if !root.iter().any(|(name, _)| name == advancement) {
        root.push((advancement.to_owned(), Json::Object(Vec::new())));
    }
    let Some((_, Json::Object(entry))) = root.iter_mut().find(|(name, _)| name == advancement) else {
        return None;
    };
    if !entry.iter().any(|(name, _)| name == "criteria") {
        entry.push(("criteria".to_owned(), Json::Object(Vec::new())));
    }
    let Some((_, Json::Object(criteria))) = entry.iter_mut().find(|(name, _)| name == "criteria") else {
        return None;
    };
    if criteria.iter().any(|(name, _)| name == "code_trigger") {
        return None;
    }
    criteria.push(("code_trigger".to_owned(), Json::String(DATE.to_owned())));
    match entry.iter_mut().find(|(name, _)| name == "done") {
        Some((_, slot)) => *slot = Json::Bool(true),
        None => entry.push(("done".to_owned(), Json::Bool(true))),
    }
    let mut out = String::new();
    Json::Object(root).write(&mut out);
    Some(out)
}

/// Whether `text` already carries `advancement`'s `code_trigger`. `None` when the text does not
/// parse.
pub fn done(text: &str, advancement: &str) -> Option<bool> {
    let Json::Object(root) = json::parse(text).ok()? else { return Some(false) };
    Some(root.iter().any(|(name, entry)| {
        name == advancement
            && entry.get("criteria").and_then(Json::object).is_some_and(|criteria| {
                criteria.iter().any(|(name, _)| name == "code_trigger")
            })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADV: &str = "buildcraftenergy:powering_up";

    #[test]
    fn broken_json_is_never_written() {
        assert_eq!(award("{not json", ADV), None);
        assert_eq!(done("{not json", ADV), None);
    }

    #[test]
    fn an_awarded_trigger_is_not_written_again() {
        let text = r#"{"buildcraftenergy:powering_up":{"criteria":{"code_trigger":"1970-01-01 00:00:00 +0000"},"done":true}}"#;
        assert_eq!(award(text, ADV), None);
        assert_eq!(done(text, ADV), Some(true));
    }

    #[test]
    fn other_criteria_and_advancements_survive() {
        let text = r#"{"minecraft:story/root":{"criteria":{"x":"1"},"done":false},"buildcraftenergy:powering_up":{"criteria":{"other_criterion":"2020-01-02 03:04:05 +0000"},"done":false}}"#;
        let out = award(text, ADV).expect("awarded");
        assert!(out.contains(r#""minecraft:story/root":{"criteria":{"x":"1"},"done":false}"#), "{out}");
        assert!(out.contains(r#""other_criterion":"2020-01-02 03:04:05 +0000""#), "{out}");
        assert!(out.contains(r#""code_trigger":"1970-01-01 00:00:00 +0000""#), "{out}");
        assert!(done(&out, ADV) == Some(true));
    }
}

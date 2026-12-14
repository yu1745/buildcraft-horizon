//! Host tests of the advancement-progress merge: bad JSON is never written back, an awarded
//! trigger is not written again, and other criteria and advancements survive.

#[path = "../src/energy/advance_json.rs"]
mod advance_json;

#[test]
fn a_damaged_progress_file_is_left_alone() {
    assert!(advance_json::award("{not json", "buildcraftenergy:powering_up").is_none());
    assert!(advance_json::done("{not json", "buildcraftenergy:powering_up").is_none());
}

#[test]
fn an_awarded_trigger_is_not_written_again() {
    let text = r#"{"buildcraftenergy:powering_up":{"criteria":{"code_trigger":"1970-01-01 00:00:00 +0000"},"done":true}}"#;
    assert!(advance_json::award(text, "buildcraftenergy:powering_up").is_none());
    assert_eq!(advance_json::done(text, "buildcraftenergy:powering_up"), Some(true));
}

#[test]
fn other_criteria_and_advancements_survive() {
    let text = r#"{"minecraft:story/root":{"criteria":{"x":"1"},"done":false},"buildcraftenergy:powering_up":{"criteria":{"other_criterion":"2020-01-02 03:04:05 +0000"},"done":false}}"#;
    let out = advance_json::award(text, "buildcraftenergy:powering_up").expect("awarded");
    assert!(out.contains(r#""minecraft:story/root":{"criteria":{"x":"1"},"done":false}"#), "{out}");
    assert!(out.contains(r#""other_criterion":"2020-01-02 03:04:05 +0000""#), "{out}");
    assert!(out.contains(r#""code_trigger":"1970-01-01 00:00:00 +0000""#), "{out}");
    assert_eq!(advance_json::done(&out, "buildcraftenergy:powering_up"), Some(true));
}

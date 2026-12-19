//! The fields an upstream entry may carry.

use super::*;

/// An entry as it arrives, carrying `field` beside what it needs.
fn entry_with(field: &str, type_code: &str, name: Option<&str>) -> RawCard {
    serde_json::from_value(json!({
        "code": "01104",
        "name": name,
        "type_code": type_code,
        "faction_code": "neutral",
        "pack_code": "core",
        "quantity": 1,
        "deck_limit": 1,
        field: "anything",
    }))
    .expect("an undeclared field still deserializes")
}

#[test]
fn a_field_the_pipeline_has_never_heard_of_is_refused() {
    for (type_code, name) in [
        ("asset", Some("Named")),
        // Entries that make no card are checked as well.
        ("scenario", Some("Named")),
        ("story", Some("Named")),
        ("asset", None),
    ] {
        let err = build_error(entry_with("bonded_to", type_code, name));
        assert!(err.contains("bonded_to"), "{type_code} {name:?}: {err}");
        assert!(err.contains("01104"), "{type_code} {name:?}: {err}");
    }
}

#[test]
fn an_ignored_field_is_accepted() {
    for field in ["illustrator", "is_unique", "exile"] {
        build(entry_with(field, "asset", Some("Named")));
    }
}

use super::*;

#[test]
fn every_known_faction_is_a_class() {
    for (faction, expected) in [
        ("guardian", Class::Guardian),
        ("seeker", Class::Seeker),
        ("rogue", Class::Rogue),
        ("mystic", Class::Mystic),
        ("survivor", Class::Survivor),
        ("neutral", Class::Neutral),
        ("mythos", Class::Mythos),
    ] {
        let mut raw = raw_card("01001");
        raw.faction_code = Some(faction.to_owned());
        assert_eq!(build(raw).class(), Some(expected));
    }
}

#[test]
fn an_unknown_faction_is_refused() {
    let mut raw = raw_card("01001");
    raw.faction_code = Some("wibble".to_owned());
    let err = build_error(raw);
    assert!(err.contains("faction_code"), "{err}");
    assert!(err.contains("wibble"), "{err}");
    assert!(err.contains("01001"), "{err}");
}

#[test]
fn a_missing_faction_is_refused() {
    let mut raw = raw_card("01001");
    raw.faction_code = None;
    let err = build_error(raw);
    assert!(err.contains("missing faction_code"), "{err}");
    assert!(err.contains("01001"), "{err}");
}

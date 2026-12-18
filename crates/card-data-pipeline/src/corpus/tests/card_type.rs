use super::*;

#[test]
fn every_known_type_makes_its_own_kind() {
    for (type_code, expected) in [
        ("investigator", CardType::Investigator),
        ("asset", CardType::Asset),
        ("event", CardType::Event),
        ("skill", CardType::Skill),
        ("treachery", CardType::Treachery),
        ("enemy", CardType::Enemy),
        ("location", CardType::Location),
        ("agenda", CardType::Agenda),
        ("act", CardType::Act),
    ] {
        let mut raw = raw_card("01001");
        raw.type_code = Some(type_code.to_owned());
        assert_eq!(build(raw).card_type(), expected);
    }
}

#[test]
fn an_unknown_type_is_refused() {
    let mut raw = raw_card("01001");
    raw.type_code = Some("wibble".to_owned());
    let err = build_error(raw);
    assert!(err.contains("type_code"), "{err}");
    assert!(err.contains("wibble"), "{err}");
    assert!(err.contains("01001"), "{err}");
}

#[test]
fn a_missing_type_is_refused() {
    let mut raw = raw_card("01001");
    raw.type_code = None;
    let err = build_error(raw);
    assert!(err.contains("missing type_code"), "{err}");
    assert!(err.contains("01001"), "{err}");
}

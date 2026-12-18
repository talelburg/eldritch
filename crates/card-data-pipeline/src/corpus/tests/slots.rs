use super::*;

/// The slots of an asset whose `slot` field is `slot`.
fn slots_of(slot: &str) -> Vec<Slot> {
    let mut raw = raw_card("TEST01");
    raw.slot = Some(slot.to_owned());
    build(raw).slots().to_vec()
}

/// The error from an asset whose `slot` field is `slot`.
fn slot_error(slot: &str) -> String {
    let mut raw = raw_card("TEST01");
    raw.slot = Some(slot.to_owned());
    build_error(raw)
}

#[test]
fn a_bare_name_is_one_slot() {
    for (name, slot) in [
        ("Hand", Slot::Hand),
        ("Accessory", Slot::Accessory),
        ("Ally", Slot::Ally),
        ("Arcane", Slot::Arcane),
        ("Body", Slot::Body),
        ("Tarot", Slot::Tarot),
    ] {
        assert_eq!(slots_of(name), [slot]);
    }
}

#[test]
fn a_count_repeats_the_slot() {
    assert_eq!(slots_of("Hand x2"), [Slot::Hand, Slot::Hand]);
    assert_eq!(slots_of("Arcane x2"), [Slot::Arcane, Slot::Arcane]);
}

#[test]
fn a_missing_slot_is_no_slot() {
    assert_eq!(build(raw_card("TEST01")).slots(), []);
}

/// Head is printed only on `core_2026` cards, which are out of scope.
/// "Hand. Hand." is a notation upstream doesn't use: two hands are "Hand x2".
#[test]
fn an_unknown_slot_is_refused() {
    for slot in ["Head", "Head x2", "Hand. Hand.", ""] {
        let err = slot_error(slot);
        assert!(err.contains("unknown slot"), "{slot}: {err}");
        assert!(err.contains("TEST01"), "{slot}: {err}");
    }
}

#[test]
fn a_malformed_slot_count_is_refused() {
    for slot in ["Hand x", "Hand xtwo", "Hand x-1", "Hand x0"] {
        let err = slot_error(slot);
        assert!(err.contains("slot count"), "{slot}: {err}");
        assert!(err.contains("TEST01"), "{slot}: {err}");
    }
}

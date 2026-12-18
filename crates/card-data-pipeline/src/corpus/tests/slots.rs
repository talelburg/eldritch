use super::*;

/// The slots of an asset whose `slot` field is `slot`.
fn slots_of(slot: &str) -> Vec<Slot> {
    let mut raw = raw_card("TEST01");
    raw.slot = Some(slot.to_owned());
    build(raw).slots().to_vec()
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
fn an_unknown_slot_is_dropped() {
    // Head only appears on core_2026 cards we don't ingest.
    assert_eq!(slots_of("Head"), []);
    assert_eq!(slots_of("Wibble"), []);
}

#[test]
fn a_missing_or_empty_slot_is_no_slot() {
    assert_eq!(build(raw_card("TEST01")).slots(), []);
    assert_eq!(slots_of(""), []);
    assert_eq!(slots_of("   "), []);
}

#[test]
fn dot_separated_repeats_are_dropped() {
    // The "Hand. Hand." pattern was the bug-discovery shape — the
    // original parser split on '.' and would have emitted two Hand
    // slots from this. Upstream uses "Hand x2" instead. If they
    // ever switch back, this regression test pins the breakage so
    // we notice rather than silently mis-emit.
    assert_eq!(slots_of("Hand. Hand."), []);
}

#[test]
fn a_zero_count_is_no_slot() {
    // `Foo x0` is degenerate but shouldn't crash; emit nothing.
    assert_eq!(slots_of("Hand x0"), []);
}

#[test]
fn a_high_count_does_not_crash() {
    // No real card has this; just guard against panics on weird
    // upstream data.
    assert_eq!(slots_of("Hand x10").len(), 10);
}

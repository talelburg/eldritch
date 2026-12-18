//! The facts an entry can't leave out. No card prints a blank there, so an
//! entry without one is malformed upstream.

use super::*;

/// Building `raw` fails, naming `field` and the card.
fn assert_missing(raw: RawCard, field: &str) {
    let code = raw.code.clone();
    let err = build_error(raw);
    assert!(err.contains(&format!("missing {field} ")), "{field}: {err}");
    assert!(err.contains(&code), "{field}: {err}");
}

#[test]
fn an_agenda_needs_its_doom() {
    let mut raw = raw_of_type("01105", "agenda");
    raw.doom = None;
    assert_missing(raw, "doom");
}

#[test]
fn a_location_needs_its_shroud_and_clues() {
    let mut raw = raw_of_type("01111", "location");
    raw.shroud = None;
    assert_missing(raw, "shroud");

    let mut raw = raw_of_type("01111", "location");
    raw.clues = None;
    assert_missing(raw, "clues");
}

#[test]
fn an_investigator_needs_every_skill_and_its_health_and_sanity() {
    type Clear = fn(&mut RawCard);
    let without: [(&str, Clear); 6] = [
        ("skill_willpower", |raw| raw.skill_willpower = None),
        ("skill_intellect", |raw| raw.skill_intellect = None),
        ("skill_combat", |raw| raw.skill_combat = None),
        ("skill_agility", |raw| raw.skill_agility = None),
        ("health", |raw| raw.health = None),
        ("sanity", |raw| raw.sanity = None),
    ];
    for (field, clear) in without {
        let mut raw = raw_of_type("01001", "investigator");
        clear(&mut raw);
        assert_missing(raw, field);
    }
}

#[test]
fn an_encounter_card_needs_its_quantity() {
    for type_code in ["enemy", "treachery", "asset", "location", "act", "agenda"] {
        let mut raw = raw_of_type("01167", type_code);
        raw.encounter_code = Some("chilling_cold".to_owned());
        raw.quantity = None;
        assert_missing(raw, "quantity");
    }
}

/// A weakness belongs to no encounter set, but its kind carries a quantity.
#[test]
fn a_weakness_with_an_encounter_type_needs_its_quantity() {
    for type_code in ["enemy", "treachery"] {
        let mut raw = raw_of_type("01007", type_code);
        raw.subtype_code = Some("weakness".to_owned());
        raw.quantity = None;
        assert_missing(raw, "quantity");
    }
}

#[test]
fn a_deckbuilding_card_needs_its_deck_limit() {
    for type_code in ["asset", "event", "skill"] {
        let mut raw = raw_of_type("01020", type_code);
        raw.deck_limit = None;
        assert_missing(raw, "deck_limit");
    }
}

/// Helpless Passenger 02179: no deck can be built with it, so it has no limit.
#[test]
fn an_encounter_set_asset_has_no_deck_limit() {
    let mut raw = raw_card("02179");
    raw.encounter_code = Some("essex_county_express".to_owned());
    raw.deck_limit = None;
    let CardKind::Asset { deck_limit, .. } = build(raw).kind else {
        panic!("an asset entry makes an asset");
    };
    assert_eq!(deck_limit, 0);
}

#[test]
fn an_investigator_skill_out_of_range_is_refused() {
    let mut raw = raw_of_type("01001", "investigator");
    raw.skill_combat = Some(200);
    let err = build_error(raw);
    assert!(err.contains("skill_combat"), "{err}");
    assert!(err.contains("200"), "{err}");
    assert!(err.contains("01001"), "{err}");
}

#[test]
fn an_xp_out_of_range_is_refused() {
    for xp in [300, -1] {
        let mut raw = raw_card("01001");
        raw.xp = Some(xp);
        let err = build_error(raw);
        assert!(err.contains("xp"), "{err}");
        assert!(err.contains(&xp.to_string()), "{err}");
        assert!(err.contains("01001"), "{err}");
    }
}

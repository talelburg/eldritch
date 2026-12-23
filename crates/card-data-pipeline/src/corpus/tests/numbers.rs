//! The printed numbers a card's kind can't hold.

use super::*;

#[test]
fn a_dash_evade_or_fight_is_noted() {
    // Yog-Sothoth 02323 has no evade. No corpus card has no fight.
    let mut raw = raw_of_type("02323", "enemy");
    raw.name = Some("Yog-Sothoth".to_owned());
    raw.enemy_evade = None;
    let (card, notes) = build_with_notes(raw);
    assert!(matches!(
        card.kind,
        CardKind::Enemy {
            fight: 3,
            evade: 0,
            ..
        }
    ));
    assert_eq!(
        notes,
        ["02323 Yog-Sothoth: evade printed as a dash, emitted 0"]
    );

    let mut raw = raw_of_type("TEST01", "enemy");
    raw.enemy_fight = None;
    let (card, notes) = build_with_notes(raw);
    assert!(matches!(
        card.kind,
        CardKind::Enemy {
            fight: 0,
            evade: 3,
            ..
        }
    ));
    assert_eq!(
        notes,
        ["TEST01 Card TEST01: fight printed as a dash, emitted 0"]
    );
}

#[test]
fn an_encounter_quantity_is_noted_where_the_kind_has_none() {
    for (type_code, quantity, noted) in [
        // Helpless Passenger 02179 and Endless Bridge 02326.
        ("asset", 3, true),
        ("location", 2, true),
        ("location", 1, false),
        // Carried.
        ("enemy", 3, false),
        ("treachery", 3, false),
    ] {
        let mut raw = raw_of_type("TEST01", type_code);
        raw.encounter_code = Some("essex_county_express".to_owned());
        raw.quantity = Some(quantity);
        let expected: Vec<String> = noted
            .then(|| {
                format!("TEST01 Card TEST01: quantity {quantity} not modelled, emitted nothing")
            })
            .into_iter()
            .collect();
        assert_eq!(build_with_notes(raw).1, expected, "{type_code} {quantity}");
    }
}

/// A player card's quantity is how many copies the pack holds.
#[test]
fn a_player_cards_quantity_is_not_noted() {
    let mut raw = raw_card("02111");
    raw.quantity = Some(2);
    build(raw);
}

#[test]
fn a_victory_value_is_noted_where_the_kind_has_none() {
    for (type_code, noted) in [
        // Delve Too Deep 02111.
        ("event", true),
        ("enemy", false),
        ("location", false),
        ("act", false),
    ] {
        let mut raw = raw_of_type("TEST01", type_code);
        raw.victory = Some(1);
        let expected: &[&str] = if noted {
            &["TEST01 Card TEST01: victory 1 not modelled, emitted nothing"]
        } else {
            &[]
        };
        assert_eq!(build_with_notes(raw).1, expected, "{type_code}");
    }
}

#[test]
fn notes_are_sorted_by_card_with_a_fixed_order_within_one() {
    let text = "Surge. Peril.\n<b>Prey</b> - Lowest remaining sanity.\n\
                <b>Spawn</b> - Location with the most clues.";
    let enemies = ["01002", "01001"].map(|code| raw_with_text(code, "enemy", text));
    let notes = build_corpus(enemies).expect("both build").notes;
    let lines: Vec<String> = notes.iter().map(ToString::to_string).collect();
    let facts = [
        "prey \"Lowest remaining sanity\" not modelled, emitted Prey::Default",
        "spawn \"Location with the most clues\" not modelled, emitted SpawnLocation::Unrepresented",
        "keyword \"Peril\" not modelled, emitted peril: false",
        "keyword \"Surge\" not modelled, emitted surge: false",
    ];
    let expected: Vec<String> = ["01001", "01002"]
        .iter()
        .flat_map(|code| facts.map(|fact| format!("{code} Card {code}: {fact}")))
        .collect();
    assert_eq!(lines, expected);
}

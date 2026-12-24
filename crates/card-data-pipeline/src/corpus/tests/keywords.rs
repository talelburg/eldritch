//! The gameplay keywords, and what decides whether one is printed.

use super::*;

#[test]
fn peril_and_surge_are_carried_on_the_encounter_kinds() {
    for type_code in ["enemy", "treachery"] {
        // The first lines of Beyond the Veil 02084, Hunting Shadow 01135 and
        // Psychopomp's Song 02221.
        for (text, surge, peril) in [
            ("Surge.", true, false),
            ("Peril.", false, true),
            ("Surge. Peril.", true, true),
        ] {
            let card = build(raw_with_text("TEST01", type_code, text));
            assert_eq!(
                (card.surge(), card.peril()),
                (surge, peril),
                "{type_code}: {text}"
            );
        }
    }
}

/// Helpless Passenger 02179 is an asset, and Tear Through Space 02324 a
/// location.
#[test]
fn surge_on_a_kind_with_no_field_for_it_is_noted() {
    for type_code in ["asset", "location"] {
        assert_eq!(
            notes_of(type_code, "Surge."),
            ["TEST01 Card TEST01: keyword \"Surge\" not modelled, emitted nothing"]
        );
    }
}

#[test]
fn aloof_and_massive_are_noted_beside_the_keywords_that_are_read() {
    // Whippoorwill 02090's and Yog-Sothoth 02323's first lines.
    for (text, keyword, hunter_and_retaliate) in [
        ("Aloof. Hunter.", "Aloof", (true, false)),
        ("Massive. Hunter. Retaliate.", "Massive", (true, true)),
    ] {
        let (card, notes) = build_with_notes(raw_with_text("TEST01", "enemy", text));
        let CardKind::Enemy {
            hunter, retaliate, ..
        } = card.kind
        else {
            panic!("an enemy entry makes an enemy");
        };
        assert_eq!((hunter, retaliate), hunter_and_retaliate, "{text}");
        assert_eq!(
            notes,
            [format!(
                "TEST01 Card TEST01: keyword \"{keyword}\" not modelled, emitted nothing"
            )]
        );
    }
}

/// A fact the pipeline reads is lost all the same on a type that can't hold it.
/// Synthetic: no corpus card prints one.
#[test]
fn a_keyword_or_instruction_on_the_wrong_type_is_noted() {
    for (type_code, text, lost) in [
        ("treachery", "Hunter.", "keyword \"Hunter\""),
        ("location", "Retaliate.", "keyword \"Retaliate\""),
        ("skill", "Fast.", "keyword \"Fast\""),
        ("event", "Uses (4 ammo).", "uses \"(4 ammo)\""),
        (
            "asset",
            "<b>Prey</b> - Bearer only.",
            "prey \"Bearer only\"",
        ),
        ("act", "<b>Spawn</b> - Attic.", "spawn \"Attic\""),
        (
            "event",
            "Max 1 committed per skill test.",
            "commit limit \"1\"",
        ),
        (
            "asset",
            "Commit only to a skill test you are performing.",
            "commit only \"to a skill test you are performing\"",
        ),
    ] {
        assert_eq!(
            notes_of(type_code, text),
            [format!(
                "TEST01 Card TEST01: {lost} not modelled, emitted nothing"
            )]
        );
    }
}

/// A keyword an ability grants is free text, which the card's module handles.
#[test]
fn a_keyword_a_card_gains_is_not_printed() {
    // False Lead 01136, printed text verbatim from the snapshot.
    let false_lead = "<b>Revelation</b> - If you have no clues, False Lead gains surge. If you \
                      have 1 or more clues, test [intellect] (4). For each point you fail by, \
                      place 1 of your clues on your location.";
    // Synthetic: the keyword's own spelling, ending a sentence and starting the
    // next one.
    let spelled_out = "Until the end of the round, this card gains Surge. Surge. Peril.";
    for text in [false_lead, spelled_out] {
        let card = build(raw_with_text("TEST01", "treachery", text));
        assert_eq!((card.surge(), card.peril()), (false, false), "{text}");
    }
}

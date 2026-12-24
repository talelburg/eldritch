use super::*;

/// Build an enemy printing `text` alongside the location Attic 01113: its
/// spawn instruction, and the notes.
fn spawn_of(text: &str) -> (Option<Spawn>, Vec<String>) {
    let mut attic = raw_of_type("01113", "location");
    attic.name = Some("Attic".to_owned());
    // The enemy sorts before the location it names.
    let enemy = raw_with_text("01100", "enemy", text);
    let Corpus { cards, notes } = build_corpus([enemy, attic]).expect("both build");
    let CardKind::Enemy { spawn, .. } = cards[0].kind.clone() else {
        panic!("01100 is the enemy");
    };
    (spawn, notes.iter().map(ToString::to_string).collect())
}

#[test]
fn a_spawn_line_naming_a_location_carries_its_name() {
    assert_eq!(
        spawn_of("<b>Spawn</b> - Attic."),
        (
            Some(Spawn {
                location: SpawnLocation::Named("Attic".to_owned()),
            }),
            vec![]
        )
    );
}

#[test]
fn no_spawn_line_is_no_instruction() {
    assert_eq!(spawn_of("Hunter."), (None, vec![]));
}

/// Acolyte 01169, Wizard of the Order 01170 and Servant of Many Mouths 02224
/// print this clause.
#[test]
fn any_empty_location_is_read() {
    assert_eq!(
        spawn_of("<b>Spawn</b> - Any empty location."),
        (
            Some(Spawn {
                location: SpawnLocation::AnyEmptyLocation,
            }),
            vec![]
        )
    );
}

/// The Masked Hunter 01121b's first two lines.
#[test]
fn engaged_with_prey_is_read() {
    assert_eq!(
        spawn_of("<b>Spawn</b> - Engaged with Prey.\n<b>Prey</b> - Most clues."),
        (
            Some(Spawn {
                location: SpawnLocation::EngagedWithPrey,
            }),
            vec![]
        )
    );
}

/// Regression for #635: an unmodelled spawn clause does not collapse into the
/// no-instruction rule, which the engine reads as "spawns engaged with the
/// drawer". It is an explicit marker the engine refuses on, carrying the
/// clause for the rejection message. Thrall 02086 prints this one.
#[test]
fn an_unmodelled_spawn_clause_is_unrepresented_and_noted() {
    assert_eq!(
        spawn_of("<b>Spawn</b> - Location with the most clues."),
        (
            Some(Spawn {
                location: SpawnLocation::Unrepresented("Location with the most clues".to_owned()),
            }),
            vec![
                "01100 Card 01100: spawn \"Location with the most clues\" not modelled, \
                 emitted SpawnLocation::Unrepresented"
                    .to_owned()
            ]
        )
    );
}

/// "Wolf-Man" Drew 01137 prints *"Spawn - Downtown."*, and 01130 and 01131 are
/// both Downtown. Which one is meant is whichever is in play, so nothing is
/// lost.
#[test]
fn a_spawn_name_several_locations_share_is_carried_without_a_note() {
    let downtowns = ["01131", "01130"].map(|code| {
        let mut raw = raw_of_type(code, "location");
        raw.name = Some("Downtown".to_owned());
        raw
    });
    let drew = raw_with_text("01137", "enemy", "<b>Spawn</b> - Downtown.");
    let Corpus { cards, notes } =
        build_corpus(downtowns.into_iter().chain([drew])).expect("all build");
    let CardKind::Enemy { spawn, .. } = &cards[2].kind else {
        panic!("01137 is the enemy");
    };
    assert_eq!(
        *spawn,
        Some(Spawn {
            location: SpawnLocation::Named("Downtown".to_owned()),
        })
    );
    assert!(notes.is_empty(), "{notes:?}");
}

/// Regression for #575: Ruth Turner 01141's line, whose location has a period in
/// its name.
#[test]
fn a_spawn_name_with_a_period_in_it_is_read_whole() {
    let mut hospital = raw_of_type("01128", "location");
    hospital.name = Some("St. Mary's Hospital".to_owned());
    let ruth = raw_with_text("01141", "enemy", "<b>Spawn</b> - St. Mary's Hospital.");
    let Corpus { cards, notes } = build_corpus([hospital, ruth]).expect("both build");
    let CardKind::Enemy { spawn, .. } = &cards[1].kind else {
        panic!("01141 is the enemy");
    };
    assert_eq!(
        *spawn,
        Some(Spawn {
            location: SpawnLocation::Named("St. Mary's Hospital".to_owned()),
        })
    );
    assert!(notes.is_empty(), "{notes:?}");
}

/// Synthetic: no corpus card prints a keyword on its Spawn line. One before the
/// clause is looked past. Anything after it is taken into the clause, so it is
/// noted rather than dropped.
#[test]
fn a_spawn_clause_takes_the_rest_of_its_line() {
    let named_attic = Some(Spawn {
        location: SpawnLocation::Named("Attic".to_owned()),
    });
    assert_eq!(
        spawn_of("Hunter. <b>Spawn</b> - Attic."),
        (named_attic, vec![])
    );
    assert_eq!(
        spawn_of("<b>Spawn</b> - Attic. Hunter."),
        (
            Some(Spawn {
                location: SpawnLocation::Unrepresented("Attic. Hunter".to_owned()),
            }),
            vec!["01100 Card 01100: spawn \"Attic. Hunter\" not modelled, \
                 emitted SpawnLocation::Unrepresented"
                .to_owned()]
        )
    );
}

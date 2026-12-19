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
fn a_spawn_line_naming_a_location_resolves_to_its_code() {
    assert_eq!(
        spawn_of("<b>Spawn</b> - Attic."),
        (
            Some(Spawn {
                location: SpawnLocation::Specific(CardCode::from_static("01113")),
            }),
            vec![]
        )
    );
}

#[test]
fn no_spawn_line_is_no_instruction() {
    assert_eq!(spawn_of("Hunter."), (None, vec![]));
}

/// Regression for #635: an unresolved spawn clause does not collapse into the
/// no-instruction rule, which the engine reads as "spawns engaged with the
/// drawer". It is an explicit marker the engine refuses on, carrying the
/// clause for the rejection message.
#[test]
fn an_unresolved_spawn_clause_is_unrepresented_and_noted() {
    assert_eq!(
        spawn_of("<b>Spawn</b> - Any empty location."),
        (
            Some(Spawn {
                location: SpawnLocation::Unrepresented("Any empty location".to_owned()),
            }),
            vec![
                "01100 Card 01100: spawn \"Any empty location\" not resolved, \
                 emitted SpawnLocation::Unrepresented"
                    .to_owned()
            ]
        )
    );
}

/// "Wolf-Man" Drew 01137 prints *"Spawn - Downtown."*, and 01130 and 01131 are
/// both Downtown.
#[test]
fn a_spawn_name_several_locations_share_is_noted_with_every_code() {
    let downtowns = ["01131", "01130"].map(|code| {
        let mut raw = raw_of_type(code, "location");
        raw.name = Some("Downtown".to_owned());
        raw
    });
    let mut drew = raw_with_text("01137", "enemy", "<b>Spawn</b> - Downtown.");
    drew.name = Some("\"Wolf-Man\" Drew".to_owned());
    let Corpus { cards, notes } =
        build_corpus(downtowns.into_iter().chain([drew])).expect("all build");
    let CardKind::Enemy { spawn, .. } = &cards[2].kind else {
        panic!("01137 is the enemy");
    };
    assert_eq!(
        *spawn,
        Some(Spawn {
            location: SpawnLocation::Specific(CardCode::from_static("01131")),
        })
    );
    let lines: Vec<String> = notes.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        ["01137 \"Wolf-Man\" Drew: spawn \"Downtown\" names 01130 and 01131, emitted 01131"]
    );
}

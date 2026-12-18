use super::*;

/// Build an enemy printing `text` alongside the location Attic 01113: its
/// spawn instruction, and the warnings.
fn spawn_of(text: &str) -> (Option<Spawn>, Vec<String>) {
    let mut attic = raw_card("01113");
    attic.name = Some("Attic".to_owned());
    attic.type_code = Some("location".to_owned());
    // The enemy sorts before the location it names.
    let enemy = raw_with_text("01100", "enemy", text);
    let Corpus { cards, warnings } = build_corpus([enemy, attic]).expect("both build");
    let CardKind::Enemy { spawn, .. } = cards[0].kind.clone() else {
        panic!("01100 is the enemy");
    };
    (spawn, warnings)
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
fn an_unresolved_spawn_clause_is_unrepresented_and_warns() {
    assert_eq!(
        spawn_of("<b>Spawn</b> - Any empty location."),
        (
            Some(Spawn {
                location: SpawnLocation::Unrepresented("Any empty location".to_owned()),
            }),
            vec![
                "card-data-pipeline: enemy 01100 (Card 01100): unresolved Spawn location \
                 \"Any empty location\" — emitting SpawnLocation::Unrepresented"
                    .to_owned()
            ]
        )
    );
}

#[test]
fn spawn_warnings_come_before_prey_warnings() {
    // Two enemies, so that a warning order by card would interleave them.
    let text = "<b>Spawn</b> - Any empty location.\n<b>Prey</b> - Most clues.";
    let enemies = ["01001", "01002"].map(|code| raw_with_text(code, "enemy", text));
    let warnings = build_corpus(enemies).expect("both build").warnings;
    let order: Vec<(bool, bool)> = warnings
        .iter()
        .map(|w| (w.contains("Spawn location"), w.contains("01001")))
        .collect();
    assert_eq!(
        order,
        [(true, true), (true, false), (false, true), (false, false)]
    );
}

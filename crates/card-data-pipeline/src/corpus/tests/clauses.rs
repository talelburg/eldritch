//! The Uses and commit clauses, which have no topic file of their own.

use super::*;

/// An asset printing `text`: its `uses`, and the notes.
fn uses_of(text: &str) -> (Option<Uses>, Vec<String>) {
    let (card, notes) = build_with_notes(raw_with_text("TEST01", "asset", text));
    let CardKind::Asset { uses, .. } = card.kind else {
        panic!("an asset entry makes an asset");
    };
    (uses, notes)
}

#[test]
fn a_uses_clause_gives_its_count_and_kind() {
    for (text, kind, count) in [
        // .45 Automatic 01016's first clauses.
        (
            "Uses (4 ammo).\n[action] Spend 1 ammo: <b>Fight.</b>",
            UseKind::Ammo,
            4,
        ),
        ("Uses (5 charges).", UseKind::Charges, 5),
        ("Uses (3 secrets).", UseKind::Secrets, 3),
        ("Uses (3 supplies).", UseKind::Supplies, 3),
    ] {
        let expected = Uses {
            kind,
            count,
            discard_when_empty: false,
        };
        assert_eq!(uses_of(text), (Some(expected), vec![]), "{text}");
    }
    assert_eq!(uses_of("Some other card text."), (None, vec![]));
}

#[test]
fn a_depletion_clause_discards_when_empty() {
    // First Aid 01019's first line.
    let (uses, _) = uses_of("Uses (3 supplies). If First Aid has no supplies, discard it.");
    assert_eq!(
        uses,
        Some(Uses {
            kind: UseKind::Supplies,
            count: 3,
            discard_when_empty: true,
        })
    );
}

#[test]
fn a_uses_clause_with_no_value_is_noted() {
    // Jenny's Twin .45s 02010's first line: the keyword follows a deck
    // restriction, and its count is the X paid for it.
    assert_eq!(
        uses_of("Jenny Barnes deck only. Uses (X ammo)."),
        (
            None,
            vec![
                "TEST01 Card TEST01: uses \"(X ammo)\" not modelled, emitted uses: None".to_owned()
            ]
        )
    );
    // Synthetic: a kind the DSL has no `UseKind` for, and a clause cut short.
    for clause in ["(4 time)", "(4 ammo", "(ammo)"] {
        assert_eq!(
            uses_of(&format!("Uses {clause}.")),
            (
                None,
                vec![format!(
                    "TEST01 Card TEST01: uses \"{clause}\" not modelled, emitted uses: None"
                )]
            )
        );
    }
}

#[test]
fn a_uses_clause_after_a_keyword_is_read() {
    // Strange Solution 02262's first line.
    let (uses, notes) = uses_of("Researched. Uses (4 supplies).");
    assert_eq!(uses.map(|uses| uses.count), Some(4));
    assert_eq!(notes, Vec::<String>::new());
}

#[test]
fn a_skills_commit_clauses_are_read() {
    for (text, expected) in [
        // Guts 01089: a limit, not a restriction.
        (
            "Max 1 committed per skill test.\nIf this test is successful, draw 1 card.",
            (Some(1), false),
        ),
        ("Max 2 committed per skill test.", (Some(2), false)),
        // Opportunist 01053: a restriction, not a limit.
        (
            "Commit only to a skill test you are performing.\nIf you succeed by 3 or more, \
             return Opportunist to your hand after this test instead of discarding it.",
            (None, true),
        ),
        ("Practiced. 1 [intellect] icon.", (None, false)),
    ] {
        assert_eq!(commit_of(text), (expected, vec![]), "{text}");
    }
}

/// Synthetic: no corpus card prints a second instruction on one line.
#[test]
fn an_instruction_after_another_on_its_line_is_read() {
    assert_eq!(
        commit_of(
            "Max 1 committed per skill test. Commit only to a skill test you are performing."
        ),
        ((Some(1), true), vec![])
    );
}

/// The commit fields of a skill printing `text`, and the notes.
fn commit_of(text: &str) -> ((Option<u8>, bool), Vec<String>) {
    let (card, notes) = build_with_notes(raw_with_text("TEST01", "skill", text));
    let CardKind::Skill {
        commit_limit,
        commit_only_to_own_test,
        ..
    } = card.kind
    else {
        panic!("a skill entry makes a skill");
    };
    ((commit_limit, commit_only_to_own_test), notes)
}

#[test]
fn a_commit_restriction_with_a_further_condition_is_noted() {
    // Rise to the Occasion 02192, printed text verbatim from the snapshot.
    let clause = "to a skill test you are performing, and only if the difficulty of that test is \
                  at least 2 higher than your base skill value";
    assert_eq!(
        commit_of(&format!("Commit only {clause}.")),
        (
            (None, true),
            vec![format!(
                "TEST01 Card TEST01: commit only \"{clause}\" not modelled, \
                 emitted commit_only_to_own_test: true"
            )]
        )
    );
}

#[test]
fn a_commit_clause_of_another_shape_is_noted() {
    // Synthetic: no corpus card prints either.
    assert_eq!(
        commit_of("Commit only to a [combat] test.\nMax X committed per skill test."),
        (
            (None, false),
            vec![
                "TEST01 Card TEST01: commit limit \"X\" not modelled, emitted commit_limit: None"
                    .to_owned(),
                "TEST01 Card TEST01: commit only \"to a [combat] test\" not modelled, \
                 emitted commit_only_to_own_test: false"
                    .to_owned(),
            ]
        )
    );
}

//! The Uses and commit clauses, which have no topic file of their own.

use super::*;

/// An asset printing `text`: its `uses`, and the warnings.
fn uses_of(text: &str) -> (Option<Uses>, Vec<String>) {
    let (card, warnings) = build_with_warnings(raw_with_text("TEST01", "asset", text));
    let CardKind::Asset { uses, .. } = card.kind else {
        panic!("an asset entry makes an asset");
    };
    (uses, warnings)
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
fn an_unmodeled_uses_kind_warns_and_gives_none() {
    let (uses, warnings) = uses_of("Uses (4 time).");
    assert_eq!(uses, None);
    assert_eq!(
        warnings,
        ["warning: unmodeled Uses kind \"time\"; emitting uses: None"]
    );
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
        let CardKind::Skill {
            commit_limit,
            commit_only_to_own_test,
            ..
        } = build(raw_with_text("TEST01", "skill", text)).kind
        else {
            panic!("a skill entry makes a skill");
        };
        assert_eq!((commit_limit, commit_only_to_own_test), expected, "{text}");
    }
}

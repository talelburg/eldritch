use super::*;

/// An enemy printing `text`: its prey, and the notes.
fn prey_of(text: &str) -> (Prey, Vec<String>) {
    let (card, notes) = build_with_notes(raw_with_text("TEST01", "enemy", text));
    let CardKind::Enemy { prey, .. } = card.kind else {
        panic!("an enemy entry makes an enemy");
    };
    (prey, notes)
}

#[test]
fn highest_skill_ranks_by_that_skill() {
    for (icon, skill) in [
        ("willpower", SkillKind::Willpower),
        ("intellect", SkillKind::Intellect),
        ("combat", SkillKind::Combat),
        ("agility", SkillKind::Agility),
    ] {
        let expected = Prey::Ranked {
            direction: PreyDirection::Highest,
            measure: PreyMeasure::Skill(skill),
        };
        let text = format!("<b>Prey</b> - Highest [{icon}].\nHunter. Retaliate.");
        assert_eq!(prey_of(&text), (expected, vec![]));
    }
}

#[test]
fn lowest_remaining_health_ranks_by_remaining_health() {
    let expected = Prey::Ranked {
        direction: PreyDirection::Lowest,
        measure: PreyMeasure::RemainingHealth,
    };
    assert_eq!(
        prey_of("<b>Prey</b> - Lowest remaining health."),
        (expected, vec![])
    );
}

/// The Masked Hunter 01121b.
#[test]
fn most_clues_ranks_by_clues() {
    let expected = Prey::Ranked {
        direction: PreyDirection::Highest,
        measure: PreyMeasure::Clues,
    };
    assert_eq!(prey_of("<b>Prey</b> - Most clues."), (expected, vec![]));
}

/// Mob Enforcer 01101, Silver Twilight Acolyte 01102 and Stubborn Detective
/// 01103 all print *"<b>Prey</b> - Bearer only."*
#[test]
fn bearer_only_is_read() {
    assert_eq!(
        prey_of(
            "<b>Prey</b> - Bearer only.\nHunter.\n[action] Spend 4 resources: \
             <b>Parley.</b> Discard Mob Enforcer."
        ),
        (Prey::BearerOnly, vec![])
    );
}

#[test]
fn no_prey_line_is_the_default() {
    assert_eq!(prey_of("Hunter."), (Prey::Default, vec![]));
}

#[test]
fn an_unmodelled_prey_clause_is_noted_and_gives_the_default() {
    // Screeching Byakhee 01175's first lines.
    let mut raw = raw_with_text(
        "01175",
        "enemy",
        "<b>Prey</b> - Lowest remaining sanity.\nHunter.",
    );
    raw.name = Some("Screeching Byakhee".to_owned());
    let (card, notes) = build_with_notes(raw);
    assert!(matches!(
        card.kind,
        CardKind::Enemy {
            prey: Prey::Default,
            ..
        }
    ));
    assert_eq!(
        notes,
        [
            "01175 Screeching Byakhee: prey \"Lowest remaining sanity\" not modelled, \
             emitted Prey::Default"
        ]
    );
}

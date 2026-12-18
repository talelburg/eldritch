use super::*;

/// An enemy printing `text`: its prey, and the warnings.
fn prey_of(text: &str) -> (Prey, Vec<String>) {
    let (card, warnings) = build_with_warnings(raw_with_text("TEST01", "enemy", text));
    let CardKind::Enemy { prey, .. } = card.kind else {
        panic!("an enemy entry makes an enemy");
    };
    (prey, warnings)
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
fn an_unmodeled_prey_clause_warns_and_gives_the_default() {
    // Screeching Byakhee 01175's first lines.
    let mut raw = raw_with_text(
        "01175",
        "enemy",
        "<b>Prey</b> - Lowest remaining sanity.\nHunter.",
    );
    raw.name = Some("Screeching Byakhee".to_owned());
    let (card, warnings) = build_with_warnings(raw);
    assert!(matches!(
        card.kind,
        CardKind::Enemy {
            prey: Prey::Default,
            ..
        }
    ));
    assert_eq!(
        warnings,
        [
            "card-data-pipeline: enemy 01175 (Screeching Byakhee): unmodeled Prey clause \
             \"Lowest remaining sanity\" — emitting Prey::Default"
        ]
    );
}

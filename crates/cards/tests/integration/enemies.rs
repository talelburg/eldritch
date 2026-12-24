//! The six Gathering encounter enemies carry their printed stats, keywords, and
//! spawn-location in the corpus.
//!
//! Stats verified against
//! `data/arkhamdb-snapshot/pack/core/core_encounter.json`.

use card_dsl::card_data::{
    CardCode, CardKind, HealthValue, Prey, PreyDirection, PreyMeasure, SkillKind, Spawn,
    SpawnLocation,
};
use cards::codes;
use cards::impls::{mob_enforcer, silver_twilight_acolyte, stubborn_detective};

fn enemy(code: &CardCode) -> CardKind {
    cards::REGISTRY
        .metadata_for(&code.clone())
        .unwrap_or_else(|| panic!("enemy {code} in corpus"))
        .kind
        .clone()
}

#[test]
fn ghoul_priest_full_profile() {
    let CardKind::Enemy {
        fight,
        evade,
        damage,
        horror,
        health,
        victory,
        hunter,
        retaliate,
        prey,
        ..
    } = enemy(&codes::GHOUL_PRIEST)
    else {
        panic!("01116 is an enemy")
    };
    assert_eq!((fight, evade, damage, horror), (4, 4, 2, 2));
    assert_eq!(health, Some(HealthValue::PerInvestigator(5)));
    assert_eq!(victory, Some(2));
    assert!(hunter);
    assert!(retaliate);
    assert_eq!(
        prey,
        Prey::Ranked {
            direction: PreyDirection::Highest,
            measure: PreyMeasure::Skill(SkillKind::Combat),
        },
    );
}

#[test]
fn ghoul_priest_carries_ghoul_and_elite_traits() {
    // Traits flow through the pre-existing `parse_traits` onto the corpus,
    // and a spawned enemy's trait checks read them there through its code
    // (the enemy keeps no copy). "Elite" is modeled
    // as a trait, not a keyword — the Rules Reference has no standalone
    // Elite rule; card effects key off it as "non-Elite".
    let meta = cards::REGISTRY
        .metadata_for(&codes::GHOUL_PRIEST)
        .expect("Ghoul Priest in corpus");
    assert!(
        meta.traits.iter().any(|t| t == "Ghoul"),
        "{:?}",
        meta.traits
    );
    assert!(
        meta.traits.iter().any(|t| t == "Elite"),
        "{:?}",
        meta.traits
    );
}

#[test]
fn flesh_eater_spawns_at_attic() {
    let CardKind::Enemy {
        fight,
        evade,
        damage,
        horror,
        health,
        spawn,
        ..
    } = enemy(&codes::FLESH_EATER)
    else {
        panic!("enemy")
    };
    assert_eq!((fight, evade, damage, horror), (4, 1, 1, 2));
    assert_eq!(health, Some(HealthValue::Fixed(4)));
    assert_eq!(
        spawn,
        Some(Spawn {
            location: SpawnLocation::Named("Attic".to_owned()),
        }),
    );
}

#[test]
fn icy_ghoul_spawns_at_cellar() {
    let CardKind::Enemy {
        fight,
        evade,
        damage,
        horror,
        spawn,
        ..
    } = enemy(&codes::ICY_GHOUL)
    else {
        panic!("enemy")
    };
    assert_eq!((fight, evade, damage, horror), (3, 4, 2, 1));
    assert_eq!(
        spawn,
        Some(Spawn {
            location: SpawnLocation::Named("Cellar".to_owned()),
        }),
    );
}

#[test]
fn ghoul_minion_is_plain() {
    let CardKind::Enemy {
        fight,
        evade,
        damage,
        horror,
        health,
        hunter,
        retaliate,
        prey,
        quantity,
        ..
    } = enemy(&codes::GHOUL_MINION)
    else {
        panic!("enemy")
    };
    assert_eq!((fight, evade, damage, horror), (2, 2, 1, 1));
    assert_eq!(health, Some(HealthValue::Fixed(2)));
    assert!(!hunter);
    assert!(!retaliate);
    assert_eq!(prey, Prey::Default);
    assert_eq!(quantity, 3);
}

#[test]
fn ravenous_ghoul_prey_lowest_remaining_health() {
    let CardKind::Enemy {
        fight,
        evade,
        damage,
        horror,
        prey,
        ..
    } = enemy(&codes::RAVENOUS_GHOUL)
    else {
        panic!("enemy")
    };
    assert_eq!((fight, evade, damage, horror), (3, 3, 1, 1));
    assert_eq!(
        prey,
        Prey::Ranked {
            direction: PreyDirection::Lowest,
            measure: PreyMeasure::RemainingHealth,
        },
    );
}

#[test]
fn swarm_of_rats_is_a_hunter() {
    let CardKind::Enemy {
        fight,
        evade,
        damage,
        horror,
        hunter,
        quantity,
        ..
    } = enemy(&codes::SWARM_OF_RATS)
    else {
        panic!("enemy")
    };
    assert_eq!((fight, evade, damage, horror), (1, 3, 1, 0));
    assert!(hunter);
    assert_eq!(quantity, 3);
}

/// Regression for #635: a Spawn clause the pipeline cannot model is recorded
/// as unmodelled, not as a missing Spawn line, which is the positive rule for
/// a card printing none (`glossary/Spawn.md`: *"If an enemy has no spawn
/// instruction, it spawns engaged with the investigator who drew it."*).
///
/// These are all of them, five Dunwich enemies (TODO(#1794): model their
/// clauses).
#[test]
fn only_five_enemies_carry_an_unmodelled_spawn_clause() {
    let unmodelled: Vec<(&str, &str)> = cards::all()
        .iter()
        .filter_map(|card| match &card.kind {
            CardKind::Enemy {
                spawn:
                    Some(Spawn {
                        location: SpawnLocation::Unrepresented(clause),
                    }),
                ..
            } => Some((card.name.as_str(), clause.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        unmodelled,
        [
            ("Thrall", "Location with the most clues"),
            ("Lupine Thrall", "Farthest location from you"),
            (
                "Emergent Monstrosity",
                "The location to your right (or your location if there is no location to your \
                 right)"
            ),
            ("Crazed Shoggoth", "Nearest [[Altered]] location"),
            ("Interstellar Traveler", "Any [[Extradimensional]] location"),
        ]
    );
}

/// Regression for #575: Ruth Turner 01141 prints *"Spawn - St. Mary's
/// Hospital."*, and the period inside the name doesn't end it.
#[test]
fn ruth_turner_spawns_at_st_marys_hospital() {
    let CardKind::Enemy { spawn, .. } = enemy(&codes::RUTH_TURNER) else {
        panic!("01141 is an enemy")
    };
    assert_eq!(
        spawn,
        Some(Spawn {
            location: SpawnLocation::Named("St. Mary's Hospital".to_owned()),
        })
    );
}

#[test]
fn ghoul_minion_prints_no_spawn_line_and_carries_none() {
    // The other half of the unmodelled-clause distinction: Ghoul
    // Minion 01160's printed text bears no "Spawn" precursor, so `None` here
    // genuinely means "spawns engaged with the drawing investigator".
    let meta = cards::REGISTRY
        .metadata_for(&codes::GHOUL_MINION)
        .expect("Ghoul Minion in corpus");
    assert!(
        !meta.text.as_deref().unwrap_or_default().contains("Spawn"),
        "fixture assumption: 01160 prints no Spawn line, got {:?}",
        meta.text,
    );
    let CardKind::Enemy { spawn, .. } = &meta.kind else {
        panic!("01160 is an enemy")
    };
    assert_eq!(*spawn, None);
}

/// The three basic weakness enemies print *"<b>Prey</b> - Bearer only."* and
/// *"Hunter."* (Mob Enforcer 01101, Silver Twilight Acolyte 01102, Stubborn
/// Detective 01103). No CI job checks the generated corpus is fresh, so this
/// guards the regeneration that carries `Prey::BearerOnly`.
#[test]
fn basic_weakness_enemies_hunt_their_bearer_only() {
    for code in [
        mob_enforcer::CODE,
        silver_twilight_acolyte::CODE,
        stubborn_detective::CODE,
    ] {
        let CardKind::Enemy { prey, hunter, .. } = enemy(&code) else {
            panic!("{code} is an enemy")
        };
        assert_eq!(prey, Prey::BearerOnly, "{code}");
        assert!(hunter, "{code}");
    }
}

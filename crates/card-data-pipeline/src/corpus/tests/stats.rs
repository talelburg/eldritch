use super::*;

#[test]
fn an_investigators_skills_health_and_sanity_are_read() {
    // Roland Banks 01001, from the snapshot.
    let mut raw = raw_card("01001");
    raw.type_code = Some("investigator".to_owned());
    raw.faction_code = Some("guardian".to_owned());
    raw.skill_willpower = Some(3);
    raw.skill_intellect = Some(3);
    raw.skill_combat = Some(4);
    raw.skill_agility = Some(2);
    raw.health = Some(9);
    raw.sanity = Some(5);
    assert_eq!(
        build(raw).kind,
        CardKind::Investigator {
            class: Class::Guardian,
            skills: Skills {
                willpower: 3,
                intellect: 3,
                combat: 4,
                agility: 2,
            },
            health: 9,
            sanity: 5,
        }
    );
}

#[test]
fn an_enemys_numbers_and_keywords_are_read() {
    // Ghoul Priest 01116, from the snapshot.
    let mut raw = raw_with_text(
        "01116",
        "enemy",
        "<b>Prey</b> - Highest [combat].\nHunter. Retaliate.",
    );
    raw.enemy_fight = Some(4);
    raw.enemy_evade = Some(4);
    raw.enemy_damage = Some(2);
    raw.enemy_horror = Some(2);
    raw.health = Some(5);
    raw.health_per_investigator = Some(true);
    raw.victory = Some(2);
    raw.quantity = Some(1);
    assert_eq!(
        build(raw).kind,
        CardKind::Enemy {
            fight: 4,
            evade: 4,
            damage: 2,
            horror: 2,
            health: Some(HealthValue::PerInvestigator(5)),
            victory: Some(2),
            spawn: None,
            surge: false,
            peril: false,
            hunter: true,
            retaliate: true,
            prey: Prey::Ranked {
                direction: PreyDirection::Highest,
                measure: PreyMeasure::Skill(SkillKind::Combat),
            },
            quantity: 1,
        }
    );
}

/// Pins today's answer for every fact an enemy entry leaves out.
#[test]
fn an_enemys_absent_facts_take_their_defaults() {
    let mut raw = raw_card("TEST01");
    raw.type_code = Some("enemy".to_owned());
    assert_eq!(
        build(raw).kind,
        CardKind::Enemy {
            fight: 0,
            evade: 0,
            damage: 0,
            horror: 0,
            health: None,
            victory: None,
            spawn: None,
            surge: false,
            peril: false,
            hunter: false,
            retaliate: false,
            prey: Prey::Default,
            quantity: 1,
        }
    );
}

#[test]
fn an_enemys_health_is_fixed_unless_marked_per_investigator() {
    for (per_investigator, expected) in [
        (None, HealthValue::Fixed(4)),
        (Some(false), HealthValue::Fixed(4)),
        (Some(true), HealthValue::PerInvestigator(4)),
    ] {
        let mut raw = raw_card("TEST01");
        raw.type_code = Some("enemy".to_owned());
        raw.health = Some(4);
        raw.health_per_investigator = per_investigator;
        let CardKind::Enemy { health, .. } = build(raw).kind else {
            panic!("an enemy entry makes an enemy");
        };
        assert_eq!(health, Some(expected), "{per_investigator:?}");
    }
}

#[test]
fn a_treachery_carries_its_quantity() {
    // Crypt Chill 01167, from the snapshot.
    let mut raw = raw_card("01167");
    raw.type_code = Some("treachery".to_owned());
    raw.quantity = Some(2);
    assert_eq!(
        build(raw).kind,
        CardKind::Treachery {
            surge: false,
            peril: false,
            quantity: 2,
        }
    );
}

#[test]
fn a_locations_clues_are_per_investigator_unless_fixed() {
    for (clues_fixed, printed_clues) in [
        (None, ClueValue::PerInvestigator(2)),
        (Some(true), ClueValue::Fixed(2)),
    ] {
        let mut raw = raw_card("01111");
        raw.type_code = Some("location".to_owned());
        raw.shroud = Some(2);
        raw.clues = Some(2);
        raw.clues_fixed = clues_fixed;
        raw.victory = Some(1);
        assert_eq!(
            build(raw).kind,
            CardKind::Location {
                shroud: 2,
                printed_clues,
                victory: Some(1),
            }
        );
    }
}

/// Trapped 01108, Finding A Way Inside 02122 and What Have You Done? 01110.
#[test]
fn an_acts_clues_are_per_investigator_fixed_or_absent() {
    for (code, clues, clues_fixed, printed_clues) in [
        ("01108", Some(2), None, Some(ClueValue::PerInvestigator(2))),
        ("02122", Some(2), Some(true), Some(ClueValue::Fixed(2))),
        ("01110", None, None, None),
    ] {
        let mut raw = raw_card(code);
        raw.type_code = Some("act".to_owned());
        raw.clues = clues;
        raw.clues_fixed = clues_fixed;
        assert_eq!(
            build(raw).kind,
            CardKind::Act {
                printed_clues,
                victory: None,
            },
            "{code}"
        );
    }
}

#[test]
fn an_agendas_doom_is_its_threshold() {
    let mut raw = raw_card("01105");
    raw.type_code = Some("agenda".to_owned());
    raw.doom = Some(3);
    assert_eq!(build(raw).kind, CardKind::Agenda { doom_threshold: 3 });
}

#[test]
fn absent_skill_icons_and_deck_limit_are_zero() {
    let mut raw = raw_card("01001");
    raw.type_code = Some("event".to_owned());
    assert_eq!(
        build(raw).kind,
        CardKind::Event {
            class: Class::Seeker,
            cost: None,
            xp: None,
            skill_icons: SkillIcons::default(),
            is_fast: false,
            deck_limit: 0,
            play_only_during_turn: false,
        }
    );
}

#[test]
fn a_cost_out_of_range_is_refused() {
    // i8 max is 127; upstream cost is read as i32, so 200 is a valid input
    // that doesn't fit.
    let mut raw = raw_card("01001");
    raw.cost = Some(200);
    let err = build_error(raw);
    assert!(err.contains("cost"), "{err}");
    assert!(err.contains("200"), "{err}");
    assert!(err.contains("01001"), "{err}");
}

/// Pins the silent drop, which no snapshot entry exercises, so that changing
/// it is a conscious decision.
#[test]
fn an_xp_out_of_range_is_dropped() {
    let mut raw = raw_card("01001");
    raw.xp = Some(300);
    let CardKind::Asset { xp, .. } = build(raw).kind else {
        panic!("an asset entry makes an asset");
    };
    assert_eq!(xp, None);
}

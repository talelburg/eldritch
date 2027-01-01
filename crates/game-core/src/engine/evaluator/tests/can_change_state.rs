use super::*;
use crate::test_support::MockRegistry;

/// Regression for #495: discovering a clue at your location changes the game
/// state only if there is a clue to discover (`glossary/Ability.md`).
#[test]
fn discover_clue_can_change_state_only_with_clues_present() {
    let discover = dsl::discover_clue(LocationTarget::YourLocation, 1);

    let with_clues = state_with_clues_at_location(2);
    assert!(effect_can_change_state(
        &with_clues,
        TEST_REGISTRIES.cards,
        &ctx(),
        &discover
    ));

    let no_clues = state_with_clues_at_location(0);
    assert!(!effect_can_change_state(
        &no_clues,
        TEST_REGISTRIES.cards,
        &ctx(),
        &discover
    ));
}

#[test]
fn discover_zero_count_cannot_change_state() {
    let discover = dsl::discover_clue(LocationTarget::YourLocation, 0);
    let with_clues = state_with_clues_at_location(2);
    assert!(!effect_can_change_state(
        &with_clues,
        TEST_REGISTRIES.cards,
        &ctx(),
        &discover
    ));
}

#[test]
fn seq_can_change_state_iff_any_step_can() {
    let no_clues = state_with_clues_at_location(0);
    // Both steps inert (discover at 0-clue location) → Seq inert.
    let inert = dsl::seq(vec![
        dsl::discover_clue(LocationTarget::YourLocation, 1),
        dsl::discover_clue(LocationTarget::YourLocation, 1),
    ]);
    assert!(!effect_can_change_state(
        &no_clues,
        TEST_REGISTRIES.cards,
        &ctx(),
        &inert
    ));
    // One step meaningful (gain resources, conservatively state-changing).
    let mixed = dsl::seq(vec![
        dsl::discover_clue(LocationTarget::YourLocation, 1),
        dsl::gain_resources(InvestigatorTarget::You, 1),
    ]);
    assert!(effect_can_change_state(
        &no_clues,
        TEST_REGISTRIES.cards,
        &ctx(),
        &mixed
    ));
}

#[test]
fn choose_one_can_change_state_iff_any_branch_can() {
    let no_clues = state_with_clues_at_location(0);
    let choice = dsl::choose_one([
        (
            "Discover 1 clue",
            dsl::discover_clue(LocationTarget::YourLocation, 1),
        ),
        (
            "Gain 1 resource",
            dsl::gain_resources(InvestigatorTarget::You, 1),
        ),
    ]);
    assert!(effect_can_change_state(
        &no_clues,
        TEST_REGISTRIES.cards,
        &ctx(),
        &choice
    ));
}

#[test]
fn unknown_effects_are_conservatively_state_changing() {
    // Default arm: anything we can't prove inert is assumed to change state,
    // so a meaningful ability is never wrongly suppressed.
    let no_clues = state_with_clues_at_location(0);
    assert!(effect_can_change_state(
        &no_clues,
        TEST_REGISTRIES.cards,
        &ctx(),
        &dsl::gain_resources(InvestigatorTarget::You, 1)
    ));
}

/// Investigator 1 (and, when `others` is non-empty, further investigators)
/// on [`HERE`], each seeded `(id, damage, horror, deck_len)`.
fn state_with_harm(seeds: &[(u32, u8, u8, usize)]) -> GameState {
    seeds
        .iter()
        .map(|&(id, damage, horror, deck_len)| {
            seat(id)
                .at(HERE)
                .harm(damage, horror)
                .deck((0..deck_len).map(|i| format!("9000{i}")))
        })
        .fold(
            bare_board().with_location(location(HERE)),
            GameStateBuilder::with_seat,
        )
        .build()
}

/// Regression for #639: First Aid's heal on an unharmed investigator has no
/// potential to change the game state (RR "Ability"), so it does not initiate.
#[test]
fn heal_can_change_state_only_when_the_target_carries_that_harm() {
    let heal_damage = dsl::heal(HarmKind::Damage, InvestigatorTarget::You, 1);
    assert!(effect_can_change_state(
        &state_with_harm(&[(1, 2, 0, 0)]),
        TEST_REGISTRIES.cards,
        &ctx(),
        &heal_damage,
    ));
    assert!(!effect_can_change_state(
        &state_with_harm(&[(1, 0, 0, 0)]),
        TEST_REGISTRIES.cards,
        &ctx(),
        &heal_damage,
    ));
    // The kinds are independent: horror on the card doesn't make a damage
    // heal meaningful.
    assert!(!effect_can_change_state(
        &state_with_harm(&[(1, 0, 3, 0)]),
        TEST_REGISTRIES.cards,
        &ctx(),
        &heal_damage,
    ));
}

#[test]
fn heal_of_zero_cannot_change_state() {
    assert!(!effect_can_change_state(
        &state_with_harm(&[(1, 2, 2, 0)]),
        TEST_REGISTRIES.cards,
        &ctx(),
        &dsl::heal(HarmKind::Damage, InvestigatorTarget::You, 0),
    ));
}

#[test]
fn a_chosen_heal_target_scans_every_candidate_in_scope() {
    // Ungrounded `Chosen` at initiation time: the gate asks whether *any*
    // co-located investigator is an eligible target (RR "Target").
    let heal_damage = dsl::heal(
        HarmKind::Damage,
        InvestigatorTarget::chosen_at_your_location(),
        1,
    );
    assert!(
        effect_can_change_state(
            &state_with_harm(&[(1, 0, 0, 0), (2, 2, 0, 0)]),
            TEST_REGISTRIES.cards,
            &ctx(),
            &heal_damage
        ),
        "a co-located damaged investigator keeps the heal live",
    );
    assert!(
        !effect_can_change_state(
            &state_with_harm(&[(1, 0, 0, 0), (2, 0, 0, 0)]),
            TEST_REGISTRIES.cards,
            &ctx(),
            &heal_damage
        ),
        "nobody at the location has damage ⇒ no eligible target ⇒ inert",
    );
}

#[test]
fn search_deck_is_inert_only_against_an_empty_deck() {
    // Old Book of Lore 01031: an empty deck has nothing to find and
    // nothing to shuffle. A non-empty one is never proven inert (the
    // mandatory shuffle reorders it even on a fruitless search).
    let search = dsl::search_deck(
        InvestigatorTarget::chosen_at_your_location(),
        SearchScope::Top(3),
        None,
    );
    assert!(effect_can_change_state(
        &state_with_harm(&[(1, 0, 0, 4)]),
        TEST_REGISTRIES.cards,
        &ctx(),
        &search,
    ));
    assert!(!effect_can_change_state(
        &state_with_harm(&[(1, 0, 0, 0)]),
        TEST_REGISTRIES.cards,
        &ctx(),
        &search,
    ));
}

/// A draw needs a card in the encounter deck or its discard pile. One in either
/// is enough for a search that finds nothing too, since the search shuffles.
#[test]
fn drawing_an_encounter_card_needs_a_card_in_the_deck_or_its_discard_pile() {
    let can_change = |deck: &[&str], discard: &[&str], draw: &Effect| {
        let state = bare_board()
            .with_seat(seat(1))
            .with_encounter_deck(deck.iter().copied())
            .with_encounter_discard(discard.iter().copied())
            .build();
        effect_can_change_state(&state, TEST_REGISTRIES.cards, &ctx(), draw)
    };
    for draw in [
        dsl::draw_top_encounter_card(),
        dsl::search_for_encounter_card(CardFilter::with_trait("Probe")),
    ] {
        assert!(can_change(&["_ccs_card"], &[], &draw), "{draw:?}");
        assert!(can_change(&[], &["_ccs_card"], &draw), "{draw:?}");
        assert!(!can_change(&[], &[], &draw), "{draw:?}");
    }
}

/// Investigator 1 on [`HERE`] with an enemy there, engaged with them or not.
fn state_with_enemy(engaged: bool) -> GameState {
    let enemy = enemy(100).at(HERE);
    let builder = bare_board()
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE));
    if engaged {
        builder.with_enemy(enemy.engaged_with(INV))
    } else {
        builder.with_enemy(enemy)
    }
    .build()
}

#[test]
fn a_fan_out_over_an_empty_set_cannot_change_state() {
    // Elusive 01050's disengage half: with no enemy engaged with you there is
    // nothing to walk, so the fan-out is inert; with one, its body is live.
    let disengage_each = dsl::for_each(
        EnemyScope::engaged_with_you(),
        dsl::disengage(EnemyTarget::Each),
    );
    assert!(effect_can_change_state(
        &state_with_enemy(true),
        TEST_REGISTRIES.cards,
        &ctx(),
        &disengage_each
    ));
    assert!(!effect_can_change_state(
        &state_with_enemy(false),
        TEST_REGISTRIES.cards,
        &ctx(),
        &disengage_each
    ));
}

#[test]
fn disengaging_the_bound_enemy_changes_state_only_while_it_is_engaged() {
    let disengage = dsl::disengage(EnemyTarget::Each);
    let mut bound = ctx();
    bound.set_each(EachBinding::Enemy(EnemyId(100)));
    assert!(effect_can_change_state(
        &state_with_enemy(true),
        TEST_REGISTRIES.cards,
        &bound,
        &disengage
    ));
    assert!(!effect_can_change_state(
        &state_with_enemy(false),
        TEST_REGISTRIES.cards,
        &bound,
        &disengage
    ));
}

/// An enemy with the trait [`trait_registry`] gives it.
const TRAITED: &str = "_ccs_traited";

/// A registry where [`TRAITED`] prints the trait `Probe`.
fn trait_registry() -> &'static CardRegistry {
    let mut metadata = test_support::test_investigator_card(TRAITED);
    metadata.traits = vec!["Probe".to_owned()];
    MockRegistry::new().with_card(metadata).build()
}

/// [`INV`] on [`HERE`] beside one enemy, `code`.
fn state_beside(code: &str) -> GameState {
    bare_board()
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_enemy(enemy(100).code(code).at(HERE))
        .build()
}

/// A chosen enemy is proved absent by the scope's card filters too, so an
/// ability isn't offered over an enemy its target can't be.
#[test]
fn a_chosen_enemy_must_pass_the_scopes_card_filters() {
    let cards = trait_registry();
    let probe = || CardFilter::with_trait("Probe");
    let here = || EnemyScope::at(LocationSet::Here);
    let can_change = |scope: EnemyScope, code: &str| {
        let target = EnemyTarget::Chosen(Choose { scope });
        effect_can_change_state(
            &state_beside(code),
            cards,
            &ctx(),
            &dsl::deal_damage_to_enemy(target, 1),
        )
    };
    assert!(can_change(here().only(probe()), TRAITED));
    assert!(!can_change(here().only(probe()), "_ccs_plain"));
    assert!(can_change(here().except(probe()), "_ccs_plain"));
    assert!(!can_change(here().except(probe()), TRAITED));
}

#[test]
fn placing_doom_on_a_chosen_enemy_needs_an_enemy_to_choose() {
    let place = dsl::place_doom_on_enemy(EnemyTarget::chosen_at_your_location(), 1u8);
    assert!(effect_can_change_state(
        &state_with_enemy(false),
        TEST_REGISTRIES.cards,
        &ctx(),
        &place
    ));
    assert!(!effect_can_change_state(
        &state_with_clues_at_location(0),
        TEST_REGISTRIES.cards,
        &ctx(),
        &place
    ));
}

/// For every effect on an enemy. One already bound is not the nearest, so it
/// proves nothing.
#[test]
fn an_effect_on_the_nearest_enemy_needs_an_enemy_in_the_scope() {
    let nearest = || {
        EnemyTarget::Nearest(
            EnemyScope::at(LocationSet::Anywhere).only(CardFilter::with_trait("Probe")),
        )
    };
    let mut bound = ctx();
    bound.set_chosen_enemy(EnemyId(100));
    for effect in [
        dsl::deal_damage_to_enemy(nearest(), 1),
        dsl::disengage(nearest()),
        dsl::auto_evade(nearest()),
        dsl::place_doom_on_enemy(nearest(), 1u8),
        dsl::add_enemy_to_victory_display(nearest()),
    ] {
        let can_beside =
            |code| effect_can_change_state(&state_beside(code), trait_registry(), &bound, &effect);
        assert!(can_beside(TRAITED), "{effect:?}");
        assert!(!can_beside("_ccs_plain"), "{effect:?}");
    }
}

#[test]
fn placing_doom_can_change_state_only_with_doom_to_place_and_an_enemy_to_choose() {
    let state = state_with_enemy(false);
    let can = |state: &GameState, effect| {
        effect_can_change_state(state, TEST_REGISTRIES.cards, &ctx(), &effect)
    };
    let on_a_chosen_enemy =
        |count| dsl::place_doom_on_enemy(EnemyTarget::chosen_at_your_location(), count);
    for (count, places_some) in [(0u8, false), (1, true)] {
        assert_eq!(can(&state, on_a_chosen_enemy(count)), places_some);
        assert_eq!(
            can(&state, dsl::place_doom_on_this_card(count)),
            places_some
        );
        assert_eq!(
            can(&state, dsl::place_doom_that_can_advance_the_agenda(count)),
            places_some
        );
    }
    assert!(
        !can(&state_with_clues_at_location(0), on_a_chosen_enemy(1)),
        "no enemy to choose"
    );
}

/// It needs a test to wait on, and a body that can do something: with neither
/// proven, the ability is not offered.
#[test]
fn waiting_for_a_test_can_change_state_only_during_one_and_with_a_live_body() {
    let mut state = state_with_clues_at_location(0);
    let can = |state: &GameState, body| {
        effect_can_change_state(
            state,
            TEST_REGISTRIES.cards,
            &ctx(),
            &dsl::after_this_test(body),
        )
    };
    let live = || dsl::gain_resources(InvestigatorTarget::You, 1);
    assert!(!can(&state, live()), "no test in flight");
    state
        .continuations
        .push(Continuation::SkillTest(test_support::test_skill_test(
            SkillTestId(0),
            INV,
            SkillKind::Willpower,
            SkillTestKind::Plain,
            3,
        )));
    assert!(can(&state, live()));
    assert!(!can(&state, dsl::seq([])), "an inert body");
}

/// Healing needs an amount and a damaged enemy. Of a scope, one damaged enemy
/// is enough.
#[test]
fn healing_an_enemy_can_change_state_only_with_damage_to_heal() {
    let can = |damage, target, amount| {
        let state = bare_board()
            .with_location(location(HERE))
            .with_seat(seat(1).at(HERE))
            .with_enemy(enemy(ENEMY).at(HERE))
            .with_enemy(enemy(101).health(3).damage(damage).at(HERE))
            .build();
        let mut ctx =
            EvalContext::for_controller_with_source(INV, AbilitySource::Enemy(EnemyId(101)));
        ctx.set_each(EachBinding::Enemy(EnemyId(101)));
        let heal = dsl::heal_enemy(target, amount);
        effect_can_change_state(&state, TEST_REGISTRIES.cards, &ctx, &heal)
    };
    for target in [
        EnemyTarget::ThisEnemy,
        EnemyTarget::Each,
        EnemyTarget::Nearest(EnemyScope::at(LocationSet::Anywhere)),
    ] {
        assert!(can(1, target.clone(), 1), "{target:?}");
        assert!(!can(0, target.clone(), 1), "undamaged: {target:?}");
        assert!(!can(1, target.clone(), 0), "by 0: {target:?}");
    }
}

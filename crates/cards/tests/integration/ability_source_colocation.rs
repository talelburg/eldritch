//! The co-location bullet: scenario cards at your location are reachable —
//! the location itself, the encounter cards placed on it, and the threat areas
//! of *any* investigator standing there.
//!
//! `glossary/Triggered_Abilities.md`, second bullet, verbatim:
//!
//! > A scenario card that is in play and at the same location as the
//! > investigator. This includes the location itself, encounter cards placed at
//! > that location, and all encounter cards in the threat area of any
//! > investigator at that location.
//!
//! The threat-area half is **not** controller-scoped, which Haunted 01098's
//! ruling (<https://arkhamdb.com/card/01098>) states directly, verbatim:
//!
//! > Any investigator at the same location as the investigator with Haunted in
//! > their threat area may trigger the [action][action] to discard Haunted, as
//! > per the FAQ [V1.0, section 2.1].
//!
//! Both halves are asserted at both seams: an ability must be **offered** by
//! the turn-menu enumerator *and* accepted by the apply entry point. The
//! Parlor's Resign missing from the menu is as much the defect as its being
//! refused on submission.
//!
//! The engine-side peer of these cases — the reachability predicate's own
//! answers, without a registry — is `engine::ability_source`'s unit tests,
//! which build the same board shape one crate down.
//!
//! The abilities are **purpose-built** rather than borrowed from the corpus, so
//! that "reachable here" and "unreachable there" differ only in the source: the
//! same probes sit on the location, on the enemy, on the threat-area card and on
//! the investigator card. The Parlor 01115's Resign is a real implementation, but it is
//! the wrong instrument here — it eliminates its user, so every case
//! after the first would be reasoning about a board that no longer has an
//! investigator on it. Prior art: `ability_source_control.rs`.

use card_dsl::card_data::CardKind;
use card_dsl::dsl::{self, Ability, InvestigatorTarget, LimitScope, UsageLimit, UsagePeriod};
use game_core::assert_event;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::Registries;
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilityAddress, AbilitySource, CardInstanceId, EnemyId, GameState, GameStateBuilder,
    InvestigatorId, LocationId, Status,
};
use game_core::test_support::{self, seat, BoardLookup as _, MockRegistry, TestSession, TEST_INV};
use std::sync::LazyLock;

/// Synthetic **location** card, standing in for the Parlor 01115. Both
/// locations on the board print it, so "reachable here" and "unreachable
/// there" differ only in where the investigator stands.
const HALL: &str = "SRCLOC01";
/// Synthetic **enemy**, standing in for a Parley cultist — Herman Collins
/// 01138's *"\[action\] Choose and discard 4 cards from your hand: **Parley.**"*
/// is exactly one of the *"encounter cards placed at that location"*.
const CULTIST: &str = "SRCENE01";
/// Synthetic **treachery** in an investigator's threat area, standing in for
/// Haunted 01098.
const WARD: &str = "SRCTRE01";

const MINE: InvestigatorId = InvestigatorId(1);
const NEIGHBOUR: InvestigatorId = InvestigatorId(2);
const STRANGER: InvestigatorId = InvestigatorId(3);

const HERE: LocationId = LocationId(1);
const THERE: LocationId = LocationId(2);
const CULTIST_HERE: EnemyId = EnemyId(1);
const CULTIST_THERE: EnemyId = EnemyId(2);

/// Ability index of the one activation that is legal here.
const LIVE: u8 = 0;
/// Ability index of an activation whose effect cannot change the game state.
const INERT: u8 = 1;
/// Ability index of an activation carrying a *"Limit once per round"*.
const LIMITED: u8 = 2;
/// Ability index of an activation carrying a *"Group limit once per game"*.
const GROUP_LIMITED: u8 = 3;

/// The same abilities on every synthetic card — and on the investigator
/// card, so the control bullet can be re-checked against the same
/// probe — so "offered from this source" and "not offered from that one"
/// differ only in the source.
fn probe_abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::activated(
            1,
            vec![],
            dsl::gain_resources(InvestigatorTarget::Active, 1),
        ),
        // Nobody is damaged on this board, so healing damage is provably
        // inert (`effect_can_change_state`).
        dsl::activated(1, vec![], dsl::heal_damage(InvestigatorTarget::Active, 1)),
        dsl::activated(
            1,
            vec![],
            dsl::gain_resources(InvestigatorTarget::Active, 1),
        )
        .with_usage_limit(UsageLimit {
            count: 1,
            period: UsagePeriod::Round,
            scope: LimitScope::Player,
        }),
        dsl::activated(
            1,
            vec![],
            dsl::gain_resources(InvestigatorTarget::Active, 1),
        )
        .with_usage_limit(UsageLimit {
            count: 1,
            period: UsagePeriod::Game,
            scope: LimitScope::Group,
        }),
    ]
}

/// Two locations printing the same card, an enemy on each, and three
/// investigators: mine and a neighbour standing `HERE`, a stranger `THERE`.
/// The neighbour and the stranger each carry a threat-area card, so the only
/// difference between the reachable one and the unreachable one is where its
/// bearer stands.
fn board() -> GameState {
    let here = test_support::location(HERE).code(HALL);
    let there = test_support::location(THERE).code(HALL);

    let nearby_cultist = test_support::enemy(CULTIST_HERE).code(CULTIST).at(HERE);
    let distant_cultist = test_support::enemy(CULTIST_THERE).code(CULTIST).at(THERE);

    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE).threat_area([WARD]))
        .with_seat(seat(3).at(THERE).threat_area([WARD]))
        .with_location(here)
        .with_location(there)
        .with_enemy(nearby_cultist)
        .with_enemy(distant_cultist)
        .open_turn(MINE)
        .build()
}

/// The ward in the threat area of `bearer`.
fn ward_of(state: &GameState, bearer: InvestigatorId) -> CardInstanceId {
    state.in_play(bearer, WARD)
}

fn activation(source: AbilitySource, ability_index: u8) -> TurnAction {
    activation_by(MINE, source, ability_index)
}

fn activation_by(
    investigator: InvestigatorId,
    source: AbilitySource,
    ability_index: u8,
) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator,
        source,
        address: AbilityAddress::Printed(ability_index),
    }
}

/// Offered by the enumerator *and* accepted by the apply entry point, with the
/// effect actually run.
fn assert_offered_and_activatable(state: GameState, source: AbilitySource, why: &str) {
    let action = activation(source, LIVE);
    assert!(
        enumerate::legal_actions(&state, registries().cards).contains(&action),
        "{why}, so its ability belongs in the turn menu; menu was {:?}",
        enumerate::legal_actions(&state, registries().cards),
    );

    let before = state.investigators[&MINE].resources;
    let session = TestSession::new(state, registries()).take(&action);
    session.assert_at_turn_menu(MINE);
    assert_eq!(
        session.state().investigators[&MINE].resources,
        before + 1,
        "{why}, so the activation should resolve: the ability's effect (gain 1 \
         resource) should have run",
    );
}

/// Neither offered nor accepted, and the rejection leaves the board untouched.
fn assert_out_of_reach(state: GameState, source: AbilitySource, why: &str) {
    let action = activation(source, LIVE);

    assert!(
        !enumerate::legal_actions(&state, registries().cards).contains(&action),
        "{why}, so it must stay out of the turn menu; menu was {:?}",
        enumerate::legal_actions(&state, registries().cards),
    );

    // Activating it must reject.
    let reason =
        TestSession::new(state, registries()).assert_rejects(|s| s.submit_off_menu(&action));
    assert!(
        reason.contains("cannot reach"),
        "{why}, so the reason should name reachability, got: {reason}",
    );
}

/// This module's mock, built once on first use.
fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        // `TEST_INV`'s metadata rides `build`'s base, `TEST_REGISTRY`.
        cards: MockRegistry::new()
            .with_card(test_support::test_card_metadata(
                WARD,
                "Ward",
                CardKind::Treachery {
                    surge: false,
                    peril: false,
                    quantity: 1,
                },
            ))
            .with_abilities(TEST_INV, probe_abilities)
            .with_abilities(HALL, probe_abilities)
            .with_abilities(CULTIST, probe_abilities)
            .with_abilities(WARD, probe_abilities)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// *"This includes the location itself"* — the Parlor's Resign, in the shape
/// the engine can currently prove.
#[test]
fn the_location_you_stand_at_offers_its_ability() {
    assert_offered_and_activatable(
        board(),
        AbilitySource::Location(HERE),
        "you are standing at this location",
    );
}

/// `Event::AbilityActivated` names the **source**, not a card instance: a
/// location has none, so the event has to say what actually carried the
/// ability.
#[test]
fn the_activation_event_names_a_source_with_no_card_instance() {
    let result = TestSession::new(board(), registries())
        .take(&activation(AbilitySource::Location(HERE), LIVE))
        .finish();
    assert_event!(
        result.events,
        Event::AbilityActivated {
            investigator,
            source: AbilitySource::Location(location),
            code,
            address: AbilityAddress::Printed(LIVE),
        } if *investigator == MINE && *location == HERE && code.as_str() == HALL
    );
}

#[test]
fn a_location_you_are_not_at_does_not() {
    assert_out_of_reach(
        board(),
        AbilitySource::Location(THERE),
        "you are not at this location",
    );
}

/// *"encounter cards placed at that location"* — the Midnight Masks Parley
/// cultists (Herman Collins 01138, Peter Warren 01139, Victoria Devereux
/// 01140) and Mob Enforcer 01101 all print their `[action]` on an enemy.
#[test]
fn an_enemy_at_your_location_offers_its_ability() {
    assert_offered_and_activatable(
        board(),
        AbilitySource::Enemy(CULTIST_HERE),
        "this enemy is placed at your location",
    );
}

#[test]
fn an_enemy_at_another_location_does_not() {
    assert_out_of_reach(
        board(),
        AbilitySource::Enemy(CULTIST_THERE),
        "this enemy is at another location",
    );
}

/// *"all encounter cards in the threat area of **any** investigator at that
/// location"* — Haunted 01098's ruling, at the apply seam.
#[test]
fn a_colocated_investigators_threat_area_card_offers_its_ability() {
    let state = board();
    let ward = ward_of(&state, NEIGHBOUR);
    assert_offered_and_activatable(
        state,
        AbilitySource::InPlay(ward),
        "its bearer is standing at your location",
    );
}

#[test]
fn a_threat_area_card_on_an_investigator_elsewhere_does_not() {
    let state = board();
    let ward = ward_of(&state, STRANGER);
    assert_out_of_reach(
        state,
        AbilitySource::InPlay(ward),
        "its bearer is at another location",
    );
}

/// Reachability answers only *which sources are addressable*. Legality is
/// unchanged: a provably inert effect is refused from every newly reachable
/// source alike (`Appendix_I_Initiation_Sequence.md`'s *"verifying that the
/// resolution of the effect has the potential to change the game state"*).
#[test]
fn an_inert_ability_stays_unoffered_from_every_newly_reachable_source() {
    let state = board();
    let menu = enumerate::legal_actions(&state, registries().cards);
    for source in [
        AbilitySource::Location(HERE),
        AbilitySource::Enemy(CULTIST_HERE),
        AbilitySource::InPlay(ward_of(&state, NEIGHBOUR)),
    ] {
        assert!(
            !menu.contains(&activation(source, INERT)),
            "the inert ability on {source:?} must stay unoffered; menu was {menu:?}",
        );
    }
}

/// Whether the turn menu offers `action`.
fn offered(session: &TestSession, action: &TurnAction) -> bool {
    enumerate::legal_actions(session.state(), registries().cards).contains(action)
}

/// *"Each instance of an ability with such a limit may be initiated X times
/// during the designated period"* (`glossary/Limits_and_Maximums.md`), whatever
/// kind of card prints it.
#[test]
fn a_limited_ability_leaves_the_menu_once_used_on_every_kind_of_colocated_card() {
    let state = board();
    for source in [
        AbilitySource::Location(HERE),
        AbilitySource::Enemy(CULTIST_HERE),
        AbilitySource::InPlay(ward_of(&state, NEIGHBOUR)),
    ] {
        let action = activation(source, LIMITED);
        let session = TestSession::new(state.clone(), registries());
        assert!(offered(&session, &action), "{source:?} is unused");
        let session = session.take(&action);
        session.assert_at_turn_menu(MINE);
        assert!(!offered(&session, &action), "{source:?} is used up");
        let reason = session.assert_rejects(|s| s.submit_off_menu(&action));
        assert!(
            reason.contains("usage limit"),
            "the refusal names the limit, got: {reason}",
        );
    }
}

/// `MINE` uses the ability at `ability_index` on the location, then ends their
/// turn, and `NEIGHBOUR` takes the next one.
fn neighbours_turn_after_mine_used(ability_index: u8) -> TestSession {
    let session = TestSession::new(board(), registries())
        .take(&activation(AbilitySource::Location(HERE), ability_index))
        .take(&TurnAction::EndTurn)
        .choose_turn(NEIGHBOUR);
    session.assert_at_turn_menu(NEIGHBOUR);
    session
}

/// *"Unless stated otherwise, limits are player specific."*
/// (`glossary/Limits_and_Maximums.md`)
#[test]
fn a_player_limit_leaves_a_second_investigator_their_own_use() {
    let theirs = activation_by(NEIGHBOUR, AbilitySource::Location(HERE), LIMITED);
    let session = neighbours_turn_after_mine_used(LIMITED);
    assert!(offered(&session, &theirs), "their own use is left");
    let session = session.take(&theirs);
    assert!(!offered(&session, &theirs), "and it is one use");
}

/// *"if an investigator triggers an ability that is "group limit once per
/// game," no other investigator may trigger that ability during that game."*
/// (`glossary/Limits_and_Maximums.md`)
#[test]
fn a_group_limit_leaves_a_second_investigator_no_use() {
    let session = neighbours_turn_after_mine_used(GROUP_LIMITED);
    assert!(
        !offered(
            &session,
            &activation_by(NEIGHBOUR, AbilitySource::Location(HERE), GROUP_LIMITED)
        ),
        "the group has used it",
    );
}

/// The use stays counted when the investigator who made it leaves the game.
#[test]
fn a_group_limit_counts_a_use_by_an_investigator_since_eliminated() {
    let source = AbilitySource::Location(HERE);
    let session = TestSession::new(board(), registries())
        .take(&activation(source, GROUP_LIMITED))
        .take_damage(MINE, 8);
    assert_ne!(session.state().investigators[&MINE].status, Status::Active);
    let session = session.choose_turn(NEIGHBOUR);
    assert!(
        !offered(&session, &activation_by(NEIGHBOUR, source, GROUP_LIMITED)),
        "eliminating the user gives the group nothing back",
    );
    assert!(
        offered(&session, &activation_by(NEIGHBOUR, source, LIVE)),
        "the location's unlimited ability is still offered",
    );
}

/// The control bullet is untouched by the co-location bullet.
#[test]
fn abilities_reachable_under_the_control_bullet_are_unaffected() {
    let state = board();
    let own_card = state.investigators[&MINE].investigator_card.instance_id;
    assert_offered_and_activatable(
        state,
        AbilitySource::InPlay(own_card),
        "your investigator card is a card in play under your control",
    );
}

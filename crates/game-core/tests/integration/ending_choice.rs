//! How the scenario ends when an enemy's defeat accomplishes the objective and
//! nobody is left.
//!
//! The ruling on Dynamite Blast 01024 (<https://arkhamdb.com/card/01024>) lets
//! the investigator decide, *"since you both accomplished the objective and
//! were defeated."* `scenarios`' `the_gathering_resolutions.rs` plays that blast
//! at act 01110. These are the cases no implemented card reaches: the enemy's
//! own *"when defeated"* horror takes the last investigator out before it leaves
//! play, the objective is an agenda's, as 01145's *"If Umôrdhoth is defeated,
//! **(→R2)**"* is, or the objective reaches no resolution point.

use std::sync::LazyLock;

use card_dsl::dsl::{self, Effect, EventPattern, EventTiming, InitiatedAbility};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{EngineOutcome, OptionTarget, Registries};
use game_core::event::Event;
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioRegistry};
use game_core::state::{
    ChaosBag, ChaosToken, EliminationCause, EnemyId, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{
    self, agenda, enemy, location, objective_act, seat, MockRegistry, TestSession,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const FOE: EnemyId = EnemyId(100);

/// Prints *"Forced - When this enemy is defeated: Each investigator at this
/// location takes 1 horror."*
const FOE_CODE: &str = "_ec_foe";
const HORROR_HERE: &str = "_ec:horror-here";

/// *"Objective - If the enemy is defeated, advance."*, with a reverse that
/// reaches Resolution 1.
const ACT: &str = "_ec_act";
/// The same objective, with nothing on its reverse.
const BARREN_ACT: &str = "_ec_barren_act";
/// The objective, and a second forced advance in the defeat's `after` cell.
const LATE_ACT: &str = "_ec_late_act";
/// *"If the enemy is defeated, (→R2)"*, as an agenda.
const AGENDA: &str = "_ec_agenda";

/// A forced ability on the foe's defeat, in `cell`.
fn on_the_foes_defeat(cell: EventTiming, effect: Effect) -> InitiatedAbility {
    let defeated = EventPattern::EnemyDefeated {
        by_controller: false,
        code: Some(FOE_CODE.into()),
    };
    dsl::forced_on_event(defeated, cell, effect)
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_native_effect(HORROR_HERE, test_support::horror_to_each_at_this_enemy)
            .with_abilities(FOE_CODE, || {
                dsl::abilities![on_the_foes_defeat(
                    EventTiming::When,
                    dsl::native(HORROR_HERE),
                )]
            })
            .with_abilities(ACT, || {
                dsl::abilities![
                    on_the_foes_defeat(EventTiming::At, dsl::advance_current_act()),
                    dsl::forced_on_event(
                        EventPattern::ActAdvanced,
                        EventTiming::After,
                        dsl::reach_resolution(1),
                    ),
                ]
            })
            .with_abilities(BARREN_ACT, || {
                dsl::abilities![on_the_foes_defeat(
                    EventTiming::At,
                    dsl::advance_current_act(),
                )]
            })
            .with_abilities(LATE_ACT, || {
                [EventTiming::At, EventTiming::After]
                    .map(|cell| on_the_foes_defeat(cell, dsl::advance_current_act()).into())
                    .into()
            })
            .with_abilities(AGENDA, || {
                dsl::abilities![on_the_foes_defeat(
                    EventTiming::At,
                    dsl::reach_resolution(2),
                )]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// The turn of a lone investigator, 1 horror from their sanity, beside the foe,
/// which has 1 health left.
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(seat(INV.0).at(HERE).harm(0, 7))
        .with_enemy(enemy(FOE).code(FOE_CODE).health(1).at(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
}

/// The investigator's Fight brings the foe to its health, and the foe's horror
/// then defeats them.
fn fight(board: GameStateBuilder) -> TestSession {
    board
        .session()
        .take(&TurnAction::Fight {
            investigator: INV,
            enemy: FOE,
        })
        .commit(&[])
}

const fn resolution(number: u8) -> ScenarioEnding {
    ScenarioEnding::Resolution(ResolutionId::new(number))
}

/// The foe's horror defeats the investigator in a moment of its own, before the
/// foe leaves play. The ending waits for the foe, whose defeat is the objective.
#[test]
fn an_investigator_the_objective_enemys_own_horror_defeats_still_chooses() {
    let session = fight(board().with_act_deck([objective_act(ACT)]));

    assert_event_sequence!(
        session.events(),
        Event::InvestigatorEliminated {
            investigator: INV,
            cause: EliminationCause::Horror
        },
        Event::EnemyDefeated { enemy: FOE, .. },
    );
    assert_event_count!(session.events(), 1, Event::AllInvestigatorsEliminated);
    session.assert_offers_the_ending_choice(&OptionTarget::Act, INV);

    let result = session.pick_nth(0).finish();
    assert_event!(result.events, Event::ActAdvanced { from: 0 });
    assert_eq!(result.state.ending, Some(resolution(1)));
    assert_eq!(result.outcome, EngineOutcome::Done);
    assert!(result.state.continuations.is_empty());
}

/// The objective may be the agenda's, and reach its resolution point without
/// advancing anything.
#[test]
fn an_objective_on_the_agenda_is_offered_there() {
    let play = || fight(board().with_agenda_deck([agenda(AGENDA, 9)]));
    let session = play();
    session.assert_offers_the_ending_choice(&OptionTarget::Agenda, INV);

    let result = session.pick_nth(0).finish();
    assert_no_event!(result.events, Event::AgendaAdvanced { .. });
    assert_eq!(result.state.ending, Some(resolution(2)));

    let declined = play().pick_nth(1).finish();
    assert_eq!(declined.state.ending, Some(ScenarioEnding::NoResolution));
}

/// Taking the objective advances an act whose reverse reaches no resolution
/// point, the last in its deck or not. Nobody is left, so the scenario ends.
#[test]
fn an_objective_that_reaches_no_resolution_point_ends_at_no_resolution() {
    let last = vec![objective_act(BARREN_ACT)];
    let first = vec![objective_act(BARREN_ACT), objective_act("_ec_next_act")];
    for deck in [last, first] {
        let session = fight(board().with_act_deck(deck));
        session.assert_offers_the_ending_choice(&OptionTarget::Act, INV);

        let result = session.pick_nth(0).finish();
        assert_event!(result.events, Event::ActAdvanced { from: 0 });
        assert_eq!(result.state.ending, Some(ScenarioEnding::NoResolution));
        assert_eq!(result.outcome, EngineOutcome::Done);
        assert!(result.state.continuations.is_empty());
    }
}

/// With someone left, that act is malformed data, and fails loudly though the
/// foe's defeat still has its `at` cell to finish (ADR 0013).
#[test]
#[should_panic(expected = "terminal act 0 finished without an ending latched")]
fn an_objective_that_reaches_no_resolution_point_panics_with_someone_left() {
    let survivor = seat(2).at(HERE);
    let _ = fight(
        board()
            .with_seat(survivor)
            .with_act_deck([objective_act(BARREN_ACT)]),
    );
}

/// Once "No resolution" is chosen the game is over, so the act does nothing
/// more, in that cell or the next.
#[test]
fn an_act_is_silent_once_no_resolution_is_chosen() {
    let session = fight(board().with_act_deck([objective_act(LATE_ACT)]));
    session.assert_offers_the_ending_choice(&OptionTarget::Act, INV);

    let result = session.pick_nth(1).finish();
    assert_no_event!(result.events, Event::ActAdvanced { .. });
    assert_eq!(result.state.ending, Some(ScenarioEnding::NoResolution));
}

/// With no objective on the foe's defeat the ending has only waited, and nothing
/// is asked.
#[test]
fn a_defeat_that_is_nobodys_objective_asks_nothing() {
    let result = fight(board()).finish();
    assert_event!(result.events, Event::EnemyDefeated { enemy: FOE, .. });
    assert_eq!(result.state.ending, Some(ScenarioEnding::NoResolution));
    assert_eq!(result.outcome, EngineOutcome::Done);
}

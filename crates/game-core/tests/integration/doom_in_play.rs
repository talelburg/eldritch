//! Doom on any card in play: how a native places it, how it counts toward the
//! agenda's threshold, and how it leaves play before the advancing agenda's
//! reverse resolves.
//!
//! The `_dp_*` cards are probes: an asset to hold doom, and agendas whose
//! reverses give a resource or place doom.

use std::sync::LazyLock;

use card_dsl::dsl::{self, EnemyTarget, EventPattern, EventTiming, InvestigatorTarget};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{board, EngineOutcome, NativeCx, OptionTarget, Registries};
use game_core::event::Event;
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioRegistry};
use game_core::state::{
    AbilitySource, CardInstanceId, EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{
    act, agenda, doom, enemy, location, seat, terminal_code, BoardLookup as _, MockRegistry,
    TestSession,
};
use game_core::{assert_event, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const FOE: EnemyId = EnemyId(5);

/// The card in play that holds doom.
const HOLDER: &str = "_dp_holder";
/// An agenda whose reverse gives the lead a resource.
const PAYING_AGENDA: &str = "_dp_agenda_paying";
/// An agenda whose reverse places 1 doom on [`FOE`] and 1 on itself.
const DOOMING_AGENDA: &str = "_dp_agenda_dooming";
/// The agenda after the advancing one.
const NEXT_AGENDA: &str = "_dp_agenda_next";

/// Place a different number of doom on each kind of card.
fn doom_on_every_kind(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    let holder = cx.state().in_play(INV, HOLDER);
    cx.place_doom(AbilitySource::InPlay(holder), 1);
    cx.place_doom(AbilitySource::Location(HERE), 2);
    cx.place_doom(AbilitySource::Enemy(FOE), 3);
    cx.place_doom(AbilitySource::Act, 4);
    cx.place_doom(AbilitySource::Agenda, 5);
    EngineOutcome::Done
}

/// Place doom on an enemy, a card and a location that aren't in play.
fn doom_on_the_gone(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.place_doom(AbilitySource::Enemy(EnemyId(99)), 1);
    cx.place_doom(AbilitySource::InPlay(CardInstanceId(999)), 1);
    cx.place_doom(AbilitySource::Location(LocationId(99)), 1);
    EngineOutcome::Done
}

/// Place no doom, as They're Getting Out! 01107 does with no Ghoul in play.
fn no_doom(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.place_doom(AbilitySource::Enemy(FOE), 0);
    cx.place_doom(AbilitySource::Agenda, 0);
    EngineOutcome::Done
}

fn doom_from_the_reverse(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.place_doom(AbilitySource::Enemy(FOE), 1);
    cx.place_doom(AbilitySource::Agenda, 1);
    EngineOutcome::Done
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(PAYING_AGENDA, || {
                dsl::abilities![dsl::forced_on_event(
                    EventPattern::AgendaAdvanced,
                    EventTiming::After,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .with_abilities(DOOMING_AGENDA, || {
                dsl::abilities![dsl::forced_on_event(
                    EventPattern::AgendaAdvanced,
                    EventTiming::After,
                    dsl::native("test:doom-from-the-reverse"),
                )]
            })
            .with_native_effect("test:doom-from-the-reverse", doom_from_the_reverse)
            .with_native_effect("test:doom-on-every-kind", doom_on_every_kind)
            .with_native_effect("test:doom-on-the-gone", doom_on_the_gone)
            .with_native_effect("test:no-doom", no_doom)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// Investigator 1's open turn, one lone location, and `current` with
/// `threshold` as the current agenda, [`NEXT_AGENDA`] after it. The deck keeps
/// Upkeep's draw from dealing horror.
fn board_under(current: &str, threshold: u8) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .deck(["filler-card"])
                .in_play([(HOLDER, doom(1))]),
        )
        .with_agenda_deck([agenda(current, threshold), agenda(NEXT_AGENDA, 9)])
        .open_turn(INV)
}

/// End investigator 1's turn, so play runs into the next Mythos phase: step
/// 1.2 places 1 doom, and step 1.3 checks the threshold.
fn end_the_round(session: TestSession) -> TestSession {
    session.take(&TurnAction::EndTurn)
}

/// The agenda takes 1 doom at step 1.2 and the holder has 1, so a threshold of
/// 3 is missed by 1.
#[test]
fn doom_on_an_enemy_counts_toward_the_threshold() {
    let without = end_the_round(
        board_under("_dp_agenda", 3)
            .with_enemy(enemy(FOE).at(HERE).exhausted())
            .session(),
    );
    assert_no_event!(without.events(), Event::AgendaAdvanced { .. });
    without.assert_at_encounter_draw();

    let with = end_the_round(
        board_under("_dp_agenda", 3)
            .with_enemy(enemy(FOE).at(HERE).exhausted().doom(1))
            .session(),
    );
    assert_event!(with.events(), Event::AgendaAdvanced { from: 0 });
    with.assert_at_encounter_draw();
    assert_eq!(with.state().agenda_index, 1);
}

/// `glossary/Leaves_Play.md`: *"All tokens on the card are returned to the
/// token pool."*
#[test]
fn an_enemys_doom_stops_counting_once_it_leaves_play() {
    let session = board_under("_dp_agenda", 3)
        .with_enemy(enemy(FOE).at(HERE).exhausted().health(1).doom(1))
        .session();
    assert_eq!(board::doom_in_play(session.state()), 1 + 1);

    let session = session.resolve(
        INV,
        &dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
    );
    assert!(session.state().enemies.is_empty(), "the enemy is defeated");
    assert_eq!(board::doom_in_play(session.state()), 1, "the holder's");

    let session = end_the_round(session);
    assert_no_event!(session.events(), Event::AgendaAdvanced { .. });
    session.assert_at_encounter_draw();
}

/// The doom on the holder, on the location and on the enemy, and on the
/// current agenda.
fn doom_on_each(state: &GameState) -> (u8, u8, u8, u8) {
    (
        state.card_in_play(INV, HOLDER).in_play.doom,
        state.location(HERE).in_play.doom,
        state.enemy(FOE).in_play.doom,
        state.agenda_doom(),
    )
}

/// `glossary/Act_Deck_and_Agenda_Deck.md` step 1: *"If the agenda deck is
/// advancing, remove all doom from each card in play."* Step 2 flips the
/// agenda and follows its reverse.
#[test]
fn doom_stays_until_the_lead_advances_and_is_gone_before_the_reverse_resolves() {
    let mut state = board_under(PAYING_AGENDA, 7)
        .with_enemy(enemy(FOE).at(HERE).exhausted().doom(2))
        .with_agenda_doom(1)
        .with_interactive_acknowledge(true)
        .build();
    let here = state.locations.get_mut(&HERE).expect("staged");
    here.in_play.doom = 2;

    let asked = end_the_round(TestSession::new(state, registries()));
    assert_eq!(asked.offered_labels(), ["Advance"]);
    assert_eq!(doom_on_each(asked.state()), (1, 2, 2, 2));

    // The reverse is a lone forced ability, so it waits for the lead too.
    let reverse = asked.pick(OptionTarget::Agenda);
    assert_eq!(reverse.offered_at(&OptionTarget::Agenda), 1);
    assert_eq!(reverse.state().agenda_index, 0, "the reverse is unresolved");
    assert_eq!(doom_on_each(reverse.state()), (0, 0, 0, 0));
}

/// Step 1 has cleared the enemy's own 2 doom when the reverse places 1 on it.
/// Step 3: *"As a new card becomes the current act/agenda, the advancing card is
/// simultaneously removed from the game."*, so the doom the reverse placed on
/// its own agenda goes with it.
#[test]
fn doom_the_reverse_places_stays_on_an_enemy_and_leaves_with_the_agenda() {
    let session = end_the_round(
        board_under(DOOMING_AGENDA, 4)
            .with_enemy(enemy(FOE).at(HERE).exhausted().doom(2))
            .session(),
    );
    assert_event!(session.events(), Event::AgendaAdvanced { from: 0 });
    assert_eq!(
        session.doom_placed(),
        [
            (AbilitySource::Agenda, 1),
            (AbilitySource::Enemy(FOE), 1),
            (AbilitySource::Agenda, 1),
        ],
        "step 1.2's doom, then the reverse's two"
    );
    session.assert_at_encounter_draw();
    assert_eq!(session.state().agenda_index, 1);
    assert_eq!(doom_on_each(session.state()), (0, 0, 1, 0));
    assert_eq!(board::doom_in_play(session.state()), 1);
}

/// The last agenda has none after it, so it stays current, and its own doom goes
/// by step 1 alone.
#[test]
fn doom_is_gone_after_the_last_agenda_advances() {
    let session = end_the_round(
        board_under("_dp_agenda", 9)
            .with_agenda_deck([agenda(terminal_code(1), 4)])
            .with_enemy(enemy(FOE).at(HERE).exhausted().doom(2))
            .session(),
    );
    assert_event!(session.events(), Event::AgendaAdvanced { from: 0 });
    assert_eq!(
        session.state().ending,
        Some(ScenarioEnding::Resolution(ResolutionId::new(1)))
    );
    assert_eq!(session.state().agenda_index, 0);
    assert_eq!(doom_on_each(session.state()), (0, 0, 0, 0));
}

#[test]
fn advancing_the_act_clears_no_doom() {
    let session = board_under("_dp_agenda", 9)
        .with_enemy(enemy(FOE).at(HERE).exhausted().doom(2))
        .with_agenda_doom(3)
        .with_act_deck([act("_dp_act", 1), act("_dp_act_next", 1)])
        .session()
        .resolve(INV, &dsl::advance_current_act());
    assert_event!(session.events(), Event::ActAdvanced { from: 0 });
    assert_eq!(session.state().act_index, 1);
    assert_eq!(doom_on_each(session.state()), (1, 0, 2, 3));
}

#[test]
fn a_native_places_doom_on_every_kind_of_card() {
    let session = board_under("_dp_agenda", 99)
        .with_enemy(enemy(FOE).at(HERE).exhausted())
        .with_act_deck([act("_dp_act", 1)])
        .session()
        .resolve(INV, &dsl::native("test:doom-on-every-kind"));
    assert_eq!(doom_on_each(session.state()), (1 + 1, 2, 3, 5));
    assert_eq!(session.state().act_deck[0].in_play.doom, 4);
    assert_eq!(board::doom_in_play(session.state()), 2 + 2 + 3 + 4 + 5);
    let holder = session.state().in_play(INV, HOLDER);
    assert_eq!(
        session.doom_placed(),
        [
            (AbilitySource::InPlay(holder), 1),
            (AbilitySource::Location(HERE), 2),
            (AbilitySource::Enemy(FOE), 3),
            (AbilitySource::Act, 4),
            (AbilitySource::Agenda, 5),
        ]
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn doom_on_a_card_that_is_not_in_play_is_a_no_op() {
    let session = board_under("_dp_agenda", 9)
        .session()
        .resolve(INV, &dsl::native("test:doom-on-the-gone"));
    assert_eq!(board::doom_in_play(session.state()), 1, "the holder's own");
    assert_no_event!(session.events(), Event::DoomPlaced { .. });
    session.assert_at_turn_menu(INV);
}

#[test]
fn a_native_that_places_zero_doom_places_none_and_logs_nothing() {
    let session = board_under("_dp_agenda", 9)
        .with_enemy(enemy(FOE).at(HERE).exhausted())
        .session()
        .resolve(INV, &dsl::native("test:no-doom"));
    assert_eq!(doom_on_each(session.state()), (1, 0, 0, 0));
    assert_no_event!(session.events(), Event::DoomPlaced { .. });
    session.assert_at_turn_menu(INV);
}

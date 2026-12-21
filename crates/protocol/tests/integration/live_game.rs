//! [`LiveGame`] driven from outside: built from a staged board and its settled
//! prompt, then submitted to and committed, or replayed as a reload does.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, SkillIcons};
use card_dsl::dsl;
use cards::impls::{cover_up, evidence};
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{
    ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget, Registries, Responder,
};
use game_core::event::Event;
use game_core::rng::RngState;
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioId};
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId, Phase,
    SkillKind,
};
use game_core::test_support::{
    self, enemy, location, seat, BoardLookup as _, MockRegistry, TestSession, TEST_REGISTRIES,
};
use protocol::event_log::{Answered, BatchHeader, LogBatch};
use protocol::live::{LiveGame, LiveSummary, Refused};
use protocol::logged_answer::{self, LoggedAnswer, LoggedResponse, ReplayFailure, Unrecordable};
use protocol::membership::Membership;
use protocol::{
    AccountId, Assignment, CampaignEntry, CampaignId, ListedCampaign, LogPosition, Refusal,
    ServerMessage,
};

use crate::common;

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// The account holding [`INV`].
const HOLDER: AccountId = AccountId(7);
/// An account holding no investigator: a viewer.
const VIEWER: AccountId = AccountId(8);

/// The position the [`at_turn_menu`] game's open turn waits at: three answers
/// are already in its log.
const TURN_MENU: LogPosition = LogPosition(3);

/// [`INV`] assigned to [`HOLDER`], and [`VIEWER`] holding nobody.
fn holder_holds_inv() -> Assignment {
    Assignment::from_iter([(INV, HOLDER)])
}

/// One investigator with 3 resources and their turn open, as a live game three
/// answers into its log, with [`INV`] held by [`HOLDER`] and the RNG partway
/// through its stream.
fn at_turn_menu() -> LiveGame {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_rng(RngState::at(41, 5))
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE).resources(3))
        .open_turn(INV)
        .session();
    let outcome = test_support::awaiting_request(session.prompt().clone());
    LiveGame::new(
        session.state().clone(),
        outcome,
        start_log(),
        TURN_MENU,
        holder_holds_inv(),
        Membership::new(HOLDER, Vec::new()),
        TEST_REGISTRIES,
    )
}

/// An event log holding only Start's batch, which started the scenario.
fn start_log() -> Vec<LogBatch> {
    vec![LogBatch::start(vec![Event::ScenarioStarted])]
}

/// The turn menu's answer that takes a resource.
fn take_a_resource(state: &GameState) -> PlayerAction {
    PlayerAction::ResolveInput {
        investigator: INV,
        response: InputResponse::PickSingle(common::turn_option(
            state,
            TEST_REGISTRIES.cards,
            &TurnAction::Resource { investigator: INV },
        )),
    }
}

fn resources(state: &GameState) -> u8 {
    state.investigators[&INV].resources
}

#[test]
fn a_legal_answer_is_accepted_with_its_logged_answer_and_applied() {
    let mut live = at_turn_menu();
    let action = take_a_resource(live.state());
    let PlayerAction::ResolveInput {
        response: InputResponse::PickSingle(picked),
        ..
    } = action
    else {
        unreachable!("take_a_resource picks one option");
    };

    let accepted = live
        .submit(HOLDER, TURN_MENU, action)
        .expect("the engine accepts it");

    let LoggedResponse::PickSingle { option } = &accepted.answer().response else {
        panic!("logged as {:?}", accepted.answer().response);
    };
    assert_eq!(
        option.id, picked,
        "the logged answer names the option picked"
    );
    let draws = accepted.draws();
    let applied = live.commit(accepted).applied_for(HOLDER);
    assert_eq!(
        resources(&applied.state),
        4,
        "the Applied holds the next state"
    );
    assert_eq!(
        draws,
        live.state().rng.draws,
        "the draws checkpoint is the next state's"
    );
}

#[test]
fn submitting_changes_nothing_until_commit() {
    let live = at_turn_menu();
    let before = live.state().clone();
    let outcome_before = live.outcome().clone();

    let _accepted = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("the engine accepts it");

    assert_eq!(*live.state(), before);
    assert_eq!(*live.outcome(), outcome_before);
    assert_eq!(live.prompt(), TURN_MENU);
}

#[test]
fn commit_advances_to_the_applied_state() {
    let mut live = at_turn_menu();
    let accepted = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("the engine accepts it");

    let applied = live.commit(accepted).applied_for(HOLDER);

    assert_eq!(live.prompt(), LogPosition(4));
    assert_eq!(*live.outcome(), applied.outcome);
    assert_eq!(resources(live.state()), 4);
    assert_eq!(resources(&applied.state), 4);
}

#[test]
fn an_applied_names_the_position_it_answered_and_the_next_prompt() {
    let mut live = at_turn_menu();
    let accepted = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("the engine accepts it");

    let applied = live.commit(accepted).applied_for(HOLDER);

    assert_eq!(applied.answered, LogPosition(3));
    assert_eq!(applied.prompt, LogPosition(4));
}

#[test]
fn an_applied_says_who_answered_and_what_they_picked() {
    let mut live = at_turn_menu();
    let accepted = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("the engine accepts it");

    let applied = live.commit(accepted).applied_for(VIEWER);

    assert_eq!(applied.by, INV);
    let LoggedResponse::PickSingle { option } = &applied.response else {
        panic!("answered with {:?}", applied.response);
    };
    assert_eq!(option.label, "Gain resource");
    assert_eq!(option.target, Some(OptionTarget::ResourcePool(INV)));
}

#[test]
fn an_applied_carries_no_rng_state() {
    let mut live = at_turn_menu();
    let accepted = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("the engine accepts it");
    let committed = live.commit(accepted);
    assert_ne!(
        live.state().rng,
        RngState::new(0),
        "the live game holds a real RNG state"
    );

    for account in [HOLDER, VIEWER] {
        assert_eq!(
            committed.applied_for(account).state.rng,
            RngState::new(0),
            "account {account} is sent no seed and no draw count"
        );
    }
}

#[test]
fn an_answer_the_engine_rejects_is_refused() {
    let live = at_turn_menu();

    let refused = live
        .submit(
            HOLDER,
            TURN_MENU,
            PlayerAction::ResolveInput {
                investigator: INV,
                response: InputResponse::PickSingle(OptionId(999)),
            },
        )
        .expect_err("no option 999 is offered");

    assert!(matches!(refused, Refused::Engine(_)), "got {refused:?}");
}

#[test]
fn an_answer_to_an_earlier_position_is_refused_as_a_stale_prompt() {
    let live = at_turn_menu();

    let refused = live
        .submit(HOLDER, LogPosition(2), take_a_resource(live.state()))
        .expect_err("position 2 was answered already");

    assert_eq!(refused, Refused::StalePrompt);
}

#[test]
fn an_in_range_option_from_a_second_tab_on_the_old_prompt_is_refused() {
    // Tab A takes a resource; tab B, still showing that same turn menu, then
    // picks the same option. It is still in range on the new turn menu, so
    // only the position tells the two prompts apart.
    let mut live = at_turn_menu();
    let tab_b = take_a_resource(live.state());
    let tab_a = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("the engine accepts tab A's answer");
    let _ = live.commit(tab_a);

    let refused = live
        .submit(HOLDER, TURN_MENU, tab_b)
        .expect_err("tab B answered the prompt tab A already answered");

    assert_eq!(refused, Refused::StalePrompt);
}

#[test]
fn an_account_answering_for_an_investigator_it_does_not_hold_is_refused_as_not_yours() {
    let live = at_turn_menu();

    let refused = live
        .submit(VIEWER, TURN_MENU, take_a_resource(live.state()))
        .expect_err("the viewer holds no investigator");

    assert_eq!(refused, Refused::NotYours);
}

#[test]
fn a_stale_answer_for_another_accounts_investigator_is_refused_as_stale() {
    // The position is checked first: a viewer's stale tab is stale, whoever
    // it answers for.
    let live = at_turn_menu();

    let refused = live
        .submit(VIEWER, LogPosition(2), take_a_resource(live.state()))
        .expect_err("position 2 was answered already");

    assert_eq!(refused, Refused::StalePrompt);
}

#[test]
fn an_unrecordable_answer_is_refused_as_unrecordable_not_failed() {
    // Retrying an answer the log can't record fails the same way every time,
    // so the client is told it's a bug, not invited to try again.
    let refused = Refused::Unrecordable(Unrecordable::NotOffered(OptionId(999)));

    assert_eq!(Refusal::from(refused), Refusal::Unrecordable);
}

/// The probe: a mock event whose play runs [`PANIC_TAG`]'s native effect,
/// which panics, as an engine handler a deploy broke would.
const PROBE: CardCode = CardCode::from_static("LIVE-PROBE");

/// The native effect [`PROBE`]'s play runs.
const PANIC_TAG: &str = "live:panic";

/// [`PROBE`]'s metadata: a free event, so the turn menu offers its play.
fn probe_metadata() -> CardMetadata {
    CardMetadata {
        code: PROBE,
        name: "Mock Probe".to_owned(),
        traits: Vec::new(),
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_mock".to_owned(),
        weakness: None,
        kind: CardKind::Event {
            class: Class::Neutral,
            cost: Some(0),
            xp: Some(0),
            skill_icons: SkillIcons::default(),
            is_fast: false,
            deck_limit: 2,
            play_only_during_turn: false,
        },
    }
}

/// The registries [`PROBE`]'s play panics under.
fn panicking() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(probe_metadata())
            .with_abilities(PROBE, || vec![dsl::on_play(dsl::native(PANIC_TAG))])
            .with_native_effect(PANIC_TAG, |_, _| panic!("the probe panics"))
            .build(),
        ..TEST_REGISTRIES
    });
    *REGISTRIES
}

/// [`at_turn_menu`]'s game, with [`PROBE`] in hand under [`panicking`].
fn probe_in_hand() -> LiveGame {
    let session = GameStateBuilder::new()
        .with_registries(panicking())
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE).resources(3).hand([PROBE]))
        .open_turn(INV)
        .session();
    let outcome = test_support::awaiting_request(session.prompt().clone());
    LiveGame::new(
        session.state().clone(),
        outcome,
        start_log(),
        TURN_MENU,
        holder_holds_inv(),
        Membership::new(HOLDER, Vec::new()),
        panicking(),
    )
}

#[test]
fn an_answer_the_engine_panics_on_is_refused_and_the_game_goes_on() {
    let mut live = probe_in_hand();
    let before = live.state().clone();
    let play = common::prompt_request(&live)
        .options
        .iter()
        .find(|option| option.label == "Play Mock Probe")
        .expect("the turn menu offers the probe's play")
        .id;

    let refused = live
        .submit(
            HOLDER,
            TURN_MENU,
            PlayerAction::ResolveInput {
                investigator: INV,
                response: InputResponse::PickSingle(play),
            },
        )
        .expect_err("the probe's play panics");

    assert!(
        matches!(&refused, Refused::Panicked(message) if message == "the probe panics"),
        "got {refused:?}"
    );
    assert_eq!(Refusal::from(refused), Refusal::Panicked);
    assert_eq!(live.state(), &before, "the game is unchanged");
    assert_eq!(live.prompt(), TURN_MENU, "the game awaits the same prompt");
    let accepted = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("a different answer is accepted");
    let _ = live.commit(accepted);
    assert_eq!(resources(live.state()), 4);
}

#[test]
fn an_answer_for_an_investigator_not_yours_is_refused_before_the_engine_runs() {
    // Option 999 is one the engine would reject; the account check refuses
    // it first.
    let live = at_turn_menu();

    let refused = live
        .submit(
            VIEWER,
            TURN_MENU,
            PlayerAction::ResolveInput {
                investigator: INV,
                response: InputResponse::PickSingle(OptionId(999)),
            },
        )
        .expect_err("the viewer holds no investigator");

    assert_eq!(refused, Refused::NotYours);
}

#[test]
fn hello_carries_the_build_account_assignment_online_set_position_outcome_and_event_log() {
    let live = at_turn_menu();
    assert_ne!(
        live.state().rng,
        RngState::new(0),
        "the live game holds a real RNG state"
    );

    let ServerMessage::Hello {
        build,
        you,
        assigned,
        online,
        prompt,
        state,
        outcome,
        log,
        ..
    } = live.hello_for(VIEWER, BTreeSet::from([VIEWER]))
    else {
        panic!("expected Hello");
    };

    assert_eq!(build, protocol::build_id());
    assert_eq!(you, VIEWER);
    assert_eq!(assigned, holder_holds_inv());
    assert_eq!(assigned.holder(INV), Some(HOLDER));
    assert_eq!(online, BTreeSet::from([VIEWER]));
    assert_eq!(prompt, TURN_MENU);
    assert_eq!(resources(&state), 3);
    assert_eq!(state.rng, RngState::new(0), "Hello carries no RNG state");
    assert_eq!(outcome, *live.outcome());
    assert_eq!(log, start_log());
}

#[test]
fn hello_carries_setups_batch_then_each_applied_answers_header_and_events_in_order() {
    let mut live = at_turn_menu();
    let mut events = Vec::new();
    for _ in 0..2 {
        let accepted = live
            .submit(HOLDER, live.prompt(), take_a_resource(live.state()))
            .expect("the engine accepts it");
        let applied = live.commit(accepted).applied_for(HOLDER);
        assert!(!applied.events.is_empty(), "taking a resource emits events");
        events.push(applied.events);
    }

    let ServerMessage::Hello { log, .. } = live.hello_for(VIEWER, BTreeSet::new()) else {
        panic!("expected Hello");
    };

    let took_a_resource = || BatchHeader::Answer {
        by: INV,
        what: Answered::Pick {
            label: "Gain resource".to_string(),
            hidden: false,
        },
    };
    let mut expected = start_log();
    for events in events {
        expected.push(LogBatch {
            header: took_a_resource(),
            events,
        });
    }
    assert_eq!(log, expected);
    assert_eq!(
        live.log(),
        expected.as_slice(),
        "the accessor reads the same log"
    );
}

// The summary for an account, which "Your campaigns" reads.

/// Tal's account, holding [`INV`].
const TAL: AccountId = AccountId(1);
/// Sam's account, holding [`INV2`].
const SAM: AccountId = AccountId(2);
/// The second seated investigator.
const INV2: InvestigatorId = InvestigatorId(2);

/// Two investigators, [`INV`] held by [`TAL`] and [`INV2`] by [`SAM`], in
/// round 3's Investigation phase, waiting on `request`.
fn two_seats_awaiting(request: InputRequest) -> LiveGame {
    two_seats(test_support::awaiting_request(request), None)
}

/// [`two_seats_awaiting`]'s two investigators, after an apply left `outcome`
/// with the scenario's ending latched at `ending`.
fn two_seats(outcome: EngineOutcome, ending: Option<ScenarioEnding>) -> LiveGame {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .build();
    state.round = 3;
    state.phase = Phase::Investigation;
    state.ending = ending;
    LiveGame::new(
        state,
        outcome,
        Vec::new(),
        LogPosition(0),
        Assignment::from_iter([(INV, TAL), (INV2, SAM)]),
        Membership::new(TAL, Vec::new()),
        TEST_REGISTRIES,
    )
}

/// The investigators a summary waits on, as `(investigator, holder, yours)`.
fn waited(summary: &LiveSummary) -> Vec<(InvestigatorId, Option<AccountId>, bool)> {
    summary
        .waiting_on
        .iter()
        .map(|waited| (waited.investigator, waited.holder, waited.yours))
        .collect()
}

#[test]
fn a_prompt_for_your_investigator_needs_you() {
    let live = two_seats_awaiting(
        InputRequest::confirm("Mulligan?").answered_by(Responder::Investigator(INV2)),
    );

    let summary = live.summary_for(SAM);

    assert_eq!(waited(&summary), vec![(INV2, Some(SAM), true)]);
    assert!(summary.needs_you());
    assert_eq!(summary.waiting_for(), vec![SAM]);
    assert_eq!((summary.round, summary.phase), (3, Phase::Investigation));
}

#[test]
fn a_prompt_for_another_accounts_investigator_waits_for_that_account() {
    let live = two_seats_awaiting(
        InputRequest::confirm("Mulligan?").answered_by(Responder::Investigator(INV)),
    );

    let summary = live.summary_for(SAM);

    assert_eq!(waited(&summary), vec![(INV, Some(TAL), false)]);
    assert!(!summary.needs_you());
    assert_eq!(summary.waiting_for(), vec![TAL]);
}

#[test]
fn a_lead_prompt_waits_on_the_lead_investigator() {
    let live = two_seats_awaiting(
        InputRequest::confirm("Advance the act?").answered_by(Responder::Lead(INV2)),
    );

    assert_eq!(
        waited(&live.summary_for(SAM)),
        vec![(INV2, Some(SAM), true)]
    );
    assert_eq!(live.summary_for(TAL).waiting_for(), vec![SAM]);
}

#[test]
fn a_window_holding_options_for_two_accounts_needs_both() {
    let live = two_seats_awaiting(
        InputRequest::pick_single(
            "Reaction window",
            vec![
                ChoiceOption::new(OptionId(0), "Tal's reaction").offered_to(INV),
                ChoiceOption::new(OptionId(1), "Sam's reaction").offered_to(INV2),
                ChoiceOption::new(OptionId(2), "Tal passes").offered_to(INV),
            ],
        )
        .answered_by(Responder::Several),
    );

    let for_sam = live.summary_for(SAM);
    let for_tal = live.summary_for(TAL);

    assert_eq!(
        waited(&for_sam),
        vec![(INV, Some(TAL), false), (INV2, Some(SAM), true)]
    );
    assert!(for_sam.needs_you(), "Sam holds an option");
    assert!(for_tal.needs_you(), "Tal holds an option");
    assert_eq!(for_sam.waiting_for(), vec![TAL, SAM]);
}

#[test]
fn a_viewer_is_never_needed() {
    let live = two_seats_awaiting(
        InputRequest::pick_single(
            "Reaction window",
            vec![
                ChoiceOption::new(OptionId(0), "Tal's reaction").offered_to(INV),
                ChoiceOption::new(OptionId(1), "Sam's reaction").offered_to(INV2),
            ],
        )
        .answered_by(Responder::Several),
    );

    let summary = live.summary_for(VIEWER);

    assert!(!summary.needs_you());
    assert!(summary.waiting_on.iter().all(|waited| !waited.yours));
    assert_eq!(summary.waiting_for(), vec![TAL, SAM]);
}

#[test]
fn a_game_that_finished_resolving_its_ending_is_finished_with_that_ending() {
    let ending = ScenarioEnding::Resolution(ResolutionId::new(1));
    let live = two_seats(EngineOutcome::Done, Some(ending));

    let summary = live.summary_for(SAM);

    assert_eq!(summary.finished, Some(ending));
    assert!(summary.waiting_on.is_empty());
}

#[test]
fn a_game_that_reached_no_resolution_is_finished_too() {
    let live = two_seats(EngineOutcome::Done, Some(ScenarioEnding::NoResolution));

    assert_eq!(
        live.summary_for(SAM).finished,
        Some(ScenarioEnding::NoResolution)
    );
}

#[test]
fn a_game_still_resolving_its_ending_is_not_finished() {
    // A game-end prompt, asked after the ending latched and before it
    // finished resolving.
    let live = two_seats(
        test_support::awaiting_request(
            InputRequest::confirm("Acknowledge").answered_by(Responder::Investigator(INV2)),
        ),
        Some(ScenarioEnding::Resolution(ResolutionId::new(1))),
    );

    let summary = live.summary_for(SAM);

    assert_eq!(summary.finished, None);
    assert!(summary.needs_you());
}

#[test]
fn a_game_being_played_is_not_finished() {
    let live = two_seats_awaiting(
        InputRequest::confirm("Mulligan?").answered_by(Responder::Investigator(INV2)),
    );

    assert_eq!(live.summary_for(SAM).finished, None);
}

/// The first investigator was chosen to lead and is defeated, so the second
/// leads until they are defeated too.
#[test]
fn a_finished_game_everyone_left_stars_whoever_led_last() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .open_turn(INV2)
        .session()
        .take_damage(INV, 8)
        .take_damage(INV2, 8);
    let state = session.finish().state;
    assert_eq!(state.lead, Some(INV));
    assert_eq!(state.ending, Some(ScenarioEnding::NoResolution));
    let live = LiveGame::new(
        state,
        EngineOutcome::Done,
        Vec::new(),
        LogPosition(0),
        Assignment::from_iter([(INV, TAL), (INV2, SAM)]),
        Membership::new(TAL, Vec::new()),
        TEST_REGISTRIES,
    );
    let listed = ListedCampaign {
        campaign_id: CampaignId::new("finished"),
        scenario_id: ScenarioId::new("_finished"),
        membership: Membership::new(TAL, Vec::new()),
        last_activity: 0,
    };

    let entry = CampaignEntry::of_live(listed, &live, TAL);

    let starred: Vec<bool> = entry.investigators.iter().map(|i| i.lead).collect();
    assert_eq!(starred, [false, true]);
}

// Replaying a logged answer, as a reload does (ADR 0022).

/// [`at_turn_menu`]'s game taking a resource: the game it committed to, and
/// the answer and RNG checkpoint a host stored for it.
fn took_a_resource() -> (LiveGame, LoggedAnswer, u64) {
    let mut live = at_turn_menu();
    let accepted = live
        .submit(HOLDER, TURN_MENU, take_a_resource(live.state()))
        .expect("the engine accepts it");
    let answer = accepted.answer().clone();
    let draws = accepted.draws();
    let _ = live.commit(accepted);
    (live, answer, draws)
}

/// Replay `answer` with `draws` on [`at_turn_menu`]'s game, which must fail,
/// and return why.
fn replay_fails(answer: &LoggedAnswer, draws: u64) -> ReplayFailure {
    at_turn_menu()
        .replay(answer, draws)
        .expect_err("the answer doesn't replay")
}

/// `replayed` stands where `played` does: the same state, outcome, event log
/// and prompt.
fn assert_same_game(replayed: &LiveGame, played: &LiveGame) {
    assert_eq!(replayed.state(), played.state());
    assert_eq!(replayed.outcome(), played.outcome());
    assert_eq!(replayed.log(), played.log());
    assert_eq!(replayed.prompt(), played.prompt());
}

#[test]
fn a_replayed_answer_leaves_the_game_where_committing_it_did() {
    let (played, answer, draws) = took_a_resource();

    let replayed = at_turn_menu()
        .replay(&answer, draws)
        .expect("the answer replays");

    assert_same_game(&replayed, &played);
}

#[test]
fn a_logged_pick_finds_its_option_by_label_not_by_id() {
    let (played, mut answer, draws) = took_a_resource();
    // As if a PR had reordered the turn menu: the logged pick now carries the
    // id that is End turn's, but still names Gain resource.
    let end_turn = common::turn_option(
        at_turn_menu().state(),
        TEST_REGISTRIES.cards,
        &TurnAction::EndTurn,
    );
    let LoggedResponse::PickSingle { option } = &mut answer.response else {
        panic!("logged as {:?}", answer.response);
    };
    option.id = end_turn;

    let replayed = at_turn_menu()
        .replay(&answer, draws)
        .expect("the answer replays");

    assert_same_game(&replayed, &played);
}

#[test]
fn a_logged_pick_the_prompt_no_longer_offers_does_not_replay() {
    let (_, mut answer, draws) = took_a_resource();
    // As if a PR had renamed the option.
    let LoggedResponse::PickSingle { option } = &mut answer.response else {
        panic!("logged as {:?}", answer.response);
    };
    option.label = "Take a resource".to_owned();

    let failure = replay_fails(&answer, draws);

    assert!(
        matches!(
            &failure,
            ReplayFailure::OptionNotFound { option, matches: 0 }
                if option.label == "Take a resource"
        ),
        "the pick finds no option, got {failure:?}"
    );
}

#[test]
fn an_answer_to_a_changed_prompt_does_not_replay() {
    let (_, mut answer, draws) = took_a_resource();
    // As if the turn menu had been asked of someone else when it was logged.
    answer.prompt.responder = Responder::Investigator(INV2);

    let failure = replay_fails(&answer, draws);

    assert!(
        matches!(
            &failure,
            ReplayFailure::PromptChanged { recorded, now: Some(now) }
                if recorded.responder == Responder::Investigator(INV2)
                    && now.responder == Responder::Investigator(INV)
        ),
        "the prompt differs, got {failure:?}"
    );
}

#[test]
fn an_answer_to_a_game_awaiting_none_does_not_replay() {
    let (_, answer, draws) = took_a_resource();
    let finished = two_seats(EngineOutcome::Done, Some(ScenarioEnding::NoResolution));

    let failure = finished
        .replay(&answer, draws)
        .expect_err("the answer doesn't replay");

    assert_eq!(
        failure,
        ReplayFailure::PromptChanged {
            recorded: answer.prompt,
            now: None,
        }
    );
}

#[test]
fn an_answer_logged_for_an_investigator_the_prompt_doesnt_ask_does_not_replay() {
    let (_, mut answer, draws) = took_a_resource();
    // As if the answer had been logged for someone whose turn it isn't.
    answer.investigator = InvestigatorId(99);

    let failure = replay_fails(&answer, draws);

    assert!(
        matches!(failure, ReplayFailure::Rejected(_)),
        "the engine rejects the answer, got {failure:?}"
    );
}

#[test]
fn an_answer_that_now_draws_differently_does_not_replay() {
    let (played, answer, draws) = took_a_resource();
    assert_eq!(draws, played.state().rng.draws);

    // As if the answer had drawn once more when it was logged.
    let failure = replay_fails(&answer, draws + 1);

    assert_eq!(
        failure,
        ReplayFailure::Draws {
            recorded: draws + 1,
            now: draws,
        }
    );
}

#[test]
fn an_answer_the_engine_now_panics_on_does_not_replay() {
    let live = probe_in_hand();
    let request = common::prompt_request(&live);
    let play = request
        .options
        .iter()
        .find(|option| option.label == "Play Mock Probe")
        .expect("the turn menu offers the probe's play")
        .id;
    // As if the probe's play had been logged by a build where it didn't
    // panic.
    let answer = logged_answer::record(request, INV, &InputResponse::PickSingle(play))
        .expect("the play is offered");

    let failure = live
        .replay(&answer, 0)
        .expect_err("the answer doesn't replay");

    assert_eq!(
        failure,
        ReplayFailure::Panicked("the probe panics".to_owned())
    );
}

/// Two copies of Evidence! 01022 in hand, *"Fast. Play after you defeat an
/// enemy."*, are offered as one option once a Fight defeats an enemy, so the
/// logged pick of one finds exactly one match when the game is replayed.
#[test]
fn a_game_that_played_one_of_two_copies_in_hand_replays() {
    const ENEMY: EnemyId = EnemyId(100);
    let registries = cards::TEST_REGISTRIES;
    let window = TestSession::new(
        GameStateBuilder::new()
            .with_registries(registries)
            .open_turn(INV)
            .with_seat(
                seat(1)
                    .at(HERE)
                    .skill(SkillKind::Combat, 4)
                    .hand([evidence::CODE, evidence::CODE])
                    .resources(2),
            )
            .with_enemy(enemy(ENEMY).fight(1).health(1).engaged_with(INV))
            .with_location(location(HERE).clues(2))
            .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
            .build(),
        registries,
    )
    .take(&TurnAction::Fight {
        investigator: INV,
        enemy: ENEMY,
    })
    .commit(&[]);
    let before = LiveGame::new(
        window.state().clone(),
        test_support::awaiting_request(window.prompt().clone()),
        start_log(),
        TURN_MENU,
        holder_holds_inv(),
        Membership::new(HOLDER, Vec::new()),
        registries,
    );
    let evidence = common::prompt_request(&before)
        .options
        .iter()
        .find(|option| {
            option.target
                == Some(OptionTarget::HandCardByCode {
                    investigator: INV,
                    code: evidence::CODE,
                })
        })
        .expect("the window offers Evidence!")
        .id;
    let mut played = before.clone();
    let accepted = played
        .submit(
            HOLDER,
            TURN_MENU,
            PlayerAction::ResolveInput {
                investigator: INV,
                response: InputResponse::PickSingle(evidence),
            },
        )
        .expect("the engine accepts it");
    let answer = accepted.answer().clone();
    let draws = accepted.draws();
    let _ = played.commit(accepted);
    let hand = &played.state().investigators[&INV].hand;
    assert_eq!(hand, &[evidence::CODE], "one copy was played");

    let replayed = before.replay(&answer, draws).expect("the answer replays");

    assert_same_game(&replayed, &played);
}

// Reporting a finish: a **finished game**'s ending is set and its outcome is
// done (GLOSSARY), and the commit of the one answer that makes it so says so.

/// Investigator 1's turn on a board whose only act is terminal, so advancing it
/// reaches Resolution 1, with a Cover Up 01007 holding 3 clues in their threat
/// area, as a live game with [`INV`] held by [`HOLDER`]. The server's default,
/// interactive acknowledges, is on, so the ending doesn't resolve in the answer
/// that reaches it: the act's reverse waits on an acknowledge, and then so does
/// the Cover Up's *"Forced – When the game ends, if there are 1 or more clues on
/// Cover Up, you suffer 1 mental trauma."*
fn reaching_resolution_one() -> LiveGame {
    let registries = cards::TEST_REGISTRIES;
    let session = GameStateBuilder::new()
        .with_registries(registries)
        // 1 clue meets the act's clue threshold.
        .with_seat(
            seat(1)
                .clues(1)
                .threat_area([(cover_up::CODE, test_support::clues(3))]),
        )
        .open_turn(INV)
        .with_act_deck([test_support::act(test_support::terminal_code(1), 1)])
        .with_interactive_acknowledge(true)
        .session();
    let outcome = test_support::awaiting_request(session.prompt().clone());
    LiveGame::new(
        session.state().clone(),
        outcome,
        start_log(),
        LogPosition(0),
        holder_holds_inv(),
        Membership::new(HOLDER, Vec::new()),
        registries,
    )
}

/// [`HOLDER`]'s answer picking the option `live`'s prompt anchors on `target`.
fn pick_at(live: &LiveGame, target: &OptionTarget) -> PlayerAction {
    let option = common::prompt_request(live)
        .options
        .iter()
        .find(|option| option.target.as_ref() == Some(target))
        .unwrap_or_else(|| panic!("the prompt offers nothing on {target:?}"))
        .id;
    PlayerAction::ResolveInput {
        investigator: INV,
        response: InputResponse::PickSingle(option),
    }
}

/// [`HOLDER`]'s answer advancing the act from the turn menu.
fn advance_the_act(live: &LiveGame) -> PlayerAction {
    PlayerAction::ResolveInput {
        investigator: INV,
        response: InputResponse::PickSingle(common::turn_option(
            live.state(),
            cards::TEST_REGISTRIES.cards,
            &TurnAction::AdvanceAct { investigator: INV },
        )),
    }
}

/// Submit and commit `action` as [`HOLDER`], and hand back what the commit
/// reported finished, if anything.
fn answer(live: &mut LiveGame, action: PlayerAction) -> Option<ScenarioEnding> {
    let accepted = live
        .submit(HOLDER, live.prompt(), action)
        .expect("the engine accepts it");
    let at_submit = accepted.finished();
    let committed = live.commit(accepted);
    assert_eq!(
        committed.finished(),
        at_submit,
        "the commit reports what the accepted answer did"
    );
    committed.finished()
}

/// [`reaching_resolution_one`]'s game once the act has advanced and its
/// reverse's acknowledge is answered: the ending is latched, and the Cover Up's
/// acknowledge waits.
fn resolving_its_ending() -> LiveGame {
    let mut live = reaching_resolution_one();
    let advance = advance_the_act(&live);
    assert_eq!(answer(&mut live, advance), None);
    let acknowledge = pick_at(&live, &OptionTarget::Act);
    assert_eq!(
        answer(&mut live, acknowledge),
        None,
        "an ending still resolving is not a finish"
    );
    assert_eq!(
        live.state().ending,
        Some(ScenarioEnding::Resolution(ResolutionId::new(1))),
        "the ending is latched"
    );
    live
}

#[test]
fn an_answer_that_leaves_the_game_being_played_reports_no_finish() {
    let mut live = at_turn_menu();
    let take = take_a_resource(live.state());

    assert_eq!(answer(&mut live, take), None);
}

#[test]
fn an_answer_that_leaves_the_ending_still_resolving_reports_no_finish() {
    let live = resolving_its_ending();

    assert!(live.prompt_waiting(), "the Cover Up's acknowledge waits");
    assert_eq!(live.finished(), None);
}

#[test]
fn the_answer_that_finishes_resolving_the_ending_reports_the_finish() {
    let mut live = resolving_its_ending();
    let acknowledge = pick_at(&live, &live.state().card(INV, cover_up::CODE));

    let finished = answer(&mut live, acknowledge);

    let resolution_one = Some(ScenarioEnding::Resolution(ResolutionId::new(1)));
    assert_eq!(finished, resolution_one);
    assert_eq!(live.finished(), resolution_one, "the game is finished");
    assert_eq!(
        live.summary_for(HOLDER).finished,
        resolution_one,
        "\"Your campaigns\" reads the same finish"
    );
}

#[test]
fn a_refused_answer_reports_nothing_and_the_finish_is_reported_once() {
    let mut live = resolving_its_ending();
    let acknowledge = pick_at(&live, &live.state().card(INV, cover_up::CODE));

    let refused = live.submit(VIEWER, live.prompt(), acknowledge.clone());
    assert_eq!(refused.err(), Some(Refused::NotYours));
    assert_eq!(live.finished(), None, "a refused answer changes nothing");

    assert!(answer(&mut live, acknowledge.clone()).is_some());
    let again = live.submit(HOLDER, live.prompt(), acknowledge);
    assert!(
        again.is_err(),
        "a finished game accepts no answer, so it can't finish twice: {again:?}"
    );
}

/// A reload replays the finishing answer into the same finished game, and
/// [`LiveGame::replay`] hands back only the game: nothing reports the finish
/// a second time.
#[test]
fn replaying_the_finishing_answer_reaches_the_finished_game_without_reporting_it() {
    let before = resolving_its_ending();
    let mut played = before.clone();
    let acknowledge = pick_at(&played, &played.state().card(INV, cover_up::CODE));
    let accepted = played
        .submit(HOLDER, played.prompt(), acknowledge)
        .expect("the engine accepts it");
    let (logged, draws) = (accepted.answer().clone(), accepted.draws());
    let _ = played.commit(accepted);

    let replayed = before.replay(&logged, draws).expect("the answer replays");

    assert_same_game(&replayed, &played);
    assert!(replayed.finished().is_some());
}

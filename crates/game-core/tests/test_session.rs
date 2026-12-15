//! The step-wise [`TestSession`] over the real engine.
//!
//! Every test drives through the session's public steps and asserts only on
//! what a player or client could observe — the prompt (its options, anchors and
//! nature), the events, the board — never on the continuation stack.
//!
//! Synthetic probes only (ADR 0016). Each `_ts_*` code models one engine
//! primitive — an activated choice among board entities, a choice printed as
//! alternatives, a free ability a Fast window can offer — and none stands in
//! for a printed card. They live here, the one binary that reads them.

use game_core::scenario::ScenarioRegistry;
use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata, Class, SkillIcons};
use card_dsl::dsl::{
    self, Ability, Cost, EnemyTarget, EventPattern, EventTiming, HarmKind, HarmPlacedScope,
    InvestigatorTarget, LocationTarget, SkillTestKind,
};
use game_core::action::{Action, InputResponse, PlayerAction};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{
    EngineOutcome, EvalContext, InputKind, OptionId, OptionTarget, PromptNature, Registries,
    Responder,
};
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, CardInstanceId, ChaosBag, ChaosToken, EnemyId,
    FastWindowKind, GameState, GameStateBuilder, InvestigationPhaseFrame, InvestigationResume,
    InvestigatorId, LocationId, Phase, PhaseStep, SkillKind, SkillTestId, SkillTestStep,
    SubstitutionPromptFrame, UpkeepPhaseFrame, UpkeepResume,
};
use game_core::test_support::{
    self, enemy, seat, BoardLookup as _, MockRegistry, Share, TestSession,
};
use game_core::{assert_event, assert_event_count};

/// `[action]: Deal 1 damage to an enemy at your location.` — a choice among
/// board entities, so a Selection whose options anchor to the enemies.
const SELECT: &str = "_ts_select";
/// `[action]: Choose one — gain 1 resource, or gain 2 resources.` — two
/// alternatives printed on one card, so a Decision.
const DECIDE: &str = "_ts_decide";
/// `[free]: Gain 1 resource.` — a 0-action ability, which a Fast window offers.
const FREE: &str = "_ts_free";
/// `[action]: Heal 1 damage from an investigator at your location.` — a choice
/// among investigators, whose options anchor to each investigator's card.
const HEAL: &str = "_ts_heal";
/// `[free]: Gain 1 resource.` and `[free]: Gain 2 resources.` — two abilities
/// printed on one card, which a Fast window offers on the same anchor.
const TWO_FREE: &str = "_ts_two_free";
/// An asset with 2 health and 2 sanity, which can take some of either harm.
const SOAKER: &str = "_ts_soaker";
/// An asset with 1 health and no sanity, which can take damage only.
const PADDING: &str = "_ts_padding";
/// An asset costing 0 with no text, which can be played from hand.
const PLAYABLE: &str = "_ts_playable";
/// `[action] Exhaust: Gain 1 resource.` — an in-play ability whose cost marks
/// the copy it was activated on.
const EXHAUSTER: &str = "_ts_exhauster";
/// An encounter treachery printed `[action]: Gain 1 resource.` — an ability in
/// a threat area, which an investigator at the same location can activate.
const THREAT: &str = "_ts_threat";
/// An investigator printed `[action]: Gain 1 resource.` — an ability on the
/// investigator card itself.
const INVESTIGATOR: &str = "_ts_investigator";
/// `[reaction] When the round ends: Gain 1 resource.`
const WHEN_REACTION: &str = "_ts_when_reaction";
/// `Forced - At the end of the round: Gain 1 resource.`, printed twice, so the
/// lead orders the two.
const AT_TWO_FORCED: &str = "_ts_at_two_forced";
/// `Forced - After the round ends: Take 1 horror.`
const AFTER_FORCED: &str = "_ts_after_forced";
/// `Forced - At the end of the round: Take 1 horror.`
const AT_HORROR: &str = "_ts_at_horror";
/// `[reaction] After 1 or more horror is placed on your investigator: Gain 1
/// resource.`
const AFTER_HORROR: &str = "_ts_after_horror";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const FIRST: EnemyId = EnemyId(7);
const SECOND: EnemyId = EnemyId(8);

/// An asset costing 0 with `health` and `sanity` and no other text.
fn asset(code: &str, health: Option<u8>, sanity: Option<u8>) -> CardMetadata {
    CardMetadata {
        code: code.to_owned(),
        name: code.to_owned(),
        text: None,
        traits: vec![],
        back_name: None,
        back_text: None,
        pack_code: "test".to_owned(),
        weakness: None,
        kind: CardKind::Asset {
            class: Class::Neutral,
            cost: Some(0),
            xp: None,
            slots: vec![],
            health,
            sanity,
            skill_icons: SkillIcons::default(),
            is_fast: false,
            deck_limit: 1,
            uses: None,
            play_only_during_turn: false,
        },
    }
}

/// `registry` with the probes `play`, `activate` and `activate_on` find by
/// code: a playable asset, an exhausting in-play ability, a threat-area
/// treachery and an investigator card.
fn with_play_and_activate_probes(registry: MockRegistry) -> MockRegistry {
    registry
        .with_card(asset(PLAYABLE, None, None))
        .with_abilities(PLAYABLE, Vec::new)
        .with_abilities(EXHAUSTER, || -> Vec<Ability> {
            vec![dsl::activated(
                1,
                vec![Cost::Exhaust],
                dsl::gain_resources(InvestigatorTarget::You, 1),
            )]
        })
        .with_card(test_support::test_card_metadata(
            THREAT,
            THREAT,
            CardKind::Treachery {
                surge: false,
                peril: false,
                quantity: 1,
            },
        ))
        .with_abilities(THREAT, gain_one_as_an_action)
        .with_card(test_support::test_investigator_card(INVESTIGATOR))
        .with_abilities(INVESTIGATOR, gain_one_as_an_action)
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: with_play_and_activate_probes(MockRegistry::new())
            .with_card(asset(SOAKER, Some(2), Some(2)))
            .with_card(asset(PADDING, Some(1), None))
            .with_abilities(SELECT, || -> Vec<Ability> {
                vec![dsl::activated(
                    1,
                    vec![],
                    dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
                )]
            })
            .with_abilities(DECIDE, || -> Vec<Ability> {
                vec![dsl::activated(
                    1,
                    vec![],
                    dsl::choose_one([
                        (
                            "Gain 1 resource",
                            dsl::gain_resources(InvestigatorTarget::You, 1),
                        ),
                        (
                            "Gain 2 resources",
                            dsl::gain_resources(InvestigatorTarget::You, 2),
                        ),
                    ]),
                )]
            })
            .with_abilities(HEAL, || -> Vec<Ability> {
                vec![dsl::activated(
                    1,
                    vec![],
                    dsl::heal_damage(InvestigatorTarget::chosen_at_your_location(), 1),
                )]
            })
            .with_abilities(FREE, || -> Vec<Ability> {
                vec![dsl::activated(
                    0,
                    vec![],
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .with_abilities(TWO_FREE, || -> Vec<Ability> {
                vec![
                    dsl::activated(0, vec![], dsl::gain_resources(InvestigatorTarget::You, 1)),
                    dsl::activated(0, vec![], dsl::gain_resources(InvestigatorTarget::You, 2)),
                ]
            })
            .with_abilities(WHEN_REACTION, || -> Vec<Ability> {
                vec![dsl::reaction_on_event(
                    EventPattern::RoundEnded,
                    EventTiming::When,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .with_abilities(AT_TWO_FORCED, || -> Vec<Ability> {
                let gain = dsl::forced_on_event(
                    EventPattern::RoundEnded,
                    EventTiming::At,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                );
                vec![gain.clone(), gain]
            })
            .with_abilities(AFTER_FORCED, || -> Vec<Ability> {
                vec![dsl::forced_on_event(
                    EventPattern::RoundEnded,
                    EventTiming::After,
                    dsl::deal_horror(InvestigatorTarget::You, 1u8),
                )]
            })
            .with_abilities(AT_HORROR, || -> Vec<Ability> {
                vec![dsl::forced_on_event(
                    EventPattern::RoundEnded,
                    EventTiming::At,
                    dsl::deal_horror(InvestigatorTarget::You, 1u8),
                )]
            })
            .with_abilities(AFTER_HORROR, || -> Vec<Ability> {
                vec![dsl::reaction_on_event(
                    EventPattern::HarmPlaced {
                        kind: HarmKind::Horror,
                        scope: HarmPlacedScope::YourInvestigator,
                    },
                    EventTiming::After,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// `[action]: Gain 1 resource.`
fn gain_one_as_an_action() -> Vec<Ability> {
    vec![dsl::activated(
        1,
        vec![],
        dsl::gain_resources(InvestigatorTarget::You, 1),
    )]
}

/// One investigator at `HERE` with the two action probes in play, two
/// unengaged enemies at `HERE`, and a chaos bag of `Numeric(0)`.
fn board() -> GameStateBuilder {
    board_with(&[SELECT, DECIDE])
}

/// The turn-begins Fast window, open over the Investigation phase as the
/// engine leaves it just before the turn's actions, with the free-ability probe
/// in play so the window has something to offer.
fn turn_begins_window() -> GameStateBuilder {
    turn_begins_window_with(FREE)
}

/// The turn-begins Fast window with `code` in play.
fn turn_begins_window_with(code: &str) -> GameStateBuilder {
    board_with(&[code])
        .with_phase(Phase::Investigation)
        .with_active_investigator(INV)
        .with_phase_anchor(InvestigationPhaseFrame::at(InvestigationResume::TurnBegins))
        .with_open_window(FastWindowKind::Phase(PhaseStep::TurnPlayerWindow))
}

fn board_with(in_play: &[&str]) -> GameStateBuilder {
    here().with_seat(seat(1).at(HERE).in_play(in_play.iter().copied()))
}

/// `HERE` with its two unengaged enemies and a chaos bag of `Numeric(0)`, and
/// nobody seated yet.
fn here() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(test_support::location(HERE))
        .with_enemy(enemy(FIRST).at(HERE))
        .with_enemy(enemy(SECOND).at(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
}

/// Activating the first ability of the seated card `code`, as an action the
/// off-menu tests submit.
fn activate_action(state: &GameState, code: &str) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator: INV,
        source: AbilitySource::InPlay(state.in_play(INV, code)),
        address: AbilityAddress::Printed(0),
    }
}

fn resources_of(session: &TestSession, investigator: InvestigatorId) -> u8 {
    session.state().investigators[&investigator].resources
}

// ---- settling ----------------------------------------------------------

/// Construction settles an open turn to the turn menu: the prompt is anchored to
/// the acting investigator's turn control.
#[test]
fn settling_an_open_turn_yields_the_turn_menu() {
    let session = board().open_turn(INV).session();
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

/// Construction settles an open Fast window by re-surfacing its prompt: the
/// skippable pick offering the free ability, anchored to its card.
#[test]
fn settling_an_open_fast_window_resurfaces_its_prompt() {
    let session = turn_begins_window().session();
    let prompt = session.prompt();
    assert!(prompt.skippable, "a Fast window is skippable: {prompt:?}");
    let free = session.state().card(INV, FREE);
    assert!(
        prompt
            .options
            .iter()
            .any(|o| o.target.as_ref() == Some(&free)),
        "the free ability is offered on its card: {prompt:?}",
    );
}

/// A staged substitution prompt shows its prompt, built from the frame and the
/// skill test beneath it: the decision between the test's own skill and the
/// substitute. Answering it substitutes, and the test goes on to its commit
/// window.
#[test]
fn settling_a_staged_substitution_prompt_shows_its_decision() {
    // A test the substitution covers, about to open its ST.1 window — where
    // initiation leaves it when it pushes the prompt.
    let mut test = test_support::test_skill_test(
        SkillTestId(0),
        INV,
        SkillKind::Combat,
        SkillTestKind::Plain,
        2,
    );
    test.continuation = SkillTestStep::PreCommitWindow;
    let session = board()
        .open_turn(INV)
        .with_frame(test)
        .with_frame(SubstitutionPromptFrame { investigator: INV })
        .session();

    let prompt = session.prompt();
    assert_eq!(prompt.nature, PromptNature::Decision, "{prompt:?}");
    let labels: Vec<&str> = prompt.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Use Intellect", "Keep Combat"]);
    assert_eq!(prompt.responder, Responder::Investigator(INV), "the tester");

    let session = session.pick_nth(0);
    assert_eq!(
        session.state().current_skill_test().map(|t| t.skill),
        Some(SkillKind::Intellect),
    );
    assert!(
        matches!(session.prompt().kind, InputKind::PickMultiple(_)),
        "commit window"
    );
}

/// A fixture that settles on a frame that is not a prompt is a stack the engine
/// never rests at. Settling it fails loudly rather than handing back a session
/// parked nowhere.
#[test]
#[should_panic(expected = "is not a prompt")]
fn settling_a_fixture_parked_on_a_frame_that_is_not_a_prompt_panics() {
    // The Investigation phase anchor about to begin the first turn, with no
    // investigator to take it, makes no progress and asks nothing.
    let _ = GameStateBuilder::new()
        .with_registries(registries())
        .with_phase(Phase::Investigation)
        .with_phase_anchor(InvestigationPhaseFrame::at(InvestigationResume::Begins))
        .session();
}

/// A staged setup mulligan settles at its prompt, and answering it runs the
/// mulligan: the redrawn card leaves the hand and setup's end opens the turn.
#[test]
fn settling_a_staged_mulligan_shows_its_prompt() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).hand(["_ts_kept_out"]).deck(["_ts_drawn"]))
        .with_location(test_support::location(HERE))
        .with_mulligan_remaining([INV])
        .session();
    assert!(matches!(session.prompt().kind, InputKind::PickMultiple(_)));

    let session = session.choose_from_hand(&["_ts_kept_out"]);

    assert_event!(session.events(), Event::MulliganPerformed { .. });
    assert_eq!(
        session.state().investigators[&INV].hand,
        vec![CardCode::new("_ts_drawn")],
    );
}

/// `choose_from_hand` names two copies of one card by repeating its code, as
/// `commit` does: both copies are redrawn and the card beside them stays.
#[test]
fn choose_from_hand_names_duplicate_copies_by_repeating_the_code() {
    let (twin, kept, drawn) = ("_ts_twin", "_ts_kept", "_ts_drawn");
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(
            seat(1)
                .at(HERE)
                .hand([twin, kept, twin])
                .deck([drawn, drawn]),
        )
        .with_location(test_support::location(HERE))
        .with_mulligan_remaining([INV])
        .session()
        .choose_from_hand(&[twin, twin]);

    let mut hand = session.state().investigators[&INV].hand.clone();
    hand.sort();
    assert_eq!(hand, [drawn, drawn, kept].map(CardCode::new));
}

/// `choose_from_hand` answers a mulligan or a hand-size discard and nothing
/// else: at a Fast window it panics rather than answer it.
#[test]
#[should_panic(expected = "not at a mulligan or a hand-size discard")]
fn choose_from_hand_at_another_prompt_panics() {
    let _ = turn_begins_window().session().choose_from_hand(&[]);
}

/// A staged Mythos encounter draw settles at its prompt: the `Confirm`
/// anchored to the encounter deck.
#[test]
fn settling_a_staged_encounter_draw_shows_its_prompt() {
    let session = board().with_mythos_draw_remaining([INV]).session();
    let prompt = session.prompt();
    assert_eq!(prompt.kind, InputKind::Confirm);
    assert_eq!(prompt.target, Some(OptionTarget::EncounterDeck));
}

/// A staged upkeep hand-size discard settles at its prompt, and answering it
/// discards down to the cap.
#[test]
fn settling_a_staged_hand_size_discard_shows_its_prompt() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).hand(["_ts_filler"; 9]))
        .with_location(test_support::location(HERE))
        .with_phase(Phase::Upkeep)
        .with_phase_anchor(UpkeepPhaseFrame {
            resume: UpkeepResume::Begins,
        })
        .with_hand_size_discard_pending([INV])
        .session();
    assert!(matches!(session.prompt().kind, InputKind::PickMultiple(_)));

    let session = session.choose_from_hand(&["_ts_filler"]);

    assert_eq!(session.state().investigators[&INV].hand.len(), 8);
    assert_eq!(session.state().investigators[&INV].discard.len(), 1);
}

// ---- test_skill and commit -------------------------------------------------

/// The commit window a skill test opens: a `PickMultiple` that holds the test
/// open, so the test has not ended yet.
fn assert_at_commit_window(session: &TestSession) {
    assert!(matches!(session.prompt().kind, InputKind::PickMultiple(_)));
    assert_event_count!(session.events(), 0, Event::SkillTestEnded { .. });
}

/// `test_skill` starts a plain skill test from where the session rests and
/// stops at its commit window; `commit(&[])` commits nothing and the test
/// resolves.
#[test]
fn test_skill_stops_at_the_commit_window_and_commit_nothing_resolves_it() {
    let session = board().session().test_skill(INV, SkillKind::Willpower, 2);
    assert_at_commit_window(&session);

    let session = session.commit(&[]);

    assert_event!(session.events(), Event::SkillTestEnded { .. });
}

/// `commit` answers the commit window by card code: the named card leaves the
/// hand and, once the test resolves, lands in the discard pile; the card
/// beside it stays.
#[test]
fn commit_by_code_commits_that_card() {
    let (committed, kept) = ("_ts_committed", "_ts_kept");
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).hand([kept, committed]))
        .with_location(test_support::location(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .test_skill(INV, SkillKind::Willpower, 2)
        .commit(&[committed]);

    assert_event!(session.events(), Event::SkillTestEnded { .. });
    let me = &session.state().investigators[&INV];
    assert_eq!(me.hand, vec![CardCode::new(kept)]);
    assert_eq!(me.discard, vec![CardCode::new(committed)]);
}

/// `commit` names two copies of one card by repeating its code, as
/// `choose_from_hand` does: both copies are committed and the card between
/// them stays.
#[test]
fn commit_names_duplicate_copies_by_repeating_the_code() {
    let (twin, kept) = ("_ts_twin", "_ts_kept");
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).hand([twin, kept, twin]))
        .with_location(test_support::location(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .test_skill(INV, SkillKind::Willpower, 2)
        .commit(&[twin, twin]);

    assert_event!(session.events(), Event::SkillTestEnded { .. });
    let me = &session.state().investigators[&INV];
    assert_eq!(me.hand, vec![CardCode::new(kept)]);
    assert_eq!(me.discard, [twin, twin].map(CardCode::new));
}

/// `commit` panics when a code is not in the committer's hand, rather than
/// commit something else.
#[test]
#[should_panic(expected = "not found in")]
fn commit_of_a_code_not_in_hand_panics() {
    let _ = board()
        .session()
        .test_skill(INV, SkillKind::Willpower, 2)
        .commit(&["_ts_missing"]);
}

/// `commit` panics when the card is in hand but the window does not offer it:
/// the soak asset has no skill icons, so the window offers only the card beside
/// it.
#[test]
#[should_panic(expected = "is not offered")]
fn commit_of_a_card_the_window_does_not_offer_panics() {
    let _ = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).hand(["_ts_kept", SOAKER]))
        .with_location(test_support::location(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .test_skill(INV, SkillKind::Willpower, 2)
        .commit(&[SOAKER]);
}

/// A skill test started from the turn menu exposes the turn again when it
/// resolves: the session comes back to the menu.
#[test]
fn test_skill_from_the_turn_menu_returns_to_the_menu() {
    let session = board()
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Intellect, 2);
    assert_at_commit_window(&session);

    let session = session.commit(&[]);

    assert_event!(session.events(), Event::SkillTestEnded { .. });
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

/// `commit` answers a prompt, so at the turn menu it panics rather than be
/// read as a turn action.
#[test]
#[should_panic(expected = "at the turn menu")]
fn commit_at_the_turn_menu_panics() {
    let _ = board().open_turn(INV).session().commit(&[]);
}

/// `commit` answers a skill test's commit window and nothing else: at another
/// `PickMultiple` — a mulligan — it panics rather than answer it.
#[test]
#[should_panic(expected = "not at a skill test's commit window")]
fn commit_at_another_pick_multiple_panics() {
    let _ = board().with_mulligan_remaining([INV]).session().commit(&[]);
}

/// `choose_from_hand` answers a `PickMultiple` that is not a commit window: at
/// a skill test's commit window it panics and sends the author to `commit`.
#[test]
#[should_panic(expected = "commit cards with `commit(&[code])`")]
fn choose_from_hand_at_a_commit_window_panics() {
    let _ = board()
        .session()
        .test_skill(INV, SkillKind::Willpower, 2)
        .choose_from_hand(&[]);
}

// ---- submit_off_menu ---------------------------------------------------------

/// `submit_off_menu` sends an action the menu does not offer straight to its
/// handler — what a client could send over the wire without consulting the
/// menu. With no actions left the menu withholds the activation, and the
/// handler itself rejects it: the reason reads back, nothing is spent, and the
/// turn menu still stands.
#[test]
fn submit_off_menu_reaches_the_handler_and_its_rejection_reads_back() {
    let mut state = board().open_turn(INV).build();
    state
        .investigators
        .get_mut(&INV)
        .expect("seated")
        .actions_remaining = 0;

    let action = activate_action(&state, DECIDE);
    let session = TestSession::new(state, registries()).submit_off_menu(&action);

    assert!(
        session.expect_rejected().contains("action"),
        "the handler names the missing action: {}",
        session.expect_rejected(),
    );
    assert_eq!(resources_of(&session, INV), 5);
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

// ---- take ----------------------------------------------------------------

/// `take` applies a turn action and rests back at the turn menu; `events`
/// accumulates across steps while `finish` reports the last step alone.
#[test]
fn take_applies_a_turn_action_and_returns_to_the_turn_menu() {
    let session = board()
        .open_turn(INV)
        .session()
        .take(&TurnAction::Resource { investigator: INV })
        .take(&TurnAction::Resource { investigator: INV });

    assert_eq!(resources_of(&session, INV), 7);
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
    assert_event_count!(session.events(), 2, Event::ResourcesGained { .. });

    let last = session.finish();
    assert_event_count!(last.events, 1, Event::ResourcesGained { .. });
    assert!(matches!(last.outcome, EngineOutcome::AwaitingInput { .. }));
}

/// `take` refuses to run anywhere but the turn menu.
#[test]
#[should_panic(expected = "not at the turn menu")]
fn take_away_from_the_turn_menu_panics() {
    let _ = board()
        .open_turn(INV)
        .session()
        .activate(INV, SELECT, 0)
        .take(&TurnAction::Resource { investigator: INV });
}

// ---- play ----------------------------------------------------------------

/// `play` plays the named card wherever it sits in the hand, and rests back at
/// the turn menu.
#[test]
fn play_plays_the_named_card_whatever_its_hand_position() {
    let session = here()
        .with_seat(seat(1).at(HERE).hand([PADDING, PLAYABLE]))
        .open_turn(INV)
        .session()
        .play(INV, PLAYABLE);

    let investigator = &session.state().investigators[&INV];
    assert_eq!(investigator.hand, [CardCode::new(PADDING)]);
    let _ = session.state().in_play(INV, PLAYABLE);
    session.assert_at_turn_menu(INV);
}

/// With two copies in hand, `play` plays the first, left to right: the card
/// between them is left at the front.
#[test]
fn play_of_two_copies_plays_the_first() {
    let session = here()
        .with_seat(seat(1).at(HERE).hand([PLAYABLE, PADDING, PLAYABLE]))
        .open_turn(INV)
        .session()
        .play(INV, PLAYABLE);

    assert_eq!(
        session.state().investigators[&INV].hand,
        [CardCode::new(PADDING), CardCode::new(PLAYABLE)],
    );
}

/// `play` of a card not in the hand fails at the step, naming the hand.
#[test]
#[should_panic(expected = "is not in InvestigatorId(1)'s hand")]
fn play_of_a_card_not_in_hand_panics() {
    let _ = here()
        .with_seat(seat(1).at(HERE).hand([PADDING]))
        .open_turn(INV)
        .session()
        .play(INV, PLAYABLE);
}

/// `play` of a card the turn menu does not offer fails at the step: a card
/// with no implementation is never offered.
#[test]
#[should_panic(expected = "TestSession::play: PlayCard")]
fn play_of_a_card_the_turn_menu_does_not_offer_panics() {
    let _ = here()
        .with_seat(seat(1).at(HERE).hand([PADDING]))
        .open_turn(INV)
        .session()
        .play(INV, PADDING);
}

/// `play` refuses to run anywhere but the turn menu.
#[test]
#[should_panic(expected = "TestSession::play: the session is not at the turn menu")]
fn play_away_from_the_turn_menu_panics() {
    let _ = board()
        .open_turn(INV)
        .session()
        .activate(INV, DECIDE, 0)
        .play(INV, PLAYABLE);
}

// ---- activate and activate_on ----------------------------------------------

const FRIEND: InvestigatorId = InvestigatorId(2);

/// `activate` takes the printed ability its 0-based index names: the second
/// of two abilities gains 2 resources, not 1.
#[test]
fn activate_takes_the_printed_ability_named_by_index() {
    let session = board_with(&[TWO_FREE]).open_turn(INV).session();
    let before = resources_of(&session, INV);

    let session = session.activate(INV, TWO_FREE, 1);

    assert_eq!(resources_of(&session, INV), before + 2);
    session.assert_at_turn_menu(INV);
}

/// `activate` rests at the first prompt the ability opens, for the next step
/// to answer.
#[test]
fn activate_rests_at_the_prompt_the_ability_opens() {
    let session = board().open_turn(INV).session().activate(INV, DECIDE, 0);

    assert_eq!(session.prompt().nature, PromptNature::Decision);
    let session = session.pick_nth(1);
    session.assert_at_turn_menu(INV);
}

/// `activate` finds a card in another investigator's threat area: the friend,
/// active and at the same location, activates the treachery and gains the
/// resource.
#[test]
fn activate_finds_a_card_in_another_investigators_threat_area() {
    let session = here()
        .with_seat(seat(1).at(HERE).threat_area([THREAT]))
        .with_seat(seat(2).at(HERE))
        .open_turn(FRIEND)
        .session();
    let before = resources_of(&session, FRIEND);

    let session = session.activate(FRIEND, THREAT, 0);

    assert_eq!(resources_of(&session, FRIEND), before + 1);
    assert_eq!(session.state().investigators[&INV].threat_area.len(), 1);
}

/// `activate` finds the investigator card itself.
#[test]
fn activate_finds_the_investigator_card() {
    let session = here()
        .with_seat(seat(1).as_card(INVESTIGATOR).at(HERE))
        .open_turn(INV)
        .session();
    let before = resources_of(&session, INV);

    let session = session.activate(INV, INVESTIGATOR, 0);

    assert_eq!(resources_of(&session, INV), before + 1);
}

/// `activate` of a code no investigator controls fails at the step.
#[test]
#[should_panic(expected = "no card _ts_exhauster")]
fn activate_of_a_card_nobody_controls_panics() {
    let _ = board().open_turn(INV).session().activate(INV, EXHAUSTER, 0);
}

/// `activate` of a code with two copies on the table is ambiguous, and says
/// how to name one.
#[test]
#[should_panic(expected = "activate_on")]
fn activate_of_two_copies_panics() {
    let _ = here()
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play_as(CardInstanceId(100), EXHAUSTER)
                .in_play_as(CardInstanceId(101), EXHAUSTER),
        )
        .open_turn(INV)
        .session()
        .activate(INV, EXHAUSTER, 0);
}

/// `activate_on` activates the named copy: its exhaust cost is paid on that
/// copy alone.
#[test]
fn activate_on_activates_the_named_copy() {
    let (first, second) = (CardInstanceId(100), CardInstanceId(101));
    let session = here()
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play_as(first, EXHAUSTER)
                .in_play_as(second, EXHAUSTER),
        )
        .open_turn(INV)
        .session()
        .activate_on(INV, second, 0);

    let exhausted = |id| {
        session.state().investigators[&INV]
            .cards_in_play
            .iter()
            .find(|card| card.instance_id == id)
            .expect("seated")
            .exhausted
    };
    assert!(exhausted(second), "the named copy paid the cost");
    assert!(!exhausted(first), "the other copy is untouched");
}

/// `activate` refuses to run anywhere but the turn menu.
#[test]
#[should_panic(expected = "TestSession::activate: the session is not at the turn menu")]
fn activate_away_from_the_turn_menu_panics() {
    let _ = board()
        .open_turn(INV)
        .session()
        .activate(INV, DECIDE, 0)
        .activate(INV, SELECT, 0);
}

// ---- pick ----------------------------------------------------------------

/// `pick` chooses the option anchored to the named entity, whatever its
/// position: the second enemy is offered second, and picking it by anchor
/// damages it and not the first.
#[test]
fn pick_chooses_the_anchored_option_whatever_its_position() {
    let session = board().open_turn(INV).session().activate(INV, SELECT, 0);
    let prompt = session.prompt();
    assert_eq!(prompt.nature, PromptNature::Selection);
    assert_eq!(
        prompt
            .options
            .iter()
            .position(|o| o.target == Some(OptionTarget::Enemy(SECOND))),
        Some(1),
        "the second enemy is not the first option: {prompt:?}",
    );

    let session = session.pick(OptionTarget::Enemy(SECOND));

    assert_eq!(session.state().enemies[&SECOND].damage, 1);
    assert_eq!(session.state().enemies[&FIRST].damage, 0);
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

/// No option anchored to the target is a test-authoring error.
#[test]
#[should_panic(expected = "no option anchored to")]
fn pick_of_an_unoffered_target_panics() {
    let _ = board()
        .open_turn(INV)
        .session()
        .activate(INV, SELECT, 0)
        .pick(OptionTarget::Enemy(EnemyId(99)));
}

/// An option choosing an investigator anchors to that investigator's card, so
/// `pick` names it through `Investigator::card_anchor` like any board entity
/// — here the heal's choice between two damaged investigators.
#[test]
fn pick_chooses_an_investigator_by_their_card() {
    let board = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).harm(1, 0).in_play([HEAL]))
        .with_seat(seat(2).at(HERE).harm(1, 0))
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .session();
    let session = board.activate(INV, HEAL, 0);
    let theirs = session.state().investigators[&InvestigatorId(2)].card_anchor();

    let session = session.pick(theirs);

    assert_eq!(
        session.state().investigators[&InvestigatorId(2)].damage(),
        0
    );
    assert_eq!(session.state().investigators[&INV].damage(), 1);
}

// ---- pick_nth --------------------------------------------------------------

/// `pick_nth` answers a Decision by printed position.
#[test]
fn pick_nth_answers_a_decision_by_position() {
    let session = board().open_turn(INV).session().activate(INV, DECIDE, 0);
    assert_eq!(session.prompt().nature, PromptNature::Decision);

    let session = session.pick_nth(1);

    assert_eq!(resources_of(&session, INV), 7, "the second branch gains 2");
}

/// `pick_nth` on a Selection panics and sends the author to `pick`.
#[test]
#[should_panic(expected = "pick by target")]
fn pick_nth_on_a_selection_panics() {
    let _ = board()
        .open_turn(INV)
        .session()
        .activate(INV, SELECT, 0)
        .pick_nth(1);
}

// ---- pick_nth_at -----------------------------------------------------------

/// Two abilities printed on one card share its anchor in a Fast window, so
/// `pick` cannot name either; `pick_nth_at` names the card and the ability by
/// the order the card prints it.
#[test]
fn pick_nth_at_chooses_among_abilities_printed_on_one_card() {
    let session = turn_begins_window_with(TWO_FREE).session();
    let card = session.state().card(INV, TWO_FREE);
    assert_eq!(
        session.offered_at(&card),
        2,
        "both abilities are offered on the card: {:?}",
        session.prompt(),
    );

    let session = session.pick_nth_at(card, 1);

    assert_eq!(resources_of(&session, INV), 7, "the second ability gains 2");
}

/// With a lone option at the anchor, `pick` names it, and `pick_nth_at` sends
/// the author there.
#[test]
#[should_panic(expected = "pick a lone one with `pick(OptionTarget)`")]
fn pick_nth_at_a_lone_anchored_option_panics() {
    let session = turn_begins_window().session();
    let free = session.state().card(INV, FREE);
    let _ = session.pick_nth_at(free, 0);
}

// ---- offered_at, assert_at_turn_menu and assert_at_encounter_draw -----------

/// `offered_at` counts the prompt's options anchored to a target: one for the
/// lone free ability, none for an entity the window does not offer.
#[test]
fn offered_at_counts_the_options_at_an_anchor() {
    let session = turn_begins_window().session();

    assert_eq!(session.offered_at(&session.state().card(INV, FREE)), 1);
    assert_eq!(session.offered_at(&OptionTarget::Enemy(FIRST)), 0);
}

/// `assert_at_turn_menu` passes at the named investigator's turn menu.
#[test]
fn assert_at_turn_menu_passes_at_the_turn_menu() {
    board().open_turn(INV).session().assert_at_turn_menu(INV);
}

/// `assert_at_turn_menu` fails at any other prompt: a Fast window is not the
/// turn menu.
#[test]
#[should_panic(expected = "expected InvestigatorId(1)'s turn menu")]
fn assert_at_turn_menu_at_another_prompt_panics() {
    turn_begins_window().session().assert_at_turn_menu(INV);
}

/// `assert_at_turn_menu` names whose menu: another investigator's turn menu
/// fails it.
#[test]
#[should_panic(expected = "expected InvestigatorId(2)'s turn menu")]
fn assert_at_turn_menu_of_another_investigator_panics() {
    board()
        .open_turn(INV)
        .session()
        .assert_at_turn_menu(InvestigatorId(2));
}

/// `assert_at_encounter_draw` passes at a staged Mythos encounter draw.
#[test]
fn assert_at_encounter_draw_passes_at_the_encounter_draw() {
    board()
        .with_mythos_draw_remaining([INV])
        .session()
        .assert_at_encounter_draw();
}

/// `assert_at_encounter_draw` fails anywhere else: the turn menu is not the
/// encounter draw.
#[test]
#[should_panic(expected = "expected the encounter-draw prompt")]
fn assert_at_encounter_draw_at_the_turn_menu_panics() {
    board().open_turn(INV).session().assert_at_encounter_draw();
}

// ---- confirm and skip ------------------------------------------------------

/// `confirm` acknowledges a pause: with the interactive acknowledge on, an
/// investigation stops at the skill-test result's `Confirm`, and confirming it
/// returns to the turn menu. The commit window before it is its own step.
#[test]
fn confirm_acknowledges_a_pause() {
    let state = board()
        .open_turn(INV)
        .with_interactive_acknowledge(true)
        .build();
    let session = TestSession::new(state, registries())
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[]);
    assert_eq!(session.prompt().kind, InputKind::Confirm);
    assert_eq!(
        session.prompt().responder,
        Responder::Investigator(INV),
        "the tester acknowledges the result"
    );

    let session = session.confirm();

    assert_event!(session.events(), Event::SkillTestEnded { .. });
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

/// `skip` passes a skippable window; `pick` plays from it, and the window
/// re-opens after the play. Passing the turn-begins window opens the turn.
#[test]
fn skip_passes_a_fast_window_and_pick_plays_from_it() {
    let session = turn_begins_window().session();
    assert_eq!(session.prompt().responder, Responder::Several);
    let free = session.state().card(INV, FREE);
    let session = session.pick(free);
    assert_eq!(resources_of(&session, INV), 6);
    assert!(session.prompt().skippable, "the window re-opens");

    let session = session.skip();

    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

// ---- resolve and resolve_in --------------------------------------------------

/// `resolve` runs an effect at the turn menu with the investigator as "you",
/// and the session comes back to the menu once it finishes.
#[test]
fn resolve_at_the_turn_menu_comes_back_to_the_menu() {
    let session = board()
        .open_turn(INV)
        .session()
        .resolve(INV, &dsl::gain_resources(InvestigatorTarget::You, 2));

    assert_eq!(resources_of(&session, INV), 7);
    session.assert_at_turn_menu(INV);
}

/// An effect with a choice among board entities rests at its prompt, and
/// answering it with `pick` finishes the effect: the chosen enemy is damaged
/// and the session is back at the turn menu.
#[test]
fn resolve_rests_at_the_effects_prompt_and_answering_it_finishes_the_effect() {
    let session = board().open_turn(INV).session().resolve(
        INV,
        &dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
    );
    assert_eq!(session.prompt().nature, PromptNature::Selection);
    assert_eq!(session.offered_at(&OptionTarget::Enemy(FIRST)), 1);
    assert_eq!(session.offered_at(&OptionTarget::Enemy(SECOND)), 1);

    let session = session.pick(OptionTarget::Enemy(SECOND));

    assert_eq!(session.state().enemies[&SECOND].damage, 1);
    assert_eq!(session.state().enemies[&FIRST].damage, 0);
    session.assert_at_turn_menu(INV);
}

/// An effect that writes and then rejects is rolled back whole: the resource
/// its first step gained is gone, no event is added, the prompt still stands,
/// and `expect_rejected` reads the reason. "Each investigator" outside a
/// for-each has no one to name, so the second step rejects.
#[test]
fn resolve_of_a_rejecting_effect_rolls_back_state_and_events() {
    let session = board().open_turn(INV).session();
    let events_before = session.events().len();

    let session = session.resolve(
        INV,
        &dsl::seq([
            dsl::gain_resources(InvestigatorTarget::You, 1),
            dsl::gain_resources(InvestigatorTarget::Each, 1),
        ]),
    );

    assert!(!session.expect_rejected().is_empty());
    assert_eq!(resources_of(&session, INV), 5);
    assert_eq!(session.events().len(), events_before);
    session.assert_at_turn_menu(INV);
}

/// Resolved at a resting commit window, the effect reads the test in flight
/// and the session comes back to that window, the test still unresolved.
#[test]
fn resolve_at_a_commit_window_comes_back_to_the_window() {
    let session = board()
        .session()
        .test_skill(INV, SkillKind::Willpower, 2)
        .resolve(INV, &dsl::gain_resources(InvestigatorTarget::You, 1));

    assert_eq!(resources_of(&session, INV), 6);
    assert_at_commit_window(&session);
}

/// A leaf that fires a timing point has it run before the step rests:
/// discovering clues moves them from the location to the investigator, so the
/// effect is not left half-resolved.
#[test]
fn resolve_runs_the_coordinator_a_leaf_fires() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_location(test_support::location(HERE).clues(3))
        .with_seat(seat(1).at(HERE))
        .open_turn(INV)
        .session()
        .resolve(INV, &dsl::discover_clue(LocationTarget::YourLocation, 2));

    assert_eq!(session.state().locations[&HERE].clues, 1);
    assert_eq!(session.state().investigators[&INV].clues, 2);
    session.assert_at_turn_menu(INV);
}

/// `resolve_in` resolves under the context it is given, so a source in it is
/// visible to the effect: "discard this card" discards the copy the context
/// names as its source.
#[test]
fn resolve_in_resolves_with_the_given_context() {
    let session = board_with(&[FREE]).open_turn(INV).session();
    let source = AbilitySource::InPlay(session.state().in_play(INV, FREE));

    let session = session.resolve_in(
        EvalContext::for_controller_with_source(INV, source),
        &dsl::discard_self(),
    );

    let me = &session.state().investigators[&INV];
    assert!(me.cards_in_play.is_empty(), "{:?}", me.cards_in_play);
    assert_eq!(me.discard, vec![CardCode::new(FREE)]);
    session.assert_at_turn_menu(INV);
}

// ---- apply and rejection -------------------------------------------------

/// A step the engine rejects leaves the session where it was: the reason reads
/// back through `expect_rejected`, and the prompt still stands.
#[test]
fn a_rejected_step_reads_back_and_leaves_the_prompt_standing() {
    let session =
        board()
            .open_turn(INV)
            .session()
            .apply(Action::Player(PlayerAction::ResolveInput {
                investigator: INV,
                response: InputResponse::Confirm,
            }));

    assert!(!session.expect_rejected().is_empty());
    assert_eq!(resources_of(&session, INV), 5);
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

/// `confirm` and `skip` answer a prompt, so at the turn menu they panic rather
/// than be read as a turn action.
#[test]
#[should_panic(expected = "at the turn menu")]
fn confirm_at_the_turn_menu_panics() {
    let _ = board().open_turn(INV).session().confirm();
}

/// `expect_rejected` on a step that was accepted panics.
#[test]
#[should_panic(expected = "was not rejected")]
fn expect_rejected_on_an_accepted_step_panics() {
    let session = board()
        .open_turn(INV)
        .session()
        .take(&TurnAction::Resource { investigator: INV });
    let _ = session.expect_rejected();
}

/// `apply` takes a raw action and rests like any other step.
#[test]
fn apply_takes_a_raw_action() {
    let session = board()
        .open_turn(INV)
        .session()
        .activate(INV, DECIDE, 0)
        .apply(Action::Player(PlayerAction::ResolveInput {
            investigator: INV,
            response: InputResponse::PickSingle(OptionId(1)),
        }));

    assert_eq!(resources_of(&session, INV), 7);
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::TurnControl(INV))
    );
}

/// `finish` refuses a session parked at a prompt nobody answered: the one-shot
/// shape is missing a step.
#[test]
#[should_panic(expected = "unanswered prompt")]
fn finish_at_an_unanswered_prompt_panics() {
    let _ = board()
        .open_turn(INV)
        .session()
        .activate(INV, SELECT, 0)
        .finish();
}

/// `rejection` reads a rejected step's reason, and `None` after an accepted one.
#[test]
fn rejection_reads_the_reason_or_none() {
    let accepted = board()
        .open_turn(INV)
        .session()
        .take(&TurnAction::Resource { investigator: INV });
    assert_eq!(accepted.rejection(), None);

    let rejected = accepted.apply(Action::Player(PlayerAction::ResolveInput {
        investigator: INV,
        response: InputResponse::Confirm,
    }));
    assert_eq!(rejected.rejection(), Some(rejected.expect_rejected()));
}

/// `assert_rejects` runs a step the engine refuses on its first apply and
/// returns the reason, having checked the state and the resting prompt did not
/// move: an activation with no actions left.
#[test]
fn assert_rejects_returns_the_reason_of_a_step_that_moved_nothing() {
    let state = board().open_turn(INV).build();
    let action = activate_action(&state, DECIDE);
    let mut state = state;
    state
        .investigators
        .get_mut(&INV)
        .expect("seated")
        .actions_remaining = 0;

    let reason =
        TestSession::new(state, registries()).assert_rejects(|s| s.submit_off_menu(&action));

    assert!(
        reason.contains("action"),
        "the handler names the missing action: {reason}"
    );
}

/// `assert_rejects` on a step the engine accepts panics.
#[test]
#[should_panic(expected = "was not rejected")]
fn assert_rejects_on_an_accepted_step_panics() {
    let _ = board()
        .open_turn(INV)
        .session()
        .assert_rejects(|s| s.take(&TurnAction::Resource { investigator: INV }));
}

// ---- assigning a deal --------------------------------------------------

/// The session at the assignment of an enemy attack's `damage` and `horror`,
/// with the cards `in_play`.
fn attacked(in_play: &[&str], damage: u8, horror: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        // A card for Upkeep's draw, so no empty-deck horror joins the attack's.
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play(in_play.iter().copied())
                .deck([FREE]),
        )
        .with_location(test_support::location(HERE))
        .with_enemy(
            enemy(FIRST)
                .attack_damage(damage)
                .attack_horror(horror)
                .engaged_with(INV),
        )
        .open_turn(INV)
        .session()
        .take(&TurnAction::EndTurn)
}

/// The damage and horror on `INV`'s investigator card.
fn own_harm(session: &TestSession) -> (u8, u8) {
    let investigator = &session.state().investigators[&INV];
    (investigator.damage(), investigator.horror())
}

/// The damage and horror on the seated asset `code`.
fn harm_on(session: &TestSession, code: &str) -> (u8, u8) {
    let card = session.state().card_in_play(INV, code);
    (card.accumulated_damage, card.accumulated_horror)
}

/// One step assigns both kinds across two cards, whichever order names them.
#[test]
fn assign_splits_a_deal_of_both_kinds() {
    let session = attacked(&[SOAKER], 2, 2);
    let (me, soaker) = (
        session.state().investigator_card(INV),
        session.state().card(INV, SOAKER),
    );

    let session = session.assign([(me, Share::both(1, 1)), (soaker, Share::both(1, 1))]);

    assert_eq!(own_harm(&session), (1, 1));
    assert_eq!(harm_on(&session, SOAKER), (1, 1));
}

/// Damage left over once every asset is full can only be the investigator's,
/// and is named like the rest.
#[test]
fn assign_names_what_is_left_over_once_every_asset_is_full() {
    let session = attacked(&[PADDING], 3, 0);
    let (me, padding) = (
        session.state().investigator_card(INV),
        session.state().card(INV, PADDING),
    );

    let session = session.assign([(padding, Share::damage(1)), (me, Share::damage(2))]);

    assert_eq!(own_harm(&session), (2, 0));
    session.assert_at_encounter_draw();
}

/// Horror no asset can take isn't asked for, so it isn't named.
#[test]
fn assign_leaves_out_a_kind_only_the_investigator_can_take() {
    let session = attacked(&[PADDING], 1, 2);
    let padding = session.state().card(INV, PADDING);

    let session = session.assign([(padding, Share::damage(1))]);

    assert_eq!(own_harm(&session), (0, 2));
}

/// The second of two deals in a row, asked as soon as the first is settled, is
/// left for the next step.
#[test]
fn assign_stops_at_the_next_deals_prompt() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).in_play([PADDING, SOAKER]).deck([FREE]))
        .with_location(test_support::location(HERE))
        .with_enemy(enemy(FIRST).attack_damage(4).engaged_with(INV))
        .with_enemy(enemy(SECOND).attack_horror(1).engaged_with(INV))
        .open_turn(INV)
        .session()
        .take(&TurnAction::EndTurn)
        .pick(OptionTarget::Enemy(SECOND));
    let (me, soaker) = (
        session.state().investigator_card(INV),
        session.state().card(INV, SOAKER),
    );
    let padding = session.state().card(INV, PADDING);

    let session = session.assign([
        (soaker.clone(), Share::damage(1)),
        (me.clone(), Share::horror(1)),
    ]);
    assert_eq!(own_harm(&session), (0, 1));

    let session = session.assign([
        (padding, Share::damage(1)),
        (soaker, Share::damage(1)),
        (me, Share::damage(2)),
    ]);
    assert_eq!(own_harm(&session), (2, 1));
}

#[test]
#[should_panic(expected = "not at a deal's assignment")]
fn assign_at_another_prompt_panics() {
    let session = board().open_turn(INV).session();
    let me = session.state().investigator_card(INV);
    let _ = session.assign([(me, Share::damage(1))]);
}

#[test]
#[should_panic(expected = "is not offered")]
fn assign_to_a_card_that_is_not_offered_panics() {
    let _ = attacked(&[SOAKER], 1, 0).assign([(OptionTarget::Enemy(FIRST), Share::damage(1))]);
}

#[test]
#[should_panic(expected = "come to 1 damage and 0 horror, but the deal asks for 2 damage")]
fn assign_short_of_the_deal_panics() {
    let session = attacked(&[SOAKER], 2, 0);
    let me = session.state().investigator_card(INV);
    let _ = session.assign([(me, Share::damage(1))]);
}

#[test]
#[should_panic(expected = "but the deal asks for 1 damage and 0 horror")]
fn assign_naming_a_kind_only_the_investigator_can_take_panics() {
    let session = attacked(&[PADDING], 1, 1);
    let me = session.state().investigator_card(INV);
    let _ = session.assign([(me, Share::both(1, 1))]);
}

#[test]
#[should_panic(expected = "can take at most")]
fn assign_past_what_defeats_an_asset_panics() {
    let session = attacked(&[PADDING], 2, 0);
    let padding = session.state().card(INV, PADDING);
    let _ = session.assign([(padding, Share::damage(2))]);
}

#[test]
#[should_panic(expected = "is named twice")]
fn assign_naming_a_card_twice_panics() {
    let session = attacked(&[SOAKER], 2, 0);
    let me = session.state().investigator_card(INV);
    let _ = session.assign([(me.clone(), Share::damage(1)), (me, Share::damage(1))]);
}

#[test]
#[should_panic(expected = "is named with an empty share")]
fn assign_naming_an_empty_share_panics() {
    let session = attacked(&[SOAKER], 1, 0);
    let (me, soaker) = (
        session.state().investigator_card(INV),
        session.state().card(INV, SOAKER),
    );
    let _ = session.assign([(me, Share::damage(1)), (soaker, Share::damage(0))]);
}

// ---- the timing cell ---------------------------------------------------

/// The session at the first prompt the end of the round opens, with the cards
/// `in_play` and `interactive_acknowledge` as given.
fn round_end(in_play: &[&str], interactive: bool) -> TestSession {
    let state = GameStateBuilder::new()
        .with_registries(registries())
        // A card for Upkeep's draw, so no empty-deck horror lands first.
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play(in_play.iter().copied())
                .deck([FREE]),
        )
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .with_interactive_acknowledge(interactive)
        .build();
    TestSession::new(state, registries()).take(&TurnAction::EndTurn)
}

/// `timing_cell` is the cell a reaction window was opened in.
#[test]
fn timing_cell_at_a_reaction_window() {
    let session = round_end(&[WHEN_REACTION], false);
    let reaction = session.state().card(INV, WHEN_REACTION);
    assert_eq!(session.offered_at(&reaction), 1);
    assert!(session.prompt().skippable);
    assert_eq!(session.timing_cell(), Some(EventTiming::When));
}

/// `timing_cell` is the cell of the forced abilities the lead is ordering.
#[test]
fn timing_cell_at_the_ordering_of_two_forced_abilities() {
    let session = round_end(&[AT_TWO_FORCED], false);
    let forced = session.state().card(INV, AT_TWO_FORCED);
    assert_eq!(session.offered_at(&forced), 2);
    assert_eq!(session.timing_cell(), Some(EventTiming::At));
}

/// `timing_cell` at the one-option acknowledge a lone forced ability raises
/// under `interactive_acknowledge`, in each of two cells.
#[test]
fn timing_cell_at_a_lone_forced_abilitys_acknowledge() {
    for (code, cell) in [
        (AT_HORROR, EventTiming::At),
        (AFTER_FORCED, EventTiming::After),
    ] {
        let session = round_end(&[code], true);
        let forced = session.state().card(INV, code);
        assert_eq!(session.offered_targets(), [Some(forced)]);
        assert_eq!(own_harm(&session), (0, 0), "it has not resolved yet");
        assert_eq!(session.timing_cell(), Some(cell));
    }
}

/// Of two sequences in progress, `timing_cell` reads the inner: the horror
/// placed by an ability in the round end's `at` cell is answered in its own
/// `after` cell.
#[test]
fn timing_cell_is_the_innermost_sequences() {
    let session = round_end(&[AT_HORROR, AFTER_HORROR], false);
    let reaction = session.state().card(INV, AFTER_HORROR);
    assert_eq!(session.offered_targets(), [Some(reaction)]);
    assert_eq!(session.timing_cell(), Some(EventTiming::After));
}

/// `timing_cell` is `None` at the turn menu, where no condition is being
/// resolved.
#[test]
fn timing_cell_at_the_turn_menu_is_none() {
    let session = board().open_turn(INV).session();
    session.assert_at_turn_menu(INV);
    assert_eq!(session.timing_cell(), None);
}

/// `timing_cell` is `None` while a condition itself resolves: an attack's
/// damage is assigned after its `when` cell and before its `at` cell.
#[test]
fn timing_cell_between_cells_is_none() {
    let session = attacked(&[SOAKER], 1, 0);
    let soaker = session.state().card(INV, SOAKER);
    assert_eq!(session.offered_at(&soaker), 1);
    assert_eq!(session.timing_cell(), None);
}

// ---- seating ---------------------------------------------------------------

/// Seats seat themselves in the order they were added, and the first seat
/// leads.
#[test]
fn seating_follows_the_order_seats_were_added() {
    let state = here()
        .with_seat(seat(2).at(HERE))
        .with_seat(seat(1).at(HERE))
        .build();

    assert_eq!(state.seating, [FRIEND, INV]);
    assert_eq!(state.lead, Some(FRIEND));
}

/// `with_investigator_at` seats its investigator like any other add.
#[test]
fn an_investigator_added_at_a_location_takes_the_next_seat() {
    let state = here()
        .with_seat(seat(1).at(HERE))
        .with_investigator_at(test_support::test_investigator(2), HERE)
        .build();

    assert_eq!(state.seating, [INV, FRIEND]);
}

/// Adding an investigator already seated replaces them in place rather than
/// seating them twice.
#[test]
fn re_adding_a_seated_investigator_keeps_their_seat() {
    let state = here()
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_seat(seat(1).at(HERE).resources(3))
        .build();

    assert_eq!(state.seating, [INV, FRIEND]);
    assert_eq!(state.investigators[&INV].resources, 3);
}

/// `with_lead` names a lead other than the first seat and leaves the seating
/// as added.
#[test]
fn with_lead_overrides_the_first_seat() {
    let state = here()
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_lead(FRIEND)
        .build();

    assert_eq!(state.seating, [INV, FRIEND]);
    assert_eq!(state.lead, Some(FRIEND));
}

/// `open_turn` keeps the full seating: ending the first seat's turn hands the
/// next turn to the second seat rather than ending the phase.
#[test]
fn open_turn_keeps_the_full_seating() {
    let session = here()
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .open_turn(INV)
        .session();
    assert_eq!(session.state().seating, [INV, FRIEND]);

    let session = session.take(&TurnAction::EndTurn);

    session.assert_at_turn_menu(FRIEND);
}

//! Every prompt is a function of its frame: a prompt frame staged on top of a
//! state settles into a session showing its prompt.
//!
//! The kinds a step pushes and then returns from — a hunter's tie, an
//! engagement tie, a spawn choice, a slot make-room pick, an
//! additional-action choice, an attack-order pick, and the substitution offer
//! (in `test_session.rs`) — are staged here first, then the kinds that do work
//! before they rest. Each test stages the frame with
//! [`GameStateBuilder::with_frame`] and reads only the prompt and the board.
//!
//! Synthetic probes only (ADR 0016): the `_sp_*` codes model one primitive
//! each and stand in for no printed card. They live here, the one file that
//! reads them.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, SkillIcons, Slot};
use card_dsl::dsl::{self, EventPattern, EventTiming, InvestigatorTarget, SkillTestKind};
use game_core::action::InputResponse;
use game_core::assert_event_count;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{
    HarmAmount, InputKind, OptionTarget, PromptNature, Registries, Responder, TimingEvent,
};
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilityAddress, AbilitySource, AcknowledgeForcedFrame, AdditionalActionChoiceFrame,
    AdvanceDeck, AdvanceReverseFrame, AdvanceStep, AdvanceTrigger, Answerer, AssetEntry,
    Assignment, AttackLoopFrame, AttackLoopStage, CandidateSource, CardInPlay, CardInstanceId,
    Continuation, DamageSource, DealDamageFrame, DealDamageStep, DefeatedEnemy, Defeats,
    EffectFrame, EffectPrompt, EncounterDrawFrame, EnemyAttackSource, EnemyId, EngagementTieFrame,
    FastWindowKind, GameStateBuilder, HandDiscardCostFrame, HunterChoice, InvestigatorId,
    LocationId, MulliganFrame, Owner, PhaseStep, ResolutionCandidate, SkillKind, SkillTestId,
    SlotDiscardFrame, SpawnCandidates, SpawnChoiceFrame, Status, SubstitutionPromptFrame,
    TiedEngagement, TimingMode, TimingPointFrame, TimingPointWindowFrame, TimingSub,
};
use game_core::test_support::{
    self, act, enemy, location, seat, BoardLookup as _, MockRegistry, Seat, TestSession,
};

/// A single-hand asset in play, holding the investigator's one hand slot
/// beside [`GRIP`].
const TORCH: &str = "_sp_torch";
/// A second single-hand asset in play.
const GRIP: &str = "_sp_grip";
/// A single-hand asset entering play into full hand slots.
const LAMP: &str = "_sp_lamp";
/// An ally with 2 health, which can soak damage.
const SOAKER: &str = "_sp_soaker";
/// `When the round ends: Gain 1 resource.` — a reaction a round-end window
/// offers.
const ROUND_END: &str = "_sp_round_end";
/// `[free]: Gain 1 resource.` — an ability a Fast window offers.
const FREE: &str = "_sp_free";
/// A plain card to hold in hand.
const FILLER: &str = "_sp_filler";
/// `Forced - When the round ends: Gain 1 resource.` — a forced ability a
/// round-end run resolves.
const FORCED_ROUND_END: &str = "_sp_forced_round_end";
/// `When the round ends: Gain 1 resource.` / `When the round ends: Gain 2
/// resources.` — two reactions a round-end window offers together, told apart
/// by their distinguishers.
const TWIN_ROUND_END: &str = "_sp_twin_round_end";

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const NORTH: LocationId = LocationId(11);
const SOUTH: LocationId = LocationId(12);
const GHOUL: EnemyId = EnemyId(7);
const RAT: EnemyId = EnemyId(8);

/// An asset whose printed name differs from its code, so a prompt that shows
/// the code where it should show the name is caught.
fn asset(code: &str, name: &str, slots: Vec<Slot>, health: Option<u8>) -> CardMetadata {
    CardMetadata {
        code: code.into(),
        name: name.to_owned(),
        text: None,
        traits: vec![],
        back_name: None,
        back_text: None,
        pack_code: "test".to_owned(),
        weakness: None,
        is_unique: false,
        kind: CardKind::Asset {
            class: Class::Neutral,
            cost: Some(0),
            xp: None,
            slots,
            health,
            sanity: None,
            skill_icons: SkillIcons::default(),
            is_fast: false,
            deck_limit: 1,
            uses: None,
            play_only_during_turn: false,
        },
    }
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(asset(TORCH, "Torch", vec![Slot::Hand], None))
            .with_card(asset(GRIP, "Grip", vec![Slot::Hand], None))
            .with_card(asset(LAMP, "Lamp", vec![Slot::Hand], None))
            .with_card(asset(SOAKER, "Soaker", vec![Slot::Ally], Some(2)))
            .with_card(asset(ROUND_END, "Round End", vec![], None))
            .with_card(asset(FILLER, "Filler", vec![], None))
            .with_card(asset(FREE, "Free", vec![], None))
            .with_card(asset(FORCED_ROUND_END, "Forced Round End", vec![], None))
            .with_card(asset(TWIN_ROUND_END, "Twin Round End", vec![], None))
            .with_abilities(TWIN_ROUND_END, || {
                dsl::abilities![
                    dsl::reaction_on_event(
                        EventPattern::RoundEnded,
                        EventTiming::When,
                        dsl::gain_resources(InvestigatorTarget::You, 1),
                    )
                    .distinguished_as("Gain 1 resource"),
                    dsl::reaction_on_event(
                        EventPattern::RoundEnded,
                        EventTiming::When,
                        dsl::gain_resources(InvestigatorTarget::You, 2),
                    )
                    .distinguished_as("Gain 2 resources"),
                ]
            })
            .with_abilities(FREE, || {
                dsl::abilities![dsl::activated(
                    0,
                    vec![],
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .with_abilities(ROUND_END, || {
                dsl::abilities![dsl::reaction_on_event(
                    EventPattern::RoundEnded,
                    EventTiming::When,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .with_abilities(FORCED_ROUND_END, || {
                dsl::abilities![dsl::forced_on_event(
                    EventPattern::RoundEnded,
                    EventTiming::When,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            // Implemented with no abilities, so the turn menu offers its play.
            .with_abilities(FILLER, Vec::new)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// `INV`'s open turn at [`HERE`], with [`NORTH`] and [`SOUTH`] beside it and
/// `in_play` on the table.
fn table(in_play: &[&str]) -> GameStateBuilder {
    table_with(seat(1).at(HERE).in_play(in_play.iter().copied()))
}

/// [`table`] with `me` seated as `INV`.
fn table_with(me: Seat) -> GameStateBuilder {
    board().with_seat(me).open_turn(INV)
}

/// [`HERE`], with [`NORTH`] and [`SOUTH`] beside it, and nobody seated.
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).name("Study"))
        .with_location(location(NORTH).name("Attic"))
        .with_location(location(SOUTH).name("Cellar"))
}

/// `me` seated as `INV` and `other` as `OTHER`, with `OTHER` the lead, so
/// player order is `[OTHER, INV]` and the first seat is not the lead. No turn
/// is open.
fn led_by_other(me: Seat, other: Seat) -> GameStateBuilder {
    board().with_seat(me).with_seat(other).with_lead(OTHER)
}

/// The instance id staged cards take, where a frame must name one.
const STAGED: CardInstanceId = CardInstanceId(40);

/// The anchors of the prompt's options, in offered order.
fn anchors(session: &TestSession) -> Vec<Option<OptionTarget>> {
    session
        .prompt()
        .options
        .iter()
        .map(|o| o.target.clone())
        .collect()
}

/// What a player must never read in a prompt or an option label: an id's
/// `Debug` form (`InvestigatorId(1)`, `EnemyId(7)`, `[LocationId(11), …]`), a
/// struct's (`SlotCounts { … }`), a raw card code where the card has a name
/// (every `_sp_*` probe here is named differently from its code), or a
/// developer's hint about the wire (`Submit InputResponse::PickSingle(OptionId)`,
/// a rules-reference page cite).
const UNREADABLE: [&str; 9] = [
    "Id(",
    "{",
    "[",
    "InputResponse",
    "OptionId",
    "PickSingle(",
    "_sp_",
    "RR p.",
    "turn order",
];

/// The prompt reads as a game: its text and every option label are free of
/// [`UNREADABLE`].
fn assert_reads_as_a_game(session: &TestSession) {
    let prompt = session.prompt();
    let texts = std::iter::once(&prompt.prompt).chain(prompt.options.iter().map(|o| &o.label));
    for text in texts {
        for forbidden in UNREADABLE {
            assert!(
                !text.contains(forbidden),
                "prompt must read as a game, found {forbidden:?} in {text:?}: {prompt:?}"
            );
        }
    }
}

/// An engagement-tie frame holding `ties`, each an enemy and its tied
/// investigators, answered in the order given.
fn engagement_tie(ties: &[(EnemyId, &[InvestigatorId])]) -> EngagementTieFrame {
    EngagementTieFrame::new(
        ties.iter()
            .map(|(enemy, tied)| TiedEngagement::new(*enemy, tied.to_vec()))
            .collect(),
    )
}

// ---- the kinds a step pushes and returns from --------------------------

/// A hunter's tie between two destinations.
fn hunter_move() -> TestSession {
    table(&[])
        .with_enemy(enemy(GHOUL).name("Ghoul"))
        .with_frame(Continuation::HunterMove(HunterChoice::Move {
            enemy: GHOUL,
            candidates: vec![NORTH, SOUTH],
        }))
        .session()
}

/// A hunter's tie between two destinations asks where it moves, on the map.
#[test]
fn a_staged_hunter_move_asks_for_its_destination() {
    let session = hunter_move();
    assert_reads_as_a_game(&session);
    assert_eq!(
        session.prompt().prompt,
        "The lead investigator chooses where Ghoul moves."
    );
    assert_eq!(
        anchors(&session),
        [
            Some(OptionTarget::Location(NORTH)),
            Some(OptionTarget::Location(SOUTH))
        ],
    );
    assert_eq!(session.prompt().responder, Responder::Lead(INV));
}

/// A drawn enemy's choice of location asks its drawer, on the map, naming the
/// enemy, which isn't on the board. A stored game reopened there asks it again.
#[test]
fn a_staged_spawn_choice_of_location_asks_the_drawer_and_survives_storing() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .with_frame(SpawnChoiceFrame::new(
            LAMP.into(),
            Owner::EncounterDeck,
            SpawnCandidates::Locations {
                spawner: INV,
                locations: vec![NORTH, SOUTH],
            },
        ))
        .session();
    assert_reads_as_a_game(&session);
    assert_eq!(session.prompt().prompt, "Choose where Lamp spawns.");
    assert_eq!(
        anchors(&session),
        [
            Some(OptionTarget::Location(NORTH)),
            Some(OptionTarget::Location(SOUTH))
        ],
    );
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));

    let stored = serde_json::to_string(session.state()).expect("a state serializes");
    let reopened = TestSession::new(
        serde_json::from_str(&stored).expect("a stored state deserializes"),
        registries(),
    );
    assert_eq!(reopened.prompt(), session.prompt());
}

/// A drawn enemy's choice among tied prey asks the lead, on their cards.
#[test]
fn a_staged_spawn_choice_of_prey_asks_the_lead_on_the_tied_cards() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .with_frame(SpawnChoiceFrame::new(
            LAMP.into(),
            Owner::EncounterDeck,
            SpawnCandidates::Investigators(vec![OTHER, INV]),
        ))
        .session();
    assert_reads_as_a_game(&session);
    session.assert_lead_asked_between(OTHER, &[OTHER, INV]);
}

/// An enemy tied between `INV` and `OTHER`, the lead.
fn one_engagement_tie() -> TestSession {
    led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .with_enemy(enemy(GHOUL).name("Ghoul").at(HERE))
        .with_frame(engagement_tie(&[(GHOUL, &[INV, OTHER])]))
        .session()
}

/// An engagement tie between two investigators asks whom the enemy engages,
/// offering their investigator cards in player order, and the lead answers it:
/// `glossary/Lead_Investigator.md`, *"the lead investigator is the final
/// arbiter in choosing among those options"*. The lead sits in the second seat,
/// so the first seat is not it. The answer engages the chosen investigator.
#[test]
fn a_staged_engagement_tie_asks_the_lead_on_the_tied_cards_and_engages_the_pick() {
    let session = one_engagement_tie();
    assert_reads_as_a_game(&session);
    assert_eq!(
        session.prompt().prompt,
        "The lead investigator chooses whom Ghoul engages."
    );
    let investigators = session.state().investigators.clone();
    assert_eq!(
        anchors(&session),
        [
            Some(investigators[&INV].card_anchor()),
            Some(investigators[&OTHER].card_anchor())
        ],
    );
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));

    let session = session.pick(investigators[&OTHER].card_anchor());
    assert_eq!(session.state().engaged_investigator(GHOUL), Some(OTHER));
    session.assert_at_turn_menu(INV);
}

/// Two engagement ties left by one step are asked one at a time, in the order
/// the frame holds them (enemy-id order, as each caller collects them), one
/// prompt per enemy. Each answer engages its enemy, and the round goes on
/// once the last is answered.
#[test]
fn two_engagement_ties_are_asked_one_enemy_at_a_time_in_order() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .with_enemy(enemy(GHOUL).name("Ghoul").at(HERE))
        .with_enemy(enemy(RAT).name("Rat").at(HERE))
        .with_frame(engagement_tie(&[
            (GHOUL, &[INV, OTHER]),
            (RAT, &[INV, OTHER]),
        ]))
        .session();
    assert_eq!(
        session.prompt().prompt,
        "The lead investigator chooses whom Ghoul engages."
    );
    let me = session.state().investigators[&INV].card_anchor();
    let other = session.state().investigators[&OTHER].card_anchor();

    let session = session.pick(other);
    assert_eq!(session.state().engaged_investigator(GHOUL), Some(OTHER));
    assert_eq!(session.state().engaged_investigator(RAT), None);
    assert_eq!(
        session.prompt().prompt,
        "The lead investigator chooses whom Rat engages."
    );
    assert_eq!(session.prompt().options.len(), 2);
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));

    let session = session.pick(me);
    assert_eq!(session.state().engaged_investigator(RAT), Some(INV));
    session.assert_at_turn_menu(INV);
}

/// The lead answers a spawn's tie, so the same pick named by the other
/// investigator is rejected and the state is left as it was (ADR 0019).
#[test]
fn a_spawn_engagement_answered_by_someone_other_than_the_lead_is_rejected() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .with_enemy(enemy(GHOUL).name("Ghoul").at(HERE))
        .with_frame(engagement_tie(&[(GHOUL, &[INV, OTHER])]))
        .session();
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));
    let other = session.state().investigators[&OTHER].card_anchor();
    let id = session
        .prompt()
        .options
        .iter()
        .find(|o| o.target.as_ref() == Some(&other))
        .expect("the lead's tie offers OTHER")
        .id;

    session.assert_rejects(|s| s.answer_as(INV, InputResponse::PickSingle(id)));
}

/// The open turn's menu belongs to the investigator whose turn it is, so an
/// action from it named by anyone else is rejected and the state is left as
/// it was.
#[test]
fn a_turn_action_answered_by_someone_other_than_the_active_investigator_is_rejected() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .session();
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
    let id = session.prompt().options[0].id;

    session.assert_rejects(|s| s.answer_as(OTHER, InputResponse::PickSingle(id)));
}

/// A third hand asset waiting for one of two to make room.
fn slot_discard() -> TestSession {
    let lamp = CardInPlay::enter_play(
        CardCode::new(LAMP),
        CardInstanceId(500),
        Owner::Investigator(INV),
    );
    table(&[TORCH, GRIP])
        .with_frame(SlotDiscardFrame {
            investigator: INV,
            card: Some(lamp),
            entry: AssetEntry::PlayedFromHand,
        })
        .session()
}

/// A slot make-room pick asks which occupier to discard, re-deriving the
/// candidates from the asset it holds; the answer discards it and the asset
/// enters play.
#[test]
fn a_staged_slot_discard_asks_which_occupier_makes_room() {
    let session = slot_discard();
    assert_reads_as_a_game(&session);
    assert_eq!(
        session.prompt().prompt,
        "Choose an asset to discard to make room for Lamp."
    );
    let torch = OptionTarget::CardInstance(session.state().in_play(INV, TORCH));
    let grip = OptionTarget::CardInstance(session.state().in_play(INV, GRIP));
    assert_eq!(anchors(&session), [Some(torch.clone()), Some(grip)]);
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));

    let session = session.pick(torch);
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.discard, [CardCode::new(TORCH)]);
    assert!(inv.cards_in_play.iter().any(|c| c.code.as_str() == LAMP));
}

/// An action two additional actions could pay for, one of them [`STAGED`]'s.
fn additional_action_choice() -> TestSession {
    let torch = STAGED;
    table_with(seat(1).at(HERE).in_play_as(torch, TORCH))
        .with_frame(AdditionalActionChoiceFrame {
            investigator: INV,
            source: AbilitySource::InPlay(torch),
            address: AbilityAddress::Printed(0),
            offered: vec![Some(torch), None],
        })
        .session()
}

/// An additional-action choice asks which offered additional action pays: one
/// granted by a card in play, on that card, and one an effect granted, in the
/// banner.
#[test]
fn a_staged_additional_action_choice_asks_which_pays() {
    let torch = STAGED;
    let session = additional_action_choice();
    assert_reads_as_a_game(&session);
    assert_eq!(
        session.prompt().prompt,
        "Choose which additional action to use for this action."
    );
    let labels: Vec<&str> = session
        .prompt()
        .options
        .iter()
        .map(|o| o.label.as_str())
        .collect();
    assert_eq!(labels, ["Torch", "Additional action gained this turn"]);
    assert_eq!(
        anchors(&session),
        [Some(OptionTarget::CardInstance(torch)), None]
    );
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// Two engaged enemies about to attack.
fn attack_order() -> TestSession {
    table(&[])
        .with_enemy(enemy(GHOUL).name("Ghoul").engaged_with(INV))
        .with_enemy(enemy(RAT).name("Rat").engaged_with(INV))
        .with_frame(AttackLoopFrame {
            investigator: INV,
            remaining_attackers: vec![GHOUL, RAT],
            source: EnemyAttackSource::AttackOfOpportunity,
            stage: AttackLoopStage::PickOrder,
        })
        .session()
}

/// An attack-order pick asks which engaged enemy attacks next.
#[test]
fn a_staged_attack_order_pick_asks_which_enemy_attacks_next() {
    let session = attack_order();
    assert_reads_as_a_game(&session);
    assert_eq!(
        session.prompt().prompt,
        "You are engaged with 2 enemies: choose which attacks next."
    );
    assert_eq!(
        anchors(&session),
        [
            Some(OptionTarget::Enemy(GHOUL)),
            Some(OptionTarget::Enemy(RAT))
        ],
    );
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

// ---- the kinds that do work before they rest ---------------------------

/// An act's advance waiting to be acknowledged.
fn advance_acknowledge() -> TestSession {
    let state = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .with_frame(AdvanceReverseFrame {
            deck: AdvanceDeck::Act,
            from: 0,
            leaving_code: CardCode::new("_sp_act_1"),
            step: AdvanceStep::AwaitAck,
            trigger: AdvanceTrigger::Forced,
        })
        .with_act_deck([act("_sp_act_1", 1), act("_sp_act_2", 1)])
        .with_interactive_acknowledge(true)
        .build();
    TestSession::new(state, registries())
}

/// An advance staged at its acknowledge shows the flip pick on the act without
/// announcing the advance again: the event was emitted when it was announced.
/// The lead acknowledges it, since the flip names no one.
#[test]
fn a_staged_advance_acknowledge_asks_the_lead_without_announcing_again() {
    let session = advance_acknowledge();
    assert_reads_as_a_game(&session);
    assert_eq!(anchors(&session), [Some(OptionTarget::Act)]);
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));
    assert_event_count!(session.events(), 0, Event::ActAdvanced { .. });
}

/// An advance acknowledge resting on the act, with `OTHER`, the stored lead,
/// resigned and `me` as `INV`.
fn advance_acknowledge_after_the_lead_resigned(me: Seat) -> TestSession {
    led_by_other(me, seat(2).at(HERE).status(Status::Resigned))
        .with_frame(AdvanceReverseFrame {
            deck: AdvanceDeck::Act,
            from: 0,
            leaving_code: CardCode::new("_sp_act_1"),
            step: AdvanceStep::AwaitAck,
            trigger: AdvanceTrigger::Forced,
        })
        .with_act_deck([act("_sp_act_1", 1), act("_sp_act_2", 1)])
        .with_interactive_acknowledge(true)
        .session()
}

/// An advance acknowledge still runs after the scenario ends (it is part of
/// the ending's resolution), so it can surface with every investigator
/// eliminated. Nobody is Active to lead then, and whoever led last answers.
#[test]
fn an_advance_acknowledge_with_everyone_eliminated_asks_whoever_led_last() {
    let session = advance_acknowledge_after_the_lead_resigned(seat(1).at(HERE)).take_damage(INV, 8);
    assert_eq!(session.state().investigators[&INV].status, Status::Defeated);
    assert_eq!(anchors(&session), [Some(OptionTarget::Act)]);
    assert_eq!(session.prompt().responder, Responder::Lead(INV));
}

/// A board staged with everyone eliminated has no record of who led last, so
/// the stored lead answers.
#[test]
fn an_advance_acknowledge_staged_with_everyone_eliminated_asks_the_stored_lead() {
    let me = seat(1).at(HERE).status(Status::Defeated);
    let session = advance_acknowledge_after_the_lead_resigned(me);
    assert_eq!(anchors(&session), [Some(OptionTarget::Act)]);
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));
}

/// The `at` cell of an enemy's defeat, asking how the scenario ends: its
/// objective is the current act's, and nobody is left. `OTHER` is the stored
/// lead.
fn ending_choice() -> TestSession {
    let objective = ResolutionCandidate::new(
        CardCode::new("_sp_act_1"),
        OTHER,
        AbilityAddress::Printed(0),
        CandidateSource::Ability(AbilitySource::Act),
    );
    let out = |id| seat(id).at(HERE).status(Status::Defeated);
    led_by_other(out(1), out(2))
        .with_act_deck([act("_sp_act_1", 1)])
        .with_frame(TimingPointFrame {
            event: TimingEvent::EnemyDefeated {
                defeats: Defeats {
                    enemies: vec![DefeatedEnemy {
                        enemy: GHOUL,
                        code: CardCode::new("_sp_ghoul"),
                    }],
                    by: None,
                    ..Defeats::default()
                },
            },
            bucket: EventTiming::At,
            sub: TimingSub::ChooseEnding(vec![objective]),
        })
        .session()
}

/// The choice of ending is the lead's, between two alternatives on the card the
/// objective is printed on.
#[test]
fn a_staged_ending_choice_asks_the_lead_on_the_objectives_card() {
    let session = ending_choice();
    assert_reads_as_a_game(&session);
    let act = Some(OptionTarget::Act);
    assert_eq!(anchors(&session), [act.clone(), act.clone()]);
    assert_eq!(session.prompt().target, act);
    assert_eq!(session.prompt().nature, PromptNature::Decision);
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));
}

/// A forced ability on [`STAGED`] waiting to be acknowledged.
fn forced_acknowledge() -> TestSession {
    let torch = STAGED;
    led_by_other(seat(1).at(HERE).in_play_as(torch, TORCH), seat(2).at(HERE))
        .open_turn(INV)
        .with_frame(AcknowledgeForcedFrame {
            candidate: ResolutionCandidate::new(
                CardCode::new(TORCH),
                INV,
                AbilityAddress::Printed(0),
                CandidateSource::Ability(AbilitySource::InPlay(torch)),
            ),
        })
        .session()
}

/// A lone forced ability's acknowledge names its card, and is asked of its
/// controller, not of the lead.
#[test]
fn a_staged_forced_acknowledge_asks_its_controller_to_resolve_on_its_card() {
    let torch = STAGED;
    let session = forced_acknowledge();
    assert_reads_as_a_game(&session);
    assert_eq!(session.prompt().prompt, "Forced — Torch");
    assert_eq!(anchors(&session), [Some(OptionTarget::CardInstance(torch))]);
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// A deal of damage staged at its distribution asks for the whole of it to be
/// assigned, among the soaking ally and the investigator. Its effect has no
/// origin, so the prompt names none.
#[test]
fn a_staged_damage_distribution_asks_for_the_deal_to_be_assigned() {
    let session = table(&[SOAKER])
        .with_frame(DealDamageFrame {
            deal: test_support::deal_to_one(
                DamageSource::Effect { origin: None },
                INV,
                Assignment::default(),
            ),
            direct: false,
            step: DealDamageStep::Distribute {
                to_assign: vec![(INV, HarmAmount::new(3, 0))],
            },
        })
        .session();
    assert_reads_as_a_game(&session);
    let prompt = session.prompt();
    assert_eq!(prompt.prompt, "Assign 3 damage");
    assert_eq!(prompt.kind, InputKind::Assign(HarmAmount::new(3, 0)));
    let soaker = session.state().card(INV, SOAKER);
    let me = session.state().investigators[&INV].card_anchor();
    assert_eq!(anchors(&session), [Some(soaker), Some(me)]);
    let limits: Vec<_> = prompt.options.iter().map(|option| option.limit).collect();
    assert_eq!(
        limits,
        [Some(HarmAmount::new(2, 0)), Some(HarmAmount::new(3, 0))]
    );
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// A cost of one of the two cards in hand.
fn hand_discard_cost() -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).name("Study"))
        .with_seat(seat(1).at(HERE).hand([FILLER, FILLER]))
        .open_turn(INV)
        .with_frame(HandDiscardCostFrame {
            investigator: INV,
            code: CardCode::new(TORCH),
        })
        .session()
}

/// A hand-discard cost asks which hand card to discard, on the cards in hand,
/// and names the card whose cost it pays at the end rather than in front: the
/// one card that prints the cost is Wendy Adams 01005, whose name the prompt
/// strip already shows.
#[test]
fn a_staged_hand_discard_cost_asks_which_hand_card() {
    let session = hand_discard_cost();
    assert_reads_as_a_game(&session);
    assert_eq!(
        session.prompt().prompt,
        "Choose a card from your hand to discard to pay for Torch. \
         Weaknesses can't be chosen."
    );
    assert_eq!(
        anchors(&session),
        [
            Some(OptionTarget::HandCard {
                investigator: INV,
                hand_index: 0
            }),
            Some(OptionTarget::HandCard {
                investigator: INV,
                hand_index: 1
            }),
        ],
    );
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// An effect resting at its choice between two branches.
fn effect_choice() -> TestSession {
    let effect = dsl::choose_one([
        (
            "Gain 1 resource",
            dsl::gain_resources(InvestigatorTarget::You, 1),
        ),
        (
            "Gain 2 resources",
            dsl::gain_resources(InvestigatorTarget::You, 2),
        ),
    ]);
    table(&[])
        .with_frame(Continuation::Effect(EffectFrame::Leaf {
            effect: Box::new(effect),
            ctx: EvalContext::for_controller(INV),
            prompt: Some(EffectPrompt {
                text: "The stored question".to_owned(),
                options: vec![
                    ("Gain 1 resource".to_owned(), None),
                    ("Gain 2 resources".to_owned(), None),
                ],
                target: None,
                nature: PromptNature::Decision,
                answered_by: Answerer::Controller,
            }),
        }))
        .session()
}

/// An effect node staged resting at its pick shows the prompt it stored, not
/// one recomputed by running it, and the answer resolves the node with the
/// pick.
#[test]
fn a_staged_effect_choice_shows_its_stored_prompt_and_resolves_the_pick() {
    let session = effect_choice();
    assert_reads_as_a_game(&session);
    let prompt = session.prompt();
    assert_eq!(prompt.prompt, "The stored question");
    assert_eq!(prompt.nature, PromptNature::Decision);
    assert_eq!(prompt.responder, Responder::Investigator(INV));
    let before = session.state().investigators[&INV].resources;

    let session = session.pick_nth(1);
    assert_eq!(session.state().investigators[&INV].resources, before + 2);
    session.assert_at_turn_menu(INV);
}

/// A skill test at its commit window.
fn commit_window() -> TestSession {
    table(&[])
        .with_frame(test_support::test_skill_test(
            SkillTestId(0),
            INV,
            SkillKind::Willpower,
            SkillTestKind::Plain,
            2,
        ))
        .session()
}

/// A skill test staged at its commit window asks for the commit.
#[test]
fn a_staged_skill_test_asks_for_its_commit() {
    let session = commit_window();
    assert_reads_as_a_game(&session);
    assert!(matches!(session.prompt().kind, InputKind::PickMultiple(_)));
    assert!(session.prompt().prompt.starts_with("Commit cards"));
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// A reaction window offering [`STAGED`]'s ability.
fn reaction_window() -> TestSession {
    let card = STAGED;
    table_with(seat(1).at(HERE).in_play_as(card, ROUND_END))
        .with_frame(TimingPointWindowFrame {
            event: TimingEvent::RoundEnded,
            bucket: EventTiming::When,
            mode: TimingMode::Reaction,
            candidates: vec![ResolutionCandidate::new(
                CardCode::new(ROUND_END),
                INV,
                AbilityAddress::Printed(0),
                CandidateSource::Ability(AbilitySource::InPlay(card)),
            )],
            passed: Vec::new(),
        })
        .session()
}

/// A reaction window staged with a candidate offers it, skippable. Several may
/// answer a window, so each option names the investigator it is offered to.
#[test]
fn a_staged_reaction_window_offers_its_candidate_to_its_controller() {
    let card = STAGED;
    let session = reaction_window();
    assert_reads_as_a_game(&session);
    assert!(session.prompt().skippable);
    assert_eq!(anchors(&session), [Some(OptionTarget::CardInstance(card))]);
    assert_eq!(session.prompt().responder, Responder::Several);
    assert_eq!(session.prompt().options[0].investigator, Some(INV));
    assert_eq!(
        session.prompt().options[0].label,
        "Resolve reaction: Round End"
    );
}

/// Two reactions on one card that answer the same window read differently: each
/// in-place option carries its ability's distinguisher after an em dash, so a
/// saved game finds each pick by its label (ADR 0022).
#[test]
fn a_staged_reaction_window_tells_two_reactions_on_one_card_apart() {
    let card = STAGED;
    let candidate = |ability| {
        ResolutionCandidate::new(
            CardCode::new(TWIN_ROUND_END),
            INV,
            AbilityAddress::Printed(ability),
            CandidateSource::Ability(AbilitySource::InPlay(card)),
        )
    };
    let session = table_with(seat(1).at(HERE).in_play_as(card, TWIN_ROUND_END))
        .with_frame(TimingPointWindowFrame {
            event: TimingEvent::RoundEnded,
            bucket: EventTiming::When,
            mode: TimingMode::Reaction,
            candidates: vec![candidate(0), candidate(1)],
            passed: Vec::new(),
        })
        .session();
    assert_eq!(
        session.offered_labels(),
        [
            "Resolve reaction: Twin Round End — Gain 1 resource",
            "Resolve reaction: Twin Round End — Gain 2 resources",
        ]
    );
}

/// Two forced abilities for the lead to order.
fn forced_run() -> TestSession {
    let mine = STAGED;
    let theirs = CardInstanceId(41);
    let candidate = |controller, card| {
        ResolutionCandidate::new(
            CardCode::new(FORCED_ROUND_END),
            controller,
            AbilityAddress::Printed(0),
            CandidateSource::Ability(AbilitySource::InPlay(card)),
        )
    };
    led_by_other(
        seat(1).at(HERE).in_play_as(mine, FORCED_ROUND_END),
        seat(2).at(HERE).in_play_as(theirs, FORCED_ROUND_END),
    )
    .open_turn(INV)
    .with_frame(TimingPointWindowFrame {
        event: TimingEvent::RoundEnded,
        bucket: EventTiming::When,
        mode: TimingMode::Forced,
        candidates: vec![candidate(INV, mine), candidate(OTHER, theirs)],
        passed: Vec::new(),
    })
    .session()
}

/// A forced run of two or more is ordered by the lead:
/// `glossary/Priority_of_Simultaneous_Resolution.md`, *"the lead investigator
/// determines the order in which the abilities resolve"*. The lead sits in the
/// second seat, and the options name no investigator of their own.
#[test]
fn a_staged_forced_run_asks_the_lead_to_order_it() {
    let session = forced_run();
    assert_eq!(session.prompt().options.len(), 2, "{:?}", session.prompt());
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));
    assert!(session
        .prompt()
        .options
        .iter()
        .all(|o| o.investigator.is_none()));
}

// ---- who answers the queue frames and the turn -------------------------

/// The open turn is asked of the investigator whose turn it is.
#[test]
fn the_open_turn_is_asked_of_whoever_takes_it() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .open_turn(INV)
        .session();
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// A mulligan queue asks its head.
#[test]
fn a_staged_mulligan_asks_the_head_of_its_queue() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .with_mulligan_remaining([OTHER, INV])
        .session();
    assert_eq!(session.prompt().responder, Responder::Investigator(OTHER));
}

/// A hand-size discard queue asks its head.
#[test]
fn a_staged_hand_size_discard_asks_the_head_of_its_queue() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE).hand([FILLER; 9]))
        .with_hand_size_discard_pending([OTHER])
        .session();
    assert!(matches!(session.prompt().kind, InputKind::PickMultiple(_)));
    assert_eq!(session.prompt().responder, Responder::Investigator(OTHER));
}

/// The Mythos encounter-draw queue asks its head.
#[test]
fn a_staged_encounter_draw_asks_the_head_of_its_queue() {
    let session = led_by_other(seat(1).at(HERE), seat(2).at(HERE))
        .with_mythos_draw_remaining([OTHER, INV])
        .session();
    session.assert_at_encounter_draw();
    assert_eq!(session.prompt().responder, Responder::Investigator(OTHER));
}

/// An offer to test Intellect in place of Combat.
fn substitution() -> TestSession {
    table(&[])
        .with_frame(test_support::test_skill_test(
            SkillTestId(0),
            INV,
            SkillKind::Combat,
            SkillTestKind::Plain,
            2,
        ))
        .with_frame(SubstitutionPromptFrame { investigator: INV })
        .session()
}

/// A substitution offer staged above its skill test is asked of its
/// investigator and names the two skills, with no wire hint. The prompt strip
/// names the investigator, so the text doesn't.
#[test]
fn a_staged_substitution_asks_its_investigator_and_names_the_skills() {
    let session = substitution();
    assert_reads_as_a_game(&session);
    assert_eq!(
        session.prompt().prompt,
        "Use Intellect in place of Combat for this test?"
    );
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// A Mythos encounter draw.
fn encounter_draw() -> TestSession {
    table(&[])
        .with_frame(Continuation::EncounterDraw(EncounterDrawFrame {
            remaining: vec![INV],
        }))
        .session()
}

/// The Mythos encounter draw is asked of its drawer, as an instruction: the
/// prompt strip names the drawer, so the text doesn't.
#[test]
fn a_staged_encounter_draw_asks_its_drawer() {
    let session = encounter_draw();
    assert_reads_as_a_game(&session);
    assert_eq!(session.prompt().prompt, "Draw an encounter card.");
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
}

/// The mulligan and the hand-size discard read as a game.
#[test]
fn a_staged_mulligan_and_hand_size_discard_read_as_a_game() {
    let mulligan = table(&[])
        .with_frame(Continuation::Mulligan(MulliganFrame {
            remaining: vec![INV],
        }))
        .session();
    assert_reads_as_a_game(&mulligan);

    let hand_size = table_with(seat(1).at(HERE).hand([FILLER; 9]))
        .with_hand_size_discard_pending([INV])
        .session();
    assert_reads_as_a_game(&hand_size);
}

/// A prompt that didn't ask for a deal to be assigned refuses an answer that
/// assigns one, though whom it asks gives it and it names an option the prompt
/// offers, and stays up.
#[test]
fn a_prompt_that_asks_no_assignment_rejects_one() {
    let mulligan = table_with(seat(1).at(HERE).hand([FILLER]))
        .with_frame(MulliganFrame {
            remaining: vec![INV],
        })
        .session();
    let hand_size_discard = table_with(seat(1).at(HERE).hand([FILLER; 9]))
        .with_hand_size_discard_pending([INV])
        .session();
    let fast_window = table(&[FREE])
        .with_open_window(FastWindowKind::Phase(PhaseStep::TurnPlayerWindow))
        .session();
    let prompts = vec![
        ("the turn menu", table(&[]).session()),
        ("a commit", commit_window()),
        ("a substitution", substitution()),
        ("a mulligan", mulligan),
        ("a hand-size discard", hand_size_discard),
        ("an encounter draw", encounter_draw()),
        ("a hunter's move", hunter_move()),
        ("an engagement tie", one_engagement_tie()),
        ("an attack order", attack_order()),
        ("a slot discard", slot_discard()),
        ("an additional action", additional_action_choice()),
        ("a hand-discard cost", hand_discard_cost()),
        ("an effect's choice", effect_choice()),
        ("an advance's acknowledge", advance_acknowledge()),
        ("a forced ability's acknowledge", forced_acknowledge()),
        ("how the scenario ends", ending_choice()),
        ("a reaction window", reaction_window()),
        ("a forced run", forced_run()),
        ("a Fast window", fast_window),
    ];
    for (asked, session) in prompts {
        let assign = test_support::assign_by_id(&[(0, 1, 0)]);
        let answerer = session.prompt().answerer(&assign);
        let answerer = answerer.unwrap_or_else(|| panic!("{asked} asks nobody"));
        let reason = session.assert_rejects(|s| s.answer_as(answerer, assign));
        assert!(!reason.is_empty(), "{asked}");
    }
}

/// The turn menu offers a card in hand by its name.
#[test]
fn the_turn_menu_offers_a_hand_card_by_name() {
    let session = table_with(seat(1).at(HERE).hand([FILLER])).session();
    assert_reads_as_a_game(&session);
    assert!(
        session
            .prompt()
            .options
            .iter()
            .any(|o| o.label == "Play Filler"),
        "{:?}",
        session.prompt()
    );
}

//! Who is asked which trauma to suffer when damage and horror defeat them at
//! once, and when.
//!
//! `glossary/Campaign_Play.md`: *"If an investigator is defeated by
//! simultaneously taking damage equal to his or her health *and* horror equal to
//! his or her sanity, he or she chooses which type of trauma to suffer."* What
//! the choice writes in the campaign record is `campaign_record.rs`'s, and
//! `cards`' `elimination_teardown.rs` plays it with Roland Banks 01001 and Cover
//! Up 01007. Here are who may answer, what the question waits for and what waits
//! for it, and two cases no implemented card reaches: one deal that defeats
//! several both ways, and horror from the enemy's own *"when defeated"* ability
//! landing on an investigator whose defeat by damage is pending.

use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata, WeaknessKind};
use card_dsl::dsl::{self, Effect, EventPattern, EventTiming};
use game_core::action::InputResponse;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{
    EngineOutcome, HarmAmount, NativeCx, OptionId, PromptNature, Registries, Responder,
};
use game_core::event::{Event, TraumaKind};
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioRegistry};
use game_core::state::{
    EliminationCause, EnemyId, GameStateBuilder, InvestigatorId, LocationId, Status,
};
use game_core::test_support::{
    self, enemy, location, seat, BoardLookup as _, MockRegistry, TestSession,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const LEAD: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const FOE: EnemyId = EnemyId(100);

/// Deals 8 damage and 8 horror, the stock investigator's whole health and
/// sanity, to everyone seated, in one deal.
const BOTH_TO_ALL: &str = "_trc:both-to-all";
/// Deals 8 damage and 8 horror to [`INV`], and 8 damage alone to [`LEAD`], in
/// one deal.
const BOTH_TO_ONE: &str = "_trc:both-to-one";
/// Deals its controller 8 damage, and 1 damage to the foe, in one deal.
const BLAST: &str = "_trc:blast";

/// A weakness that prints *"Forced - When the game ends: You suffer 1 mental
/// trauma."*
const WEAKNESS: &str = "_trc_weakness";
const WEAKNESS_TRAUMA: &str = "_trc:weakness-trauma";

/// Prints *"Forced - When this enemy is defeated: Each investigator at this
/// location takes 1 horror."*
const FOE_CODE: &str = "_trc_foe";
const HORROR_HERE: &str = "_trc:horror-here";

const fn harm(damage: u8, horror: u8) -> HarmAmount {
    HarmAmount { damage, horror }
}

fn both_to_all(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    let everyone = cx.state().investigators.keys();
    let dealt = everyone.map(|&id| (id, harm(8, 8))).collect();
    cx.deal_harm_to_each(dealt, vec![])
}

fn both_to_one(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.deal_harm_to_each(vec![(INV, harm(8, 8)), (LEAD, harm(8, 0))], vec![])
}

fn blast(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.deal_harm_to_each(vec![(ctx.controller, harm(8, 0))], vec![(FOE, 1)])
}

fn weakness_trauma(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.suffer_trauma(ctx.controller, TraumaKind::Mental, 1);
    EngineOutcome::Done
}

fn weakness() -> CardMetadata {
    CardMetadata {
        code: WEAKNESS.into(),
        name: WEAKNESS.to_owned(),
        traits: vec![],
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_test".to_owned(),
        weakness: Some(WeaknessKind::Other),
        is_unique: false,
        kind: CardKind::Treachery {
            surge: false,
            peril: false,
            quantity: 1,
        },
    }
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(weakness())
            .with_abilities(WEAKNESS, || {
                dsl::abilities![dsl::forced_on_event(
                    EventPattern::GameEnd,
                    EventTiming::When,
                    dsl::native(WEAKNESS_TRAUMA),
                )]
            })
            .with_abilities(FOE_CODE, || {
                let defeated = EventPattern::EnemyDefeated {
                    by_controller: false,
                    code: Some(FOE_CODE.into()),
                };
                dsl::abilities![dsl::forced_on_event(
                    defeated,
                    EventTiming::When,
                    dsl::native(HORROR_HERE),
                )]
            })
            .with_native_effect(BOTH_TO_ALL, both_to_all)
            .with_native_effect(BOTH_TO_ONE, both_to_one)
            .with_native_effect(BLAST, blast)
            .with_native_effect(WEAKNESS_TRAUMA, weakness_trauma)
            .with_native_effect(HORROR_HERE, test_support::horror_to_each_at_this_enemy)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// A lone investigator's turn.
fn solo() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(seat(INV.0).at(HERE))
        .open_turn(INV)
}

/// `INV`'s turn beside `LEAD`, who comes first in player order though seated
/// second. Each has the weakness in their threat area.
fn pair() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(seat(INV.0).at(HERE).threat_area([WEAKNESS]))
        .with_seat(seat(LEAD.0).at(HERE).threat_area([WEAKNESS]))
        .with_lead(LEAD)
        .open_turn(INV)
}

fn deal(board: GameStateBuilder, tag: &str) -> TestSession {
    board.session().resolve(INV, &dsl::native(tag))
}

/// Check that the session asks `investigator` to choose a trauma, on their own
/// card.
#[track_caller]
fn assert_asks(session: &TestSession, investigator: InvestigatorId) {
    let prompt = session.prompt();
    assert_eq!(prompt.responder, Responder::Investigator(investigator));
    assert_eq!(prompt.nature, PromptNature::Decision);
    assert!(!prompt.skippable);
    let card = session.state().investigator_card(investigator);
    assert_eq!(prompt.target.as_ref(), Some(&card));
    assert_eq!(session.offered_at(&card), 2);
}

/// A solo table has nobody left once the deal lands, and the scenario still
/// waits for the answer.
#[test]
fn a_lone_investigator_chooses_before_the_scenario_ends() {
    let asked = deal(solo(), BOTH_TO_ALL);
    assert_asks(&asked, INV);
    assert_eq!(asked.state().investigators[&INV].status, Status::Defeated);
    assert_eq!(asked.state().ending, None);
    assert_no_event!(asked.events(), Event::AllInvestigatorsEliminated);

    let ended = asked.pick_nth(0);
    assert_eq!(ended.state().ending, Some(ScenarioEnding::NoResolution));
    assert_event_sequence!(
        ended.events(),
        Event::InvestigatorEliminated {
            investigator: INV,
            cause: EliminationCause::DamageAndHorror
        },
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Physical,
            amount: 1
        },
        Event::AllInvestigatorsEliminated,
        Event::ScenarioResolved { .. },
    );
}

/// The choice is part of a resolution under way, so an ending already reached
/// doesn't cancel it (ADR 0004).
#[test]
fn an_ending_already_reached_does_not_cancel_the_choice() {
    let resolve_then_deal: Effect = dsl::seq([dsl::reach_resolution(1), dsl::native(BOTH_TO_ALL)]);
    let asked = solo().session().resolve(INV, &resolve_then_deal);
    let reached = Some(ScenarioEnding::Resolution(ResolutionId::new(1)));
    assert_eq!(asked.state().ending, reached);
    assert_asks(&asked, INV);

    let ended = asked.pick_nth(1).finish();
    assert_eq!(ended.state.ending, reached);
    assert_event!(
        ended.events,
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Mental,
            amount: 1
        }
    );
}

#[test]
fn only_the_defeated_investigator_may_answer_and_only_with_an_option() {
    let asked = || deal(pair(), BOTH_TO_ONE);
    assert_asks(&asked(), INV);
    asked().assert_rejects(|s| s.answer_as(LEAD, InputResponse::PickSingle(OptionId(0))));
    for answer in [
        InputResponse::PickSingle(OptionId(2)),
        InputResponse::Skip,
        InputResponse::Confirm,
    ] {
        asked().assert_rejects(|s| s.answer_as(INV, answer));
    }
}

/// The question is read from the state alone, so a reload asks it again.
#[test]
fn a_reloaded_state_asks_the_same_question() {
    let asked = deal(solo(), BOTH_TO_ALL);
    let reloaded = TestSession::new(asked.state().clone(), registries());
    assert_eq!(reloaded.prompt(), asked.prompt());
}

/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"these choices are made
/// in player order. Once all necessary choices have been made, the effect
/// resolves simultaneously upon all affected entities."* So both have chosen
/// before either one's weakness resolves or leaves.
#[test]
fn everyone_one_deal_defeats_both_ways_chooses_in_player_order_before_anyones_steps() {
    let both_weaknesses_wait = |session: &TestSession| {
        for id in [INV, LEAD] {
            assert_eq!(session.state().investigators[&id].threat_area.len(), 1);
        }
    };

    let first = deal(pair(), BOTH_TO_ALL);
    assert_asks(&first, LEAD);
    assert_event_count!(first.events(), 2, Event::InvestigatorEliminated { .. });
    both_weaknesses_wait(&first);

    let second = first.pick_nth(0);
    assert_asks(&second, INV);
    assert_event_count!(second.events(), 1, Event::TraumaSuffered { .. });
    both_weaknesses_wait(&second);

    let ended = second.pick_nth(0);
    assert_event_count!(ended.events(), 4, Event::TraumaSuffered { .. });
    assert_event_sequence!(
        ended.events(),
        Event::TraumaSuffered {
            investigator: LEAD,
            kind: TraumaKind::Physical,
            amount: 1
        },
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Physical,
            amount: 1
        },
        Event::TraumaSuffered {
            investigator: LEAD,
            kind: TraumaKind::Mental,
            amount: 1
        },
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Mental,
            amount: 1
        },
    );
}

/// One the same deal defeats by damage alone has nothing to choose: they suffer
/// at once, and their steps wait for the other's choice.
#[test]
fn one_defeated_by_damage_alone_in_the_same_deal_is_not_asked() {
    let asked = deal(pair(), BOTH_TO_ONE);
    assert_asks(&asked, INV);
    assert_event_count!(asked.events(), 1, Event::TraumaSuffered { .. });
    assert_event!(
        asked.events(),
        Event::TraumaSuffered {
            investigator: LEAD,
            kind: TraumaKind::Physical,
            amount: 1
        }
    );
    assert_eq!(asked.state().investigators[&LEAD].threat_area.len(), 1);

    let ended = asked.pick_nth(1).finish();
    assert_eq!(ended.outcome, EngineOutcome::Done);
}

/// The blast brings the investigator to their health, and the foe's *"when
/// defeated"* horror then brings them to their sanity. What defeats them was
/// fixed when the damage landed (ADR 0008).
#[test]
fn horror_after_a_defeat_by_damage_is_pending_asks_nothing() {
    let board = GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(seat(INV.0).at(HERE).harm(0, 7))
        .with_enemy(enemy(FOE).code(FOE_CODE).health(1).at(HERE))
        .open_turn(INV);
    let ended = deal(board, BLAST).finish();

    assert_eq!(ended.outcome, EngineOutcome::Done);
    assert_eq!(ended.state.investigators[&INV].horror(), 8);
    assert_event_count!(ended.events, 1, Event::TraumaSuffered { .. });
    assert_event_sequence!(
        ended.events,
        Event::HorrorPlacedOnInvestigator {
            investigator: INV,
            amount: 1
        },
        Event::InvestigatorEliminated {
            investigator: INV,
            cause: EliminationCause::Damage
        },
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Physical,
            amount: 1
        },
    );
}

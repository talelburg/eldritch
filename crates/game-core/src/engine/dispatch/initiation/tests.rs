//! The gate seam: one test per cell of the check × kind table, on synthetic
//! fixtures that each model one primitive (ADR 0016) — an ability with a usage
//! limit, an ability with an eligibility condition, an ability whose effect
//! provably cannot change the game state, a card in hand with a resource cost,
//! a constant "cannot play events", a unique card and a second code with its
//! title.
//!
//! None of them stands in for a printed card.

use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, Class, SkillIcons};
use card_dsl::dsl::{
    self, CmpOp, Condition, Cost, Effect, EventPattern, EventTiming, InvestigatorConstant,
    InvestigatorTarget, LimitScope, LocationTarget, Quantity, UsagePeriod,
};

use super::*;

use crate::state::{
    AbilityAddress, AbilitySource, CardInPlay, CardInstanceId, EncounterCardFrame,
    GameStateBuilder, LocationId, Owner,
};
use crate::test_support::{self, location, MockRegistry, TEST_REGISTRIES};

/// The card carrying every ability primitive under test, one per printed index.
const PRIMITIVES: &str = "_gate_primitives";
/// A card in hand with a printed resource cost and one Fast-event-shaped
/// `[reaction]` ability.
const COSTED_EVENT: &str = "_gate_costed_event";
/// A constant "cannot play events".
const EVENT_BAN: &str = "_gate_event_ban";
/// Events played from hand, each resolving one `OnPlay` effect: one that can
/// change the game state (and costs `EVENT_COST`), and two free ones — one that
/// provably cannot, and one gated by an eligibility condition that is false.
const PLAYED_LIVE: &str = "_gate_played_live";
const PLAYED_INERT: &str = "_gate_played_inert";
const PLAYED_SHUT_TAG: &str = "_gate_played_shut_tag";

/// A unique event with the abilities of `COSTED_EVENT` and `PLAYED_LIVE`, so
/// both forms of the gate can be asked about it, and an asset that isn't unique
/// with the same title.
const UNIQUE_EVENT: &str = "_gate_unique_event";
const SAME_TITLE_ASSET: &str = "_gate_same_title_asset";

const OPEN_TAG: &str = "_gate:open";
const SHUT_TAG: &str = "_gate:shut";
const UNREGISTERED_TAG: &str = "_gate:unregistered";

const CONTROLLER: InvestigatorId = InvestigatorId(1);
const LOCATION: LocationId = LocationId(10);
const INSTANCE: CardInstanceId = CardInstanceId(1);
/// The event's printed play cost, and so the resources it needs.
const EVENT_COST: i8 = 3;

/// An effect that can always change the game state.
fn live() -> Effect {
    dsl::gain_resources(InvestigatorTarget::You, 1)
}

/// An effect that provably cannot: discovering a clue at a location with none.
fn inert() -> Effect {
    dsl::discover_clue(LocationTarget::YourLocation, 1)
}

fn reaction(effect: Effect) -> InitiatedAbility {
    dsl::reaction_on_event(EventPattern::RoundEnded, EventTiming::When, effect)
}

fn forced(effect: Effect) -> InitiatedAbility {
    dsl::forced_on_event(EventPattern::RoundEnded, EventTiming::When, effect)
}

/// A declarative eligibility condition: there is a clue at the controller's
/// location.
fn clues_here() -> Condition {
    Condition::Compare {
        quantity: Quantity::CluesAtControllerLocation,
        op: CmpOp::Gt,
        value: 0,
    }
}

fn once_per_round() -> UsageLimit {
    UsageLimit {
        count: 1,
        period: UsagePeriod::Round,
        scope: LimitScope::Player,
    }
}

// Printed indices on `PRIMITIVES`.
const REACTION_LIVE: u8 = 0;
const REACTION_INERT: u8 = 1;
const REACTION_OPEN_TAG: u8 = 2;
const REACTION_SHUT_TAG: u8 = 3;
const REACTION_UNREGISTERED_TAG: u8 = 4;
const REACTION_LIMITED: u8 = 5;
const REACTION_EXHAUST_COST: u8 = 6;
const FORCED_LIVE: u8 = 7;
const FORCED_INERT: u8 = 8;
const FORCED_SHUT_TAG: u8 = 9;
const FORCED_LIMITED: u8 = 10;
const FORCED_EXHAUST_COST: u8 = 11;
const ACTIVATED_LIVE: u8 = 12;
const ACTIVATED_INERT: u8 = 13;
const ACTIVATED_SHUT_TAG: u8 = 14;
const ACTIVATED_LIMITED: u8 = 15;
const ACTIVATED_EXHAUST_COST: u8 = 16;
const ACTIVATED_DESIGNATED_INERT: u8 = 17;
const ACTIVATED_PARLEY_INERT: u8 = 18;
const REACTION_CLUES_HERE: u8 = 19;
const REACTION_HARM_COST: u8 = 20;
/// One past the last printed index: an address nothing resolves to.
const NOT_PRINTED: u8 = 21;

fn with_probe_abilities(registry: MockRegistry) -> MockRegistry {
    registry
        .with_abilities(PRIMITIVES, || {
            dsl::abilities![
                reaction(live()),
                reaction(inert()),
                reaction(live()).with_eligibility(dsl::native_condition(OPEN_TAG)),
                reaction(live()).with_eligibility(dsl::native_condition(SHUT_TAG)),
                reaction(live()).with_eligibility(dsl::native_condition(UNREGISTERED_TAG)),
                reaction(live()).with_usage_limit(once_per_round()),
                reaction(live()).with_costs(vec![Cost::Exhaust]),
                forced(live()),
                forced(inert()),
                forced(live()).with_eligibility(dsl::native_condition(SHUT_TAG)),
                forced(live()).with_usage_limit(once_per_round()),
                forced(live()).with_costs(vec![Cost::Exhaust]),
                dsl::activated(0, vec![], live()),
                dsl::activated(0, vec![], inert()),
                dsl::activated(0, vec![], live()).with_eligibility(dsl::native_condition(SHUT_TAG)),
                dsl::activated(0, vec![], live()).with_usage_limit(once_per_round()),
                dsl::activated(0, vec![Cost::Exhaust], live()),
                dsl::activated_as(dsl::evade(), 1, vec![], inert()),
                dsl::activated_as(ActionDesignator::Parley, 1, vec![], inert()),
                reaction(live()).with_eligibility(clues_here()),
                reaction(live()).with_costs(vec![Cost::TakeHarm {
                    damage: 1,
                    horror: 0,
                }]),
            ]
        })
        .with_abilities(COSTED_EVENT, || dsl::abilities![reaction(live())])
        .with_abilities(PLAYED_LIVE, || dsl::abilities![dsl::on_play(live())])
        .with_abilities(PLAYED_INERT, || dsl::abilities![dsl::on_play(inert())])
        .with_abilities(PLAYED_SHUT_TAG, || {
            dsl::abilities![dsl::on_play(live()).with_eligibility(dsl::native_condition(SHUT_TAG))]
        })
        .with_abilities(UNIQUE_EVENT, || {
            dsl::abilities![reaction(live()), dsl::on_play(live())]
        })
        .with_abilities(SAME_TITLE_ASSET, || dsl::abilities![reaction(live())])
        .with_abilities(EVENT_BAN, || {
            dsl::abilities![dsl::constant(dsl::controller(
                InvestigatorConstant::CannotPlay(CardType::Event,)
            ))]
        })
}

/// Event metadata for `code` at printed `cost`.
fn event_metadata(code: &str, cost: i8) -> CardMetadata {
    CardMetadata {
        code: code.into(),
        name: code.to_owned(),
        traits: vec![],
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_test".to_owned(),
        weakness: None,
        is_unique: false,
        kind: CardKind::Event {
            class: Class::Neutral,
            cost: Some(cost),
            xp: Some(0),
            skill_icons: SkillIcons::default(),
            is_fast: true,
            deck_limit: 2,
            play_only_during_turn: false,
        },
    }
}

/// [`UNIQUE_EVENT`] and [`SAME_TITLE_ASSET`].
fn same_title_metadata() -> [CardMetadata; 2] {
    let title = "Gate Shared Title".to_owned();
    [
        CardMetadata {
            name: title.clone(),
            is_unique: true,
            ..event_metadata(UNIQUE_EVENT, 0)
        },
        CardMetadata {
            name: title,
            kind: CardKind::Asset {
                class: Class::Neutral,
                cost: Some(0),
                xp: Some(0),
                slots: vec![],
                health: None,
                sanity: None,
                skill_icons: SkillIcons::default(),
                is_fast: false,
                deck_limit: 2,
                uses: None,
                play_only_during_turn: false,
            },
            ..event_metadata(SAME_TITLE_ASSET, 0)
        },
    ]
}

fn always(_: &GameState, _cards: &CardRegistry, _: &EvalContext) -> bool {
    true
}

fn never(_: &GameState, _cards: &CardRegistry, _: &EvalContext) -> bool {
    false
}

/// The fixtures, over a registry that knows nothing else.
fn registry() -> &'static CardRegistry {
    static CARDS: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
        let [unique_event, same_title_asset] = same_title_metadata();
        with_probe_abilities(MockRegistry::new())
            .with_card(unique_event)
            .with_card(same_title_asset)
            .with_card(event_metadata(COSTED_EVENT, EVENT_COST))
            .with_card(event_metadata(PLAYED_LIVE, EVENT_COST))
            .with_card(event_metadata(PLAYED_INERT, 0))
            .with_card(event_metadata(PLAYED_SHUT_TAG, 0))
            .with_native_condition(OPEN_TAG, always)
            .with_native_condition(SHUT_TAG, never)
            .over(&CardRegistry::EMPTY)
    });
    *CARDS
}

/// The controller at a clueless location, with `PRIMITIVES` in play and
/// `COSTED_EVENT` in hand.
fn state() -> GameState {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        // `in_play_as`: every candidate this file builds (`in_play`) names
        // the instance before any state exists, so it is placed at a known id.
        .with_seat(
            test_support::seat(CONTROLLER.0)
                .at(LOCATION)
                .in_play_as(INSTANCE, PRIMITIVES)
                .hand([COSTED_EVENT]),
        )
        .with_location(location(LOCATION))
        .with_round(1)
        .build()
}

fn in_play(index: u8) -> ResolutionCandidate {
    ResolutionCandidate::new(
        CardCode::new(PRIMITIVES),
        CONTROLLER,
        AbilityAddress::Printed(index),
        CandidateSource::Ability(AbilitySource::InPlay(INSTANCE)),
    )
}

fn from_hand() -> ResolutionCandidate {
    ResolutionCandidate::new(
        CardCode::new(COSTED_EVENT),
        CONTROLLER,
        AbilityAddress::Printed(0),
        CandidateSource::Hand,
    )
}

fn gate(
    state: &GameState,
    candidate: &ResolutionCandidate,
    kind: InitiationKind,
) -> Result<(), Refusal> {
    check(state, registry(), candidate, kind)
}

/// The gate asked as a Play of `code` from hand, with no ability address — the
/// play validator's question.
fn play(state: &GameState, code: &str) -> Result<(), Refusal> {
    check_play(state, registry(), CONTROLLER, &CardCode::new(code))
}

// ---- potential to change the game state ---------------------------------

#[test]
fn forced_ability_that_cannot_change_state_does_not_initiate() {
    let state = state();
    assert_eq!(
        gate(&state, &in_play(FORCED_INERT), InitiationKind::Forced),
        Err(Refusal::NoStateChange)
    );
    assert_eq!(
        gate(&state, &in_play(FORCED_LIVE), InitiationKind::Forced),
        Ok(())
    );
}

#[test]
fn reaction_that_cannot_change_state_is_refused() {
    let state = state();
    assert_eq!(
        gate(&state, &in_play(REACTION_INERT), InitiationKind::Reaction),
        Err(Refusal::NoStateChange)
    );
    assert_eq!(
        gate(&state, &in_play(REACTION_LIVE), InitiationKind::Reaction),
        Ok(())
    );
}

#[test]
fn activated_ability_that_cannot_change_state_is_refused() {
    let state = state();
    assert_eq!(
        gate(&state, &in_play(ACTIVATED_INERT), InitiationKind::Activated),
        Err(Refusal::NoStateChange)
    );
    assert_eq!(
        gate(&state, &in_play(ACTIVATED_LIVE), InitiationKind::Activated),
        Ok(())
    );
}

/// A designated ability's substance is the action it performs, not its residual
/// effect, so an inert residual beside a bold word is not a no-op — the
/// activation path asks the action's own question (`designator::can_perform`).
/// **Parley** performs nothing, so its residual is all there is to ask about.
#[test]
fn a_designated_activated_ability_is_judged_by_its_action_not_its_residual() {
    let state = state();
    assert_eq!(
        gate(
            &state,
            &in_play(ACTIVATED_DESIGNATED_INERT),
            InitiationKind::Activated
        ),
        Ok(())
    );
    assert_eq!(
        gate(
            &state,
            &in_play(ACTIVATED_PARLEY_INERT),
            InitiationKind::Activated
        ),
        Err(Refusal::NoStateChange)
    );
}

/// A Fast event offered from hand is asked about the `[reaction]` ability it
/// plays at; its effect must be able to change the game state too.
#[test]
fn a_fast_event_whose_reaction_effect_cannot_change_state_is_not_played() {
    let state = state();
    let inert_reaction = ResolutionCandidate::new(
        CardCode::new(PRIMITIVES),
        CONTROLLER,
        AbilityAddress::Printed(REACTION_INERT),
        CandidateSource::Hand,
    );
    assert_eq!(
        gate(&state, &inert_reaction, InitiationKind::Play),
        Err(Refusal::NoStateChange)
    );
}

/// A card played from hand names no ability; its `OnPlay` effect is what must
/// be able to change the game state.
#[test]
fn an_event_whose_play_effect_cannot_change_state_is_not_played() {
    let state = state();
    assert_eq!(play(&state, PLAYED_INERT), Err(Refusal::NoStateChange));
    assert_eq!(play(&state, PLAYED_LIVE), Ok(()));
}

/// A card played from hand is gated by its `OnPlay` ability's eligibility.
#[test]
fn an_event_whose_play_effect_is_ineligible_is_not_played() {
    assert_eq!(play(&state(), PLAYED_SHUT_TAG), Err(Refusal::NotEligible));
}

// ---- side in effect -------------------------------------------------------

/// A code the registry does not know resolves to nothing to play.
#[test]
fn a_card_the_registry_does_not_know_is_not_played() {
    assert_eq!(
        play(&state(), "_gate_unknown"),
        Err(Refusal::SideNotInEffect)
    );
}

#[test]
fn an_address_nothing_resolves_to_is_refused_on_every_kind() {
    let state = state();
    for kind in [
        InitiationKind::Forced,
        InitiationKind::Reaction,
        InitiationKind::Activated,
    ] {
        assert_eq!(
            gate(&state, &in_play(NOT_PRINTED), kind),
            Err(Refusal::SideNotInEffect),
            "{kind:?}"
        );
    }
}

// ---- eligibility condition ------------------------------------------------

#[test]
fn forced_ability_whose_eligibility_is_false_does_not_initiate() {
    let state = state();
    assert_eq!(
        gate(&state, &in_play(FORCED_SHUT_TAG), InitiationKind::Forced),
        Err(Refusal::NotEligible)
    );
}

#[test]
fn reaction_is_gated_by_its_native_eligibility_condition() {
    let state = state();
    assert_eq!(
        gate(
            &state,
            &in_play(REACTION_OPEN_TAG),
            InitiationKind::Reaction
        ),
        Ok(())
    );
    assert_eq!(
        gate(
            &state,
            &in_play(REACTION_SHUT_TAG),
            InitiationKind::Reaction
        ),
        Err(Refusal::NotEligible)
    );
}

/// The gate reads a condition, not just a tag: a declarative `Compare` refuses
/// on one board and passes on another, with no predicate registered for it.
#[test]
fn reaction_is_gated_by_a_declarative_eligibility_condition() {
    let mut state = state();
    assert_eq!(
        gate(
            &state,
            &in_play(REACTION_CLUES_HERE),
            InitiationKind::Reaction
        ),
        Err(Refusal::NotEligible)
    );
    state
        .locations
        .get_mut(&LOCATION)
        .expect("the controller's location")
        .clues = 1;
    assert_eq!(
        gate(
            &state,
            &in_play(REACTION_CLUES_HERE),
            InitiationKind::Reaction
        ),
        Ok(())
    );
}

/// A tag with no registered predicate is an engine invariant broken, not a
/// board answer: the cards crate's coverage test proves every corpus tag is
/// registered, so the gate panics in every build rather than refusing.
#[test]
#[should_panic(
    expected = "eval_condition: Native condition \"_gate:unregistered\" must have a registered predicate"
)]
fn an_unregistered_eligibility_tag_panics() {
    let state = state();
    let _refusal = gate(
        &state,
        &in_play(REACTION_UNREGISTERED_TAG),
        InitiationKind::Reaction,
    );
}

#[test]
fn activated_ability_whose_eligibility_is_false_is_refused() {
    let state = state();
    assert_eq!(
        gate(
            &state,
            &in_play(ACTIVATED_SHUT_TAG),
            InitiationKind::Activated
        ),
        Err(Refusal::NotEligible)
    );
}

// ---- usage limit, and recording a use -------------------------------------

/// Record one initiation of the limited ability at `index`, as the firing path
/// does at Appendix I step 3.
fn record(state: &mut GameState, index: u8) {
    record_initiation(state, &in_play(index), Some(once_per_round()));
}

#[test]
fn reaction_at_its_limit_is_refused_until_the_next_round() {
    let mut state = state();
    assert_eq!(
        gate(&state, &in_play(REACTION_LIMITED), InitiationKind::Reaction),
        Ok(())
    );
    record(&mut state, REACTION_LIMITED);
    assert_eq!(
        gate(&state, &in_play(REACTION_LIMITED), InitiationKind::Reaction),
        Err(Refusal::UsageLimitReached),
    );
    state.round += 1;
    assert_eq!(
        gate(&state, &in_play(REACTION_LIMITED), InitiationKind::Reaction),
        Ok(())
    );
}

#[test]
fn activated_ability_at_its_limit_is_refused() {
    let mut state = state();
    record(&mut state, ACTIVATED_LIMITED);
    assert_eq!(
        gate(
            &state,
            &in_play(ACTIVATED_LIMITED),
            InitiationKind::Activated
        ),
        Err(Refusal::UsageLimitReached),
    );
}

/// A limit counts every initiation, forced ones included
/// (`glossary/Limits_and_Maximums.md`), so a forced ability at its limit is
/// refused like any other.
#[test]
fn forced_ability_at_its_limit_is_refused() {
    let mut state = state();
    record(&mut state, FORCED_LIMITED);
    assert_eq!(
        gate(&state, &in_play(FORCED_LIMITED), InitiationKind::Forced),
        Err(Refusal::UsageLimitReached),
    );
}

/// Recording one ability's use leaves its siblings on the same card uncounted.
#[test]
fn a_recorded_use_counts_against_that_ability_alone() {
    let mut state = state();
    record(&mut state, ACTIVATED_LIMITED);
    assert_eq!(
        gate(&state, &in_play(REACTION_LIMITED), InitiationKind::Reaction),
        Ok(())
    );
}

/// An ability with no printed limit has nothing to count.
#[test]
fn recording_an_unlimited_ability_counts_nothing() {
    let mut state = state();
    record_initiation(&mut state, &in_play(REACTION_LIMITED), None);
    assert_eq!(
        gate(&state, &in_play(REACTION_LIMITED), InitiationKind::Reaction),
        Ok(())
    );
}

// ---- cost can be paid -----------------------------------------------------

fn exhaust_primitives(state: &mut GameState) {
    state
        .investigators
        .get_mut(&CONTROLLER)
        .expect("seated")
        .cards_in_play[0]
        .exhausted = true;
}

fn set_resources(state: &mut GameState, resources: u8) {
    state
        .investigators
        .get_mut(&CONTROLLER)
        .expect("seated")
        .resources = resources;
}

#[test]
fn reaction_whose_cost_cannot_be_paid_is_refused() {
    let mut state = state();
    assert_eq!(
        gate(
            &state,
            &in_play(REACTION_EXHAUST_COST),
            InitiationKind::Reaction
        ),
        Ok(())
    );
    exhaust_primitives(&mut state);
    assert!(matches!(
        gate(
            &state,
            &in_play(REACTION_EXHAUST_COST),
            InitiationKind::Reaction
        ),
        Err(Refusal::CostUnpayable(_)),
    ));
}

/// A reaction whose cost is harm to its controller is refused outright: the
/// payer a triggered ability shares with activations pays no harm itself.
/// TODO(#1081): pay a harm cost on a triggered ability.
#[test]
fn reaction_with_a_harm_cost_is_refused() {
    let refusal = gate(
        &state(),
        &in_play(REACTION_HARM_COST),
        InitiationKind::Reaction,
    );
    assert!(
        matches!(&refusal, Err(Refusal::CostUnpayable(reason)) if reason.contains("TakeHarm on a triggered ability is not supported yet")),
        "{refusal:?}",
    );
}

/// A forced ability is not paid for, so the gate skips the cost half for it.
#[test]
fn forced_ability_skips_the_cost_check() {
    let mut state = state();
    exhaust_primitives(&mut state);
    assert_eq!(
        gate(
            &state,
            &in_play(FORCED_EXHAUST_COST),
            InitiationKind::Forced
        ),
        Ok(())
    );
}

#[test]
fn activated_ability_whose_cost_cannot_be_paid_is_refused() {
    let mut state = state();
    exhaust_primitives(&mut state);
    assert!(matches!(
        gate(
            &state,
            &in_play(ACTIVATED_EXHAUST_COST),
            InitiationKind::Activated
        ),
        Err(Refusal::CostUnpayable(_)),
    ));
}

#[test]
fn play_needs_the_cards_resource_cost() {
    let mut state = state();
    set_resources(&mut state, u8::try_from(EVENT_COST - 1).expect("positive"));
    assert!(matches!(
        gate(&state, &from_hand(), InitiationKind::Play),
        Err(Refusal::CostUnpayable(_)),
    ));
    set_resources(&mut state, u8::try_from(EVENT_COST).expect("positive"));
    assert_eq!(gate(&state, &from_hand(), InitiationKind::Play), Ok(()));
}

/// The play validator's form of the same cell: a card played from hand with no
/// ability address still needs its resource cost.
#[test]
fn play_from_the_turn_menu_needs_the_cards_resource_cost() {
    let mut state = state();
    set_resources(&mut state, u8::try_from(EVENT_COST - 1).expect("positive"));
    assert!(matches!(
        play(&state, PLAYED_LIVE),
        Err(Refusal::CostUnpayable(_))
    ));
    set_resources(&mut state, u8::try_from(EVENT_COST).expect("positive"));
    assert_eq!(play(&state, PLAYED_LIVE), Ok(()));
}

// ---- play-ban -------------------------------------------------------------

fn ban_events(state: &mut GameState) {
    state
        .investigators
        .get_mut(&CONTROLLER)
        .expect("seated")
        .threat_area
        .push(CardInPlay::enter_play(
            CardCode::new(EVENT_BAN),
            CardInstanceId(2),
            Owner::EncounterDeck,
        ));
}

#[test]
fn play_is_refused_under_a_ban_on_its_card_type() {
    let mut state = state();
    ban_events(&mut state);
    assert_eq!(
        gate(&state, &from_hand(), InitiationKind::Play),
        Err(Refusal::PlayBanned {
            investigator: CONTROLLER,
            card_type: CardType::Event,
        }),
    );
    assert_eq!(
        play(&state, PLAYED_LIVE),
        Err(Refusal::PlayBanned {
            investigator: CONTROLLER,
            card_type: CardType::Event,
        }),
    );
}

/// A ban on *playing* events says nothing about an in-play card's reaction.
#[test]
fn reaction_is_not_held_back_by_a_play_ban() {
    let mut state = state();
    ban_events(&mut state);
    assert_eq!(
        gate(&state, &in_play(REACTION_LIVE), InitiationKind::Reaction),
        Ok(())
    );
}

// ---- uniqueness -----------------------------------------------------------

/// Both forms of the gate asked to play `code` from hand: at its `[reaction]`
/// ability's timing, as a reaction window asks, and by card, as the play
/// validator does.
fn both_forms(state: &GameState, code: &str) -> [Result<(), Refusal>; 2] {
    let at_its_reaction = ResolutionCandidate::new(
        CardCode::new(code),
        CONTROLLER,
        AbilityAddress::Printed(0),
        CandidateSource::Hand,
    );
    [
        gate(state, &at_its_reaction, InitiationKind::Play),
        play(state, code),
    ]
}

fn copy_in_play() -> Result<(), Refusal> {
    Err(Refusal::CopyInPlay {
        title: "Gate Shared Title".to_owned(),
    })
}

fn same_title_asset() -> CardInPlay {
    CardInPlay::enter_play(
        CardCode::new(SAME_TITLE_ASSET),
        CardInstanceId(2),
        Owner::Investigator(CONTROLLER),
    )
}

fn put_in_play(state: &mut GameState, card: CardInPlay) {
    state
        .investigators
        .get_mut(&CONTROLLER)
        .expect("seated")
        .cards_in_play
        .push(card);
}

/// `glossary/Copy.md`: a copy is *"any other card that shares the same title,
/// regardless of cardtype, text, artwork, or any other differing
/// characteristics between the cards."* So a card that isn't unique itself
/// still holds back the unique one.
#[test]
fn a_unique_card_is_not_played_while_another_code_with_its_title_is_in_play() {
    let mut state = state();
    assert_eq!(both_forms(&state, UNIQUE_EVENT), [Ok(()), Ok(())]);
    put_in_play(&mut state, same_title_asset());
    assert_eq!(
        both_forms(&state, UNIQUE_EVENT),
        [copy_in_play(), copy_in_play()]
    );
}

/// `glossary/In_Play_and_Out_of_Play.md`: *"each encounter card in a
/// investigator's threat area or at a location, are all considered in play."*
/// A player card put into play at a location is in play there too, though
/// nobody controls it.
#[test]
fn a_copy_at_a_location_holds_back_a_unique_card() {
    let mut state = state();
    state
        .locations
        .get_mut(&LOCATION)
        .expect("staged")
        .cards_at_location
        .push(same_title_asset());
    assert_eq!(
        both_forms(&state, UNIQUE_EVENT),
        [copy_in_play(), copy_in_play()]
    );
}

#[test]
fn a_card_that_is_not_unique_is_played_beside_its_copy() {
    let mut state = state();
    put_in_play(&mut state, same_title_asset());
    assert_eq!(both_forms(&state, SAME_TITLE_ASSET), [Ok(()), Ok(())]);
}

// ---- investigator status --------------------------------------------------

fn eliminate_controller(state: &mut GameState) {
    state
        .investigators
        .get_mut(&CONTROLLER)
        .expect("seated")
        .status = Status::Defeated;
}

#[test]
fn an_eliminated_investigator_cannot_activate_or_play() {
    let mut state = state();
    eliminate_controller(&mut state);
    let refused = Err(Refusal::NotActive {
        investigator: CONTROLLER,
        status: Some(Status::Defeated),
    });
    assert_eq!(
        gate(&state, &in_play(ACTIVATED_LIVE), InitiationKind::Activated),
        refused
    );
    assert_eq!(gate(&state, &from_hand(), InitiationKind::Play), refused);
    assert_eq!(play(&state, PLAYED_LIVE), refused);
}

/// The forced arms decide status themselves: a game-end forced ability still
/// reaches an eliminated investigator (the elimination game-end collector).
#[test]
fn forced_ability_is_not_held_back_by_status() {
    let mut state = state();
    eliminate_controller(&mut state);
    assert_eq!(
        gate(&state, &in_play(FORCED_LIVE), InitiationKind::Forced),
        Ok(())
    );
}

#[test]
fn an_eliminated_investigator_cannot_react() {
    let mut state = state();
    eliminate_controller(&mut state);
    assert_eq!(
        gate(&state, &in_play(REACTION_LIVE), InitiationKind::Reaction),
        Err(Refusal::NotActive {
            investigator: CONTROLLER,
            status: Some(Status::Defeated),
        })
    );
}

// ---- rendering at a handler boundary --------------------------------------

/// The play-ban keeps the wording the play validator has always rejected with.
#[test]
fn a_play_ban_renders_the_play_validators_wording() {
    let reason: Cow<'static, str> = Refusal::PlayBanned {
        investigator: CONTROLLER,
        card_type: CardType::Event,
    }
    .into();
    assert_eq!(
        reason,
        "PlayCard: InvestigatorId(1) cannot play a Event (a constant restriction forbids it)",
    );
}

#[test]
fn payable_play_cost_reads_a_printed_number() {
    let code = CardCode::new("01018");
    assert_eq!(payable_play_cost(Some(0), &code), Ok(0));
    assert_eq!(payable_play_cost(Some(4), &code), Ok(4));
}

/// A `"–"` cost is not an unmodelled case: per the official FAQ, *"Cards
/// with a cost of '–' have no cost that can be paid, and therefore cannot
/// be played."* (`data/official-faq/Frequently_Asked_Questions.md`.) The
/// Necronomicon 01009 and every Dunwich permanent print it.
#[test]
fn payable_play_cost_rejects_a_dash_cost_permanently() {
    let err =
        payable_play_cost(None, &CardCode::new("01009")).expect_err("a \"–\" cost cannot be paid");
    assert!(
        err.contains("cannot be played"),
        "the reject should state the rule, not a deferral: {err}"
    );
    assert!(
        !err.contains("#501"),
        "a \"–\" cost is final behaviour, not deferred work: {err}"
    );
}

/// X ingests as `Some(-2)`, so without this arm `u8::try_from(-2)
/// .unwrap_or(0)` would make an X-cost card **free**. Jenny's Twin .45s
/// 02010 is in the compiled corpus.
#[test]
fn payable_play_cost_rejects_an_x_cost_as_unmodelled() {
    let err = payable_play_cost(Some(-2), &CardCode::new("02010"))
        .expect_err("an X cost is not yet modeled");
    assert!(
        err.contains("has an X cost, which is not yet modeled"),
        "the reject should name X as unmodelled: {err}"
    );
}

/// Three gate kinds are what `glossary/Peril.md` forbids the other players:
/// *"cannot play cards, trigger abilities"*. A forced ability is neither.
#[test]
fn a_card_with_peril_bars_everyone_but_its_drawer_from_all_but_forced() {
    let drawn_by = |drawer| {
        let mut state = state();
        state.continuations.push(EncounterCardFrame {
            peril: true,
            ..test_support::test_encounter_card(drawer, "_gate_peril")
        });
        state
    };
    let initiations = |state: &GameState| {
        [
            gate(state, &in_play(REACTION_LIVE), InitiationKind::Reaction),
            gate(state, &in_play(ACTIVATED_LIVE), InitiationKind::Activated),
            gate(state, &from_hand(), InitiationKind::Play),
            play(state, PLAYED_LIVE),
        ]
    };

    let another = drawn_by(InvestigatorId(2));
    let barred = Err(Refusal::BarredByPeril {
        investigator: CONTROLLER,
    });
    assert_eq!(
        initiations(&another),
        std::array::from_fn(|_| barred.clone())
    );
    assert_eq!(
        gate(&another, &in_play(FORCED_LIVE), InitiationKind::Forced),
        Ok(())
    );

    assert_eq!(
        initiations(&drawn_by(CONTROLLER)),
        std::array::from_fn(|_| Ok(()))
    );
}

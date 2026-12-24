//! Peril: while an investigator resolves an encounter card with the keyword,
//! the others can't play cards, trigger abilities or commit to that
//! investigator's skill tests.
//!
//! `glossary/Peril.md`: *"While resolving the drawing of an encounter card with
//! the peril keyword, an investigator cannot confer with the other players.
//! Those players cannot play cards, trigger abilities, or commit cards to that
//! investigator's skill test(s) while the peril encounter is resolving."*
//!
//! No implemented card has peril, so the encounter cards are probes, over the
//! real corpus. Each comes as a pair, one with peril and one without, so a test
//! that an investigator is offered nothing runs beside one on the same board
//! where they are.
//!
//! The real cards, with their text (`data/arkhamdb-snapshot/pack/core/`):
//! - Beat Cop 01018: *"\[fast\] Discard Beat Cop: Deal 1 damage to an enemy at
//!   your location."*
//! - Working a Hunch 01037: *"Fast. Play only during your turn. Discover 1 clue
//!   at your location."*
//! - Agnes Baker 01004: *"\[reaction\] After 1 or more horror is placed on Agnes
//!   Baker: Deal 1 damage to an enemy at your location. (Limit once per
//!   phase.)"*
//! - Unexpected Courage 01093: two wild icons, so it fits any test.
//! - Ward of Protection 01065: *"Fast. Play when you draw a non-weakness
//!   treachery card. Cancel that card's revelation effect. Then, take 1
//!   horror."*

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, WeaknessKind};
use card_dsl::dsl::{
    self, Ability, Effect, EventPattern, EventTiming, HarmKind, HarmPlacedScope,
    InvestigatorTarget, InvestigatorTargetSet,
};
use cards::impls::{
    agnes_baker, beat_cop, unexpected_courage, ward_of_protection, working_a_hunch,
};
use cards::TEST_REGISTRY;
use game_core::assert_event_sequence;
use game_core::engine::{InputKind, OptionTarget, Registries, Responder};
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{
    self, enemy, location, seat, AnyKind, BoardLookup as _, MockRegistry, Seat, TestSession,
    TEST_SCENARIOS,
};

const ROLAND: InvestigatorId = InvestigatorId(1);
const DAISY: InvestigatorId = InvestigatorId(2);
/// A third investigator.
const WENDY: InvestigatorId = InvestigatorId(3);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

/// Probe: *"Revelation - Test \[willpower\] (3)."*, with nothing for either
/// result.
const TEST: &str = "_peril_test";
/// [`TEST`] without peril.
const PLAIN_TEST: &str = "_peril_plain_test";
/// Probe: *"Revelation - Each investigator takes 1 direct horror."*
const HORROR: &str = "_peril_horror";
/// [`HORROR`] without peril.
const PLAIN_HORROR: &str = "_peril_plain_horror";
/// Probe: *"Revelation - Draw the top card of the encounter deck."*
const DRAW: &str = "_peril_draw";
/// [`DRAW`] without peril.
const PLAIN_DRAW: &str = "_peril_plain_draw";
/// Probe: [`TEST`] with surge as well.
const SURGING_TEST: &str = "_peril_surging_test";
/// Probe: [`PLAIN_TEST`] with surge.
const PLAIN_SURGING_TEST: &str = "_peril_plain_surging_test";
/// Probe: [`TEST`] as a weakness, for a player's deck.
const WEAKNESS: &str = "_peril_weakness";
/// [`WEAKNESS`] without peril.
const PLAIN_WEAKNESS: &str = "_peril_plain_weakness";

/// Probe, for a threat area: *"Forced - After horror is placed on you: Gain 1
/// resource."*
const FORCED_GAIN: &str = "_peril_forced_gain";
/// Probe: *"Forced - After horror is placed on you: Test \[willpower\] (3)."*
const FORCED_TEST: &str = "_peril_forced_test";
/// Probe: *"Forced - After horror is placed on you: Draw the top card of the
/// encounter deck."*
const FORCED_DRAW: &str = "_peril_forced_draw";

/// A treachery probe's metadata.
fn treachery(code: &str, surge: bool, peril: bool) -> CardMetadata {
    test_support::test_card_metadata(
        code,
        code,
        CardKind::Treachery {
            surge,
            peril,
            quantity: 1,
        },
    )
}

fn weakness(code: &str, peril: bool) -> CardMetadata {
    CardMetadata {
        weakness: Some(WeaknessKind::Other),
        ..treachery(code, false, peril)
    }
}

fn test_willpower() -> Effect {
    dsl::skill_test(SkillKind::Willpower, 3, None, None)
}

fn test_revelation() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(test_willpower())]
}

fn horror_revelation() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::for_each(
        InvestigatorTargetSet::All,
        dsl::deal_direct_horror(InvestigatorTarget::Each, 1u8),
    ))]
}

fn draw_revelation() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::draw_top_encounter_card())]
}

/// *"Forced - After horror is placed on you: …"*
fn forced_after_horror(effect: Effect) -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::HarmPlaced {
            kind: HarmKind::Horror,
            scope: HarmPlacedScope::YourInvestigator,
        },
        EventTiming::After,
        effect,
    )]
}

/// The probes over the real corpus.
fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(treachery(TEST, false, true))
            .with_abilities(TEST, test_revelation)
            .with_card(treachery(PLAIN_TEST, false, false))
            .with_abilities(PLAIN_TEST, test_revelation)
            .with_card(treachery(HORROR, false, true))
            .with_abilities(HORROR, horror_revelation)
            .with_card(treachery(PLAIN_HORROR, false, false))
            .with_abilities(PLAIN_HORROR, horror_revelation)
            .with_card(treachery(DRAW, false, true))
            .with_abilities(DRAW, draw_revelation)
            .with_card(treachery(PLAIN_DRAW, false, false))
            .with_abilities(PLAIN_DRAW, draw_revelation)
            .with_card(treachery(SURGING_TEST, true, true))
            .with_abilities(SURGING_TEST, test_revelation)
            .with_card(treachery(PLAIN_SURGING_TEST, true, false))
            .with_abilities(PLAIN_SURGING_TEST, test_revelation)
            .with_card(weakness(WEAKNESS, true))
            .with_abilities(WEAKNESS, test_revelation)
            .with_card(weakness(PLAIN_WEAKNESS, false))
            .with_abilities(PLAIN_WEAKNESS, test_revelation)
            .with_card(treachery(FORCED_GAIN, false, false))
            .with_abilities(FORCED_GAIN, || {
                forced_after_horror(dsl::gain_resources(InvestigatorTarget::You, 1))
            })
            .with_card(treachery(FORCED_TEST, false, false))
            .with_abilities(FORCED_TEST, || forced_after_horror(test_willpower()))
            .with_card(treachery(FORCED_DRAW, false, false))
            .with_abilities(FORCED_DRAW, || {
                forced_after_horror(dsl::draw_top_encounter_card())
            })
            .over(&TEST_REGISTRY),
        scenarios: &TEST_SCENARIOS,
    });
    *REGISTRIES
}

/// `investigator` as Agnes Baker, with something to use in every way peril
/// forbids: Beat Cop in play, and Working a Hunch and Unexpected Courage in
/// hand.
fn equipped(investigator: InvestigatorId) -> Seat<AnyKind> {
    seat(investigator.0)
        .at(HERE)
        .as_card(agnes_baker::CODE)
        .in_play([beat_cop::CODE])
        .hand([working_a_hunch::CODE, unexpected_courage::CODE])
        .resources(5)
        .into()
}

/// Roland, with a card to commit and nothing else to use.
fn roland() -> Seat<AnyKind> {
    seat(ROLAND.0)
        .at(HERE)
        .hand([unexpected_courage::CODE])
        .into()
}

/// `seats` at a location with an enemy and clues, with `encounter` the
/// encounter deck, top card first. The caller stages the moment.
fn builder(seats: impl IntoIterator<Item = Seat<AnyKind>>, encounter: &[&str]) -> GameStateBuilder {
    seats
        .into_iter()
        .fold(
            GameStateBuilder::new().with_registries(registries()),
            GameStateBuilder::with_seat,
        )
        .with_location(location(HERE).clues(3))
        .with_enemy(enemy(ENEMY).health(9).at(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .with_encounter_deck(encounter.iter().copied())
}

/// Roland draws the top of `encounter`, on Daisy's turn, with `others` seated
/// after him, Daisy first.
fn roland_draws_beside(
    others: impl IntoIterator<Item = Seat<AnyKind>>,
    encounter: &[&str],
) -> TestSession {
    builder(std::iter::once(roland()).chain(others), encounter)
        .open_turn(DAISY)
        .session()
        .resolve(ROLAND, &dsl::draw_top_encounter_card())
}

/// Roland draws the top of `encounter` in the Mythos phase, with `others`
/// seated after him, Daisy first. No effect encloses the card's, so what the
/// card causes resolves while it does (ADR 0021).
fn roland_draws_in_mythos_beside(
    others: impl IntoIterator<Item = Seat<AnyKind>>,
    encounter: &[&str],
) -> TestSession {
    builder(std::iter::once(roland()).chain(others), encounter)
        .at_encounter_draw([ROLAND])
        .session()
        .confirm()
}

/// Roland draws the top of `encounter` beside an [`equipped`] Daisy, on her
/// turn, so that she may play Working a Hunch.
fn roland_draws_beside_daisy(encounter: &[&str]) -> TestSession {
    roland_draws_beside([equipped(DAISY)], encounter)
}

/// One option offered while an encounter card was resolving.
#[derive(Debug, PartialEq)]
struct Offer {
    /// The innermost card resolving.
    during: CardCode,
    to: InvestigatorId,
    at: OptionTarget,
}

/// Pass every prompt until no drawn encounter card is resolving: what was
/// offered along the way, and the session after.
fn pass_through(mut session: TestSession) -> (Vec<Offer>, TestSession) {
    let mut offers = Vec::new();
    while let Some(during) = session.state().resolving_encounter_card().cloned() {
        let prompt = session.prompt();
        for option in &prompt.options {
            let to = option
                .investigator
                .unwrap_or_else(|| match prompt.responder {
                    Responder::Investigator(id) | Responder::Lead(id) => id,
                    Responder::Several => panic!("{option:?} names nobody"),
                });
            offers.push(Offer {
                during: during.clone(),
                to,
                at: option.target.clone().expect("every option is anchored"),
            });
        }
        session = match prompt.kind {
            InputKind::PickMultiple(_) => session.commit(&[]),
            _ => session.skip(),
        };
    }
    (offers, session)
}

/// Whether `offers` hold one `to` that investigator at `at`.
fn offered(offers: &[Offer], to: InvestigatorId, at: &OptionTarget) -> bool {
    offers.iter().any(|o| o.to == to && o.at == *at)
}

/// Everything offered to `to` in `offers`.
fn offers_to(offers: &[Offer], to: InvestigatorId) -> Vec<&Offer> {
    offers.iter().filter(|o| o.to == to).collect()
}

/// Every one of `uses` is offered to `to`.
#[track_caller]
fn assert_all_offered(offers: &[Offer], to: InvestigatorId, uses: &[OptionTarget]) {
    for at in uses {
        assert!(offered(offers, to, at), "{to:?} at {at:?}: {offers:?}");
    }
}

#[track_caller]
fn assert_nothing_offered(offers: &[Offer], to: InvestigatorId) {
    assert_eq!(offers_to(offers, to), Vec::<&Offer>::new());
}

/// `investigator`'s investigator card, Agnes Baker: where her reaction is
/// offered.
fn agnes(session: &TestSession, investigator: InvestigatorId) -> OptionTarget {
    session.state().investigators[&investigator].card_anchor()
}

/// `investigator`'s Beat Cop, their Working a Hunch as a play, and their
/// Unexpected Courage as a commit: what [`equipped`] can use in a skill test.
fn uses_in_a_test(session: &TestSession, investigator: InvestigatorId) -> [OptionTarget; 3] {
    let hand_card = |hand_index| OptionTarget::HandCard {
        investigator,
        hand_index,
    };
    [
        OptionTarget::CardInstance(session.state().in_play(investigator, beat_cop::CODE)),
        hand_card(0),
        hand_card(1),
    ]
}

/// Beat Cop is a `[fast]` ability, Working a Hunch a Fast event and Unexpected
/// Courage a commit. On a card without peril Daisy is offered all three.
#[test]
fn the_others_are_offered_nothing_in_a_peril_cards_test() {
    let plain = roland_draws_beside_daisy(&[PLAIN_TEST]);
    let uses = uses_in_a_test(&plain, DAISY);
    let (offers, _) = pass_through(plain);
    assert_all_offered(&offers, DAISY, &uses);

    let (offers, _) = pass_through(roland_draws_beside_daisy(&[TEST]));
    assert_nothing_offered(&offers, DAISY);
}

/// Agnes's `[reaction]`, in the hands of an investigator beside the drawer.
#[test]
fn the_others_are_offered_no_reaction_to_what_a_peril_card_does() {
    let plain = roland_draws_in_mythos_beside([equipped(DAISY)], &[PLAIN_HORROR]);
    let reaction = agnes(&plain, DAISY);
    let (offers, _) = pass_through(plain);
    assert_all_offered(&offers, DAISY, &[reaction]);

    let (offers, session) =
        pass_through(roland_draws_in_mythos_beside([equipped(DAISY)], &[HORROR]));
    assert_nothing_offered(&offers, DAISY);
    assert_eq!(session.state().investigators[&DAISY].horror(), 1);
}

/// When an effect draws the peril card, a reaction to what the card did waits
/// for that whole effect (ADR 0021), by when the card has resolved.
#[test]
fn a_reaction_held_until_the_peril_card_has_resolved_is_offered() {
    let (offers, session) = pass_through(roland_draws_beside_daisy(&[HORROR]));
    assert_nothing_offered(&offers, DAISY);
    assert_eq!(session.offered_at(&agnes(&session, DAISY)), 1);
}

/// Peril bars the *other* players: the drawer plays, triggers and commits on
/// their own card.
#[test]
fn the_drawer_is_offered_everything_on_their_own_peril_card() {
    let seats = || [equipped(ROLAND), seat(DAISY.0).at(HERE).into()];
    let session = builder(seats(), &[TEST])
        .open_turn(ROLAND)
        .session()
        .resolve(ROLAND, &dsl::draw_top_encounter_card());
    let uses = uses_in_a_test(&session, ROLAND);
    assert_all_offered(&pass_through(session).0, ROLAND, &uses);

    let session = builder(seats(), &[HORROR])
        .at_encounter_draw([ROLAND])
        .session()
        .confirm();
    let reaction = agnes(&session, ROLAND);
    assert_all_offered(&pass_through(session).0, ROLAND, &[reaction]);
}

/// A window only a barred investigator could use doesn't open, so nobody has to
/// skip it: the first prompt is Roland's own commit.
#[test]
fn a_window_only_the_barred_could_use_does_not_open() {
    let session = roland_draws_beside_daisy(&[PLAIN_TEST]);
    assert_eq!(session.prompt().responder, Responder::Several);

    let session = roland_draws_beside_daisy(&[TEST]);
    assert_eq!(session.prompt().responder, Responder::Investigator(ROLAND));
    session.commit(&[]).assert_at_turn_menu(DAISY);
}

/// `glossary/Ability.md` lists forced abilities apart from triggered ones.
#[test]
fn a_forced_ability_of_a_barred_investigator_resolves() {
    let daisy = seat(DAISY.0)
        .at(HERE)
        .resources(0)
        .threat_area([FORCED_GAIN]);
    let session = roland_draws_in_mythos_beside([daisy.into()], &[HORROR]);
    // The card is discarded last, so the ability resolved while it did.
    assert_event_sequence!(
        session.events(),
        Event::CardRevealed { code, .. } if *code == CardCode::new(HORROR),
        Event::ResourcesGained { investigator, amount: 1, .. } if *investigator == DAISY,
        Event::CardDiscarded { code, .. } if *code == CardCode::new(HORROR),
    );
}

/// *"that investigator's skill test(s)"* are the drawer's. In a test Daisy
/// performs she commits, and so may Wendy, but Daisy still can't trigger Beat
/// Cop.
#[test]
fn a_test_a_barred_investigator_performs_takes_commits() {
    let hand_card = |investigator| OptionTarget::HandCard {
        investigator,
        hand_index: 0,
    };
    for (card, beat_cop_offered) in [(PLAIN_HORROR, true), (HORROR, false)] {
        let daisy = seat(DAISY.0)
            .at(HERE)
            .in_play([beat_cop::CODE])
            .hand([unexpected_courage::CODE])
            .threat_area([FORCED_TEST]);
        let wendy = seat(WENDY.0).at(HERE).hand([unexpected_courage::CODE]);
        let session = roland_draws_in_mythos_beside([daisy.into(), wendy.into()], &[card]);
        let beat_cop = OptionTarget::CardInstance(session.state().in_play(DAISY, beat_cop::CODE));

        let (offers, _) = pass_through(session);
        assert_all_offered(&offers, DAISY, &[hand_card(DAISY)]);
        assert_all_offered(&offers, WENDY, &[hand_card(WENDY)]);
        assert_eq!(
            offered(&offers, DAISY, &beat_cop),
            beat_cop_offered,
            "{card}"
        );
    }
}

/// The peril card is still resolving while the card it drew does.
#[test]
fn the_others_stay_barred_while_a_peril_card_draws_one_without() {
    let plain = roland_draws_beside_daisy(&[PLAIN_DRAW, PLAIN_TEST]);
    let uses = uses_in_a_test(&plain, DAISY);
    assert_all_offered(&pass_through(plain).0, DAISY, &uses);

    let session = roland_draws_beside_daisy(&[DRAW, PLAIN_TEST]);
    assert_eq!(
        session.state().resolving_encounter_card(),
        Some(&CardCode::new(PLAIN_TEST))
    );
    let (offers, session) = pass_through(session);
    assert_nothing_offered(&offers, DAISY);
    session.assert_at_turn_menu(DAISY);
}

/// A card Daisy draws inside Roland's peril card doesn't free her to play Ward
/// of Protection on it.
#[test]
fn a_barred_investigator_is_barred_on_the_card_they_draw_too() {
    let ward = OptionTarget::HandCardByCode {
        investigator: DAISY,
        code: ward_of_protection::CODE,
    };
    for (card, ward_offered) in [(PLAIN_HORROR, true), (HORROR, false)] {
        let daisy = seat(DAISY.0)
            .at(HERE)
            .hand([ward_of_protection::CODE])
            .resources(5)
            .threat_area([FORCED_DRAW]);
        let (offers, session) = pass_through(roland_draws_in_mythos_beside(
            [daisy.into()],
            &[card, PLAIN_TEST],
        ));
        assert_eq!(offered(&offers, DAISY, &ward), ward_offered, "{card}");
        assert!(session.state().encounter_deck.is_empty(), "she drew it");
    }
}

/// Once the peril card has resolved, Daisy's turn menu has her Beat Cop and
/// Working a Hunch again.
#[test]
fn the_others_may_act_once_the_peril_card_has_resolved() {
    let (_, session) = pass_through(roland_draws_beside_daisy(&[TEST]));
    session.assert_at_turn_menu(DAISY);
    let session = session.activate(DAISY, beat_cop::CODE, 1);
    assert_eq!(session.state().enemies[&ENEMY].damage, 1);
    let session = session.play(DAISY, working_a_hunch::CODE);
    assert_eq!(session.state().investigators[&DAISY].clues, 1);
}

/// Each card of a surge has its own keywords, whichever of the two has peril.
#[test]
fn peril_covers_its_own_card_of_a_surge_and_not_the_other() {
    for (encounter, barred, free) in [
        ([SURGING_TEST, PLAIN_TEST], SURGING_TEST, PLAIN_TEST),
        ([PLAIN_SURGING_TEST, TEST], TEST, PLAIN_SURGING_TEST),
    ] {
        let session = roland_draws_beside_daisy(&encounter);
        let uses = uses_in_a_test(&session, DAISY);
        let (barred_offers, free_offers): (Vec<_>, Vec<_>) = pass_through(session)
            .0
            .into_iter()
            .partition(|offer| offer.during == CardCode::new(barred));
        assert!(!barred_offers.is_empty(), "Roland commits to {barred}");
        assert_nothing_offered(&barred_offers, DAISY);
        assert!(free_offers.iter().all(|o| o.during == CardCode::new(free)));
        assert_all_offered(&free_offers, DAISY, &uses);
    }
}

/// A weakness Roland draws from his own deck.
#[test]
fn a_weakness_with_peril_bars_the_others() {
    let draws = |weakness| {
        let roland = seat(ROLAND.0)
            .at(HERE)
            .hand([unexpected_courage::CODE])
            .deck([CardCode::new(weakness), working_a_hunch::CODE]);
        builder([roland.into(), equipped(DAISY)], &[])
            .open_turn(DAISY)
            .session()
            .resolve(ROLAND, &dsl::draw_cards(InvestigatorTarget::You, 1u8))
    };
    let plain = draws(PLAIN_WEAKNESS);
    let uses = uses_in_a_test(&plain, DAISY);
    assert_all_offered(&pass_through(plain).0, DAISY, &uses);

    let (offers, session) = pass_through(draws(WEAKNESS));
    assert!(!offers.is_empty(), "Roland commits to his own test");
    assert_nothing_offered(&offers, DAISY);
    assert_eq!(
        session.state().investigators[&ROLAND].discard,
        [CardCode::new(WEAKNESS)]
    );
}

/// The Mythos phase's draw. It is nobody's turn, so Working a Hunch can't be
/// played whatever is drawn.
#[test]
fn a_peril_card_drawn_in_the_mythos_phase_bars_the_others() {
    let draws = |card| roland_draws_in_mythos_beside([equipped(DAISY)], &[card]);
    let plain = draws(PLAIN_TEST);
    let [beat_cop, _, courage] = uses_in_a_test(&plain, DAISY);
    assert_all_offered(&pass_through(plain).0, DAISY, &[beat_cop.clone(), courage]);

    let (offers, session) = pass_through(draws(TEST));
    assert!(!offers.is_empty(), "Roland commits to his own test");
    assert_nothing_offered(&offers, DAISY);
    // The player window after the draws.
    assert_eq!(session.offered_at(&beat_cop), 1);
}

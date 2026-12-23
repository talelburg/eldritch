//! Integration: Dynamite Blast 01024's `Choose either your
//! location or a connecting location. Deal 3 damage to each enemy and to each
//! investigator at the chosen location.` end-to-end against the real
//! `cards::REGISTRY`.
//!
//! Exercises (a) the location choice — auto when there's one candidate, a
//! suspend/resume `Continuation::Choice` when there are 2+; (b) the area
//! damage over both enemies and investigators at the chosen location (and *not* the other
//! location); (c) self-damage when blasting your own location; (d) the
//! played-event being discarded on *completion* of a suspending `OnPlay`
//! (RR Appendix I step 4) rather than stranded in hand — it rides its
//! `Continuation::PlayFromHand` frame in the meantime.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, EventPattern, EventTiming, InvestigatorTarget};
use cards::impls::{cover_up, dynamite_blast, evidence, guard_dog, hypochondria, roland_banks};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::{self, OptionTarget, Registries, Responder};
use game_core::event::{Event, TraumaKind};
use game_core::scenario::ScenarioEnding;
use game_core::state::{EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{
    self, clues, seat, AnyKind, BoardLookup as _, MockRegistry, Seat, Share, TestSession,
};
use game_core::{assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const HALLWAY: LocationId = LocationId(11);
const ENEMY_A: EnemyId = EnemyId(100);
const ENEMY_B: EnemyId = EnemyId(101);

fn play(state: GameState) -> TestSession {
    TestSession::new(state, TEST_REGISTRIES).play(INV, dynamite_blast::CODE)
}

/// Two connected locations. The controller (Dynamite in hand) and a 3-health
/// enemy sit at `HERE`; a second investigator and a 5-health enemy sit at the
/// connecting `HALLWAY`.
fn board() -> GameState {
    let loc_a = test_support::location(HERE)
        .name("Cellar")
        .connections(vec![HALLWAY]);
    let loc_b = test_support::location(HALLWAY)
        .name("Hallway")
        .connections(vec![HERE]);

    // 3 damage defeats it
    let enemy_a = test_support::enemy(ENEMY_A).at(HERE).health(3);
    // survives, to assert it's untouched
    let enemy_b = test_support::enemy(ENEMY_B).at(HALLWAY).health(5);

    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).hand([dynamite_blast::CODE]))
        .with_seat(seat(2).at(HALLWAY))
        .with_location(loc_a)
        .with_location(loc_b)
        .with_enemy(enemy_a)
        .with_enemy(enemy_b)
        .open_turn(INV)
        .build()
}

#[test]
fn blasts_only_the_chosen_location_then_discards_the_event() {
    // Two candidates (your location + the connection) → suspend.
    let s = play(board());
    assert_eq!(
        (
            s.offered_at(&OptionTarget::Location(HERE)),
            s.offered_at(&OptionTarget::Location(HALLWAY)),
        ),
        (1, 1),
        "2 candidate locations → choice suspends: {:?}",
        s.prompt(),
    );
    // Each option names its location, not the `Debug` form of its id.
    let labels: Vec<_> = s
        .prompt()
        .options
        .iter()
        .map(|o| o.label.as_str())
        .collect();
    assert_eq!(labels, ["Cellar", "Hallway"]);
    // The event has left hand ("commences being played") but isn't discarded yet.
    assert!(
        s.state().investigators[&INV].hand.is_empty(),
        "event left hand"
    );
    assert!(
        s.state().investigators[&INV].discard.is_empty(),
        "not discarded until the effect completes",
    );
    assert_eq!(
        test_support::play_in_progress(s.state()).map(|(_, c)| c.clone()),
        Some(dynamite_blast::CODE),
        "the event is mid-play, held by its frame",
    );

    // Blast the controller's own location.
    let s = s.pick(OptionTarget::Location(HERE));
    s.assert_at_turn_menu(INV);

    // HERE: enemy defeated (3 dmg ≥ 3 health), controller took 3 (self-damage).
    assert!(
        !s.state().enemies.contains_key(&ENEMY_A),
        "enemy at the blasted location was defeated and removed",
    );
    assert_eq!(
        s.state().investigators[&INV].damage(),
        3,
        "the controller blasted its own location and took 3",
    );
    // HALLWAY (not chosen): untouched.
    assert_eq!(
        s.state().enemies[&ENEMY_B].damage,
        0,
        "enemy at HALLWAY untouched"
    );
    assert_eq!(
        s.state().investigators[&INV2].damage(),
        0,
        "investigator at HALLWAY untouched",
    );

    // Discard-on-completion (RR Appendix I step 4): the event is now discarded.
    assert_eq!(
        s.state().investigators[&INV].discard,
        vec![dynamite_blast::CODE],
        "event discarded when its effect completed",
    );
    assert!(
        test_support::play_in_progress(s.state()).is_none(),
        "no play left in progress once the card is placed",
    );
}

#[test]
fn auto_targets_and_discards_when_your_location_is_the_only_candidate() {
    // A single location with no connections → one candidate → auto, no suspend.
    let loc_a = test_support::location(HERE); // no connections
                                              // survives, to assert the 3-damage amount
    let enemy_a = test_support::enemy(ENEMY_A).at(HERE).health(5);

    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).hand([dynamite_blast::CODE]))
        .with_location(loc_a)
        .with_enemy(enemy_a)
        .open_turn(INV)
        .build();

    let s = play(state);
    // Returns to the open-turn menu; the damage assertions below prove the
    // blast resolved fully (a single candidate auto-binds — no target-pick
    // suspend).
    s.assert_at_turn_menu(INV);
    assert_eq!(s.state().enemies[&ENEMY_A].damage, 3, "enemy took 3");
    assert_eq!(
        s.state().investigators[&INV].damage(),
        3,
        "controller took 3"
    );
    assert_eq!(
        s.state().investigators[&INV].discard,
        vec![dynamite_blast::CODE],
        "event discarded",
    );
}

#[test]
fn blast_is_rejected_when_the_controller_has_no_location() {
    // Between locations, there is neither "your location" nor a connecting
    // one to choose, so the empty candidate list rejects the blast.
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).hand([dynamite_blast::CODE]))
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .build();
    assert_eq!(state.investigators[&INV].current_location, None);

    let s = play(state);
    assert_eq!(
        s.expect_rejected(),
        "01024 blast: controller has no location to target",
    );
    // The rejection rolls the play back: the event is still in hand, nothing
    // was discarded, and the session rests at the turn menu.
    s.assert_at_turn_menu(INV);
    assert_eq!(
        s.state().investigators[&INV].hand,
        vec![dynamite_blast::CODE],
        "event back in hand",
    );
    assert!(s.state().investigators[&INV].discard.is_empty());
}

/// The blast's investigator damage is dealt the way an enemy attack's is: a
/// health-bearing asset is offered the soak, rather than absorbing the damage
/// silently.
#[test]
fn blasted_investigator_is_offered_the_soak() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .hand([dynamite_blast::CODE])
                .in_play([guard_dog::CODE]),
        )
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .build();
    let dog = state.in_play(INV, guard_dog::CODE);

    let s = play(state);
    let dog_target = OptionTarget::CardInstance(dog);
    let me = s.state().investigators[&INV].card_anchor();
    assert_eq!((s.offered_at(&dog_target), s.offered_at(&me)), (1, 1));
    assert_eq!(
        s.state().investigators[&INV].damage(),
        0,
        "nothing placed yet"
    );

    // One point on the dog, two on the investigator: the player's split, not
    // the soak-first default.
    let s = s.assign([(dog_target, Share::damage(1)), (me, Share::damage(2))]);
    s.assert_at_turn_menu(INV);
    assert_eq!(s.state().investigators[&INV].damage(), 2);
    let dog_card = s.state().investigators[&INV]
        .cards_in_play
        .iter()
        .find(|c| c.instance_id == dog)
        .expect("Guard Dog still in play");
    assert_eq!(dog_card.accumulated_damage, 1);
}

/// Two investigators share the blast with an enemy, and investigator 2 leads.
/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"these choices are made
/// in player order. Once all necessary choices have been made, the effect
/// resolves simultaneously upon all affected entities."* So the lead assigns
/// first though seated second, the other then sees what the lead has assigned,
/// and nothing is placed on anyone, the enemy included, until both have.
#[test]
fn blasted_investigators_assign_in_player_order_before_anything_is_placed() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .hand([dynamite_blast::CODE])
                .in_play([guard_dog::CODE]),
        )
        .with_seat(seat(2).at(HERE).in_play([guard_dog::CODE]))
        .with_lead(INV2)
        .with_location(test_support::location(HERE))
        .with_enemy(test_support::enemy(ENEMY_A).at(HERE).health(5))
        .open_turn(INV)
        .build();
    let dog = |inv| OptionTarget::CardInstance(state.in_play(inv, guard_dog::CODE));
    let (dog1, dog2) = (dog(INV), dog(INV2));
    let me = |inv| state.investigators[&inv].card_anchor();
    let (me1, me2) = (me(INV), me(INV2));

    let s = play(state);
    assert_eq!(s.prompt().responder, Responder::Investigator(INV2));
    assert_eq!((s.offered_at(&dog2), s.offered_at(&dog1)), (1, 0));
    assert_nothing_placed(&s);

    let s = s.assign([(dog2.clone(), Share::damage(1)), (me2, Share::damage(2))]);
    assert_eq!(s.prompt().responder, Responder::Investigator(INV));
    assert_eq!((s.offered_at(&dog2), s.offered_at(&dog1)), (0, 1));
    assert_nothing_placed(&s);
    let leads: Vec<_> = s
        .state()
        .unplaced_assignments(INV2)
        .map(|a| {
            let soaked: u8 = a.asset_damage.values().sum();
            (a.investigator_damage, soaked)
        })
        .collect();
    assert_eq!(leads, [(2, 1)], "the lead's tokens wait beside their cards");

    let s = s.assign([(dog1, Share::damage(2)), (me1, Share::damage(1))]);
    s.assert_at_turn_menu(INV);
    let on = |inv| s.state().investigators[&inv].damage();
    assert_eq!((on(INV), on(INV2)), (1, 2));
    assert_eq!(s.state().enemies[&ENEMY_A].damage, 3);
}

/// Check that no damage has landed on any enemy, investigator or asset.
#[track_caller]
fn assert_nothing_placed(s: &TestSession) {
    for enemy in s.state().enemies.values() {
        assert_eq!(enemy.damage, 0, "{enemy:?}");
    }
    for inv in s.state().investigators.values() {
        assert_eq!(inv.damage(), 0, "{:?}", inv.id);
        for card in &inv.cards_in_play {
            assert_eq!(card.accumulated_damage, 0, "{card:?}");
        }
    }
}

/// An investigator with no asset to soak with has nothing to choose, so only
/// the other is asked, and the first's damage still waits for the answer.
#[test]
fn a_blasted_investigator_with_nothing_to_soak_with_is_not_asked() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).hand([dynamite_blast::CODE]))
        .with_seat(seat(2).at(HERE).in_play([guard_dog::CODE]))
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .build();
    let me2 = state.investigators[&INV2].card_anchor();

    let s = play(state);
    assert_eq!(s.prompt().responder, Responder::Investigator(INV2));
    assert_nothing_placed(&s);

    let s = s.assign([(me2, Share::damage(3))]);
    s.assert_at_turn_menu(INV);
    let on = |inv| s.state().investigators[&inv].damage();
    assert_eq!((on(INV), on(INV2)), (3, 3));
}

/// One blast kills two enemies and an investigator, and everything it deals is
/// placed before any of them is defeated. The enemies then leave play before
/// the investigator is eliminated, so the dying one engaged with them engages
/// nobody else.
#[test]
fn the_whole_blast_is_placed_before_anything_is_defeated() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).hand([dynamite_blast::CODE]).harm(5, 0))
        .with_seat(seat(2).at(HERE))
        .with_location(test_support::location(HERE))
        .with_enemy(
            test_support::enemy(ENEMY_A)
                .health(3)
                // so its attack of opportunity places nothing
                .attack_damage(0)
                .engaged_with(INV),
        )
        .with_enemy(test_support::enemy(ENEMY_B).at(HERE).health(3))
        .open_turn(INV)
        .build();

    let s = play(state);

    let log: Vec<&str> = s
        .events()
        .iter()
        .filter_map(|e| match e {
            Event::EnemyDamaged { .. } | Event::DamagePlacedOnInvestigator { .. } => Some("placed"),
            Event::EnemyDefeated { .. } => Some("enemy defeated"),
            Event::InvestigatorEliminated { .. } => Some("eliminated"),
            Event::EnemyEngaged { .. } => Some("engaged"),
            _ => None,
        })
        .collect();
    assert_eq!(
        log,
        [
            "placed",
            "placed",
            "placed",
            "placed",
            "enemy defeated",
            "enemy defeated",
            "eliminated",
        ],
    );
}

/// A regression guard: the blast's damage to every enemy at the location lands
/// before Roland's *"After you defeat an enemy"* reaction is offered.
/// `glossary/Effects.md`: *"All aspects of an effect have timing priority over
/// all "after..." triggering conditions that might arise as a consequence of
/// that effect."* The location holds a clue, or the reaction could not
/// discover one and would never be offered (ruling,
/// <https://arkhamdb.com/card/01001>: *"You can only 'discover' a clue if there
/// is a clue on your location."*).
#[test]
fn both_blasted_enemies_take_their_damage_before_rolands_reaction_is_offered() {
    let cellar = test_support::location(HERE).clues(1);
    let enemy_a = test_support::enemy(ENEMY_A).at(HERE).health(3);
    let enemy_b = test_support::enemy(ENEMY_B).at(HERE).health(3);
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(roland_banks::CODE)
                .at(HERE)
                .hand([dynamite_blast::CODE]),
        )
        .with_location(cellar)
        .with_enemy(enemy_a)
        .with_enemy(enemy_b)
        .open_turn(INV)
        .build();
    let rolands_card =
        OptionTarget::CardInstance(state.investigators[&INV].investigator_card.instance_id);

    let s = play(state);

    assert_eq!(s.offered_at(&rolands_card), 1, "{:?}", s.prompt());
    assert!(
        !s.state().enemies.contains_key(&ENEMY_A) && !s.state().enemies.contains_key(&ENEMY_B),
        "both enemies were defeated before the reaction is offered"
    );
}

/// Hypochondria's *"**Forced** - After you take 1 or more damage: Take 1
/// direct horror."* waits until the whole blast has landed, on the other
/// investigator at the location too. `glossary/Effects.md`:
/// *"All aspects of an effect have timing priority over all "after..."
/// triggering conditions that might arise as a consequence of that effect."*
#[test]
fn the_whole_blast_lands_before_hypochondrias_direct_horror() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .hand([dynamite_blast::CODE])
                .threat_area([hypochondria::CODE]),
        )
        .with_seat(seat(2).at(HERE))
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .build();

    let s = play(state);

    s.assert_at_turn_menu(INV);
    assert_eq!(s.state().investigators[&INV].horror(), 1);
    assert_event_sequence!(
        s.events(),
        Event::DamagePlacedOnInvestigator { investigator, amount: 3 } if *investigator == INV,
        Event::DamagePlacedOnInvestigator { investigator, amount: 3 } if *investigator == INV2,
        Event::HorrorPlacedOnInvestigator { investigator, amount: 1 } if *investigator == INV,
    );
}

/// The enemy dies inside the blast's placement, so its defeat is the inner
/// sequence: Roland's *"\[reaction\] After you defeat an enemy"* is offered
/// before Hypochondria's horror lands. `glossary/Nested_Sequences.md`: *"each
/// nested sequence must complete before returning to the sequence that spawned
/// it."*
#[test]
fn rolands_reaction_is_offered_before_hypochondrias_horror_lands() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(roland_banks::CODE)
                .at(HERE)
                .hand([dynamite_blast::CODE])
                .threat_area([hypochondria::CODE]),
        )
        .with_location(test_support::location(HERE).clues(1))
        .with_enemy(test_support::enemy(ENEMY_A).at(HERE).health(3))
        .open_turn(INV)
        .build();
    let roland = state.investigators[&INV].card_anchor();

    let s = play(state);
    assert_eq!(s.offered_at(&roland), 1, "{:?}", s.prompt());
    let me = &s.state().investigators[&INV];
    assert_eq!((me.damage(), me.horror()), (3, 0));

    let s = s.pick(roland);
    s.assert_at_turn_menu(INV);
    let me = &s.state().investigators[&INV];
    assert_eq!((me.clues, me.horror()), (1, 1));
}

/// Two blasted investigators each have Hypochondria, and one deal hits them
/// both, so the two Forced abilities wait on the same moment.
/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"the lead investigator
/// determines the order in which the abilities resolve."*
#[test]
fn the_lead_orders_two_blasted_investigators_hypochondrias() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .hand([dynamite_blast::CODE])
                .threat_area([hypochondria::CODE]),
        )
        .with_seat(seat(2).at(HERE).threat_area([hypochondria::CODE]))
        .with_lead(INV2)
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .build();
    let card = |inv| OptionTarget::CardInstance(state.in_play(inv, hypochondria::CODE));
    let (theirs, the_leads) = (card(INV), card(INV2));

    let s = play(state);
    assert_eq!(s.prompt().responder, Responder::Lead(INV2));
    assert_eq!(s.prompt().options.len(), 2, "{:?}", s.prompt());

    let s = s.pick(theirs).pick(the_leads);
    s.assert_at_turn_menu(INV);
    let order: Vec<InvestigatorId> = s
        .events()
        .iter()
        .filter_map(|e| match e {
            Event::HorrorPlacedOnInvestigator { investigator, .. } => Some(*investigator),
            _ => None,
        })
        .collect();
    assert_eq!(order, [INV, INV2]);
}

// ---------------------------------------------------------------------------
// The defeat: everyone one blast brings to their limit is defeated together.
// ---------------------------------------------------------------------------

const INV3: InvestigatorId = InvestigatorId(3);
const INV4: InvestigatorId = InvestigatorId(4);

/// A probe asset: *"\[reaction\] After you defeat an enemy: Gain 1 resource."*,
/// with no limit.
const AFTER_YOU_DEFEAT: CardCode = CardCode::from_static("_db_after_you_defeat");
/// A probe asset: *"Forced - After an enemy is defeated: Gain 1 resource."*
const AFTER_ANY_DEFEAT: CardCode = CardCode::from_static("_db_after_any_defeat");

/// [`TEST_REGISTRIES`] with the probe assets.
fn probe_registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(AFTER_YOU_DEFEAT.as_str(), || {
                dsl::abilities![dsl::reaction_on_event(
                    EventPattern::EnemyDefeated {
                        by_controller: true,
                        code: None,
                    },
                    EventTiming::After,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .with_abilities(AFTER_ANY_DEFEAT.as_str(), || {
                dsl::abilities![dsl::forced_on_event(
                    EventPattern::EnemyDefeated {
                        by_controller: false,
                        code: None,
                    },
                    EventTiming::After,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .over(TEST_REGISTRIES.cards),
        scenarios: TEST_REGISTRIES.scenarios,
    });
    *REGISTRIES
}

/// `seats` together in one place with two Ghoul Minions 01160, whom a blast
/// there kills, and `clues` clues, in `INV`'s turn. The Ghouls are engaged with
/// nobody, so they make no attack of opportunity against the play.
fn beside_two_ghouls<S: Into<Seat<AnyKind>>>(
    registries: Registries,
    clues: u8,
    seats: impl IntoIterator<Item = S>,
) -> GameStateBuilder {
    let mut builder = GameStateBuilder::new()
        .with_registries(registries)
        .with_location(test_support::location(HERE).clues(clues));
    for seat in seats {
        builder = builder.with_seat(seat);
    }
    for ghoul in [ENEMY_A, ENEMY_B] {
        builder = builder.with_enemy(
            test_support::enemy(ghoul)
                .as_card(codes::GHOUL_MINION)
                .at(HERE),
        );
    }
    builder.open_turn(INV)
}

/// `glossary/Ability.md`: *"Each \[reaction\] ability may be triggered only once
/// each time the specified condition on the ability is met."* Two Ghouls
/// defeated by one blast meet it twice, in one window: the ability is used
/// twice there, and not a third time.
#[test]
fn an_unlimited_reaction_is_used_once_for_each_enemy_one_blast_defeats() {
    let state = beside_two_ghouls(
        probe_registries(),
        0,
        [seat(1)
            .at(HERE)
            .hand([dynamite_blast::CODE])
            .in_play([AFTER_YOU_DEFEAT])],
    )
    .build();
    let reactor = state.card(INV, AFTER_YOU_DEFEAT);

    let s = TestSession::new(state, probe_registries()).play(INV, dynamite_blast::CODE);
    let before = s.state().investigators[&INV].resources;
    // One option, however many times it can be used.
    assert_eq!(s.offered_at(&reactor), 1, "{:?}", s.prompt());
    let s = s.pick(reactor.clone());
    assert_eq!(s.offered_at(&reactor), 1, "{:?}", s.prompt());
    let s = s.pick(reactor);

    s.assert_at_turn_menu(INV);
    assert_eq!(s.state().investigators[&INV].resources, before + 2);
}

/// Both defeats are one moment, so one pass declines them both.
#[test]
fn one_pass_declines_both_of_a_blasts_defeats() {
    let state = beside_two_ghouls(
        probe_registries(),
        0,
        [seat(1)
            .at(HERE)
            .hand([dynamite_blast::CODE])
            .in_play([AFTER_YOU_DEFEAT])],
    )
    .build();

    TestSession::new(state, probe_registries())
        .play(INV, dynamite_blast::CODE)
        .skip()
        .assert_at_turn_menu(INV);
}

/// `glossary/Ability.md`: *"The initiation of a forced ability that has the
/// potential to change the game state is mandatory each time its specified
/// timing point is met."* So a forced ability resolves for each Ghoul.
#[test]
fn a_forced_ability_resolves_once_for_each_enemy_one_blast_defeats() {
    let state = beside_two_ghouls(
        probe_registries(),
        0,
        [seat(1)
            .at(HERE)
            .hand([dynamite_blast::CODE])
            .in_play([AFTER_ANY_DEFEAT])],
    )
    .build();
    let forced = state.card(INV, AFTER_ANY_DEFEAT);

    let s = TestSession::new(state, probe_registries()).play(INV, dynamite_blast::CODE);
    let before = s.state().investigators[&INV].resources;
    let s = s.pick(forced.clone()).pick(forced);

    s.assert_at_turn_menu(INV);
    assert_eq!(s.state().investigators[&INV].resources, before + 2);
}

/// Evidence! 01022, *"Fast. Play after you defeat an enemy."*, answers one of
/// the two Ghouls a blast killed, and its effect is *"Discover 1 clue at your
/// location."* So two copies answer both, and one copy can't: playing it takes
/// it out of hand.
#[test]
fn each_evidence_answers_one_of_the_enemies_one_blast_defeats() {
    for copies in [1, 2] {
        let mut hand = vec![dynamite_blast::CODE];
        hand.extend(vec![evidence::CODE; copies]);
        let state = beside_two_ghouls(
            TEST_REGISTRIES,
            3,
            [seat(1).at(HERE).hand(hand).resources(9)],
        )
        .build();
        let in_hand = OptionTarget::HandCardByCode {
            investigator: INV,
            code: evidence::CODE,
        };

        let mut s = play(state);
        for _ in 0..copies {
            assert_eq!(s.offered_at(&in_hand), 1, "{:?}", s.prompt());
            s = s.pick(in_hand.clone());
        }

        s.assert_at_turn_menu(INV);
        assert_eq!(usize::from(s.state().investigators[&INV].clues), copies);
        // Every copy offered was played, so nothing it could answer was
        // withdrawn.
        assert_no_event!(s.events(), Event::ReactionOptionLapsed { .. });
    }
}

/// Roland's own blast defeats him with the Ghouls.
/// `glossary/Elimination.md`: *"The only manner in which eliminated
/// investigators interact with the game is when establishing "per investigator"
/// values"*, so his *"\[reaction\] After you defeat an enemy"* is not offered.
#[test]
fn an_investigator_defeated_by_their_own_blast_gets_no_reaction_to_it() {
    let state = beside_two_ghouls(
        TEST_REGISTRIES,
        3,
        [seat(1)
            .as_card(roland_banks::CODE)
            .at(HERE)
            .hand([dynamite_blast::CODE, evidence::CODE])
            .harm(6, 0)],
    )
    .with_seat(seat(2))
    .build();

    let s = play(state);

    s.assert_at_turn_menu(INV2);
    assert_event_count!(s.events(), 2, Event::EnemyDefeated { .. });
    assert_event_count!(s.events(), 1, Event::InvestigatorEliminated { .. });
}

/// One blast defeats the lead and the next seat, each engaged with an enemy
/// that survives it. The lead passes once, to the third seat, and each freed
/// enemy can engage only the two still in the game, though at the first freeing
/// the second seat's elimination has not run.
#[test]
fn a_blast_that_defeats_the_lead_and_the_next_seat_leaves_both_to_the_survivors() {
    let tough = |id, with| {
        test_support::enemy(id)
            .health(5)
            // so its attack of opportunity places nothing
            .attack_damage(0)
            .engaged_with(with)
    };
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE))
        .with_seat(seat(1).at(HERE).hand([dynamite_blast::CODE]).harm(5, 0))
        .with_seat(seat(2).at(HERE).harm(5, 0))
        .with_seat(seat(3).at(HERE))
        .with_seat(seat(4).at(HERE))
        .with_enemy(tough(ENEMY_A, INV))
        .with_enemy(tough(ENEMY_B, INV2))
        .open_turn(INV)
        .build();
    let fourth = state.investigators[&INV4].card_anchor();

    let s = play(state);
    s.assert_lead_asked_between(INV3, &[INV3, INV4]);
    let s = s.pick(fourth.clone());
    s.assert_lead_asked_between(INV3, &[INV3, INV4]);
    let s = s.pick(fourth);

    for enemy in [ENEMY_A, ENEMY_B] {
        assert_eq!(s.state().engaged_investigator(enemy), Some(INV4));
    }
    assert_eq!(engine::the_lead(s.state()), Some(INV3));
    assert_no_event!(
        s.events(),
        Event::EnemyEngaged { investigator, .. } if *investigator != INV4
    );
}

/// A blast eliminates everyone, and Roland holds Cover Up 01007, whose
/// *"**Forced** - When the game ends, if there are any clues on Cover Up: You
/// suffer 1 mental trauma."* resolves during his elimination. Everyone is out
/// before it does, and the scenario ends once, after the last elimination.
#[test]
fn a_blast_that_eliminates_everyone_ends_the_scenario_once() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE))
        .with_seat(
            seat(1)
                .as_card(roland_banks::CODE)
                .at(HERE)
                .hand([dynamite_blast::CODE])
                .threat_area([(cover_up::CODE, clues(3))])
                .harm(6, 0),
        )
        .with_seat(seat(2).at(HERE).harm(5, 0))
        .open_turn(INV)
        .build();

    let s = play(state);

    assert_eq!(s.state().ending, Some(ScenarioEnding::NoResolution));
    assert_event_count!(s.events(), 1, Event::AllInvestigatorsEliminated);
    assert_event_sequence!(
        s.events(),
        Event::InvestigatorEliminated { investigator: INV, .. },
        Event::InvestigatorEliminated { investigator: INV2, .. },
        Event::TraumaSuffered { investigator: INV, kind: TraumaKind::Mental, .. },
        Event::CardRemovedFromGame { code, .. } if *code == cover_up::CODE,
        Event::AllInvestigatorsEliminated,
    );
}

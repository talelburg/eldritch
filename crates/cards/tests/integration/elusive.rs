//! Elusive 01050 and its taboo version 01050-t4 end-to-end against the real
//! corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01050):
//!
//! > Fast. Play only during your turn.
//! > Disengage from each enemy engaged with you and move to a revealed location
//! > with no enemies.
//!
//! Rulings (<https://arkhamdb.com/card/01050>):
//!
//! > - Disengaging does not exhaust an enemy.
//! > - You can play Elusive to move to another location even if you're not
//! >   engaged with any enemies.
//! > - You can move to any revealed location with no enemies, not necessarily a
//! >   connecting one.
//! > - You must move when you play Elusive, as it is not a 'may' effect, unless
//! >   there is no legal place to move to or a rule effect forbids movement.
//!
//! Taboo text (`data/arkhamdb-snapshot/taboos.json`, list 010):
//!
//! > This card now reads: "Disengage from each enemy engaged with you and move to
//! > a connecting location with no enemies."

use card_dsl::card_data::CardCode;
use cards::impls::{barricade, beat_cop, elusive, elusive_t4, magnifying_glass, parlor};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{self, PlaySource, TurnAction};
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    CardInPlay, CardInstanceId, EnemyId, FastWindowKind, GameStateBuilder, InvestigationPhaseFrame,
    InvestigationResume, InvestigatorId, LocationId, Owner, Phase, PhaseStep,
};
use game_core::test_support::{enemy, location, seat, StagedEnemy, StagedLocation, TestSession};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

use crate::common::with_attic;

const INV: InvestigatorId = InvestigatorId(1);
/// A second investigator, left behind at `HERE`.
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
/// A revealed location with no enemies, not connected to `HERE`.
const THERE: LocationId = LocationId(11);
/// A revealed location with no enemies, connected to `HERE`.
const NEXT_DOOR: LocationId = LocationId(12);
/// A location that has not been revealed.
const UNREVEALED: LocationId = LocationId(13);
/// A revealed location with an enemy at it.
const OCCUPIED: LocationId = LocationId(14);
/// The Parlor 01115, unrevealed: *"You cannot move into the Parlor."*
const PARLOR: LocationId = LocationId(15);

// Beat Cop (01018): its `[fast]` ability keeps the Enemy phase's player
// window standing.
// Magnifying Glass (01030): a Fast asset, so its owner's window offers it.

/// Playing the first card in `INV`'s hand, for what no turn-menu step covers:
/// whether the menu offers the play, and the handler's own refusal of one it
/// doesn't offer.
const PLAY: TurnAction = TurnAction::PlayCard {
    investigator: INV,
    source: PlaySource::Hand(0),
};

/// `INV` at `HERE` with Elusive in hand and the resources to play it, the
/// given extra locations in play, and `engaged` enemies engaged with `INV`.
fn board(
    locations: impl IntoIterator<Item = StagedLocation>,
    engaged: impl IntoIterator<Item = StagedEnemy>,
) -> GameStateBuilder {
    board_holding(elusive::CODE, location(HERE), locations, engaged)
}

/// [`board`], with `card`, one of Elusive's versions, in hand, and `here` for
/// `HERE`.
fn board_holding(
    card: CardCode,
    here: StagedLocation,
    locations: impl IntoIterator<Item = StagedLocation>,
    engaged: impl IntoIterator<Item = StagedEnemy>,
) -> GameStateBuilder {
    let mut builder = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).hand([card]).resources(2).actions(3))
        .with_location(here);
    for location in locations {
        builder = builder.with_location(location);
    }
    for enemy in engaged {
        builder = builder.with_enemy(enemy.engaged_with(INV));
    }
    builder
}

fn session(builder: GameStateBuilder) -> TestSession {
    builder.open_turn(INV).session()
}

fn location_of(session: &TestSession) -> Option<LocationId> {
    session.state().investigators[&INV].current_location
}

/// `builder` plus the two locations Elusive cannot move to: an unrevealed one,
/// and a revealed one with an (exhausted, so it stays put) unengaged enemy at
/// it.
fn with_non_destinations(builder: GameStateBuilder) -> GameStateBuilder {
    let unrevealed = location(UNREVEALED).unrevealed();
    let lurker = enemy(200).at(OCCUPIED).exhausted();
    builder
        .with_location(unrevealed)
        .with_location(location(OCCUPIED))
        .with_enemy(lurker)
}

fn is_playable(session: &TestSession) -> bool {
    enumerate::legal_actions(session.state(), TEST_REGISTRIES.cards).contains(&PLAY)
}

#[test]
fn both_engaged_enemies_are_disengaged_and_stay_ready() {
    let (a, b) = (EnemyId(100), EnemyId(101));
    let session =
        session(board([location(THERE)], [enemy(a.0), enemy(b.0)])).play(INV, elusive::CODE);

    session.assert_at_turn_menu(INV);
    for id in [a, b] {
        let e = &session.state().enemies[&id];
        assert_eq!(
            session.state().engaged_investigator(e.id),
            None,
            "{id:?} disengaged"
        );
        assert!(
            !e.exhausted,
            "{id:?} still ready: disengaging does not exhaust"
        );
        assert_eq!(e.current_location, Some(HERE), "{id:?} stays behind");
        assert_event!(
            session.events(),
            Event::EnemyDisengaged { enemy, investigator } if *enemy == id && *investigator == INV
        );
    }
    assert_eq!(
        location_of(&session),
        Some(THERE),
        "moved to the lone destination"
    );
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.damage(), 0, "no attack of opportunity");
    assert_eq!(inv.actions_remaining, 3, "a Fast play spends no action");
    assert_eq!(inv.resources, 0, "cost 2 paid");
    assert_eq!(inv.discard, vec![elusive::CODE]);
}

#[test]
fn several_destinations_offer_each_revealed_enemy_free_location_connecting_or_not() {
    // `HERE` connects to `NEXT_DOOR` only; `THERE` does not connect at all.
    let here = location(HERE).connections(vec![NEXT_DOOR]);
    let session = session(with_non_destinations(board(
        [here, location(THERE), location(NEXT_DOOR)],
        [enemy(100)],
    )))
    .play(INV, elusive::CODE);

    assert_eq!(session.offered_at(&OptionTarget::Location(NEXT_DOOR)), 1);
    assert_eq!(
        session.offered_at(&OptionTarget::Location(THERE)),
        1,
        "a non-connecting revealed location is offered too"
    );
    for (ruled_out, why) in [
        (UNREVEALED, "unrevealed"),
        (OCCUPIED, "has an enemy"),
        (HERE, "where you are"),
    ] {
        assert_eq!(
            session.offered_at(&OptionTarget::Location(ruled_out)),
            0,
            "{why}: not offered"
        );
    }

    let session = session.pick(OptionTarget::Location(THERE));
    session.assert_at_turn_menu(INV);
    assert_eq!(location_of(&session), Some(THERE));
}

#[test]
fn with_no_destination_you_stay_and_the_disengaged_enemies_engage_you_again() {
    let (a, b) = (EnemyId(100), EnemyId(101));
    let session = session(with_non_destinations(board([], [enemy(a.0), enemy(b.0)])))
        .play(INV, elusive::CODE);

    session.assert_at_turn_menu(INV);
    assert_eq!(
        location_of(&session),
        Some(HERE),
        "nowhere to move: no move"
    );
    assert_no_event!(session.events(), Event::InvestigatorMoved { .. });
    for id in [a, b] {
        // Disengaged by the card, then re-engaged by the engagement rule once
        // it has resolved: a ready unengaged enemy at your location engages you.
        assert_event_sequence!(
            session.events(),
            Event::EnemyDisengaged { enemy, .. } if *enemy == id,
            Event::EnemyEngaged { enemy, investigator } if *enemy == id && *investigator == INV,
        );
        let e = &session.state().enemies[&id];
        assert_eq!(
            session.state().engaged_investigator(e.id),
            Some(INV),
            "{id:?} engages you again"
        );
        assert!(!e.exhausted, "{id:?} still ready");
    }
    assert_eq!(
        session.state().investigators[&INV].discard,
        vec![elusive::CODE],
        "the card still resolved"
    );
}

#[test]
fn playable_with_no_engaged_enemies_and_moves_you() {
    let session = session(board([location(THERE)], []));
    assert!(is_playable(&session));

    let session = session.play(INV, elusive::CODE);
    session.assert_at_turn_menu(INV);
    assert_eq!(location_of(&session), Some(THERE));
    assert_no_event!(session.events(), Event::EnemyDisengaged { .. });
}

#[test]
fn not_playable_when_it_can_neither_disengage_nor_move() {
    // No enemy engaged with you, and nowhere Elusive could move you: the effect
    // cannot change the game state, so the play is not offered.
    let session = session(with_non_destinations(board([], [])));
    assert!(
        !is_playable(&session),
        "Elusive must not be on the turn menu"
    );
}

/// The option playing investigator 1's Elusive in a Fast window.
const ELUSIVE_IN_HAND: OptionTarget = OptionTarget::HandCard {
    investigator: INV,
    hand_index: 0,
};

/// *"Play only during your turn"*, which the taboo version keeps: in
/// investigator 2's turn-begins window, standing on their Magnifying Glass
/// 01030 (a Fast asset), neither Elusive is offered to investigator 1 even with
/// a destination to move to.
#[test]
fn not_playable_in_another_investigators_turn() {
    for card in [elusive::CODE, elusive_t4::CODE] {
        let here = location(HERE).connections([NEXT_DOOR]);
        let window = board_holding(card.clone(), here, [location(NEXT_DOOR)], [])
            .with_seat(seat(2).at(HERE).hand([magnifying_glass::CODE]).resources(1))
            .with_phase(Phase::Investigation)
            .with_active_investigator(INV2)
            .with_phase_anchor(InvestigationPhaseFrame::at(InvestigationResume::TurnBegins))
            .with_open_window(FastWindowKind::Phase(PhaseStep::TurnPlayerWindow))
            .session();
        let glass = OptionTarget::HandCard {
            investigator: INV2,
            hand_index: 0,
        };
        assert_eq!(window.offered_at(&glass), 1, "{card}: the window stands");
        assert_eq!(
            window.offered_at(&ELUSIVE_IN_HAND),
            0,
            "{card}: it is not investigator 1's turn: {:?}",
            window.prompt(),
        );
        let _ = window.assert_rejects(|s| s.submit_off_menu(&PLAY));
    }
}

/// *"Play only during your turn"*: the Enemy phase is no one's turn. Beat Cop
/// 01018's `[fast]` ability keeps the phase's player window standing. The enemy
/// engaged with investigator 1 is enough for either version to resolve.
#[test]
fn not_playable_in_the_enemy_phase() {
    for card in [elusive::CODE, elusive_t4::CODE] {
        let paused = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(
                seat(1)
                    .at(HERE)
                    .hand([card.clone()])
                    .resources(2)
                    .in_play([beat_cop::CODE]),
            )
            .with_location(location(HERE))
            .with_location(location(THERE))
            .with_enemy(enemy(100).engaged_with(INV))
            .open_turn(INV)
            .session()
            .take(&TurnAction::EndTurn);
        assert_eq!(paused.state().phase, Phase::Enemy);
        assert_eq!(
            paused.offered_at(&ELUSIVE_IN_HAND),
            0,
            "{card}: the Enemy phase window does not offer it: {:?}",
            paused.prompt(),
        );
        let _ = paused.assert_rejects(|s| s.submit_off_menu(&PLAY));
    }
}

#[test]
fn the_move_fires_leave_and_enter_timing() {
    // Barricade 01038 at `HERE`: "Forced - When an investigator leaves attached
    // location: Discard Barricade." The Attic 01113 as the lone destination:
    // "Forced - After you enter the Attic: Take 1 horror."
    let here = location(HERE).attachments([CardInPlay::enter_play(
        barricade::CODE,
        CardInstanceId(900),
        Owner::Investigator(INV),
    )]);
    let (session, attic) = with_attic(session(board([here], [enemy(100)])), &[]);
    let session = session.play(INV, elusive::CODE);

    session.assert_at_turn_menu(INV);
    assert_eq!(location_of(&session), Some(attic));
    assert_event_sequence!(
        session.events(),
        Event::CardDiscarded { code, .. } if *code == barricade::CODE,
        Event::InvestigatorMoved { to, .. } if *to == attic,
    );
    assert!(
        session.state().locations[&HERE].attachments.is_empty(),
        "Barricade discarded on leaving"
    );
    assert_eq!(
        session.state().investigators[&INV].horror(),
        1,
        "the Attic's after-enter Forced resolved"
    );
}

/// The enemy Elusive disengages engages the investigator left behind before
/// the Attic 01113's *"**Forced** - After you enter the Attic: Take 1
/// horror."* resolves. The engagement is the move's ENGAGE step, part of the
/// effect, and `glossary/Effects.md` reads: *"All aspects of an effect have
/// timing priority over all "after..." triggering conditions that might arise
/// as a consequence of that effect."* A second investigator has to stay at
/// `HERE`: with no one left behind, ENGAGE has nobody to engage.
#[test]
fn the_disengaged_enemy_engages_whoever_stays_before_the_attics_horror() {
    let ghoul = EnemyId(100);
    let (session, attic) = with_attic(
        session(board([], [enemy(ghoul.0)]).with_seat(seat(2).at(HERE))),
        &[],
    );
    let session = session.play(INV, elusive::CODE);

    session.assert_at_turn_menu(INV);
    assert_eq!(location_of(&session), Some(attic));
    assert_eq!(session.state().engaged_investigator(ghoul), Some(INV2));
    assert_eq!(session.state().investigators[&INV].horror(), 1);
    assert_event_sequence!(
        session.events(),
        Event::EnemyDisengaged { enemy, investigator } if *enemy == ghoul && *investigator == INV,
        Event::InvestigatorMoved { to, .. } if *to == attic,
        Event::EnemyEngaged { enemy, investigator } if *enemy == ghoul && *investigator == INV2,
        Event::HorrorPlacedOnInvestigator { investigator, amount: 1 } if *investigator == INV,
    );
}

// ---------------------------------------------------------------------------
// The engagement tie when you stay beside another investigator
// ---------------------------------------------------------------------------

/// `INV` (the lead) and `INV2` at `HERE`, the only location, with `engaged`
/// engaged with `INV`: Elusive has *"no legal place to move to"*
/// (<https://arkhamdb.com/card/01050>), so `INV` stays, and each disengaged
/// enemy is ready and unengaged beside both. With no Prey they tie:
/// `glossary/Prey.md`, *"if multiple investigators are tied in meeting these
/// instructions, the lead investigator may decide among them"*.
fn staying_beside_inv2_with(engaged: &[EnemyId]) -> TestSession {
    session(board([], engaged.iter().map(|id| enemy(id.0))).with_seat(seat(2).at(HERE)))
        .play(INV, elusive::CODE)
}

#[test]
fn with_no_destination_beside_another_investigator_the_lead_picks_whom_the_enemy_engages() {
    let ghoul = EnemyId(100);
    let session = staying_beside_inv2_with(&[ghoul]);

    assert_eq!(
        location_of(&session),
        Some(HERE),
        "nowhere to move: no move"
    );
    assert_eq!(session.state().engaged_investigator(ghoul), None);
    session.assert_lead_asked_between(INV, &[INV, INV2]);

    let inv2 = session.state().investigators[&INV2].card_anchor();
    let session = session.pick(inv2);

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().engaged_investigator(ghoul), Some(INV2));
    assert_event!(
        session.events(),
        Event::EnemyEngaged { enemy, investigator } if *enemy == ghoul && *investigator == INV2
    );
}

/// Two enemies disengaged by one play are asked about one after the other, in
/// enemy-id order, each answer engaging its own enemy.
#[test]
fn two_disengaged_enemies_are_asked_about_in_enemy_id_order() {
    let (a, b) = (EnemyId(100), EnemyId(101));
    let session = staying_beside_inv2_with(&[b, a]);
    let inv = session.state().investigators[&INV].card_anchor();
    let inv2 = session.state().investigators[&INV2].card_anchor();

    session.assert_lead_asked_between(INV, &[INV, INV2]);
    let session = session.pick(inv2);
    assert_eq!(
        (
            session.state().engaged_investigator(a),
            session.state().engaged_investigator(b)
        ),
        (Some(INV2), None),
        "the lower enemy id is asked about first"
    );

    session.assert_lead_asked_between(INV, &[INV, INV2]);
    let session = session.pick(inv);

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().engaged_investigator(a), Some(INV2));
    assert_eq!(session.state().engaged_investigator(b), Some(INV));
}

// ---------------------------------------------------------------------------
// The taboo version
// ---------------------------------------------------------------------------

/// The taboo version in hand, and `HERE` connecting to `connections`.
fn taboo_board(
    connections: impl IntoIterator<Item = LocationId>,
    locations: impl IntoIterator<Item = StagedLocation>,
    engaged: impl IntoIterator<Item = StagedEnemy>,
) -> GameStateBuilder {
    let here = location(HERE).connections(connections);
    board_holding(elusive_t4::CODE, here, locations, engaged)
}

/// *"a connecting location with no enemies"*, revealed or not.
#[test]
fn the_taboo_version_offers_only_connecting_enemy_free_locations_revealed_or_not() {
    let session = session(with_non_destinations(taboo_board(
        [NEXT_DOOR, UNREVEALED, OCCUPIED],
        [location(THERE), location(NEXT_DOOR)],
        [enemy(100)],
    )))
    .play(INV, elusive_t4::CODE);

    assert_eq!(
        session.offered_targets(),
        [NEXT_DOOR, UNREVEALED].map(|id| Some(OptionTarget::Location(id))),
        "not THERE, which doesn't connect, nor OCCUPIED, which has an enemy"
    );
    assert_eq!(session.prompt().prompt, "Choose a location to move to");

    let session = session.pick(OptionTarget::Location(UNREVEALED));
    session.assert_at_turn_menu(INV);
    assert_eq!(location_of(&session), Some(UNREVEALED));
    assert!(
        session.state().locations[&UNREVEALED].revealed,
        "moving there revealed it"
    );
}

/// The Parlor 01115's *"You cannot move into the Parlor."* bars it while it is
/// unrevealed, so it is no destination, and `NEXT_DOOR` is the only one.
#[test]
fn the_taboo_version_doesnt_offer_a_connecting_location_a_rule_bars() {
    let builder = taboo_board([PARLOR, NEXT_DOOR], [location(NEXT_DOOR)], [enemy(100)])
        .with_location(location(PARLOR).as_card(parlor::CODE).unrevealed());
    let session = session(builder).play(INV, elusive_t4::CODE);

    session.assert_at_turn_menu(INV);
    assert_eq!(location_of(&session), Some(NEXT_DOOR));
}

/// The list rewrites the effect sentence only, so it is still *"Fast."*
#[test]
fn the_taboo_version_is_still_fast() {
    let session = session(taboo_board(
        [NEXT_DOOR],
        [location(NEXT_DOOR)],
        [enemy(100)],
    ))
    .play(INV, elusive_t4::CODE);

    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.actions_remaining, 3, "a Fast play spends no action");
    assert_eq!(inv.damage(), 0, "no attack of opportunity");
    assert_eq!(inv.resources, 0, "cost 2 paid");
    assert_eq!(inv.discard, [elusive_t4::CODE]);
}

#[test]
fn the_taboo_version_still_disengages_with_nowhere_to_move() {
    // `THERE` is revealed and has no enemies, but doesn't connect.
    let ghoul = EnemyId(100);
    let session =
        session(taboo_board([], [location(THERE)], [enemy(ghoul.0)]).with_seat(seat(2).at(HERE)))
            .play(INV, elusive_t4::CODE);

    assert_eq!(location_of(&session), Some(HERE));
    assert_event!(
        session.events(),
        Event::EnemyDisengaged { enemy, investigator } if *enemy == ghoul && *investigator == INV
    );
    // Ready and unengaged beside both, it may engage either.
    session.assert_lead_asked_between(INV, &[INV, INV2]);
}

#[test]
fn the_taboo_version_is_not_playable_when_it_can_neither_disengage_nor_move() {
    let nowhere = session(taboo_board([], [location(THERE)], []));
    assert!(!is_playable(&nowhere), "THERE doesn't connect");

    let next_door = location(NEXT_DOOR).unrevealed();
    let somewhere = session(taboo_board([NEXT_DOOR], [next_door], []));
    assert!(is_playable(&somewhere), "an unrevealed one is enough");
}

/// Regression for #1083: a connecting location the player can't enter is
/// nowhere to move to, so the play would do nothing and isn't offered. Engaged
/// with an enemy, it can still disengage.
#[test]
fn the_taboo_version_is_not_playable_when_the_only_connecting_location_is_barred() {
    let parlor = || location(PARLOR).as_card(parlor::CODE).unrevealed();
    let board = |engaged: Vec<StagedEnemy>| {
        session(taboo_board([PARLOR], [], engaged).with_location(parlor()))
    };
    assert!(!is_playable(&board(vec![])));
    let _ = board(vec![]).assert_rejects(|s| s.submit_off_menu(&PLAY));
    assert!(is_playable(&board(vec![enemy(100)])));
}

/// Two decks on different lists in one game: investigator 1's printed Elusive
/// reaches any revealed location, and investigator 2's taboo one only those
/// connecting.
#[test]
fn a_printed_elusive_and_a_taboo_one_each_follow_their_own_rule_in_one_game() {
    let here = location(HERE).connections([NEXT_DOOR, UNREVEALED]);
    let builder = with_non_destinations(board_holding(
        elusive::CODE,
        here,
        [location(THERE), location(NEXT_DOOR)],
        [enemy(100)],
    ))
    .with_seat(
        seat(2)
            .at(HERE)
            .hand([elusive_t4::CODE])
            .resources(2)
            .actions(3),
    );
    let printed = session(builder).play(INV, elusive::CODE);
    assert_eq!(
        printed.offered_targets(),
        [THERE, NEXT_DOOR].map(|id| Some(OptionTarget::Location(id)))
    );

    // Investigator 1 goes `THERE`, the ghoul engages investigator 2, and the
    // window their turn opens with offers them theirs.
    let taboo = printed
        .pick(OptionTarget::Location(THERE))
        .take(&TurnAction::EndTurn)
        .pick(OptionTarget::HandCard {
            investigator: INV2,
            hand_index: 0,
        });
    assert_eq!(
        taboo.offered_targets(),
        [NEXT_DOOR, UNREVEALED].map(|id| Some(OptionTarget::Location(id)))
    );
}

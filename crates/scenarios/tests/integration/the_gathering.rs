//! End to end: The Gathering starts its roster at the Study and
//! reaches a resolution; the Attic/Cellar forced-on-enter abilities fire
//! through the real card registry, named as `scenarios::TEST_REGISTRIES` (the
//! real `cards` corpus with the synthetic test cards, plus this crate's
//! scenario modules).

use std::collections::BTreeSet;

use card_dsl::card_data::CardCode;
use cards::codes;
use cards::impls::{
    agnes_baker, attic, barricade, cellar, daisy_walker, lita_chantler, obscuring_fog, parlor,
    roland_banks, skids_otoole,
};
use game_core::action::RosterEntry;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::{self, OptionTarget};
use game_core::event::Event;
use game_core::scenario::ScenarioId;
use game_core::state::{
    CardInPlay, DiscardPile, GameState, GameStateBuilder, InvestigatorId, LocationId, Owner, Phase,
    Status, Zone,
};
use game_core::test_support;
use game_core::test_support::{location, seat, start_keeping_hands, TestSession};
use scenarios::the_gathering;

use crate::common;

const INV: InvestigatorId = InvestigatorId(1);

/// Seat solo Roland (01001, empty deck) and keep his opening hand at the
/// mulligan, leaving him at his first turn menu.
fn setup_and_seat() -> GameState {
    let roster = vec![RosterEntry {
        investigator: roland_banks::CODE,
        deck: vec![],
    }];
    let session = start_keeping_hands(
        &common::gathering_inputs(roster),
        scenarios::TEST_REGISTRIES,
    );
    session.assert_at_turn_menu(INV);
    session.finish().state
}

/// The mulligans are answered before anything is set up, and setup leaves the
/// Act-1 board however many play: the Study revealed with its 2 clues per
/// investigator, everyone in it, and Act 1's 2 clues per investigator to spend.
#[test]
fn the_board_is_set_up_after_the_mulligans_at_every_player_count() {
    let everyone = [
        roland_banks::CODE,
        daisy_walker::CODE,
        skids_otoole::CODE,
        agnes_baker::CODE,
    ];
    for seats in 1..=4u8 {
        let roster = everyone[..usize::from(seats)].iter();
        let inputs = common::gathering_inputs(
            roster
                .map(|code| test_support::roster_entry(code.clone(), vec![]))
                .collect(),
        );

        let opened =
            engine::start_game(&inputs, scenarios::TEST_REGISTRIES).expect("the game starts");
        let state = &opened.state;
        assert_eq!(state.current_mulligan(), Some(INV));
        assert!(state.locations.is_empty() && state.set_aside_cards.is_empty());
        assert!(state.act_deck.is_empty() && state.agenda_deck.is_empty());
        assert!(state.encounter_deck.is_empty());

        let session = start_keeping_hands(&inputs, scenarios::TEST_REGISTRIES);
        let state = session.state();
        assert_eq!(state.locations.len(), 1);
        let study_id = location_id(state, &codes::STUDY);
        let study = &state.locations[&study_id];
        assert!(study.revealed, "the Study is where everyone begins");
        assert_eq!(study.clues, 2 * seats, "2 clues per investigator");
        assert_eq!(state.investigators.len(), usize::from(seats));
        assert!(state
            .investigators
            .values()
            .all(|i| i.current_location == Some(study_id)));
        assert_eq!(
            state.set_aside_cards,
            [
                codes::HALLWAY,
                attic::CODE,
                cellar::CODE,
                parlor::CODE,
                codes::GHOUL_PRIEST,
                lita_chantler::CODE
            ]
        );
        assert_eq!(state.encounter_deck.len(), 26);
        let act = &state.act_deck[0];
        assert_eq!(act.clues_to_advance(state), Some(2 * seats));
        assert_eq!(state.agenda_deck[0].doom_threshold, 3);
        assert!(state.round_position.is_some(), "round 1 has begun");
    }
}

/// The set-aside zone as printed codes, in order.
fn set_aside_codes(state: &GameState) -> Vec<CardCode> {
    state.set_aside_cards.clone()
}

/// Act 2's reverse leaves the Parlor (01115) revealed with Lita Chantler
/// (01117) in play *at* it under nobody's control — lines 1 and 2 of the three
/// it prints.
fn assert_parlor_revealed_with_lita(state: &GameState) {
    let parlor = state
        .locations
        .values()
        .find(|l| l.code == parlor::CODE)
        .expect("Parlor (01115) in play");
    assert!(parlor.revealed, "act 2's reverse reveals the Parlor");
    assert_eq!(
        parlor
            .cards_at_location
            .iter()
            .map(|c| c.code.clone())
            .collect::<Vec<_>>(),
        [lita_chantler::CODE],
        "Lita is put into play in the Parlor, under nobody's control",
    );
}

#[test]
fn drives_act_1_then_act_2_via_round_end_window() {
    let inv = INV;
    let mut state = setup_and_seat();

    // Enough clues to clear act 1 (threshold 2, AdvanceAct) and then act 2
    // (threshold 3) via its round-end objective; a small deck so the upkeep
    // draw doesn't deck out. Act 3 (01110) advances on Ghoul-Priest-defeat —
    // covered by cards/tests/integration/act_advancement.rs — so this test stops at
    // reaching act 3 through the real deck.
    {
        let i = state.investigators.get_mut(&inv).unwrap();
        i.clues = 7;
        i.deck = (0..5)
            .map(|n| CardCode::new(format!("filler{n}")))
            .collect();
    }

    // Act 1: the normal Investigation-phase clue spend. Board builds and the
    // investigator relocates to the Hallway (01112) — the act-2 contributors.
    let session = TestSession::new(state, scenarios::TEST_REGISTRIES)
        .take(&TurnAction::AdvanceAct { investigator: inv });
    session.assert_at_turn_menu(inv);
    let state = session.state();
    assert_eq!(state.act_index, 1, "act 1 advanced to act 2");

    // The board act 1 builds puts the Parlor (01115) into play
    // **unrevealed**, and its unrevealed back reads *"The entrance to the
    // Parlor is blocked by a darkly glowing unfathomable barrier. You cannot
    // move into the Parlor."* — so the Hallway investigator is not offered it,
    // while the Attic and Cellar off the same Hallway stay reachable. Without
    // the barrier an investigator could walk in from round 1 and skip act 2's
    // gate entirely, which is exactly what this act-2 advance is.
    let parlor_id = location_id(state, &parlor::CODE);
    assert!(
        !state.locations[&parlor_id].revealed,
        "the Parlor enters play unrevealed",
    );
    let offered = enumerate::legal_actions(state, scenarios::TEST_REGISTRIES.cards);
    assert!(
        !offered.contains(&TurnAction::Move {
            investigator: inv,
            destination: parlor_id,
        }),
        "the Parlor's barrier is up before act 2 advances; offered {offered:?}",
    );
    for code in [attic::CODE, cellar::CODE] {
        let id = location_id(state, &code);
        assert!(
            offered.contains(&TurnAction::Move {
                investigator: inv,
                destination: id,
            }),
            "{code} is an ordinary Hallway neighbour and stays reachable; \
             offered {offered:?}",
        );
    }

    // End the round: the cascade reaches step 4.6 and opens act 2's round-end
    // window (Hallway investigator holds >= 3 clues). The window is the round
    // end's `when`: it sits in round 1's Upkeep, offering the act's clue spend
    // as a reaction the player may pass.
    let round_end = session.take(&TurnAction::EndTurn);
    assert_eq!(
        round_end.state().round,
        1,
        "the window sits on round 1's end"
    );
    assert_eq!(
        round_end.state().phase,
        Phase::Upkeep,
        "the round ends at the close of Upkeep"
    );
    assert_eq!(
        round_end.offered_at(&OptionTarget::Act),
        1,
        "round end opens the act-2 clue-spend window, got {:?}",
        round_end.prompt(),
    );
    assert!(round_end.prompt().skippable, "a reaction window");

    // Pick the act-advance candidate (the window's sole option): act 2 advances
    // to act 3 via 01109's `When`-RoundEnded group clue-spend. A
    // rejected pick would leave the act where it was.
    let after_spend = round_end.pick(OptionTarget::Act);
    let r = after_spend.state();
    assert_eq!(r.act_index, 2, "act 2 advanced to act 3 (01110)");
    assert_eq!(
        r.act_deck.len(),
        3,
        "act 3 (01110) is the last act, which is what makes it terminal — its \
         resolution point is an effect on its reverse (ADR 0013), reached when \
         the Ghoul-Priest defeat advances it",
    );

    // Act 2's reverse fired on advance: all three of its printed lines
    // ran, so the Parlor (01115) is revealed, Lita Chantler (01117) is in play
    // *at* the Parlor under nobody's control, and the set-aside Ghoul
    // Priest (01116) is in the Hallway (01112) — which makes act 3's "Ghoul
    // Priest defeated" objective reachable in real play.
    assert!(
        set_aside_codes(r).is_empty(),
        "the reverse emptied the set-aside zone, got {:?}",
        set_aside_codes(r),
    );
    let priest = r
        .enemies
        .values()
        .find(|e| e.code == codes::GHOUL_PRIEST)
        .expect("Ghoul Priest (01116) spawned");
    let hallway_id = r
        .locations
        .values()
        .find(|l| l.code == codes::HALLWAY)
        .unwrap()
        .id;
    assert_eq!(
        priest.current_location,
        Some(hallway_id),
        "the Ghoul Priest spawns in the Hallway",
    );
    assert_parlor_revealed_with_lita(r);

    // …and revealing it is what lifts the barrier, which is the whole
    // point of 01109b's *"The barrier blocking passage into the parlor has
    // vanished. Reveal the Parlor."* The Hallway investigator can now move in.
    assert!(
        engine::investigator_can_enter_location(
            r,
            scenarios::TEST_REGISTRIES.cards,
            location_id(r, &parlor::CODE)
        ),
        "the reveal lifts the barrier",
    );
}

/// The id of the in-play location with `code`.
fn location_id(state: &GameState, code: &CardCode) -> LocationId {
    state
        .locations
        .values()
        .find(|l| l.code == *code)
        .unwrap_or_else(|| panic!("location {code} in play"))
        .id
}

/// The investigator's location: a plain room connected to the one entered.
const HERE: LocationId = LocationId(10);
/// The room entered, printed as the Attic or the Cellar.
const ENTERED: LocationId = LocationId(20);

/// `INV` moves from `HERE` into the room printed as `code`: the real Move
/// whose arrival fires the room's `EnteredLocation` forced ability.
fn move_into(code: &CardCode) -> TestSession {
    GameStateBuilder::new()
        .with_registries(scenarios::TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE))
        .with_location(location(HERE).connections([ENTERED]))
        .with_location(location(ENTERED).as_card(code.clone()))
        .open_turn(INV)
        .session()
        .take(&TurnAction::Move {
            investigator: INV,
            destination: ENTERED,
        })
}

/// Attic 01113: *"**Forced** - After you enter the Attic: Take 1 horror."*
#[test]
fn attic_forced_enter_deals_one_horror() {
    let session = move_into(&attic::CODE);
    session.assert_at_turn_menu(INV);
    let investigator = &session.state().investigators[&INV];
    assert_eq!(
        investigator.current_location,
        Some(ENTERED),
        "the Move arrived"
    );
    assert_eq!(
        investigator.horror(),
        1,
        "entering the Attic deals 1 horror to the entering investigator",
    );
}

/// Cellar 01114: *"**Forced** - After you enter the Cellar: Take 1 damage."*
#[test]
fn cellar_forced_enter_deals_one_damage() {
    let session = move_into(&cellar::CODE);
    session.assert_at_turn_menu(INV);
    let investigator = &session.state().investigators[&INV];
    assert_eq!(
        investigator.current_location,
        Some(ENTERED),
        "the Move arrived"
    );
    assert_eq!(
        investigator.damage(),
        1,
        "entering the Cellar deals 1 damage to the entering investigator",
    );
}

/// Solo Roland seated at the Study for real, at his first turn menu, holding
/// the 2 clues act 1 (01108) needs to advance.
fn act_1_ready_to_advance() -> GameState {
    let mut state = setup_and_seat();
    state
        .investigators
        .get_mut(&INV)
        .expect("Roland seated")
        .clues = 2;
    state
}

#[test]
fn advancing_act_1_rebuilds_the_board() {
    let inv = INV;
    let state = act_1_ready_to_advance();

    let session = TestSession::new(state, scenarios::TEST_REGISTRIES)
        .take(&TurnAction::AdvanceAct { investigator: inv });
    session.assert_at_turn_menu(inv);
    let result = session.finish();

    // Board rebuilt: four locations in play, Study gone, set-aside empty.
    let codes: BTreeSet<CardCode> = result
        .state
        .locations
        .values()
        .map(|l| l.code.clone())
        .collect();
    assert_eq!(
        codes,
        BTreeSet::from([codes::HALLWAY, attic::CODE, cellar::CODE, parlor::CODE])
    );
    assert_eq!(
        set_aside_codes(&result.state),
        [codes::GHOUL_PRIEST, lita_chantler::CODE],
        "the Ghoul Priest (Act 2 spawns it) and Lita Chantler (#772) are still \
         set aside",
    );

    // The layout table wired the rooms as they entered: Hallway hub,
    // Attic/Cellar/Parlor spokes. Each id is minted at entry, so this is
    // the first moment any of these connections could exist.
    let id_of = |code: CardCode| {
        result
            .state
            .locations
            .values()
            .find(|l| l.code == code)
            .unwrap_or_else(|| panic!("{code} in play"))
            .id
    };
    let hallway_id = id_of(codes::HALLWAY);
    let mut spokes = [attic::CODE, cellar::CODE, parlor::CODE].map(id_of);
    spokes.sort_unstable();
    let mut hall_conns = result.state.locations[&hallway_id].connections.clone();
    hall_conns.sort_unstable();
    assert_eq!(
        hall_conns,
        spokes.to_vec(),
        "Hallway connects to Attic/Cellar/Parlor",
    );
    for spoke in spokes {
        assert_eq!(
            result.state.locations[&spoke].connections,
            vec![hallway_id],
            "each spoke connects back to the Hallway",
        );
    }

    // Investigator relocated to the Hallway (01112).
    assert_eq!(
        result.state.investigators[&inv].current_location,
        Some(hallway_id)
    );

    // Act cursor moved to Act 2.
    assert_eq!(result.state.act_index, 1);

    // Hallway (01112) was revealed when the investigator was relocated there.
    assert!(
        result.state.locations[&hallway_id].revealed,
        "relocate-to-Hallway reveals it",
    );
}

/// Every location the scenario puts into play, the Study in setup and the rest
/// when act 1 advances, has a cell on the map that no other has.
#[test]
fn every_location_put_into_play_has_a_map_cell_of_its_own() {
    let before = act_1_ready_to_advance();
    let after = TestSession::new(before.clone(), scenarios::TEST_REGISTRIES)
        .take(&TurnAction::AdvanceAct { investigator: INV })
        .finish()
        .state;
    let in_play: BTreeSet<CardCode> = [&before, &after]
        .into_iter()
        .flat_map(|state| state.locations.values().map(|l| l.code.clone()))
        .collect();
    assert_eq!(
        in_play.len(),
        5,
        "the Study and the four rooms: {in_play:?}"
    );

    let id = ScenarioId::new(the_gathering::ID);
    let cells = scenarios::module_for(&id).expect("it is built").map_cells;
    let mut taken = BTreeSet::new();
    for code in &in_play {
        let (_, cell) = cells
            .iter()
            .find(|(placed, _)| placed == code)
            .unwrap_or_else(|| panic!("{code} has no cell"));
        assert!(taken.insert(*cell), "{code} shares {cell:?}");
    }
}

/// **Removing the Study discards what is attached to it, each by its owner**
/// — Trapped 01108's reverse prints *"Remove the Study from the game."*,
/// and `glossary/Leaves_Play.md` makes a card's attachments go with it: *"All
/// attachments on the card are discarded."* Obscuring Fog 01168 drawn in Act 1
/// attaches to the Study; it is the encounter deck's, so it lands in the
/// encounter discard, while a Barricade 01038 its player put there lands in that
/// player's discard (`glossary/Discard_Piles.md`: *"Any time a card is
/// discarded, it is placed faceup on top of its owner's discard pile. Encounter
/// cards are owned by the encounter deck."*).
#[test]
fn removing_the_study_discards_its_attachments_by_owner() {
    let inv = INV;
    let mut state = act_1_ready_to_advance();
    let study = location_id(&state, &codes::STUDY);
    // No seat places a location attachment: attach both to the Study by hand,
    // with ids minted from the state's own counter.
    let fog = state.card_instance_ids.mint();
    let barricade = state.card_instance_ids.mint();
    let attachments = &mut state.locations.get_mut(&study).unwrap().attachments;
    attachments.push(CardInPlay::enter_play(
        obscuring_fog::CODE,
        fog,
        Owner::EncounterDeck,
    ));
    attachments.push(CardInPlay::enter_play(
        barricade::CODE,
        barricade,
        Owner::Investigator(inv),
    ));

    let session = TestSession::new(state, scenarios::TEST_REGISTRIES)
        .take(&TurnAction::AdvanceAct { investigator: inv });
    session.assert_at_turn_menu(inv);
    let result = session.finish();

    assert!(!result.state.locations.contains_key(&study), "Study gone");
    assert_eq!(result.state.encounter_discard, vec![obscuring_fog::CODE]);
    assert_eq!(
        result.state.investigators[&inv].discard,
        vec![barricade::CODE],
    );
    assert_eq!(
        result.state.removed_from_game,
        vec![codes::STUDY],
        "the Study itself is removed from the game",
    );
    let leaving: Vec<&Event> = result
        .events
        .iter()
        .filter(|e| {
            matches!(
                e,
                Event::CardDiscarded { .. } | Event::CardRemovedFromGame { .. }
            )
        })
        .collect();
    assert_eq!(
        leaving,
        [
            &Event::CardRemovedFromGame {
                code: codes::STUDY,
                from: Zone::Location,
            },
            &Event::CardDiscarded {
                code: obscuring_fog::CODE,
                from: Zone::LocationAttachment,
                to: DiscardPile::Encounter,
            },
            &Event::CardDiscarded {
                code: barricade::CODE,
                from: Zone::LocationAttachment,
                to: DiscardPile::Investigator(inv),
            },
        ],
        "the Study's own event, then one per attachment, in order",
    );
}

/// *"Place each investigator in the Hallway."* reaches only the investigators
/// still in the game: one who has resigned has left it, and is not placed back
/// onto the board.
#[test]
fn advancing_act_1_does_not_place_a_resigned_investigator() {
    let mut state = act_1_ready_to_advance();
    let resigned = InvestigatorId(2);
    let mut gone = test_support::test_investigator(resigned.0);
    gone.status = Status::Resigned;
    state.investigators.insert(resigned, gone);
    state.seating.push(resigned);
    // The resigned investigator started the scenario, so Trapped's "2 per
    // investigator" asks 4.
    state.investigators.get_mut(&INV).expect("seated").clues = 4;

    let session = TestSession::new(state, scenarios::TEST_REGISTRIES)
        .take(&TurnAction::AdvanceAct { investigator: INV });
    session.assert_at_turn_menu(INV);
    let state = session.finish().state;

    assert_eq!(state.investigators[&resigned].current_location, None);
    assert!(
        state.investigators[&INV].current_location.is_some(),
        "the investigator still in the game is placed",
    );
}

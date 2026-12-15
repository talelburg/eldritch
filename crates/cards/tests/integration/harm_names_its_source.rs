//! The assign prompt names what is dealing the damage or horror, for every deal
//! that isn't an enemy attack. Each test drives a real card or rule with Beat
//! Cop 01018 in play to take some of the harm, and reads the prompt.
//!
//! An attack's prompt is in `soak_distribution.rs`, and a chaos token's in
//! `crates/scenarios/tests/integration/the_gathering_symbols.rs`.

use cards::impls::{
    ancient_evils, attic, automatic_45, beat_cop, cellar, dynamite_blast, emergency_cache,
    forbidden_knowledge, grasping_hands, medical_texts, rotting_remains, shrivelling,
    ward_of_protection, whats_going_on,
};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::engine::{OptionTarget, Responder};
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, ChaosBag, ChaosToken, EnemyId, GameStateBuilder,
    InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase, SkillKind, UseKind,
};
use game_core::test_support::{
    enemy, location, seat, uses, BoardLookup as _, CardSetup, Seat, TestSession,
};

// Beat Cop 01018: 2 health, 2 sanity.

const INV: InvestigatorId = InvestigatorId(1);
const TEAMMATE: InvestigatorId = InvestigatorId(2);
const ENEMY: EnemyId = EnemyId(100);
const HERE: LocationId = LocationId(10);
const NEXT_DOOR: LocationId = LocationId(20);

/// Investigator `n` at `HERE`, controlling Beat Cop.
fn guarded(n: u32) -> Seat {
    seat(n).at(HERE).in_play([beat_cop::CODE])
}

/// Attic 01113: *"**Forced** - After you enter the Attic: Take 1 horror."*
/// Cellar 01114: *"**Forced** - After you enter the Cellar: Take 1 damage."*
#[test]
fn a_locations_forced_harm_names_the_location() {
    for (code, asked) in [
        (attic::CODE, "Attic: assign 1 horror"),
        (cellar::CODE, "Cellar: assign 1 damage"),
    ] {
        let session = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(guarded(1))
            .with_location(location(HERE).connections([NEXT_DOOR]))
            .with_location(location(NEXT_DOOR).as_card(code))
            .open_turn(INV)
            .session()
            .take(&TurnAction::Move {
                investigator: INV,
                destination: NEXT_DOOR,
            });
        assert_eq!(session.prompt().prompt, asked);
    }
}

/// `seats` at `HERE` on investigator 1's turn, with one 10-health enemy engaged
/// with investigator 1 and a chaos bag holding only `token`.
fn turn(seats: impl IntoIterator<Item = Seat>, token: ChaosToken) -> TestSession {
    seats
        .into_iter()
        .fold(
            GameStateBuilder::new().with_registries(TEST_REGISTRIES),
            GameStateBuilder::with_seat,
        )
        .with_location(location(HERE))
        .with_enemy(enemy(ENEMY).fight(3).health(10).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([token]))
        .open_turn(INV)
        .session()
}

/// Investigator 1 uses the first printed ability of their in-play `code`.
fn activate(session: TestSession, code: &str) -> TestSession {
    let source = AbilitySource::InPlay(session.state().in_play(INV, code));
    session.take(&TurnAction::ActivateAbility {
        investigator: INV,
        source,
        address: AbilityAddress::Printed(0),
    })
}

/// Investigator 1, guarded and holding `hand`, has drawn `treachery` from the
/// encounter deck in the Mythos phase. The chaos bag holds only a -2.
fn drawn(treachery: &str, hand: &[&str]) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(guarded(1).hand(hand.iter().copied()).resources(5))
        .with_seating([INV])
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_agenda_deck([whats_going_on::CODE])
        .with_encounter_deck([treachery])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(-2)]))
        .session()
        .confirm()
}

/// Forbidden Knowledge 01058: *"\[fast\] Exhaust Forbidden Knowledge and take 1
/// horror: Move 1 secret from Forbidden Knowledge to your resource pool, as a
/// resource."*
#[test]
fn a_costs_harm_names_the_card_whose_ability_it_pays_for() {
    let seat = seat(1).at(HERE).in_play([
        (beat_cop::CODE, CardSetup::default()),
        (forbidden_knowledge::CODE, uses(UseKind::Secrets, 4)),
    ]);
    let session = activate(
        turn([seat], ChaosToken::Numeric(0)),
        forbidden_knowledge::CODE,
    );
    assert_eq!(
        session.prompt().prompt,
        "Forbidden Knowledge: assign 1 horror"
    );
}

/// Dynamite Blast 01024: *"Choose either your location or a connecting location.
/// Deal 3 damage to each enemy and to each investigator at the chosen
/// location."* The teammate didn't play it, and it isn't on the board.
#[test]
fn a_played_event_is_named_to_the_teammate_it_harms() {
    let player = seat(1).at(HERE).hand([dynamite_blast::CODE]).resources(5);
    let session = turn([player, guarded(2)], ChaosToken::Numeric(0)).take(&TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::Hand(0),
    });
    let prompt = session.prompt();
    assert_eq!(prompt.responder, Responder::Investigator(TEAMMATE));
    assert_eq!(prompt.prompt, "Dynamite Blast: assign 3 damage");
}

/// Ward of Protection 01065: *"Cancel that card's revelation effect. Then, take
/// 1 horror."* The horror is Ward's, not the cancelled Ancient Evils 01166's.
#[test]
fn a_cancelling_event_is_named_rather_than_the_treachery_it_cancels() {
    let session = drawn(ancient_evils::CODE, &[ward_of_protection::CODE]).pick(
        OptionTarget::HandCardByCode {
            investigator: INV,
            code: CardCode::new(ward_of_protection::CODE),
        },
    );
    assert_eq!(
        session.prompt().prompt,
        "Ward of Protection: assign 1 horror"
    );
}

/// What's Going On?! 01105's reverse: *"The lead investigator must decide
/// (choose one): Either each investigator discards 1 card at random from his or
/// her hand, or the lead investigator takes 2 horror."*
#[test]
fn an_agendas_reverse_names_the_agenda() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        // A card for Upkeep's draw, so no empty-deck horror comes first.
        .with_seat(guarded(1).deck([emergency_cache::CODE]))
        .with_location(location(HERE))
        .open_turn(INV)
        .with_agenda_deck([whats_going_on::CODE])
        .with_agenda_doom(2)
        .session()
        .take(&TurnAction::EndTurn)
        .pick_nth(1);
    assert_eq!(
        session.prompt().prompt,
        "What's Going On?!: assign 2 horror"
    );
}

/// Grasping Hands 01162: *"**Revelation** - Test \[agility\] (3). For each point
/// you fail by, take 1 damage."* Rotting Remains 01163: *"**Revelation** - Test
/// \[willpower\] (3). For each point you fail by, take 1 horror."* A 3 and a -2
/// fail by 2.
#[test]
fn a_failed_tests_harm_names_the_treachery_that_started_it() {
    for (treachery, asked) in [
        (grasping_hands::CODE, "Grasping Hands: assign 2 damage"),
        (rotting_remains::CODE, "Rotting Remains: assign 2 horror"),
    ] {
        let session = drawn(treachery, &[]).commit(&[]);
        assert_eq!(session.prompt().prompt, asked);
    }
}

/// Medical Texts 01035: *"Choose an investigator at your location and test
/// \[intellect\] (2). \[...\] If you fail, deal 1 damage to that
/// investigator."* The teammate is asked, and it is not their test.
#[test]
fn a_failed_tests_harm_to_another_investigator_names_its_card() {
    let reader = seat(1)
        .at(HERE)
        .skill(SkillKind::Intellect, 1)
        .in_play([medical_texts::CODE]);
    let session = turn([reader, guarded(2)], ChaosToken::Numeric(0));
    let teammate = session.state().investigator_card(TEAMMATE);
    let session = activate(session, medical_texts::CODE)
        .pick(teammate)
        .skip()
        .commit(&[])
        .skip();
    let prompt = session.prompt();
    assert_eq!(prompt.responder, Responder::Investigator(TEAMMATE));
    assert_eq!(prompt.prompt, "Medical Texts: assign 1 damage");
}

/// Shrivelling 01060: *"If a \[skull\], \[cultist\], \[tablet\],
/// \[elder_thing\], or \[auto_fail\] symbol is revealed during this attack,
/// take 1 horror."* The clause is the card's, so the token isn't named.
#[test]
fn a_cards_clause_on_a_revealed_symbol_names_the_card() {
    let caster = seat(1).at(HERE).in_play([
        (beat_cop::CODE, CardSetup::default()),
        (shrivelling::CODE, uses(UseKind::Charges, 4)),
    ]);
    let session = activate(turn([caster], ChaosToken::Cultist), shrivelling::CODE);
    let session = session.skip().commit(&[]).skip();
    assert_eq!(session.prompt().prompt, "Shrivelling: assign 1 horror");
}

/// `glossary/Drawing_Cards.md`: *"If an investigator with an empty investigator
/// deck needs to draw a card, that investigator shuffles his or her discard pile
/// back into his or her deck, then draws the card, and upon completion of the
/// entire draw takes one horror."* The horror is the rule's, so the card drawn
/// isn't named.
#[test]
fn an_empty_decks_horror_names_the_empty_deck() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(guarded(1).discard([emergency_cache::CODE]))
        .open_turn(INV)
        .session()
        .take(&TurnAction::Draw { investigator: INV });
    assert_eq!(session.prompt().prompt, "Empty deck: assign 1 horror");
}

/// `glossary/Fight_Action.md`: *"if an investigator fails this test against an
/// enemy that is engaged with another single investigator, the damage of the
/// attack is dealt to the investigator engaged with that enemy."* The prompt
/// names the investigator who failed, with or without a weapon: .45 Automatic
/// 01016 *"deals +1 damage"*.
#[test]
fn a_failed_attacks_damage_names_the_attacker() {
    let board = || {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(
                seat(1)
                    .at(HERE)
                    .in_play([(automatic_45::CODE, uses(UseKind::Ammo, 4))]),
            )
            .with_seat(guarded(2))
            .with_enemy(enemy(ENEMY).fight(9).engaged_with(TEAMMATE))
            .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
            .open_turn(INV)
            .session()
    };
    let basic = board().take(&TurnAction::Fight {
        investigator: INV,
        enemy: ENEMY,
    });
    let armed = activate(board(), automatic_45::CODE);
    for (session, asked) in [
        (
            basic,
            "Test Investigator 1's failed attack: assign 1 damage",
        ),
        (
            armed,
            "Test Investigator 1's failed attack: assign 2 damage",
        ),
    ] {
        let session = session.skip().commit(&[]).skip();
        let prompt = session.prompt();
        assert_eq!(prompt.responder, Responder::Investigator(TEAMMATE));
        assert_eq!(prompt.prompt, asked);
    }
}

//! The modified-value sweep, end to end over all seven collections a
//! modifying card can sit in.
//!
//! Mirrors `activate_ability.rs`.
//!
//! No corpus card declares a non-controller audience yet — the fourteen
//! that will (Lita Chantler 01117, Whippoorwill 02090, Whateley Ruins
//! 02250, The Ritual Begins 01144, …) are card work of their own — so
//! mock cards shaped after them are the only way to exercise the sweep.
//! Each mock below names the printed card it is shaped after.

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, ConstantEffect, EnemyAudience, EnemyConstant, InvestigatorAudience, InvestigatorConstant,
    LocationConstant, Stat,
};
use game_core::assert_event;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::modified_value::{
    self, ContributionSource, ModifiedQuantity, ModifierTarget, ReadContext,
};
use game_core::engine::Registries;
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    CardInPlay, CardInstanceId, ChaosBag, ChaosToken, EnemyId, GameState, GameStateBuilder,
    InvestigatorId, LocationId, Owner, SkillKind,
};
use game_core::test_support::{
    act, agenda, enemy, location, seat, MockRegistry, Seat, TestSession,
};

/// Shaped after Lita Chantler 01117: *"Each investigator at your
/// location gets +1 \[combat\]."* An asset one investigator controls that
/// reaches everyone standing with them.
const LITA: &str = "MOCK-LITA";

/// Shaped after Whateley Ruins 02250: *"Each investigator in Whateley
/// Ruins gets -1 \[willpower\]."* A location card modifying from its own
/// place on the board.
const WHATELEY: &str = "MOCK-WHATELEY";

/// Shaped after Obscuring Fog 01168: *"Attached location gets +2
/// shroud."*
const FOG: &str = "MOCK-FOG";

/// Shaped after Whippoorwill 02090: *"Each investigator at
/// Whippoorwill's location gets -1 \[willpower\], -1 \[intellect\], -1
/// \[combat\], and -1 \[agility\]."* Only the intellect clause is modelled
/// here; one clause is enough to prove the enemy is swept.
const WHIPPOORWILL: &str = "MOCK-WHIPPOORWILL";

/// Shaped after Towering Beasts 02256: *"Attached enemy gets +1 fight
/// and +1 health."* Only the fight clause is modelled.
const TOWERING_BEASTS: &str = "MOCK-TOWERING";

/// Shaped after The Ritual Begins 01144: *"Each enemy gets +1 fight and
/// +1 evade."*
const RITUAL_BEGINS: &str = "MOCK-RITUAL";

/// An act or agenda that modifies nothing: the one showing when a test wants
/// [`RITUAL_BEGINS`] in the deck but not yet current.
const QUIET: &str = "MOCK-QUIET";

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(LITA, || {
                dsl::abilities![dsl::constant(dsl::investigators(
                    InvestigatorAudience::AtSourceLocation,
                    InvestigatorConstant::Modify {
                        stat: Stat::Combat,
                        delta: 1
                    }
                ))]
            })
            .with_abilities(WHATELEY, || {
                dsl::abilities![dsl::constant(dsl::investigators(
                    InvestigatorAudience::AtSourceLocation,
                    InvestigatorConstant::Modify {
                        stat: Stat::Willpower,
                        delta: -1
                    }
                ))]
            })
            .with_abilities(FOG, || {
                dsl::abilities![dsl::constant(ConstantEffect::Location(
                    LocationConstant::Modify {
                        stat: Stat::Shroud,
                        delta: 2
                    }
                ))]
            })
            .with_abilities(WHIPPOORWILL, || {
                dsl::abilities![dsl::constant(dsl::investigators(
                    InvestigatorAudience::AtSourceLocation,
                    InvestigatorConstant::Modify {
                        stat: Stat::Intellect,
                        delta: -1
                    }
                ))]
            })
            .with_abilities(TOWERING_BEASTS, || {
                dsl::abilities![dsl::constant(dsl::enemies(
                    EnemyAudience::Attached,
                    EnemyConstant::Modify {
                        stat: Stat::Fight,
                        delta: 1
                    }
                ))]
            })
            .with_abilities(RITUAL_BEGINS, || {
                dsl::abilities![
                    dsl::constant(dsl::enemies(
                        EnemyAudience::Each,
                        EnemyConstant::Modify {
                            stat: Stat::Fight,
                            delta: 1
                        }
                    )),
                    dsl::constant(dsl::enemies(
                        EnemyAudience::Each,
                        EnemyConstant::Modify {
                            stat: Stat::Evade,
                            delta: 1
                        }
                    )),
                ]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

const ME: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);

/// The instance id of the one card a test places on a location or an enemy:
/// a seat cannot place one there, so its id is named here, and seated cards
/// are minted past it.
const PLACED: CardInstanceId = CardInstanceId(1);

/// Me, at `HERE`.
fn me() -> Seat {
    seat(1).at(HERE)
}

/// A two-investigator board on my open turn: `me` and `teammate`, the Study
/// (`HERE`) and the Hallway (`THERE`), a chaos bag of a single `Numeric(0)`
/// so the token never moves a total.
fn board_of(me: Seat, teammate: Seat) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .open_turn(ME)
        .with_seat(me)
        .with_seat(teammate)
        .with_location(location(HERE))
        .with_location(location(THERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
}

/// [`board_of`] with [`me`], and my teammate wherever `teammate_at` says.
fn board(teammate_at: LocationId) -> GameStateBuilder {
    board_of(me(), seat(2).at(teammate_at))
}

/// `code` entering play as [`PLACED`], owned by `owner`, for a location's
/// or an enemy's own zones.
fn placed(code: &str, owner: Owner) -> CardInPlay {
    CardInPlay::enter_play(CardCode::new(code), PLACED, owner)
}

/// I test `skill` against `difficulty` on `board`, committing nothing; the
/// test resolves back to my turn menu.
fn my_test(board: GameStateBuilder, skill: SkillKind, difficulty: i8) -> TestSession {
    let session = board
        .session()
        .test_skill(ME, skill, difficulty)
        .commit(&[]);
    session.assert_at_turn_menu(ME);
    session
}

// ---- 1. another investigator's cards in play --------------------

/// Lita Chantler's *"Each investigator at your location gets +1
/// \[combat\]"* reaches a teammate. My combat is 3; against difficulty 4
/// the test fails by 1 on my own, and passes with Lita standing next to
/// me.
#[test]
fn a_card_another_investigator_controls_reaches_me() {
    let board = board_of(me(), seat(2).at(HERE).in_play([LITA]));

    let result = my_test(board, SkillKind::Combat, 4);
    assert_event!(
        result.events(),
        Event::SkillTestSucceeded { investigator, margin: 0, .. } if *investigator == ME
    );
}

/// The same card, with its controller standing somewhere else, reaches
/// nobody — the audience is *at your location*, not *everywhere*.
#[test]
fn a_card_another_investigator_controls_elsewhere_does_not_reach_me() {
    let board = board_of(me(), seat(2).at(THERE).in_play([LITA]));

    let result = my_test(board, SkillKind::Combat, 4);
    assert_event!(
        result.events(),
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == ME
    );
}

// ---- 2. a location's own card -----------------------------------

/// Whateley Ruins' *"Each investigator in Whateley Ruins gets -1
/// \[willpower\]"* applies to whoever is standing in it. Willpower 3 − 1
/// against difficulty 3 fails by 1.
#[test]
fn a_modifier_on_a_location_reaches_investigators_in_it() {
    let ruins = location(HERE).code(WHATELEY);
    let result = my_test(board(THERE).with_location(ruins), SkillKind::Willpower, 3);
    assert_event!(
        result.events(),
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == ME
    );
}

/// An investigator at a *different* location is untouched by it.
#[test]
fn a_modifier_on_a_location_does_not_reach_investigators_elsewhere() {
    let ruins = location(THERE).code(WHATELEY);
    let result = my_test(board(THERE).with_location(ruins), SkillKind::Willpower, 3);
    assert_event!(
        result.events(),
        Event::SkillTestSucceeded { investigator, margin: 0, .. } if *investigator == ME
    );
}

// ---- 3. a location's attachments --------------------------------

/// Obscuring Fog's *"Attached location gets +2 shroud"* reaches the
/// location it is attached to, and no other.
#[test]
fn a_modifier_on_a_location_attachment_reaches_that_location() {
    let fogged = location(HERE).attachments([placed(FOG, Owner::EncounterDeck)]);
    let state = board(THERE).with_location(fogged).build();

    assert_eq!(shroud(&state, HERE), 4, "printed 2 + 2 from the attachment");
    assert_eq!(
        shroud(&state, THERE),
        2,
        "an unfogged location is untouched"
    );
}

// ---- 3b. cards put into play at a location ----------------------

/// Lita Chantler put into play *in* a location, controlled by nobody,
/// reaches the investigators standing there — the same audience, resolved
/// against the location she sits in rather than a controller's seat.
/// Combat 3 + 1 against difficulty 4 passes by 0.
#[test]
fn a_card_put_into_play_at_my_location_reaches_me() {
    let parlor = location(HERE).cards_at_location([placed(LITA, Owner::Scenario)]);
    let result = my_test(board(THERE).with_location(parlor), SkillKind::Combat, 4);
    assert_event!(
        result.events(),
        Event::SkillTestSucceeded { investigator, margin: 0, .. } if *investigator == ME
    );
}

/// The same card at another location reaches nobody: the placement's
/// location *is* the source's location, so the audience is bounded by it.
#[test]
fn a_card_put_into_play_at_another_location_does_not_reach_me() {
    let parlor = location(THERE).cards_at_location([placed(LITA, Owner::Scenario)]);
    let result = my_test(board(THERE).with_location(parlor), SkillKind::Combat, 4);
    assert_event!(
        result.events(),
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == ME
    );
}

/// The zone is not the attachment zone. A card *at* a location is not
/// attached to it, so a `LocationConstant` on it — Obscuring Fog's
/// *"Attached location gets +2 shroud"* — does not reach the location it
/// is standing in. `glossary/Attach_To.md` gives attachment its own
/// lifetime and its own audience; being put into play in a place buys
/// neither.
#[test]
fn a_card_put_into_play_at_a_location_is_not_attached_to_it() {
    let fogged = location(HERE).cards_at_location([placed(FOG, Owner::EncounterDeck)]);
    let state = board(THERE).with_location(fogged).build();

    assert_eq!(
        shroud(&state, HERE),
        2,
        "printed 2 — a card at the location is not an attachment on it",
    );
}

// ---- 4. an enemy's own card -------------------------------------

/// Whippoorwill is an *enemy* modifying every investigator at its
/// location. Intellect 3 − 1 against difficulty 3 fails by 1.
#[test]
fn a_modifier_on_an_enemy_reaches_investigators_at_its_location() {
    let bird = enemy(7).code(WHIPPOORWILL).at(HERE);
    let result = my_test(board(THERE).with_enemy(bird), SkillKind::Intellect, 3);
    assert_event!(
        result.events(),
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == ME
    );
}

/// The same enemy at another location leaves me alone.
#[test]
fn a_modifier_on_an_enemy_elsewhere_does_not_reach_me() {
    let bird = enemy(7).code(WHIPPOORWILL).at(THERE);
    let result = my_test(board(THERE).with_enemy(bird), SkillKind::Intellect, 3);
    assert_event!(
        result.events(),
        Event::SkillTestSucceeded { investigator, margin: 0, .. } if *investigator == ME
    );
}

// ---- 5. an enemy's attachments ----------------------------------

/// Towering Beasts' *"Attached enemy gets +1 fight"* reaches the enemy
/// it is attached to. Asked of the query directly; that this value *is*
/// the difficulty of a Fight action against that enemy is driven through
/// a real action below.
#[test]
fn a_modifier_on_an_enemy_attachment_reaches_that_enemy() {
    let brood = enemy(7)
        .at(HERE)
        .attachments([placed(TOWERING_BEASTS, Owner::EncounterDeck)]);
    let state = board(THERE)
        .with_enemy(brood)
        .with_enemy(enemy(8).at(HERE))
        .build();

    assert_eq!(
        fight(&state, EnemyId(7)),
        3,
        "printed 2 + 1 from the attachment"
    );
    assert_eq!(
        fight(&state, EnemyId(8)),
        2,
        "an unattached enemy is untouched"
    );
}

// ---- 6. the current act and agenda -------------------------------

/// The Ritual Begins' *"Each enemy gets +1 fight and +1 evade"* reaches
/// every enemy in play, wherever it stands, from the agenda.
#[test]
fn a_modifier_on_the_current_agenda_reaches_every_enemy() {
    let mut state = board(THERE)
        .with_enemy(enemy(7).at(HERE))
        .with_enemy(enemy(8).at(THERE))
        .with_agenda_deck([agenda(QUIET, 3), agenda(RITUAL_BEGINS, 3)])
        .build();

    assert_eq!(
        fight(&state, EnemyId(7)),
        2,
        "a different agenda is showing"
    );

    state.agenda_index = 1;
    assert_eq!(fight(&state, EnemyId(7)), 3);
    assert_eq!(fight(&state, EnemyId(8)), 3);
    assert_eq!(evade(&state, EnemyId(7)), 3);
}

/// The act is swept on the same footing as the agenda, and only the
/// *current* one of each contributes.
#[test]
fn a_modifier_on_the_current_act_reaches_every_enemy() {
    let mut state = board(THERE)
        .with_enemy(enemy(7).at(HERE))
        .with_act_deck([act(QUIET, 2), act(RITUAL_BEGINS, 2)])
        .build();

    assert_eq!(fight(&state, EnemyId(7)), 2, "a different act is showing");

    state.act_index = 1;
    assert_eq!(fight(&state, EnemyId(7)), 3);
}

/// The AC's read-time property, isolated: the same query over the same
/// board gives two different answers either side of a change to that
/// board, with nothing invalidated, recomputed or re-registered in
/// between. Whippoorwill walks out of the room and the debuff is simply
/// gone at the next read.
#[test]
fn a_modifier_answers_differently_either_side_of_a_board_change() {
    let mut state = board(THERE)
        .with_enemy(enemy(7).code(WHIPPOORWILL).at(HERE))
        .build();

    let intellect = |state: &GameState| {
        modified_value::modified_value(
            state,
            registries().cards,
            ModifierTarget::Investigator(ME),
            ModifiedQuantity::Skill(SkillKind::Intellect),
            ReadContext::OutsideTest,
        )
        .total()
    };

    assert_eq!(intellect(&state), 2, "the enemy is here");
    state.enemies.get_mut(&EnemyId(7)).unwrap().current_location = Some(THERE);
    assert_eq!(intellect(&state), 3, "it left, and nothing had to be told");
    state.enemies.get_mut(&EnemyId(7)).unwrap().current_location = Some(HERE);
    assert_eq!(intellect(&state), 2, "it came back");
}

// ---- an enemy's stats as a test's difficulty ---------------------

/// A Fight action's difficulty **is** the attacked enemy's modified
/// fight value — `glossary/Skill_Tests.md`, "Variable Difficulty
/// Skill Tests", quoted on `DifficultyBasis`.
///
/// Combat 2 against a Ghoul (printed fight 2) succeeds by 0; with The
/// Ritual Begins' *"Each enemy gets +1 fight"* showing, the same attack
/// fails by 1.
#[test]
fn a_modifier_on_an_enemys_fight_raises_a_fight_actions_difficulty() {
    let attack = |ritual: bool| {
        let mut board = board_of(me().skill(SkillKind::Combat, 2), seat(2).at(THERE))
            .with_enemy(enemy(7).at(HERE));
        if ritual {
            board = board.with_agenda_deck([agenda(RITUAL_BEGINS, 3)]);
        }
        let session = board
            .session()
            .take(&TurnAction::Fight {
                investigator: ME,
                enemy: EnemyId(7),
            })
            .commit(&[]);
        session.assert_at_turn_menu(ME);
        session
    };

    let plain = attack(false);
    assert_event!(
        plain.events(),
        Event::SkillTestStarted { difficulty: 2, .. }
    );
    assert_event!(
        plain.events(),
        Event::SkillTestSucceeded { investigator, margin: 0, .. } if *investigator == ME
    );

    let harder = attack(true);
    assert_event!(
        harder.events(),
        Event::SkillTestStarted { difficulty: 3, .. }
    );
    assert_event!(
        harder.events(),
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == ME
    );
}

/// The same for Evade: the difficulty is the enemy's modified evade
/// value. Agility 2 against a Ghoul (printed evade 2) succeeds by 0, and
/// fails by 1 under The Ritual Begins' *"+1 evade"*.
#[test]
fn a_modifier_on_an_enemys_evade_raises_an_evade_actions_difficulty() {
    let dodge = |ritual: bool| {
        let mut board = board_of(me().skill(SkillKind::Agility, 2), seat(2).at(THERE))
            .with_enemy(enemy(7).engaged_with(ME));
        if ritual {
            board = board.with_agenda_deck([agenda(RITUAL_BEGINS, 3)]);
        }
        let session = board
            .session()
            .take(&TurnAction::Evade {
                investigator: ME,
                enemy: EnemyId(7),
            })
            .commit(&[]);
        session.assert_at_turn_menu(ME);
        session
    };

    let plain = dodge(false);
    assert_event!(
        plain.events(),
        Event::SkillTestStarted { difficulty: 2, .. }
    );
    assert_event!(
        plain.events(),
        Event::SkillTestSucceeded { investigator, margin: 0, .. } if *investigator == ME
    );

    let harder = dodge(true);
    assert_event!(
        harder.events(),
        Event::SkillTestStarted { difficulty: 3, .. }
    );
    assert_event!(
        harder.events(),
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == ME
    );
}

/// The difficulty is read at ST.6, not banked at ST.1: an enemy whose
/// fight rises **after** the test started is harder to hit than the test
/// announced. Driven by advancing the agenda deck's index mid-test,
/// which is the smallest stand-in for a card that changes an enemy's
/// fight while a test is in flight.
#[test]
fn a_fights_difficulty_is_re_read_after_the_test_started() {
    let state = board_of(me().skill(SkillKind::Combat, 2), seat(2).at(THERE))
        .with_enemy(enemy(7).at(HERE))
        .with_agenda_deck([agenda(QUIET, 3), agenda(RITUAL_BEGINS, 3)])
        .build();

    // ST.1: announced against the unmodified fight of 2.
    let started = TestSession::new(state, registries()).take(&TurnAction::Fight {
        investigator: ME,
        enemy: EnemyId(7),
    });
    assert_event!(
        started.events(),
        Event::SkillTestStarted { difficulty: 2, .. }
    );

    // The ritual begins while the test is paused at its commit window: no
    // step changes the agenda while a prompt is open.
    let resolved = started
        .edit_state(|state| state.agenda_index = 1)
        .commit(&[])
        .finish();
    assert_event!(
        resolved.events,
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == ME
    );
}

// ---- the breakdown ----------------------------------------------

/// A value with two contributions reads back its base and both, each
/// attributed to the card that produced it.
#[test]
fn a_breakdown_reads_back_its_base_and_every_contribution() {
    let state = board(HERE)
        .with_location(location(HERE).code(WHATELEY))
        // A second copy of the same audience from a wholly different place
        // on the board: a Whippoorwill standing in the ruins.
        .with_enemy(enemy(7).code(WHIPPOORWILL).at(HERE))
        .build();

    let willpower = modified_value::modified_value(
        &state,
        registries().cards,
        ModifierTarget::Investigator(ME),
        ModifiedQuantity::Skill(SkillKind::Willpower),
        ReadContext::OutsideTest,
    );
    assert_eq!(willpower.base, 3, "the printed willpower");
    assert_eq!(willpower.total(), 2, "one of the two touches willpower");
    assert_eq!(willpower.contributions.len(), 1);
    assert_eq!(
        willpower.contributions[0].source,
        ContributionSource::Card {
            code: CardCode::new(WHATELEY),
            instance: None,
        },
        "the location card has no in-play instance of its own",
    );

    let intellect = modified_value::modified_value(
        &state,
        registries().cards,
        ModifierTarget::Investigator(ME),
        ModifiedQuantity::Skill(SkillKind::Intellect),
        ReadContext::OutsideTest,
    );
    assert_eq!(intellect.contributions.len(), 1);
    assert_eq!(
        intellect.contributions[0].source,
        ContributionSource::Card {
            code: CardCode::new(WHIPPOORWILL),
            instance: None,
        },
    );
    assert_eq!(intellect.contributions[0].delta, -1);
}

// ---- helpers ----------------------------------------------------

fn read(state: &GameState, target: ModifierTarget, quantity: ModifiedQuantity) -> i32 {
    modified_value::modified_value(
        state,
        registries().cards,
        target,
        quantity,
        ReadContext::from_state(state),
    )
    .total()
}

fn shroud(state: &GameState, location: LocationId) -> i32 {
    read(
        state,
        ModifierTarget::Location(location),
        ModifiedQuantity::Shroud,
    )
}

fn fight(state: &GameState, enemy: EnemyId) -> i32 {
    read(state, ModifierTarget::Enemy(enemy), ModifiedQuantity::Fight)
}

fn evade(state: &GameState, enemy: EnemyId) -> i32 {
    read(state, ModifierTarget::Enemy(enemy), ModifiedQuantity::Evade)
}

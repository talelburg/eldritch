//! The **grant sweep**: a card's abilities are what it prints *plus*
//! what the board grants it, and a granted ability is addressed by where it is
//! printed.
//!
//! `data/rules-reference/rules/glossary/Gains.md`, verbatim:
//!
//! > If a card gains a characteristic (such as an icon, a trait, a keyword, or
//! > ability text), the card functions as if it possesses the gained
//! > characteristic.
//!
//! > "Gained" characteristics are not considered to be "printed" on the card.
//! > If an ability refers to the printed characteristics of a card, it does not
//! > refer to gained characteristics.
//!
//! Both halves are load-bearing here. The first is why the recipient is the
//! source an activation names — the ability *is* hers. The second is why the
//! sweep reads printed abilities only, and why an
//! [`AbilityAddress::Granted`](game_core::state::AbilityAddress) names the
//! *granter's* clause rather than a position in the recipient's merged list.
//! `docs/adr/0014-a-granted-ability-is-a-constant-effect-swept-off-the-board.md`
//! has the argument.
//!
//! The corpus peer — the Parlor 01115 granting Lita Chantler 01117 her Parley,
//! end to end — is `lita_parley.rs`; these cases are the ones no printed card
//! reaches (a granted grant, a grant conditioned on a "you" the recipient has
//! not got, a granter that leaves play mid-window).

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, CmpOp, Condition, ControlStatus, GrantTarget, InitiatedAbility,
    InvestigatorTarget, LimitScope, Quantity, UsageLimit, UsagePeriod,
};
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::Registries;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilityAddress, AbilitySource, CardInPlay, CardInstanceId, GameState, GameStateBuilder,
    InvestigatorId, LocationId, Owner,
};
use game_core::test_support::{self, seat, BoardLookup as _, MockRegistry, TestSession};
use std::sync::LazyLock;

/// The **granter**: a location whose printed text grants an ability to
/// [`RECIPIENT`] while nobody controls it — the Parlor 01115's shape.
const GRANTER: &str = "GRANTLOC";
/// The **recipient**: an asset put into play at [`HERE`] under nobody's
/// control, printing nothing of its own — the position Lita Chantler 01117
/// holds in the Parlor.
const RECIPIENT: &str = "GRANTREC";
/// A second recipient, used only to prove that a **granted grant** does not
/// apply.
const SECOND_HAND: &str = "GRANTSND";
/// A granter whose grant is gated on a condition that needs a "you" — the case
/// the sweep answers `false` for an uncontrolled recipient.
const NEEDS_YOU: &str = "GRANTYOU";

/// A granter whose granted activation carries a usage limit: Clover Club Lounge
/// 02071's *"(Limit once per game.)"* shape.
const GRANTS_LIMITED: &str = "GRANTLIM";

const MINE: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(1);
const THERE: LocationId = LocationId(2);
/// The instance ids of the two cards [`board`] puts into play at the
/// location. A seat cannot place a card at a location, so the builder does not
/// mint these; they are fixed here, and seated cards are minted past them.
const RECIPIENT_INST: CardInstanceId = CardInstanceId(50);
const SECOND_INST: CardInstanceId = CardInstanceId(51);

/// The one ability every grant in this file hands over: a plain one-action
/// activation that always changes state, so nothing but the grant itself can
/// decide whether it is offered.
fn granted_activation() -> InitiatedAbility {
    dsl::activated(
        1,
        vec![],
        dsl::gain_resources(InvestigatorTarget::Active, 1),
    )
}

/// "While RECIPIENT is not controlled by a player, it gains: <activation>."
fn granter_abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::grant(
        GrantTarget::Card(RECIPIENT.into()),
        dsl::abilities![
            granted_activation(),
            // A **granted grant**. The sweep reads printed abilities only,
            // so this one never reaches SECOND_HAND.
            dsl::constant(dsl::grant(
                GrantTarget::Card(SECOND_HAND.into()),
                dsl::abilities![granted_activation()],
            )),
        ],
    ))
    .with_condition(dsl::control_status(RECIPIENT, ControlStatus::ByNoPlayer))]
}

/// "While you have a clue at your location, RECIPIENT gains: …" — a condition
/// that needs a "you", which an uncontrolled recipient has not got.
fn needs_you_abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::grant(
        GrantTarget::Card(RECIPIENT.into()),
        dsl::abilities![granted_activation()],
    ))
    .with_condition(Condition::Compare {
        quantity: Quantity::CluesAtControllerLocation,
        op: CmpOp::Gt,
        value: 0,
    })]
}

/// "RECIPIENT gains: <activation> (Limit once per game.)"
fn grants_limited_abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::grant(
        GrantTarget::Card(RECIPIENT.into()),
        dsl::abilities![granted_activation().with_usage_limit(UsageLimit {
            count: 1,
            period: UsagePeriod::Game,
            scope: LimitScope::Player,
        })],
    ))]
}

/// The board: the investigator standing at [`HERE`], whose location card is
/// `granter_code`, with the recipient and a second card put into play there
/// under nobody's control.
fn board(granter_code: &str) -> GameState {
    board_with_clues(granter_code, 0)
}

/// [`board`] with `clues` clues on [`HERE`].
fn board_with_clues(granter_code: &str, clues: u8) -> GameState {
    let here = test_support::location(HERE)
        .code(granter_code)
        .clues(clues)
        .cards_at_location([
            CardInPlay::enter_play(CardCode::new(RECIPIENT), RECIPIENT_INST, Owner::Scenario),
            CardInPlay::enter_play(CardCode::new(SECOND_HAND), SECOND_INST, Owner::Scenario),
        ]);
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE))
        .with_location(here)
        .with_location(test_support::location(THERE))
        .open_turn(MINE)
        .build()
}

/// The address the grant lands at: the granter's ability 0, sub-ability 0.
fn granted_address() -> AbilityAddress {
    AbilityAddress::Granted {
        granter: CardCode::new(GRANTER),
        ability: 0,
        sub: 0,
    }
}

fn activation(instance: CardInstanceId, address: AbilityAddress) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator: MINE,
        source: AbilitySource::InPlay(instance),
        address,
    }
}

// ---- the sweep -------------------------------------------------------

/// This module's mock, built once on first use.
fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        // `TEST_INV`'s metadata rides `build`'s base, `TEST_REGISTRY`.
        cards: MockRegistry::new()
            .with_abilities(GRANTER, granter_abilities)
            .with_abilities(NEEDS_YOU, needs_you_abilities)
            .with_abilities(GRANTS_LIMITED, grants_limited_abilities)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// The recipient prints nothing at all, and is offered the granted activation
/// anyway. *"the card functions as if it possesses the gained characteristic"*
/// — so the ability is hers, and the source the menu names is her instance.
#[test]
fn a_granted_ability_is_offered_on_its_recipient() {
    let state = board(GRANTER);
    assert!(
        enumerate::legal_actions(&state, registries().cards)
            .contains(&activation(RECIPIENT_INST, granted_address())),
        "the granted activation is offered on the recipient, got {:?}",
        enumerate::legal_actions(&state, registries().cards),
    );
}

/// Uses are counted by printed index, which a granted ability has not got. So a
/// limit on one is refused rather than ignored.
#[test]
fn a_granted_ability_with_a_usage_limit_is_refused() {
    let state = board(GRANTS_LIMITED);
    let action = activation(
        RECIPIENT_INST,
        AbilityAddress::Granted {
            granter: CardCode::new(GRANTS_LIMITED),
            ability: 0,
            sub: 0,
        },
    );
    assert!(!enumerate::legal_actions(&state, registries().cards).contains(&action));
    let reason =
        TestSession::new(state, registries()).assert_rejects(|s| s.submit_off_menu(&action));
    assert!(
        reason.contains("usage limit") && reason.contains("not supported yet"),
        "the reason should name the limit and say it is not supported yet, got: {reason}",
    );
}

/// The same board with the condition flipped: a player controls the recipient,
/// so *"while … not controlled by a player"* no longer holds and the grant
/// lapses. The recipient is still in play and still reachable — only the grant
/// is gone.
#[test]
fn a_grant_vanishes_when_its_condition_stops_holding() {
    let mut state = board(GRANTER);
    // Move the recipient into the investigator's play area: now a player
    // controls her, and the grant's condition is false.
    let card = state
        .locations
        .get_mut(&HERE)
        .expect("HERE is on the board")
        .cards_at_location
        .remove(0);
    state
        .investigators
        .get_mut(&MINE)
        .expect("investigator present")
        .cards_in_play
        .push(card);

    assert!(
        !enumerate::legal_actions(&state, registries().cards)
            .contains(&activation(RECIPIENT_INST, granted_address())),
        "the grant lapses once a player controls the recipient, got {:?}",
        enumerate::legal_actions(&state, registries().cards),
    );
}

/// **A grant cannot be granted.** The sweep calls the *printed* lookup, not the
/// merged one, so the grant sitting inside the granter's own granted
/// list never reaches the board. That is what leaves the addressing with a
/// vector that is a pure function of `(code, side)` — and the whole reason
/// there is no fixed point to iterate to.
#[test]
fn a_granted_grant_does_not_apply() {
    let state = board(GRANTER);
    let offered = enumerate::legal_actions(&state, registries().cards);
    assert!(
        !offered.iter().any(|action| matches!(
            action,
            TurnAction::ActivateAbility {
                source: AbilitySource::InPlay(inst),
                ..
            } if *inst == SECOND_INST
        )),
        "the second-hand recipient is granted nothing, got {offered:?}",
    );
}

/// **Who "you" is for a source with no controller.** The sweep evaluates a
/// grant's condition against the *recipient's* controller, and a card put into
/// play at a location has none. A condition that needs a "you" therefore does
/// not hold — it is not silently treated as true, and it does not borrow some
/// other investigator's seat.
#[test]
fn a_condition_needing_a_you_does_not_hold_for_an_uncontrolled_recipient() {
    // A clue on the location, so the condition *would* hold for anybody who
    // had a "you" there.
    let state = board_with_clues(NEEDS_YOU, 3);

    let address = AbilityAddress::Granted {
        granter: CardCode::new(NEEDS_YOU),
        ability: 0,
        sub: 0,
    };
    assert!(
        !enumerate::legal_actions(&state, registries().cards)
            .contains(&activation(RECIPIENT_INST, address)),
        "a condition needing a controller does not hold on an uncontrolled recipient, got {:?}",
        enumerate::legal_actions(&state, registries().cards),
    );
}

// ---- addressing across a suspension ----------------------------------

/// A candidate minted while the grant applied and fired after the granter left
/// play resolves to nothing, and the activation is **rejected** rather than
/// firing whatever now sits at that position. The granter here is the location
/// itself, so "left play" is the investigator walking away from it.
#[test]
fn a_granted_address_resolves_to_nothing_once_the_granter_is_gone() {
    let mut state = board(GRANTER);
    let minted = activation(RECIPIENT_INST, granted_address());
    assert!(
        enumerate::legal_actions(&state, registries().cards).contains(&minted),
        "precondition: the activation is live before the granter goes",
    );

    // The granting location stops granting: its printed text is replaced by a
    // code the probe registry implements nothing for.
    state
        .locations
        .get_mut(&HERE)
        .expect("HERE is on the board")
        .code = CardCode::new("GRANTNIL");

    // The menu no longer offers it, so the stale candidate is submitted
    // straight to the handler, as a client still holding it would.
    let session = TestSession::new(state, registries()).submit_off_menu(&minted);
    // A stale granted address must reject.
    let _ = session.expect_rejected();
}

/// The same shape with the *condition* flipping rather than the granter
/// leaving: a candidate minted against an uncontrolled recipient lapses once
/// somebody controls her, rather than firing the wrong ability. This is the
/// hazard `AbilityAddress` exists for — with a merged index, position 0 on the
/// recipient would name one ability at scan time and another at resolve time.
#[test]
fn a_granted_address_lapses_when_the_condition_flips_mid_window() {
    let mut state = board(GRANTER);
    let minted = activation(RECIPIENT_INST, granted_address());
    assert!(
        enumerate::legal_actions(&state, registries().cards).contains(&minted),
        "precondition: the activation is live while nobody controls the recipient",
    );

    let card = state
        .locations
        .get_mut(&HERE)
        .expect("HERE is on the board")
        .cards_at_location
        .remove(0);
    state
        .investigators
        .get_mut(&MINE)
        .expect("investigator present")
        .cards_in_play
        .push(card);

    // The menu no longer offers it, so the stale candidate is submitted
    // straight to the handler, as a client still holding it would.
    let session = TestSession::new(state, registries()).submit_off_menu(&minted);
    // An address whose grant no longer applies must reject.
    let _ = session.expect_rejected();
}

/// **A grant reaches only the card it names.** The granter grants to
/// `RECIPIENT` by code, and an investigator standing somewhere else is offered
/// nothing — the recipient is reachable through the co-location bullet, and
/// that bullet is what the grant rides in on.
#[test]
fn a_grant_is_not_offered_to_an_investigator_elsewhere() {
    let mut state = board(GRANTER);
    state
        .investigators
        .get_mut(&MINE)
        .expect("investigator present")
        .current_location = Some(THERE);
    assert!(
        !enumerate::legal_actions(&state, registries().cards)
            .contains(&activation(RECIPIENT_INST, granted_address())),
        "an investigator elsewhere cannot reach the recipient, got {:?}",
        enumerate::legal_actions(&state, registries().cards),
    );
}

// ---- a grant printed on a back side ------------------------------------

/// A granter whose grant is printed on its **back**: a location that grants
/// [`RECIPIENT`] an ability while it is unrevealed, and prints no front at
/// all. Museum Halls 02127's back has the shape, granting to a different
/// card: *"Museum Entrance gains: …"*.
const BACK_GRANTER: &str = "GRANTBCK";

/// "RECIPIENT gains: <activation>." — printed on [`BACK_GRANTER`]'s back.
fn back_granter_abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::grant(
        GrantTarget::Card(RECIPIENT.into()),
        dsl::abilities![granted_activation()],
    ))]
}

/// This module's mock with [`BACK_GRANTER`]'s back registered and no front.
fn back_side_registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_back_abilities(BACK_GRANTER, back_granter_abilities)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// **A grant printed on a back side applies while that side is in effect.** A
/// location's back is in effect while it is unrevealed, so the granted
/// activation is on the recipient's controller's turn menu while the granter
/// is face down, and gone once entering the granter reveals it, since its
/// front prints nothing.
///
/// The recipient sits in the investigator's play area, where she can reach
/// it from anywhere, so the move changes nothing about reach: only the
/// granter's side changes.
#[test]
fn a_grant_on_an_unrevealed_locations_back_applies_until_it_is_revealed() {
    let cards = back_side_registries().cards;
    let state = GameStateBuilder::new()
        .with_registries(back_side_registries())
        .with_seat(seat(1).at(HERE).in_play([RECIPIENT]))
        .with_location(test_support::location(HERE).connections([THERE]))
        .with_location(
            test_support::location(THERE)
                .code(BACK_GRANTER)
                .unrevealed()
                .connections([HERE]),
        )
        .open_turn(MINE)
        .build();
    let recipient = state.in_play(MINE, RECIPIENT);
    let back_granted = activation(
        recipient,
        AbilityAddress::Granted {
            granter: CardCode::new(BACK_GRANTER),
            ability: 0,
            sub: 0,
        },
    );
    assert!(
        enumerate::legal_actions(&state, cards).contains(&back_granted),
        "the unrevealed granter's back grants the activation, got {:?}",
        enumerate::legal_actions(&state, cards),
    );

    let session = TestSession::new(state, back_side_registries()).take(&TurnAction::Move {
        investigator: MINE,
        destination: THERE,
    });
    assert!(
        session.state().location(THERE).revealed,
        "precondition: entering the granter reveals it",
    );
    assert!(
        !enumerate::legal_actions(session.state(), cards).contains(&back_granted),
        "the revealed granter's front grants nothing, got {:?}",
        enumerate::legal_actions(session.state(), cards),
    );
}

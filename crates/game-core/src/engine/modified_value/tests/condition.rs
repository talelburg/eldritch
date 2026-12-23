//! A constant's [condition](card_dsl::dsl::ConstantAbility::condition): when it
//! is read, who "you" is in it, and which card "this card" is.

use card_dsl::dsl::{CmpOp, ConstantAbility};

use super::*;
use crate::test_support::horror;

const HERE: LocationId = LocationId(10);
const ID: InvestigatorId = InvestigatorId(1);
const NEIGHBOUR: InvestigatorId = InvestigatorId(2);
const ENEMY: EnemyId = EnemyId(7);

/// The native condition that reads a modified value: "your \[intellect\] is 5
/// or higher".
const INTELLECT_5: &str = "test:intellect-5";
/// The native condition "you have a clue".
const YOU_HAVE_A_CLUE: &str = "test:you-have-a-clue";

fn at_least_one(quantity: Quantity) -> Condition {
    Condition::Compare {
        quantity,
        op: CmpOp::Ge,
        value: 1,
    }
}

/// "+1 fight" on each enemy.
fn each_enemy_plus_1_fight() -> Effect {
    dsl::modify_for(
        ModifierAudience::EachEnemy,
        Stat::Fight,
        1,
        ModifierScope::WhileInPlay,
    )
}

/// The probes whose constant carries a condition, layered into
/// [`mock_registry`].
pub(super) fn with_condition_probes(registry: MockRegistry) -> MockRegistry {
    with_conditional_grant_probes(registry)
        .with_native_condition(INTELLECT_5, |state, cards, ctx| {
            modified_value(
                state,
                cards,
                ModifierTarget::Investigator(ctx.controller),
                ModifiedQuantity::Skill(SkillKind::Intellect),
                ReadContext::from_state(state),
            )
            .total()
                >= 5
        })
        .with_native_condition(YOU_HAVE_A_CLUE, |state, _, ctx| {
            state.investigators[&ctx.controller].clues >= 1
        })
        // "While there is a clue at your location, you get +1 [willpower]."
        .with_abilities("willpower-plus-1-while-clue-here", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Willpower,
                1,
                ModifierScope::WhileInPlay
            ))
            .with_condition(at_least_one(Quantity::CluesAtControllerLocation))]
        })
        // "While your [intellect] is 5 or higher, you get +1 [willpower]."
        .with_abilities("willpower-plus-1-while-intellect-5", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Willpower,
                1,
                ModifierScope::WhileInPlay
            ))
            .with_condition(dsl::native_condition(INTELLECT_5))]
        })
        // "Each investigator at your location gets +1 [combat]", for each who
        // has a clue.
        .with_abilities("combat-plus-1-here-while-you-have-a-clue", || {
            dsl::abilities![dsl::constant(dsl::modify_for(
                ModifierAudience::EachInvestigatorAtSourceLocation,
                Stat::Combat,
                1,
                ModifierScope::WhileInPlay,
            ))
            .with_condition(dsl::native_condition(YOU_HAVE_A_CLUE))]
        })
        .with_abilities("enemy-fight-plus-1-while-clue-here", || {
            dsl::abilities![dsl::constant(each_enemy_plus_1_fight())
                .with_condition(at_least_one(Quantity::CluesAtControllerLocation))]
        })
        .with_abilities("enemy-fight-plus-1-while-investigating", || {
            dsl::abilities![dsl::constant(each_enemy_plus_1_fight())
                .with_condition(Condition::SkillTestKind(SkillTestKind::Investigate))]
        })
}

/// The probes that put a condition on a grant, on a constant inside one, and on
/// a blank.
fn with_conditional_grant_probes(registry: MockRegistry) -> MockRegistry {
    registry
        .with_abilities("grants-combat-while-investigating", || {
            dsl::abilities![dsl::constant(dsl::grant(
                GrantTarget::Card("grant-recipient".into()),
                dsl::abilities![plus_1_combat_constant()],
            ))
            .with_condition(Condition::SkillTestKind(SkillTestKind::Investigate))]
        })
        // "While there is horror on this card, `grant-recipient` gains: …"
        .with_abilities("grants-combat-while-horror-on-it", || {
            dsl::abilities![dsl::constant(dsl::grant(
                GrantTarget::Card("grant-recipient".into()),
                dsl::abilities![plus_1_combat_constant()],
            ))
            .with_condition(at_least_one(Quantity::HorrorOnSource))]
        })
        // "`grant-recipient` gains: 'While there is horror on this card, …'"
        .with_abilities("grants-a-while-horror-on-it-combat", || {
            dsl::abilities![dsl::constant(dsl::grant(
                GrantTarget::Card("grant-recipient".into()),
                dsl::abilities![
                    plus_1_combat_constant().with_condition(at_least_one(Quantity::HorrorOnSource))
                ],
            ))]
        })
        // Blanks each investigator here who has a clue.
        .with_abilities("blanks-here-while-you-have-a-clue", || {
            dsl::abilities![dsl::constant(Effect::BlankText {
                target: BlankTarget::InvestigatorsAtThisLocation,
            })
            .with_condition(dsl::native_condition(YOU_HAVE_A_CLUE))]
        })
}

/// *"You get +1 \[combat\]."*
fn plus_1_combat_constant() -> ConstantAbility {
    dsl::constant(dsl::modify(Stat::Combat, 1, ModifierScope::WhileInPlay))
}

fn fight(state: &GameState, context: ReadContext) -> i32 {
    modified_value(
        state,
        mock_registry(),
        ModifierTarget::Enemy(ENEMY),
        ModifiedQuantity::Fight,
        context,
    )
    .total()
}

/// Investigator 1's combat, read in `context`.
fn combat(state: &GameState, context: ReadContext) -> i32 {
    modified_value(
        state,
        mock_registry(),
        ModifierTarget::Investigator(ID),
        ModifiedQuantity::Skill(SkillKind::Combat),
        context,
    )
    .total()
}

/// Nothing is remembered between reads: the modifier's source stays where it is
/// and only its condition flips.
#[test]
fn a_modifier_answers_differently_either_side_of_its_condition_flipping() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(1))
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play(["willpower-plus-1-while-clue-here"]),
        )
        .build();
    assert_eq!(skill(&state, ID, SkillKind::Willpower), 4);
    state.locations.get_mut(&HERE).expect("on the board").clues = 0;
    assert_eq!(skill(&state, ID, SkillKind::Willpower), 3);
}

/// The condition is checked after the stat, so sweeping \[intellect\] for it
/// never comes back to the \[willpower\] constant that asked.
#[test]
fn a_condition_can_read_a_different_modified_value() {
    let (state, id) = state_with_cards_in_play(&["willpower-plus-1-while-intellect-5"]);
    assert_eq!(skill(&state, id, SkillKind::Willpower), 3);
    let (state, id) =
        state_with_cards_in_play(&["willpower-plus-1-while-intellect-5", "intellect-plus-2"]);
    assert_eq!(skill(&state, id, SkillKind::Willpower), 4);
}

/// "You" is each investigator the modifier reaches, not the controller of the
/// card it is printed on (ADR 0019).
#[test]
fn you_is_the_investigator_the_modifier_reaches() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .clues(1)
                .in_play(["combat-plus-1-here-while-you-have-a-clue"]),
        )
        .with_seat(seat(2).at(HERE))
        .build();
    assert_eq!(skill(&state, ID, SkillKind::Combat), 4);
    assert_eq!(skill(&state, NEIGHBOUR, SkillKind::Combat), 3);
}

/// An Investigate in flight at a location with a clue, investigator 1 there and
/// controlling `in_play`, and one enemy.
fn investigating_with(in_play: &str) -> GameState {
    let mut state = state_with_test_at(DifficultyBasis::Shroud(HERE), location(HERE).clues(1));
    let investigator = state.investigators.get_mut(&ID).expect("seated");
    investigator.current_location = Some(HERE);
    investigator.cards_in_play.push(CardInPlay::enter_play(
        CardCode::new(in_play),
        CardInstanceId(900),
        Owner::Investigator(ID),
    ));
    state
}

/// A modifier on an enemy binds no "you", although an investigator controls the
/// card it is printed on.
#[test]
fn a_condition_needing_a_you_does_not_hold_for_a_modifier_on_an_enemy() {
    let state = investigating_with("enemy-fight-plus-1-while-clue-here");
    assert_eq!(fight(&state, ReadContext::from_state(&state)), 2);
}

/// *"While investigating"* names no "you", so it holds on an enemy too.
#[test]
fn while_investigating_needs_no_you() {
    let state = investigating_with("enemy-fight-plus-1-while-investigating");
    assert_eq!(fight(&state, ReadContext::from_state(&state)), 3);
    assert_eq!(fight(&state, ReadContext::OutsideTest), 2);
}

/// A grant's *"while investigating"* is answered from the read's context as a
/// modifier's is.
#[test]
fn an_outside_a_test_read_leaves_out_an_ability_granted_while_investigating() {
    let mut state = investigating_with("grants-combat-while-investigating");
    state
        .investigators
        .get_mut(&ID)
        .expect("seated")
        .cards_in_play
        .push(CardInPlay::enter_play(
            CardCode::new("grant-recipient"),
            CardInstanceId(901),
            Owner::Investigator(ID),
        ));
    assert_eq!(combat(&state, ReadContext::from_state(&state)), 4);
    assert_eq!(combat(&state, ReadContext::OutsideTest), 3);
}

/// Investigator 1's combat, controlling `granter` with `on_granter` horror and
/// `grant-recipient` with `on_recipient`.
fn combat_with_horror(granter: &str, on_granter: u8, on_recipient: u8) -> i32 {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).in_play([
            (granter, horror(on_granter)),
            ("grant-recipient", horror(on_recipient)),
        ]))
        .build();
    combat(&state, ReadContext::OutsideTest)
}

/// "This card" in a grant's own condition is the card the grant is printed on.
#[test]
fn this_card_in_a_grants_condition_is_the_granter() {
    assert_eq!(
        combat_with_horror("grants-combat-while-horror-on-it", 1, 0),
        4
    );
    assert_eq!(
        combat_with_horror("grants-combat-while-horror-on-it", 0, 1),
        3
    );
}

/// "This card" in a gained constant's condition is the card that gained it:
/// *"the card functions as if it possesses the gained characteristic"*
/// (`glossary/Gains.md`).
#[test]
fn this_card_in_a_gained_constants_condition_is_the_recipient() {
    assert_eq!(
        combat_with_horror("grants-a-while-horror-on-it-combat", 0, 1),
        4
    );
    assert_eq!(
        combat_with_horror("grants-a-while-horror-on-it-combat", 1, 0),
        3
    );
}

/// Whether investigator 1, whose card prints an elder sign, has it at [`HERE`]
/// with `clues` clues and the conditional blanker there.
fn has_elder_sign_beside_the_blanker(clues: u8) -> bool {
    let blanker = enemy(ENEMY)
        .code(CardCode::new("blanks-here-while-you-have-a-clue"))
        .at(HERE);
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE).clues(clues))
        .with_enemy(blanker)
        .build();
    // Set after the build: the seat builder reads a card's metadata from the
    // registry, and the mock code prints only abilities.
    state
        .investigators
        .get_mut(&ID)
        .expect("seated")
        .investigator_card
        .code = CardCode::new("elder-sign-clues-here");
    elder_sign_outcome(&state, mock_registry(), ID).is_some()
}

/// A blank's condition is asked of each investigator it reaches.
#[test]
fn a_blank_reaches_only_an_investigator_its_condition_holds_for() {
    assert!(!has_elder_sign_beside_the_blanker(1));
    assert!(has_elder_sign_beside_the_blanker(0));
}

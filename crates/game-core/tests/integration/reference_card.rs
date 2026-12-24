//! A scenario's reference card supplying what its chaos symbols do, with a mock
//! scenario and a mock reference card: a symbol runs a native effect, and its
//! modifier is a native number read when ST.5 determines the skill value.

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, ScenarioSymbol, TokenOutcome};
use game_core::assert_event;
use game_core::card_registry::CardRegistry;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, Registries};
use game_core::event::Event;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    AbilitySource, ChaosBag, ChaosToken, GameState, GameStateBuilder, InvestigatorId, SkillKind,
    TokenModifiers, TokenResolution,
};
use game_core::test_support::{agenda, seat, MockRegistry, TestSession, NO_OP_MODULE};

const INV: InvestigatorId = InvestigatorId(1);

const SCENARIO: &str = "_rc_scenario";
const REFERENCE: CardCode = CardCode::from_static("_rc_reference");
/// A scenario whose reference card has no record.
const SCENARIO_UNRECORDED: &str = "_rc_scenario_unrecorded";
const UNRECORDED: CardCode = CardCode::from_static("_rc_unrecorded");

static MODULE: ScenarioModule = ScenarioModule {
    reference_card: Some(&REFERENCE),
    ..NO_OP_MODULE
};

static MODULE_UNRECORDED: ScenarioModule = ScenarioModule {
    reference_card: Some(&UNRECORDED),
    ..NO_OP_MODULE
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    match id.as_str() {
        SCENARIO => Some(&MODULE),
        SCENARIO_UNRECORDED => Some(&MODULE_UNRECORDED),
        _ => None,
    }
}

/// The mock reference card:
///
/// - `[skull]`: -X, X the doom on the agenda. Place 2 doom on it.
/// - `[cultist]`: a number no registry serves.
fn symbols() -> Vec<Ability> {
    dsl::abilities![
        dsl::scenario_symbol(
            ScenarioSymbol::Skull,
            TokenOutcome {
                immediate: Some(dsl::native("test:place-doom")),
                ..TokenOutcome::modifier(dsl::native_number("test:minus-doom"))
            },
        ),
        dsl::scenario_symbol(
            ScenarioSymbol::Cultist,
            TokenOutcome::modifier(dsl::native_number("test:missing")),
        ),
    ]
}

fn place_doom(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.place_doom(AbilitySource::Agenda, 2);
    EngineOutcome::Done
}

fn minus_doom(state: &GameState, _cards: &CardRegistry, _ctx: &EvalContext) -> i8 {
    -i8::try_from(state.agenda_doom()).expect("a small doom count")
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(REFERENCE, symbols)
            .with_native_effect("test:place-doom", place_doom)
            .with_native_number("test:minus-doom", minus_doom)
            .build(),
        scenarios: &ScenarioRegistry { module_for },
    });
    *REGISTRIES
}

/// A willpower-3 investigator in `scenario`, with 1 doom on the agenda, takes a
/// difficulty-0 willpower test drawing `token`. The static modifier of an
/// `[elder_thing]`, which the reference card doesn't print, is -9, so falling
/// back to it would show.
fn reveal(scenario: &str, token: ChaosToken) -> TestSession {
    let mut static_modifiers = TokenModifiers::default();
    static_modifiers.elder_thing = -9;
    let state = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).skill(SkillKind::Willpower, 3))
        .with_agenda_deck([agenda("_rc_agenda", 10)])
        .with_agenda_doom(1)
        .with_chaos_bag(ChaosBag::new([token]))
        .with_token_modifiers(static_modifiers)
        .with_scenario_id(ScenarioId::new(scenario))
        .open_turn(INV)
        .build();
    TestSession::new(state, registries())
        .test_skill(INV, SkillKind::Willpower, 0)
        .commit(&[])
}

/// The skull is announced as -1, its effect then places 2 doom, and ST.5 reads
/// -3: 3 - 3 = 0 against 0, a success by 0 rather than by 2.
#[test]
fn a_symbols_native_number_is_read_after_its_native_effect() {
    let session = reveal(SCENARIO, ChaosToken::Skull);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().agenda_doom(), 3, "the native effect ran");
    assert_event!(
        session.events(),
        Event::ChaosTokenRevealed {
            token: ChaosToken::Skull,
            resolution: TokenResolution::Modifier(-1),
        }
    );
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
}

#[test]
fn a_symbol_the_reference_card_does_not_print_is_a_zero() {
    let session = reveal(SCENARIO, ChaosToken::ElderThing);
    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::ChaosTokenRevealed {
            token: ChaosToken::ElderThing,
            resolution: TokenResolution::Modifier(0),
        }
    );
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 3, .. }
    );
}

/// An unregistered tag is a card-authoring bug, not a 0: it panics in every
/// build.
#[test]
#[should_panic(
    expected = "eval_int_expr: Native number \"test:missing\" must have a registered fn"
)]
fn a_native_number_panics_on_an_unknown_tag() {
    drop(reveal(SCENARIO, ChaosToken::Cultist));
}

#[test]
#[should_panic(
    expected = "reference_card_outcome: reference card _rc_unrecorded must have a record"
)]
fn a_reference_card_with_no_record_panics() {
    drop(reveal(SCENARIO_UNRECORDED, ChaosToken::Skull));
}

//! The Gathering (Night of the Zealot, scenario reference card, 01104).
//!
//! ```text
//! The Gathering
//!
//! Easy / Standard
//! [skull] -X. X is the number of [[Ghoul]] enemies at your location.
//! [cultist] -1. If you fail, take 1 horror.
//! [tablet] -2. If there is a [[Ghoul]] enemy at your location, take 1 damage.
//!
//! Hard / Expert
//! [skull] -2. If you fail, after this skill test, search the encounter deck and discard pile for a [[Ghoul]] enemy, and draw it. Shuffle the encounter deck.
//! [cultist] Reveal another token. If you fail, take 2 horror.
//! [tablet] -4. If there is a [[Ghoul]] enemy at your location, take 1 damage and 1 horror.
//! ```
//!
//! # Scope
//!
//! The Easy / Standard face, one [`Trigger::ScenarioSymbol`] ability per
//! symbol. The card prints no `[elder_thing]`, so that token is a 0 with no
//! effect.
//!
//! - **`[skull]`**: its modifier is a native number, read when ST.5 determines
//!   the skill value. A Ghoul defeated between the reveal and ST.5 is not
//!   counted.
//! - **`[cultist]`**: *"If you fail"* is a skill test result, applied at ST.7.
//! - **`[tablet]`**: the damage is dealt at ST.4, gated on a native condition
//!   read as it resolves.
//!
//! TODO(#1138): both natives become the `Quantity` that counts Ghouls at the
//! performer's location.
//!
//! # Module gap
//!
//! TODO(#862): the Hard / Expert face, which waits on picking a face by the
//! campaign's difficulty. Its `[cultist]` also needs *"Reveal another token"*,
//! which [`TokenOutcome`] can't express.
//!
//! [`Trigger::ScenarioSymbol`]: card_dsl::dsl::Trigger::ScenarioSymbol

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, IntExpr, InvestigatorTarget, ScenarioSymbol, TokenOutcome};
use game_core::card_registry::{CardRecord, CardRegistry};
use game_core::engine::evaluator::EvalContext;
use game_core::state::GameState;

use crate::generated::traits::GHOUL;

/// `ArkhamDB` code for The Gathering's scenario reference card.
pub const CODE: CardCode = CardCode::from_static("01104");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities)
    .conditions(&[(GHOUL_HERE, is_ghoul_here)])
    .numbers(&[(MINUS_GHOULS_HERE, minus_ghouls_here)]);

/// Native-number tag: the `[skull]`'s -X.
const MINUS_GHOULS_HERE: &str = "01104:minus-ghouls-here";
/// Native-condition tag: the `[tablet]`'s Ghoul check.
const GHOUL_HERE: &str = "01104:ghoul-here";

/// The three symbols the Easy / Standard face prints.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![
        dsl::scenario_symbol(
            ScenarioSymbol::Skull,
            TokenOutcome::modifier(dsl::native_number(MINUS_GHOULS_HERE)),
        ),
        dsl::scenario_symbol(
            ScenarioSymbol::Cultist,
            TokenOutcome {
                on_fail: Some(dsl::deal_horror(InvestigatorTarget::You, 1u8)),
                ..TokenOutcome::modifier(IntExpr::Lit(-1))
            },
        ),
        dsl::scenario_symbol(
            ScenarioSymbol::Tablet,
            TokenOutcome {
                immediate: Some(dsl::if_(
                    dsl::native_condition(GHOUL_HERE),
                    dsl::deal_damage(InvestigatorTarget::You, 1u8),
                )),
                ..TokenOutcome::modifier(IntExpr::Lit(-2))
            },
        ),
    ]
}

/// The number of Ghoul enemies at the performer's location, 0 when they are at
/// none.
fn ghouls_here(state: &GameState, cards: &CardRegistry, ctx: &EvalContext) -> usize {
    let Some(here) = state
        .investigators
        .get(&ctx.controller)
        .and_then(|inv| inv.current_location)
    else {
        return 0;
    };
    state
        .enemies
        .values()
        .filter(|enemy| {
            enemy.current_location == Some(here) && crate::has_trait(cards, &enemy.code, GHOUL)
        })
        .count()
}

fn minus_ghouls_here(state: &GameState, cards: &CardRegistry, ctx: &EvalContext) -> i8 {
    -i8::try_from(ghouls_here(state, cards, ctx)).unwrap_or(i8::MAX)
}

fn is_ghoul_here(state: &GameState, cards: &CardRegistry, ctx: &EvalContext) -> bool {
    ghouls_here(state, cards, ctx) > 0
}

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
//! The Easy / Standard face, one [`ChaosSymbolAbility::ScenarioSymbol`] per
//! symbol. The card prints no `[elder_thing]`, so that token is a 0 with no
//! effect.
//!
//! - **`[skull]`**: its modifier is minus a live count, read when ST.5
//!   determines the skill value. A Ghoul defeated between the reveal and ST.5 is
//!   not counted.
//! - **`[cultist]`**: *"If you fail"* is a skill test result, applied at ST.7.
//! - **`[tablet]`**: the damage is dealt at ST.4, gated on the same
//!   count, read as it resolves.
//!
//! # Module gap
//!
//! TODO(#862): the Hard / Expert face, which waits on picking a face by the
//! campaign's difficulty. Its `[cultist]` also needs *"Reveal another token"*,
//! which [`TokenOutcome`] can't express.
//!
//! [`ChaosSymbolAbility::ScenarioSymbol`]: card_dsl::dsl::ChaosSymbolAbility::ScenarioSymbol

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, CardFilter, EnemyScope, IntExpr, InvestigatorTarget, LocationSet,
    ScenarioSymbol, TokenOutcome,
};
use game_core::card_registry::CardRecord;

use crate::generated::traits::GHOUL;

/// `ArkhamDB` code for The Gathering's scenario reference card.
pub const CODE: CardCode = CardCode::from_static("01104");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The three symbols the Easy / Standard face prints.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::scenario_symbol(
            ScenarioSymbol::Skull,
            TokenOutcome::modifier(dsl::minus(dsl::enemy_count(ghouls_here()))),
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
                    dsl::there_is_an_enemy(ghouls_here()),
                    dsl::deal_damage(InvestigatorTarget::You, 1u8),
                )),
                ..TokenOutcome::modifier(IntExpr::Lit(-2))
            },
        ),
    ]
}

/// *"\[\[Ghoul\]\] enemies at your location"*, where "you" is the test's
/// performer.
fn ghouls_here() -> EnemyScope {
    EnemyScope::at(LocationSet::Here).only(CardFilter::with_trait(GHOUL))
}

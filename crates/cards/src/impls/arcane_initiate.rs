//! Arcane Initiate (Mystic ally asset, 01063).
//!
//! ```text
//! Ally. Sorcerer.
//! Forced - After Arcane Initiate enters play: Place 1 doom on it.
//! [fast] Exhaust Arcane Initiate: Search the top 3 cards of your deck for a
//!   [[Spell]] card and draw it. Shuffle your deck.
//! ```
//!
//! **Cell: the `after` cell of the `EnteredPlay` condition**, for the forced:
//! the printed word is *"After"*, and the self-referential pattern hears only
//! this instance entering play. It places the doom through a card-local native
//! on the firing instance — one consumer, so no DSL primitive. The doom lives on the instance, so it counts toward the agenda's
//! threshold while the Initiate is in play and leaves play with it
//! (`glossary/Doom.md`: *"Doom on cards other than the agenda (such as enemies,
//! allies, locations, etc.) counts towards the amount of doom in play."*).
//!
//! **The search** is [`Effect::SearchDeck`](card_dsl::dsl::Effect::SearchDeck)
//! over the top 3 with a Spell filter. "Draw it" is modeled as the search's
//! move to hand, as for Old Book of Lore 01031. The primitive already holds the
//! ruling (<https://arkhamdb.com/card/01063>):
//!
//! > … if there is a ***Spell*** among them, you must draw it, even if it is
//! > [Dark Memory](https://arkhamdb.com/card/01013). You cannot choose to fail
//! > to find what you're searching for if it's there.
//!
//! One eligible card is taken outright, two or more prompt a pick with no
//! decline, and the deck is shuffled either way.
//!
//! Ally soak (health 1, sanity 2) rides on metadata.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, CardFilter, Cost, EventPattern, EventTiming, InvestigatorTarget, SearchScope,
};
use game_core::card_registry::CardRecord;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx};
use game_core::state::AbilitySource;

use crate::generated::traits::SPELL;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01063");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities).effects(&[(PLACE_DOOM, place_doom)]);

const PLACE_DOOM: &str = "01063:place-doom";

/// The forced doom placement, then the `[fast]` Spell search, in printed order.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::forced_on_event(
            EventPattern::EnteredPlay,
            EventTiming::After,
            dsl::native(PLACE_DOOM),
        ),
        dsl::activated(
            0,
            vec![Cost::Exhaust],
            dsl::search_deck(
                InvestigatorTarget::You,
                SearchScope::Top(3),
                Some(CardFilter::with_trait(SPELL)),
            ),
        ),
    ]
}

/// *"Place 1 doom on it."* — on the instance that just entered play.
fn place_doom(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    let Some(source) = ctx.source_instance() else {
        return EngineOutcome::Rejected {
            reason: "arcane_initiate place doom: no source instance".into(),
        };
    };
    cx.place_doom(AbilitySource::InPlay(source), 1);
    EngineOutcome::Done
}

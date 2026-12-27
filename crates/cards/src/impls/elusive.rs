//! Elusive (Rogue event, 01050).
//!
//! ```text
//! Fast. Play only during your turn.
//! Disengage from each enemy engaged with you and move to a revealed location
//!   with no enemies.
//! ```
//!
//! Three steps on play, in order:
//!
//! 1. **Disengage** — a typed fan-out, [`for_each`](dsl::for_each) over
//!    [`EnemyScope::engaged_with_you`] running [`disengage`](dsl::disengage) on
//!    each. Ruling: *"Disengaging does not exhaust an enemy."*
//! 2. **Move** — [`move_to_location`](dsl::move_to_location) over every
//!    revealed location with no enemies, connecting or not (ruling: *"You can
//!    move to any revealed location with no enemies, not necessarily a
//!    connecting one."*). With nowhere to go you stay (ruling: *"You must move
//!    when you play Elusive, as it is not a 'may' effect, unless there is no
//!    legal place to move to or a rule effect forbids movement."*).
//! 3. **Engage** — the disengaged enemies are still ready and unengaged where
//!    you left them. Once the card has resolved, the engagement rule applies to
//!    them (`glossary/Enemy_Engagement.md`: *"Any time a ready unengaged enemy
//!    is at the same location as an investigator, it engages that
//!    investigator, …"*): with no destination they engage you again; after a
//!    move, any investigator still at the location you left. The rule is a
//!    standing one, and the engine applies it at named points rather than as a
//!    check after every change, so this step applies it by hand.
//!    TODO(#1087): make engagement a settle check.
//!
//! Ruling: *"You can play Elusive to move to another location even if you're
//! not engaged with any enemies."* So the card is offered while it can do
//! either half — engaged with an enemy, or with a destination to move to — and
//! not when it can do neither (its eligibility condition), since an effect with no
//! potential to change the game state cannot be initiated.
//!
//! The taboo version, [`elusive_t4`](crate::impls::elusive_t4), moves you
//! somewhere else and is otherwise this card, so what the two share takes the
//! version's [`LocationScope`].
//!
//! All rulings: <https://arkhamdb.com/card/01050>.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, EnemyScope, EnemyTarget, LocationScope};
use game_core::card_registry::{CardRecord, CardRegistry};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{self, EngineOutcome, NativeCx};
use game_core::state::GameState;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01050");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities)
    .effects(&[(TAGS.engage, engage_ready_enemies)])
    .conditions(&[(TAGS.can_resolve, can_resolve)]);

/// The native tags a version of Elusive registers under its own code.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tags {
    /// Native tag: the engagement rule, once the card has resolved.
    pub(super) engage: &'static str,
    /// Native-condition tag, the play's eligibility: engaged with an enemy, or
    /// a destination to move to.
    pub(super) can_resolve: &'static str,
}

/// The printed card's tags.
const TAGS: Tags = Tags {
    engage: "01050:engage",
    can_resolve: "01050:can-resolve",
};

/// The printed card's *"a revealed location with no enemies"*, connecting or
/// not.
fn destination() -> LocationScope {
    LocationScope::anywhere().revealed().no_enemies()
}

/// On play: disengage from each enemy engaged with you, move, then let the
/// engagement rule catch up.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    abilities_with(destination(), TAGS)
}

/// A version of Elusive's one ability, moving you to the version's own
/// `destination` and naming its own native `tags`.
pub(super) fn abilities_with(destination: LocationScope, tags: Tags) -> Vec<Ability> {
    dsl::abilities![dsl::on_play(dsl::seq([
        dsl::for_each(
            EnemyScope::engaged_with_you(),
            dsl::disengage(EnemyTarget::Each)
        ),
        dsl::move_to_location(destination),
        dsl::native(tags.engage),
    ]))
    .with_eligibility(dsl::native_condition(tags.can_resolve))]
}

/// Step 3: the engagement rule, applied by hand once the card has resolved.
/// The engine has no standing engagement check to catch the disengaged enemies
/// up. TODO(#1087): drop this step once engagement is a settle check.
pub(super) fn engage_ready_enemies(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.engage_ready_enemies();
    EngineOutcome::Done
}

fn can_resolve(state: &GameState, cards: &CardRegistry, ctx: &EvalContext) -> bool {
    can_resolve_by(state, cards, ctx, &destination())
}

/// Engaged with an enemy, or with a legal place in `destination` to move to.
///
/// The play states this itself because the engine can't prove the engage step's
/// native does nothing. TODO(#1087): drop it with that step.
pub(super) fn can_resolve_by(
    state: &GameState,
    cards: &CardRegistry,
    ctx: &EvalContext,
    destination: &LocationScope,
) -> bool {
    let engaged = state.enemies_engaged_with(ctx.controller).next().is_some();
    engaged || !engine::legal_destinations(state, cards, ctx.controller, destination).is_empty()
}

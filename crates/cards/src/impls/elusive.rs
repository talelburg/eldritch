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
//! 2. **Move** — a card-local native. The candidates are every revealed
//!    location with no enemies other than your own, in id order, connecting or
//!    not (ruling: *"You can move to any revealed location with no enemies, not
//!    necessarily a connecting one."*). One candidate moves you there, several
//!    ask you to pick, none moves you nowhere (ruling: *"You must move when you
//!    play Elusive, as it is not a 'may' effect, unless there is no legal place
//!    to move to or a rule effect forbids movement."* — the Parlor's barrier is
//!    such a rule, so a location you cannot enter is no candidate). It moves
//!    you through [`NativeCx::move_investigator`], so the leave and enter
//!    timing of a move fires, and no attack of opportunity does.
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
//! somewhere else and is otherwise this card, so the steps here take the
//! version's `Destinations`.
//!
//! All rulings: <https://arkhamdb.com/card/01050>.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, EnemyScope, EnemyTarget};
use game_core::card_registry::{CardRecord, CardRegistry};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{self, EngineOutcome, Grounded, NativeCx, OptionTarget};
use game_core::state::{GameState, InvestigatorId, Location, LocationId};

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01050");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities)
    .effects(&[
        (TAGS.move_you, move_to_revealed_location),
        (TAGS.engage, engage_ready_enemies),
    ])
    .conditions(&[(TAGS.can_resolve, can_resolve)]);

/// The native tags a version of Elusive registers under its own code.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tags {
    /// Native tag: move to one of the version's `Destinations`.
    pub(super) move_you: &'static str,
    /// Native tag: the engagement rule, once the card has resolved.
    pub(super) engage: &'static str,
    /// Native-condition tag, the play's eligibility: engaged with an enemy, or
    /// a destination to move to.
    pub(super) can_resolve: &'static str,
}

/// The printed card's tags.
const TAGS: Tags = Tags {
    move_you: "01050:move",
    engage: "01050:engage",
    can_resolve: "01050:can-resolve",
};

/// On play: disengage from each enemy engaged with you, move, then let the
/// engagement rule catch up.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    abilities_with(TAGS)
}

/// A version of Elusive's one ability, naming the version's own native `tags`.
pub(super) fn abilities_with(tags: Tags) -> Vec<Ability> {
    dsl::abilities![dsl::on_play(dsl::seq([
        dsl::for_each(
            EnemyScope::engaged_with_you(),
            dsl::disengage(EnemyTarget::Each)
        ),
        dsl::native(tags.move_you),
        dsl::native(tags.engage),
    ]))
    .with_eligibility(dsl::native_condition(tags.can_resolve))]
}

/// Which locations with no enemies a version of Elusive moves you to.
#[derive(Debug, Clone, Copy)]
pub(super) enum Destinations {
    /// The printed card's *"a revealed location"*, connecting or not.
    Revealed,
    /// The taboo version's *"a connecting location"*, revealed or not.
    Connecting,
}

impl Destinations {
    /// Whether the rule reaches `location` from a location with
    /// `connections`.
    fn reach(self, location: &Location, connections: &[LocationId]) -> bool {
        match self {
            Self::Revealed => location.revealed,
            Self::Connecting => connections.contains(&location.id),
        }
    }

    /// What the player choosing among several is asked.
    fn prompt(self) -> &'static str {
        match self {
            Self::Revealed => "Choose a revealed location with no enemies to move to",
            Self::Connecting => "Choose a connecting location with no enemies to move to",
        }
    }
}

/// Where Elusive's text sends `investigator`: each location in play that
/// `rule` reaches, in id order, that is not where they are and has no enemy at
/// it. Empty when they are not at a location.
///
/// Whether a rule forbids entering one is the move's own check
/// ([`enterable_destinations`]), since it needs the card registry.
fn destinations(
    state: &GameState,
    investigator: InvestigatorId,
    rule: Destinations,
) -> Vec<LocationId> {
    let Some(here) = state
        .investigators
        .get(&investigator)
        .and_then(|i| i.current_location)
    else {
        return Vec::new();
    };
    let connections = state
        .locations
        .get(&here)
        .map(|l| l.connections.as_slice())
        .unwrap_or_default();
    state
        .locations
        .values()
        .filter(|loc| {
            loc.id != here
                && rule.reach(loc, connections)
                && !state
                    .enemies
                    .values()
                    .any(|e| e.current_location == Some(loc.id))
        })
        .map(|loc| loc.id)
        .collect()
}

/// [`destinations`] less those a rule forbids `investigator` to enter (the
/// Parlor 01115's barrier) — the legal places to move to.
fn enterable_destinations(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    rule: Destinations,
) -> Vec<LocationId> {
    let mut candidates = destinations(state, investigator, rule);
    candidates.retain(|&loc| engine::investigator_can_enter_location(state, cards, loc));
    candidates
}

fn move_to_revealed_location(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    move_by(cx, ctx, Destinations::Revealed)
}

/// Step 2: move to one of the destinations `rule` reaches.
pub(super) fn move_by(cx: &mut NativeCx, ctx: &EvalContext, rule: Destinations) -> EngineOutcome {
    let investigator = ctx.controller;
    let candidates = enterable_destinations(cx.state(), cx.cards(), investigator, rule);
    match engine::resolve_grounded_choice(
        cx.state(),
        cx.cards(),
        ctx,
        &candidates,
        rule.prompt(),
        |id| OptionTarget::Location(*id),
    ) {
        Grounded::Picked(destination) => cx.move_investigator(investigator, destination),
        // No legal place to move to: the card resolves without the move.
        Grounded::Empty => EngineOutcome::Done,
        Grounded::Suspend(suspension) => cx.suspend(suspension),
    }
}

/// Step 3: the engagement rule, applied by hand once the card has resolved.
/// The engine has no standing engagement check to catch the disengaged enemies
/// up. TODO(#1087): drop this step once engagement is a settle check.
pub(super) fn engage_ready_enemies(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.engage_ready_enemies();
    EngineOutcome::Done
}

fn can_resolve(state: &GameState, _cards: &CardRegistry, ctx: &EvalContext) -> bool {
    can_resolve_by(state, ctx, Destinations::Revealed)
}

/// Engaged with an enemy, or with somewhere `rule` reaches to move to.
///
/// TODO(#1083): reads [`destinations`], not [`enterable_destinations`], so a
/// destination a rule forbids entering still counts here. That errs the conservative way — the card is offered, and its
/// move finds nowhere to go — rather than refusing a play that could resolve.
pub(super) fn can_resolve_by(state: &GameState, ctx: &EvalContext, rule: Destinations) -> bool {
    let engaged = state.enemies_engaged_with(ctx.controller).next().is_some();
    engaged || !destinations(state, ctx.controller, rule).is_empty()
}

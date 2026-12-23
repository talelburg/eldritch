//! Parlor (The Gathering location, 01115).
//!
//! ```text
//! Shroud: 2. Clues: 0.
//! [action] Resign. "This is too much for me!" You run out the front door,
//! fleeing in panic.
//! While Lita Chantler is not controlled by a player, she gains: "[action]:
//! Parley. Test [intellect] (4). If you succeed, take control of Lita
//! Chantler."
//! ```
//!
//! The unrevealed back:
//!
//! ```text
//! The entrance to the Parlor is blocked by a darkly glowing unfathomable
//! barrier. You cannot move into the Parlor.
//! ```
//!
//! # The front's second clause: Lita's Parley
//!
//! *"While Lita Chantler is not controlled by a player, she gains: '\[action\]:
//! **Parley.** Test \[intellect\] (4). If you succeed, take control of Lita
//! Chantler.'"*
//!
//! **The ability is Lita's, not the Parlor's.** `glossary/Gains.md`: *"If a card
//! gains a characteristic (such as an icon, a trait, a keyword, or ability text),
//! the card functions as if it possesses the gained characteristic."* — so an
//! investigator in the Parlor activates it *on Lita*, and the source it names is
//! her instance in `cards_at_location`. What the Parlor prints is the **grant**:
//! a constant `Effect::Grant`, inspected by the engine's grant sweep
//! and never executed (ADR 0014).
//!
//! Three things about the shape are load-bearing:
//!
//! - **The condition is a field on the `Grant`, never an `Effect::If` around
//!   it.** A gated grant is silently invisible to the sweep, exactly as a gated
//!   `Effect::Modify` is invisible to the modifier sweep (TODO(#679): sweep a
//!   conditional constant modifier). A wrapped grant fails the card tests in
//!   `crates/cards/tests/integration/lita_parley.rs`, because nobody is offered
//!   the Parley.
//! - **The gate is board-global.** *"not controlled by a player"* asks about
//!   Lita and about nobody's "you" — which is what lets it be answered at all,
//!   since the sweep evaluates a grant's condition against the *recipient's*
//!   controller and Lita has none until the Parley succeeds. Hence
//!   `Condition::ControlStatus` rather than a card-local native tag, whose
//!   predicate could not be asked without a controller to bind.
//! - **The two grants are complements, and nothing enforces it.** Lita's own
//!   card grants her a different pair *while* a player controls her, so
//!   exactly one of the two applies at a time. That is the two cards agreeing,
//!   not a property of the mechanism.
//!
//! `[action]` **Parley** needs no new action type: `ActionDesignator::Parley`
//! carries its attack-of-opportunity exemption, and
//! `glossary/Parley.md` says the designator performs nothing of its own — *"Some
//! abilities are identified with a **Parley** action designator. Such abilities
//! are initiated using the 'Activate' action."* — so the whole ability is the
//! test and its success clause.
//!
//! # The back: the barrier
//!
//! **The card is double-sided**, and the barrier is printed on the side in
//! effect while the location is unrevealed — so the barrier is a property of
//! the Parlor being **unrevealed**, and act 01109b lifts it by revealing: *"The
//! barrier blocking passage into the parlor has vanished. Reveal the Parlor."*
//! Nothing on the card conditions it, so [`back_abilities`] is a plain
//! unconditional constant `Effect::Restrict` — a bare restriction,
//! never an `Effect::If`. The engine picks the side
//! (`game_core::engine::abilities_in_effect`); this module only declares what
//! each side says.
//!
//! **The restriction is investigator-side only**, and the card's only
//! `ArkhamDB` ruling is why:
//!
//! > **Q:** Can enemies move into Parlor even when investigators are blocked by
//! > the barrier? **A:** Yes; in The Gathering scenario, enemies can move into
//! > The Parlor even when the investigators are blocked by the barrier.
//! > (March 2024)
//!
//! (<https://arkhamdb.com/card/01115>) — which is why
//! `Restriction::InvestigatorMovementBlocked` is a second restriction beside
//! Barricade 01038's `EnemyMovementBlocked` rather than one shared block: the
//! Parlor stops investigators and not enemies, Barricade stops enemies and not
//! investigators.
//!
//! # Designator and effect
//!
//! **Designator: Resign**, declared on the ability, which is what exempts the
//! activation from attacks of opportunity — `glossary/Attack_of_Opportunity.md`
//! exempts *"an action other than to **fight**, to **evade**, or to activate a
//! **parley** or **resign** ability"* — and which **performs the elimination**
//! Nothing is printed beside it: the designator is the whole
//! ability, as Machete 01020's **Fight** is the whole of its.
//!
//! The quoted sentence is flavour: `glossary/Resign.md` gives the ability its
//! whole meaning — *"When an investigator resigns, the investigator is
//! eliminated by resignation … An investigator who resigns is not considered to
//! have been defeated."* No cost beyond the one action, and no eligibility
//! clause: the reachability rule (an investigator may use a scenario card's
//! ability while at its location — ADR 0010) is the whole restriction, and it is
//! the engine's, not the card's.

use card_dsl::card_data::{SkillKind, CardCode};
use card_dsl::dsl::{
    self, Ability, ActionDesignator, ControlStatus, GrantTarget, InitiatedAbility, Restriction,
};
use game_core::card_registry::CardRecord;

use crate::impls::lita_chantler;

/// `ArkhamDB` code for the Parlor.
pub const CODE: CardCode = CardCode::from_static("01115");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities).back(back_abilities);

/// The Parlor's front — its `[action]` **Resign**, and the Parley it grants
/// Lita Chantler while nobody controls her. In effect while the location is
/// revealed.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::activated_as(ActionDesignator::Resign, 1, vec![], dsl::seq([])),
        dsl::constant(dsl::grant(
            GrantTarget::Card(lita_chantler::CODE),
            Some(dsl::control_status(
                lita_chantler::CODE,
                ControlStatus::ByNoPlayer,
            )),
            dsl::abilities![lita_parley()],
        )),
    ]
}

/// The granted ability, verbatim: *"\[action\]: **Parley.** Test
/// \[intellect\] (4). If you succeed, take control of Lita Chantler."*
///
/// One action, no payment cost, and no eligibility clause — the reachability
/// rule (an investigator may use a scenario card's ability while at its
/// location, ADR 0010) is the whole restriction, and it is the engine's. The
/// success clause is the test's `on_success`, so a failed Parley leaves Lita
/// where she is and costs only the action.
fn lita_parley() -> InitiatedAbility {
    dsl::activated_as(
        ActionDesignator::Parley,
        1,
        vec![],
        dsl::skill_test(
            SkillKind::Intellect,
            4,
            Some(dsl::take_control(lita_chantler::CODE)),
            None,
        ),
    )
}

/// The Parlor's unrevealed back — the barrier. In effect while the location is
/// unrevealed, which is exactly until act 01109b reveals it.
#[must_use]
pub fn back_abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::restrict(
        Restriction::InvestigatorMovementBlocked,
    ))]
}

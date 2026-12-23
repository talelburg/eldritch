//! Dr. Milan Christopher (Seeker ally asset, 01033).
//!
//! ```text
//! Ally. Miskatonic.
//! You get +1 [intellect].
//! [reaction] After you successfully investigate: Gain 1 resource.
//! ```
//!
//! Two abilities: a constant +1 intellect while in play, and an `OnEvent`
//! reaction at the after-successful-investigate window that gains the
//! controller 1 resource. *"After **you** successfully investigate"* is the
//! pattern's `by_controller: true`, which matches only his controller's own
//! test, and the effect's `You` resolves to that controller.
//!
//! # Ally soak
//!
//! Card metadata gives Dr. Milan `health: 1, sanity: 2` — ally
//! damage/horror soak, not a max-stat boost on the controller. Soak is
//! engine-modeled from that metadata, as for Holy Rosary and
//! Beat Cop; `abilities()` declares only the +1 intellect and the
//! reaction — the soak half rides on metadata.
//!
//! **Cell: the `after` cell of the `SkillTestResolved` condition.** The printed
//! word is *"After"* — *"\[reaction\] After you successfully investigate: Gain
//! 1 resource."* — and `glossary/After.md` puts that *"immediately after the
//! specified timing point or triggering condition has fully resolved."* The
//! condition is the success itself, so the resource arrives before the clue. The
//! Official FAQ (`data/official-faq/Frequently_Asked_Questions.md`): *"Dr. Milan
//! Christopher’s ability is a reaction to succeeding at a skill test, and
//! therefore is triggered and resolved during step 6, after success is
//! determined. During step 7, the game result of the investigation (discovering
//! 1 clue), …"*. A barren location still fires it, since *"You can successfully
//! **Investigate** a location even if there are no clues on it."*
//! (<https://arkhamdb.com/card/01033>).

use card_dsl::dsl::{
    self, Ability, ConstantAbility, EventPattern, EventTiming, InitiatedAbility,
    InvestigatorTarget, ModifierScope, SkillTestKind, Stat, TestOutcome, TestedLocationScope,
};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01033");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// +1 intellect while in play, and "After you successfully investigate: Gain
/// 1 resource."
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![plus_one_intellect(), gain_a_resource()]
}

/// *"You get +1 \[intellect\]."*
pub(super) fn plus_one_intellect() -> ConstantAbility {
    dsl::constant(dsl::modify(Stat::Intellect, 1, ModifierScope::WhileInPlay))
}

/// *"\[reaction\] After you successfully investigate: Gain 1 resource."*
pub(super) fn gain_a_resource() -> InitiatedAbility {
    dsl::reaction_on_event(
        EventPattern::SkillTestResolved {
            outcome: TestOutcome::Success,
            kind: Some(SkillTestKind::Investigate),
            by_controller: true,
            tested_location: TestedLocationScope::Any,
            margin: None,
        },
        EventTiming::After,
        dsl::gain_resources(InvestigatorTarget::You, 1),
    )
}

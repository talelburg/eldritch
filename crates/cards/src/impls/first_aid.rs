//! First Aid (Guardian item asset, 01019).
//!
//! ```text
//! Uses (3 supplies). If First Aid has no supplies, discard it.
//! [action] Spend 1 supply: Heal 1 damage or horror from an investigator
//!   at your location.
//! ```
//!
//! One activated ability: an action paying 1 supply (`Cost::SpendUses`) to
//! heal 1 damage **or** horror from a chosen investigator at the controller's
//! location. The damage-or-horror choice is an `Effect::ChooseOne` over the
//! two `Effect::Heal` branches, each targeting the keystone's
//! `InvestigatorTarget::Chosen(At(your location))`.
//!
//! **The branch labels split one printed sentence.** 01019 prints the two modes
//! in a single clause, verbatim (`data/arkhamdb-snapshot/pack/core/core.json`):
//!
//! > \[action\] Spend 1 supply: Heal 1 damage or horror from an investigator
//! > at your location.
//!
//! so unlike a card that prints its options as bullets, labelling means
//! dividing that clause — *"Heal 1 damage from an investigator at your
//! location"* and *"Heal 1 horror from an investigator at your location"*.
//! The division is the sentence's own *"damage or horror"*; nothing is added.
//! 01019 has no rulings (`data/arkhamdb-faq/no-rulings.txt`). The `Uses (3
//! supplies)` pool and the "If First Aid has no supplies, discard it."
//! depletion-discard are corpus metadata (`CardKind::Asset.uses` +
//! `Uses.discard_when_empty`, pipeline-parsed) — `abilities()` declares
//! only the action; the engine discards the asset automatically when the last
//! supply is spent.

use card_dsl::card_data::UseKind;
use card_dsl::dsl::{self, Ability, Cost, InvestigatorTarget};
use game_core::card_registry::CardRecord;
use game_core::state::CardCode;

/// `ArkhamDB` code for First Aid (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01019");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Label for the damage mode of the printed *"Heal 1 damage or horror"* choice.
const HEAL_DAMAGE_LABEL: &str = "Heal 1 damage from an investigator at your location";
/// Label for the horror mode of the same printed clause.
const HEAL_HORROR_LABEL: &str = "Heal 1 horror from an investigator at your location";

/// First Aid's `[action] Spend 1 supply: heal 1 damage or horror` ability.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![dsl::activated(
        1,
        vec![Cost::SpendUses {
            kind: UseKind::Supplies,
            count: 1,
        }],
        // Labels split the one printed sentence quoted in the module doc: the
        // card names both modes in a single "damage or horror" clause, so each
        // branch's label is that clause narrowed to its own mode.
        dsl::choose_one([
            (
                HEAL_DAMAGE_LABEL,
                dsl::heal_damage(InvestigatorTarget::chosen_at_your_location(), 1),
            ),
            (
                HEAL_HORROR_LABEL,
                dsl::heal_horror(InvestigatorTarget::chosen_at_your_location(), 1),
            ),
        ]),
    )]
}

//! Blinding Light (Mystic event, 01069), 2 experience: the upgrade of 01066.
//!
//! ```text
//! Spell.
//! Evade. This evasion attempt uses [willpower] instead of [agility]. If you
//! succeed, deal 2 damage to the enemy just evaded. If a [skull], [cultist],
//! [tablet], [elder_thing], or [auto_fail] symbol is revealed during this
//! evasion attempt, lose 1 action this turn and take 1 horror.
//! ```
//!
//! **Designator: Evade**, declared as [`blinding_light`](super::blinding_light)
//! declares it, whose module says how the play performs the evade action and
//! where each clause resolves. This one deals 2 damage, and its
//! [`RevealClause`] also takes 1 horror, after the action is lost.
//!
//! Ruling (<https://arkhamdb.com/card/01069>): *"The "If a symbol is
//! revealed..." effect triggers during Step 3 of the Skill Test Timing."* So
//! the horror is assigned, and any reaction to it resolves, before the
//! evasion's result is determined. If a reaction defeats the enemy being
//! evaded, the engine abandons the test with no result: no rule settles that
//! case, and [`DifficultyBasis`](game_core::state::DifficultyBasis) records the
//! decision.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{self, Ability, ChaosSymbol, EnemyTarget, InvestigatorTarget, RevealClause};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01069");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// On play, an Evade testing `[willpower]` in place of `[agility]`: 2 damage
/// to the evaded enemy on success, and 1 action lost and 1 horror taken if a
/// non-elder-sign symbol is revealed.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::on_play_as(
        dsl::evade()
            .testing(SkillKind::Willpower)
            .with_reveal_clause(RevealClause {
                symbols: ChaosSymbol::ALL_BUT_ELDER_SIGN.to_vec(),
                effect: Box::new(dsl::seq([
                    dsl::lose_actions(1),
                    dsl::deal_horror(InvestigatorTarget::You, 1u8),
                ])),
            })
            .on_success(dsl::deal_damage_to_enemy(EnemyTarget::JustEvaded, 2)),
        dsl::seq([]),
    )]
}

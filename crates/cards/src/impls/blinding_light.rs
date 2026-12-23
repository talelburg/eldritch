//! Blinding Light (Mystic event, 01066).
//!
//! ```text
//! Evade. This evasion attempt uses [willpower] instead of [agility]. If you
//! succeed, deal 1 damage to the enemy just evaded. If a [skull], [cultist],
//! [tablet], [elder_thing], or [auto_fail] symbol is revealed during this
//! evasion attempt, lose 1 action this turn.
//! ```
//!
//! **Designator: Evade**, on the event's `OnPlay` ability. Playing it **performs
//! an evade action** against an enemy engaged with you, modified as the card
//! prints: it tests `[willpower]` in place of `[agility]` (the designator's
//! skill override), carries the lost action onto the test as a
//! [`RevealClause`], and deals the damage as the test's success clause. The
//! ability's own effect is empty. Being an evade action, the play provokes no
//! attack of opportunity, and with no enemy engaged it cannot be played.
//!
//! The lost action is not a reaction to the token. Ruling
//! (<https://arkhamdb.com/card/01066>): *"The "If a symbol is revealed..."
//! effect triggers during Step 3 of the Skill Test Timing."* So it resolves
//! inside the test, as the token is revealed, whether the evasion then
//! succeeds or fails.
//!
//! The damage resolves inside the test too, at step 7, once the enemy is
//! evaded: [`EnemyTarget::JustEvaded`] reads the evaded enemy off the test in
//! flight. If that enemy has left play by then, there is nothing to damage.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{self, Ability, ChaosSymbol, EnemyTarget, RevealClause};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Blinding Light.
pub const CODE: CardCode = CardCode::from_static("01066");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// On play, an Evade testing `[willpower]` in place of `[agility]`: 1 damage
/// to the evaded enemy on success, and 1 action lost if a non-elder-sign symbol
/// is revealed.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::on_play_as(
        dsl::evade()
            .testing(SkillKind::Willpower)
            .with_reveal_clause(RevealClause {
                symbols: ChaosSymbol::ALL_BUT_ELDER_SIGN.to_vec(),
                effect: Box::new(dsl::lose_actions(1)),
            })
            .on_success(dsl::deal_damage_to_enemy(EnemyTarget::JustEvaded, 1)),
        dsl::seq([]),
    )]
}

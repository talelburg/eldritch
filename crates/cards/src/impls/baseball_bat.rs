//! Baseball Bat (Survivor melee weapon asset, 01074).
//!
//! ```text
//! [action]: Fight. You get +2 [combat] for this attack. This attack deals +1
//! damage. If a [skull] or [auto_fail] symbol is revealed during this attack,
//! discard Baseball Bat after the attack resolves.
//! ```
//!
//! **Designator: Fight** — the bold word **performs the attack**, modified as
//! the card prints: `+2 [combat]` and `1 + 1` damage on success. The discard
//! clause rides the attack's skill test as a [`RevealClause`] over `[skull]`
//! and `[auto_fail]`, as Shrivelling 01060's horror does. The ability's own
//! effect is empty.
//!
//! The clause is not a reaction to the token. Ruling
//! (<https://arkhamdb.com/card/01074>): *"The "If a symbol is revealed..."
//! effect triggers during Step 3 of the Skill Test Timing."* It triggers then,
//! but what it does is put off: *"after the attack resolves"*. So the clause
//! only queues the discard ([`Effect::AfterThisTest`](dsl::Effect::AfterThisTest)),
//! which resolves once the attack's test is over, past its ST.7 damage and any
//! Retaliate. A test abandoned because its target left play discards it as well.
//! A Bat that has left play by then stays where it went.
//!
//! The clause reads the token the test counts, so an `[elder_sign]` The
//! Necronomicon 01009 treats as an `[auto_fail]` discards the Bat too. A token
//! cancelled in its entirety (Wendy Adams 01005) triggers nothing, per the same
//! ruling page.
//!
//! Its two `Hand` slots come from the corpus (`slot: "Hand x2"`,
//! pipeline-parsed).

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, ChaosSymbol, RevealClause};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Baseball Bat.
pub const CODE: CardCode = CardCode::from_static("01074");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The `[action]` Fight: `+2 [combat]`, `+1` damage, and the Bat discarded
/// after the attack if a `[skull]` or `[auto_fail]` is revealed.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::activated_as(
        dsl::fight(2i8, 1u8).with_reveal_clause(RevealClause {
            symbols: vec![ChaosSymbol::Skull, ChaosSymbol::AutoFail],
            effect: Box::new(dsl::after_this_test(dsl::discard_self())),
        }),
        1,
        vec![],
        dsl::seq([]),
    )]
}

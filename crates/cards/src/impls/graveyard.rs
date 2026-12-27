//! Graveyard (The Midnight Masks location, 01133).
//!
//! ```text
//! Shroud: 1. Clues: 2 per investigator. Victory 1.
//! Forced - After you enter the Graveyard: Test [willpower] (3). If you fail,
//!   you must either take 2 horror or move to Rivertown.
//! ```
//!
//! The entering investigator is "you", as at the Attic 01113. The shroud, clues
//! and victory are location state set as it enters play, so only the Forced
//! ability lives here.
//!
//! **The move names Rivertown**, so it goes there from the Graveyard whether or
//! not the two connect. It is a move by a card effect, so the enemies that
//! engaged you on entering come along. Rulings
//! (<https://arkhamdb.com/card/01133>): *"If there are any ready enemies in the
//! Graveyard when you move there, they will engage you even before the
//! **Forced** ability resolves. So if you fail the test and choose to move to
//! Rivertown, they will move with you."* and *"If a card effect instructs you to
//! move, you do not need to spend an action, and it doesn't provoke attacks of
//! opportunity."*
//!
//! **The move is offered only when it can happen.** `glossary/Must.md`: *"If an
//! investigator is instructed that he or she "must" choose among multiple
//! options, the investigator is compelled to choose an option that has the
//! potential to change the game state."* [`choose_one`](dsl::choose_one) drops a
//! branch that can do nothing, so an investigator already at Rivertown when a
//! waiting test resolves takes the horror.
//!
//! **Cell: the `after` cell of the `EnteredLocation` condition.** The printed
//! word is *"After"*, and `glossary/After.md` puts that *"immediately after the
//! specified timing point or triggering condition has fully resolved."* So the
//! investigator is at the Graveyard, and engaged, when the test is made.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, InvestigatorTarget, LocationScope};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the Graveyard.
pub const CODE: CardCode = CardCode::from_static("01133");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The Forced willpower (3) test on entering, whose failure is a choice of 2
/// horror or the move to Rivertown.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::EnteredLocation,
        EventTiming::After,
        dsl::skill_test(
            SkillKind::Willpower,
            3,
            None,
            Some(dsl::choose_one([
                (
                    "Take 2 horror",
                    dsl::deal_horror(InvestigatorTarget::You, 2u8),
                ),
                (
                    "Move to Rivertown",
                    dsl::move_to_location(LocationScope::anywhere().named("Rivertown")),
                ),
            ])),
        ),
    )]
}

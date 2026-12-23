//! Lucky! (Survivor event, 01084), 2 experience: the upgrade of 01080.
//!
//! ```text
//! Fortune.
//! Fast. Play when you would fail a skill test.
//! Get +2 to your skill value for that test. Draw 1 card.
//! ```
//!
//! **Cell: the `when` cell of the `SkillTestResolved` condition**, on a
//! failure, for the reasons [`lucky`](super::lucky) gives. Its rulings are the
//! same (<https://arkhamdb.com/card/01084>): *"The "When you would fail a skill
//! test" triggering condition comes before the "After you fail a skill test"
//! triggering condition, so you cannot play Lucky! after you use Rabbit’s Foot
//! or play "Look what I found!"."* and *"If you reveal an Auto-Fail token, your
//! total skill value is considered to be 0, all modifiers are ignored."*
//!
//! The card is drawn in that cell too, whether or not the +2 makes the test
//! succeed. So a Lucky! drawn while the test still fails can be played in the
//! same window, as Rabbit's Foot 01075's ruling has it
//! (<https://arkhamdb.com/card/01075>): *"If you use this to draw a card with
//! the same triggering condition (e.g. "Look what I found!"), you can play that
//! card during the same reaction window."*
//!
//! The Fast/cost metadata comes from the generated corpus.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, EventPattern, EventTiming, InvestigatorTarget, ModifierScope, Stat, TestOutcome,
    TestedLocationScope,
};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01084");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// "Play when you would fail a skill test. / Get +2 to your skill value for
/// that test. Draw 1 card."
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::reaction_on_event(
        EventPattern::SkillTestResolved {
            outcome: TestOutcome::Failure,
            kind: None,
            by_controller: true,
            tested_location: TestedLocationScope::Any,
            margin: None,
        },
        EventTiming::When,
        dsl::seq([
            dsl::modify(Stat::TestedSkill, 2, ModifierScope::ThisSkillTest),
            dsl::draw_cards(InvestigatorTarget::You, 1u8),
        ]),
    )]
}

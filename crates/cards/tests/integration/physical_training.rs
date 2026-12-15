//! End-to-end test for Physical Training (01017): the two `[fast]` activated
//! abilities record a `ThisSkillTest`-scoped modifier for willpower (index 0)
//! or combat (index 1).
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core.json`):
//! *"\[fast\] Spend 1 resource: You get +1 \[willpower\] for this skill
//! test."* / *"\[fast\] Spend 1 resource: You get +1 \[combat\] for this
//! skill test."*
//!
//! The shape is Hyperawareness 01034's, whose test file covers the shared
//! machinery (no buff without a test in flight, the empty wallet, the expiry
//! into the next test). This file pins what differs: the two stats, and each
//! ability's own cost and bonus.

use cards::impls::physical_training;
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::event::Event;
use game_core::state::{ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, SkillKind};
use game_core::test_support::{seat, BoardLookup as _, TestSession};

const INV: InvestigatorId = InvestigatorId(1);

/// The printed order of Physical Training's two `[fast]` abilities.
const WILLPOWER_ABILITY: usize = 0;
const COMBAT_ABILITY: usize = 1;

/// Run a `skill` test at difficulty 4 with Physical Training in play, buying
/// `ability` once at the test's ST.1 player window, then committing nothing.
/// The controller has the stock 3 in every skill and 5 resources, and the bag
/// holds a lone `Numeric(0)`.
fn test_buying(skill: SkillKind, ability: usize) -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).resources(5).in_play([physical_training::CODE]))
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session();
    let card = session.state().card(INV, physical_training::CODE);
    let session = session
        .test_skill(INV, skill, 4)
        .pick_nth_at(card, ability)
        .skip()
        .commit(&[])
        .skip();
    session.assert_at_turn_menu(INV);
    session
}

#[test]
fn willpower_ability_buffs_a_willpower_test() {
    // 3 willpower + 1 + 0 (token) = 4 vs 4 → succeed by 0; unbuffed it fails.
    let session = test_buying(SkillKind::Willpower, WILLPOWER_ABILITY);

    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { investigator, skill: SkillKind::Willpower, margin: 0, .. }
            if *investigator == INV
    );
    assert_eq!(
        session.state().investigators[&INV].resources,
        4,
        "1 resource paid"
    );
}

#[test]
fn combat_ability_buffs_a_combat_test() {
    let session = test_buying(SkillKind::Combat, COMBAT_ABILITY);

    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { investigator, skill: SkillKind::Combat, margin: 0, .. }
            if *investigator == INV
    );
    assert_eq!(
        session.state().investigators[&INV].resources,
        4,
        "1 resource paid"
    );
}

#[test]
fn willpower_ability_does_not_buff_a_combat_test() {
    // The row targets willpower; 3 combat + 0 vs 4 → fail by 1.
    let session = test_buying(SkillKind::Combat, WILLPOWER_ABILITY);

    assert_event!(
        session.events(),
        Event::SkillTestFailed { investigator, skill: SkillKind::Combat, by: 1, .. }
            if *investigator == INV
    );
}

#[test]
fn combat_ability_does_not_buff_a_willpower_test() {
    // The row targets combat; 3 willpower + 0 vs 4 → fail by 1.
    let session = test_buying(SkillKind::Willpower, COMBAT_ABILITY);

    assert_event!(
        session.events(),
        Event::SkillTestFailed { investigator, skill: SkillKind::Willpower, by: 1, .. }
            if *investigator == INV
    );
}

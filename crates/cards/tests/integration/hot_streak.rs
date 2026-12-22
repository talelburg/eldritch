//! Hot Streak 01057 end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01057):
//!
//! > Gain 10 resources.
//!
//! Cost 3, one `[wild]` icon, and no rulings
//! (`data/arkhamdb-faq/no-rulings.txt`).

use cards::impls::hot_streak;
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// Investigator 1's turn with Hot Streak in hand and `resources` resources.
fn board(resources: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .actions(3)
                .resources(resources)
                .hand([hot_streak::CODE]),
        )
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

#[test]
fn it_costs_three_and_an_action_and_gains_ten() {
    let session = board(4).play(INV, hot_streak::CODE);

    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.resources, 11, "4, less 3, plus 10");
    assert_eq!(inv.actions_remaining, 2);
    assert_eq!(inv.discard, [hot_streak::CODE]);
}

/// The 10 resources don't help pay for the play that gains them.
#[test]
fn it_cannot_be_played_with_two_resources() {
    let play = TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::Hand(0),
    };
    board(2).assert_rejects(|session| session.submit_off_menu(&play));
}

#[test]
fn it_commits_one_wild_icon() {
    // The stock 3 agility and its icon against 4.
    let session = board(0)
        .test_skill(INV, SkillKind::Agility, 4)
        .commit(&[hot_streak::CODE]);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
}

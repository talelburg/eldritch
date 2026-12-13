use game_core::engine::HarmAmount;
use protocol::event_log::AnsweredShare;

use super::*;

/// [`applied`], as the frame it arrives in.
fn applied_by(by: u32, what: Answered) -> ServerMessage {
    ServerMessage::Applied(applied(by, what))
}

/// The header of the one batch an `Applied` logged, as the log prints
/// it.
fn only_header(s: &ClientState) -> String {
    assert_eq!(s.log.len(), 1, "one batch logged");
    s.log_header(&s.log[0].header)
}

/// Seat 2 picked "Fight: Ghoul Priest". An account holding nobody reads
/// the pick under seat 2's name.
#[test]
fn another_investigators_pick_is_logged_under_their_name_and_label() {
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            2,
            Answered::Pick {
                label: "Fight: Ghoul Priest".into(),
                hidden: false,
            },
        ),
    );
    assert_eq!(only_header(&s), "Test Investigator 2: Fight: Ghoul Priest");
}

#[test]
fn a_commit_is_logged_with_the_cards_it_committed() {
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::PickMultiple {
                picking: MultiPick::Commit,
                labels: vec!["Guts".into(), "Overpower".into()],
                hidden: false,
            },
        ),
    );
    assert_eq!(
        only_header(&s),
        "Test Investigator 1: Commit Guts, Overpower"
    );
}

/// The account holding seat 1 reads which cards it mulliganed.
#[test]
fn a_mulligan_is_logged_with_the_cards_it_redrew() {
    let mut s = watching().you_hold_every_investigator();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::PickMultiple {
                picking: MultiPick::Mulligan,
                labels: vec!["Guts".into(), "Overpower".into()],
                hidden: true,
            },
        ),
    );
    assert_eq!(
        only_header(&s),
        "Test Investigator 1: Mulligan Guts, Overpower"
    );
}

/// An account not holding seat 1 reads how many cards it mulliganed, in
/// the singular for one.
#[test]
fn another_accounts_mulligan_of_one_card_is_logged_as_a_count() {
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::PickMultiple {
                picking: MultiPick::Mulligan,
                labels: vec!["Guts".into()],
                hidden: true,
            },
        ),
    );
    assert_eq!(only_header(&s), "Test Investigator 1: Mulligan 1 card");
}

#[test]
fn a_hand_size_discard_is_logged_with_the_cards_it_discarded() {
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::PickMultiple {
                picking: MultiPick::HandSizeDiscard,
                labels: vec!["Guts".into()],
                hidden: false,
            },
        ),
    );
    assert_eq!(only_header(&s), "Test Investigator 1: Discard Guts");
}

#[test]
fn an_empty_commit_is_logged_as_committing_nothing() {
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::PickMultiple {
                picking: MultiPick::Commit,
                labels: Vec::new(),
                hidden: false,
            },
        ),
    );
    assert_eq!(only_header(&s), "Test Investigator 1: Commit no cards");
}

/// A multi-pick on a frame that takes none says only what was picked.
#[test]
fn a_multi_pick_on_an_unrecognised_frame_is_logged_as_a_pick() {
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::PickMultiple {
                picking: MultiPick::Unrecognised,
                labels: vec!["Guts".into()],
                hidden: false,
            },
        ),
    );
    assert_eq!(only_header(&s), "Test Investigator 1: Pick Guts");
}

#[test]
fn an_empty_mulligan_is_logged_as_keeping_the_opening_hand() {
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::PickMultiple {
                picking: MultiPick::Mulligan,
                labels: Vec::new(),
                hidden: true,
            },
        ),
    );
    assert_eq!(only_header(&s), "Test Investigator 1: Keep opening hand");
}

#[test]
fn an_assigned_deal_is_logged_with_each_cards_share_in_the_order_answered() {
    let share = |label: &str, damage, horror| AnsweredShare {
        label: label.into(),
        amount: HarmAmount { damage, horror },
    };
    let mut s = watching();
    reduce(
        &mut s,
        applied_by(
            1,
            Answered::Assign {
                shares: vec![share("Beat Cop", 1, 0), share("Roland Banks", 1, 1)],
            },
        ),
    );
    assert_eq!(
        only_header(&s),
        "Test Investigator 1: Assign 1 damage to Beat Cop, 1 damage and 1 horror to Roland Banks"
    );
}

#[test]
fn a_pass_is_logged() {
    let mut s = watching();
    reduce(&mut s, applied_by(2, Answered::Pass));
    assert_eq!(only_header(&s), "Test Investigator 2: Pass");
}

#[test]
fn a_confirm_is_logged() {
    let mut s = watching();
    reduce(&mut s, applied_by(1, Answered::Confirm));
    assert_eq!(only_header(&s), "Test Investigator 1: Confirm");
}

#[test]
fn a_confirm_of_the_encounter_draw_is_logged_as_the_draw() {
    let mut s = watching();
    reduce(&mut s, applied_by(1, Answered::DrawEncounterCard));
    assert_eq!(only_header(&s), "Test Investigator 1: Draw encounter card");
}

use game_core::engine::{OptionId, OptionTarget};
use game_core::state::CommittedIndex;

use crate::test_table::{seen_by, AGNES, ALEX, DAISY, ROLAND, SAM, TAL};

use super::*;

/// What Roland's strip carries of `request` on Tal's client, the board
/// providing a `MultiSelect`.
fn rolands_strip(request: InputRequest) -> Option<StripContents> {
    strip_of(TAL, request, ROLAND)
}

/// What `investigator`'s strip carries of `request` on `you`'s client, the
/// board providing a `MultiSelect`.
fn strip_of(
    you: protocol::AccountId,
    request: InputRequest,
    investigator: InvestigatorId,
) -> Option<StripContents> {
    investigator_strip(&seen_by(you, request), investigator, true)
}

/// The labels of the options `contents` carries a button for.
fn labels(contents: &StripContents) -> Vec<&str> {
    contents.options.iter().map(|o| o.label.as_str()).collect()
}

/// A prompt asking Roland to pick one of `options`.
fn rolands_pick(prompt: &str, options: Vec<ChoiceOption>) -> InputRequest {
    InputRequest::pick_single(prompt, options).answered_by(Responder::Investigator(ROLAND))
}

#[test]
fn a_strip_names_the_prompt() {
    let strip = rolands_strip(rolands_pick(
        "Redraw your opening hand",
        vec![ChoiceOption::new(OptionId(0), "Keep")],
    ))
    .expect("a strip");
    assert_eq!(strip.prompt.as_deref(), Some("Redraw your opening hand"));
}

/// The open-turn menu is recognised by its `TurnControl` anchor, never by its
/// "Choose an action" text (ADR 0011). With every option on the board, the
/// strip has nothing to say and nothing to offer.
#[test]
fn the_open_turn_menu_with_every_option_on_the_board_has_no_strip() {
    let menu = rolands_pick(
        "Choose an action",
        vec![ChoiceOption::new(OptionId(0), "End turn").at(OptionTarget::TurnControl(ROLAND))],
    )
    .at(OptionTarget::TurnControl(ROLAND));
    assert_eq!(rolands_strip(menu), None);
}

/// Only the text: an open-turn action whose own anchor is `None` (Investigate
/// with no current location) has no board home, so the strip keeps it.
#[test]
fn the_open_turn_menu_loses_its_text_but_not_its_unanchored_action() {
    let menu = rolands_pick(
        "Choose an action",
        vec![
            ChoiceOption::new(OptionId(0), "End turn").at(OptionTarget::TurnControl(ROLAND)),
            ChoiceOption::new(OptionId(1), "Investigate"),
        ],
    )
    .at(OptionTarget::TurnControl(ROLAND));
    let strip = rolands_strip(menu).expect("a strip for Investigate");
    assert_eq!(strip.prompt, None);
    assert_eq!(labels(&strip), ["Investigate"]);
}

/// A decision's modal shows its text and its branches, so the strip carries
/// neither, but a Pass with nowhere else to go stays.
#[test]
fn under_a_decision_modal_the_strip_keeps_only_the_pass() {
    let decision = rolands_pick(
        "Choose one",
        vec![
            ChoiceOption::new(OptionId(0), "Heal 1 damage"),
            ChoiceOption::new(OptionId(1), "Heal 1 horror"),
        ],
    )
    .deciding()
    .skippable();
    let strip = rolands_strip(decision).expect("a strip for the Pass");
    assert_eq!(strip.prompt, None);
    assert!(strip.options.is_empty());
    assert_eq!(strip.pass, Some(Share::All));
}

/// With the round-end advance anchored to the act card, the strip carries
/// only the un-anchored option, in a skippable window as anywhere.
#[test]
fn a_strip_carries_only_unanchored_options() {
    let window = rolands_pick(
        "You may advance",
        vec![
            ChoiceOption::new(OptionId(0), "Advance act").at(OptionTarget::Act),
            ChoiceOption::new(OptionId(1), "Some global"),
        ],
    )
    .skippable();
    let strip = rolands_strip(window).expect("a strip");
    assert_eq!(strip.prompt.as_deref(), Some("You may advance"));
    assert_eq!(labels(&strip), ["Some global"]);
    assert_eq!(strip.pass, Some(Share::All));
}

/// The ST.7 result-order prompt anchors a committed card's result to its
/// place in the committed list, and the skill-test panel carries it there.
#[test]
fn a_strip_carries_no_committed_cards_option() {
    let order = rolands_pick(
        "Choose which result of the skill test to apply next.",
        vec![
            ChoiceOption::new(OptionId(0), "Result of the act").at(OptionTarget::Act),
            ChoiceOption::new(OptionId(1), "Result of Guts").at(OptionTarget::CommittedCard {
                index: CommittedIndex(0),
            }),
        ],
    );
    let strip = rolands_strip(order).expect("a strip naming the prompt");
    assert!(strip.options.is_empty());
}

/// A `PickMultiple` gets the Confirm that submits the selection, with the
/// count it admits.
#[test]
fn a_pick_multiple_carries_its_confirm_with_the_count_asked() {
    let discard = InputRequest::pick_multiple(
        "Choose 1 card to discard",
        vec![
            ChoiceOption::new(OptionId(0), "Flashlight"),
            ChoiceOption::new(OptionId(1), "Knife"),
        ],
        PickCount::exactly(1),
    )
    .answered_by(Responder::Investigator(ROLAND));
    let strip = rolands_strip(discard).expect("a strip");
    assert_eq!(strip.multi_confirm, Some(PickCount::exactly(1)));
}

/// An un-anchored `Confirm` the skill-test panel is not carrying gets the
/// strip's fallback Confirm, so it is never unreachable.
#[test]
fn an_unanchored_confirm_gets_the_fallback_confirm() {
    let confirm =
        InputRequest::confirm("Something happened").answered_by(Responder::Investigator(ROLAND));
    let strip = rolands_strip(confirm).expect("a strip");
    assert_eq!(strip.prompt.as_deref(), Some("Something happened"));
    assert!(strip.confirm_fallback);
}

/// The Mythos draw's button is on the encounter deck: the strip names the
/// prompt but carries no second Confirm.
#[test]
fn an_anchored_confirm_gets_its_text_but_no_strip_confirm() {
    let draw = InputRequest::confirm("Draw")
        .at(OptionTarget::EncounterDeck)
        .answered_by(Responder::Investigator(ROLAND));
    let strip = rolands_strip(draw).expect("a strip naming the prompt");
    assert_eq!(strip.prompt.as_deref(), Some("Draw"));
    assert!(!strip.confirm_fallback);
}

/// A window Roland, Daisy and Agnes answer, each offered one un-anchored
/// reaction, and one option offered to no one.
fn three_reactions() -> InputRequest {
    InputRequest::pick_single(
        "You may trigger",
        vec![
            ChoiceOption::new(OptionId(0), "Roland's reaction").offered_to(ROLAND),
            ChoiceOption::new(OptionId(1), "Daisy's reaction").offered_to(DAISY),
            ChoiceOption::new(OptionId(2), "Agnes's reaction").offered_to(AGNES),
            ChoiceOption::new(OptionId(3), "No one's option"),
        ],
    )
    .skippable()
    .answered_by(Responder::Several)
}

/// In a window several answer, each strip carries the prompt, its own
/// investigator's option and a Pass for them alone (ADR 0019). The first of
/// Tal's strips, Roland's, also carries the option naming no investigator,
/// which the store answers as him.
#[test]
fn in_a_window_several_answer_each_strip_carries_its_own_option_and_pass() {
    let roland = strip_of(TAL, three_reactions(), ROLAND).expect("Roland's strip");
    assert_eq!(roland.prompt.as_deref(), Some("You may trigger"));
    assert_eq!(labels(&roland), ["Roland's reaction", "No one's option"]);
    assert_eq!(
        roland.pass,
        Some(Share::Own {
            investigator: ROLAND,
            first: true,
        })
    );

    let agnes = strip_of(TAL, three_reactions(), AGNES).expect("Agnes's strip");
    assert_eq!(agnes.prompt.as_deref(), Some("You may trigger"));
    assert_eq!(labels(&agnes), ["Agnes's reaction"]);
    assert_eq!(
        agnes.pass,
        Some(Share::Own {
            investigator: AGNES,
            first: false,
        })
    );
}

/// Only the first strip carries a `PickMultiple`'s Confirm in a window
/// several answer.
#[test]
fn in_a_window_several_answer_only_the_first_strip_carries_the_confirm() {
    let commit = InputRequest::pick_multiple(
        "Commit",
        vec![
            ChoiceOption::new(OptionId(0), "Roland's card").offered_to(ROLAND),
            ChoiceOption::new(OptionId(1), "Agnes's card").offered_to(AGNES),
        ],
        PickCount::up_to(2),
    )
    .answered_by(Responder::Several);
    let roland = strip_of(TAL, commit.clone(), ROLAND).expect("Roland's strip");
    let agnes = strip_of(TAL, commit, AGNES).expect("Agnes's strip");
    assert_eq!(roland.multi_confirm, Some(PickCount::up_to(2)));
    assert_eq!(agnes.multi_confirm, None);
}

/// Sam holds Daisy alone of the three asked: his one strip carries Daisy's
/// option and a Pass for her, and is the first of his, so it also carries
/// the option naming no investigator.
#[test]
fn an_account_holding_one_answerer_gets_its_option_and_a_pass_for_them() {
    let daisy = strip_of(SAM, three_reactions(), DAISY).expect("Daisy's strip");
    assert_eq!(labels(&daisy), ["Daisy's reaction", "No one's option"]);
    assert_eq!(
        daisy.pass,
        Some(Share::Own {
            investigator: DAISY,
            first: true,
        })
    );
    assert_eq!(strip_of(SAM, three_reactions(), ROLAND), None);
}

/// Alex, a viewer, holds nobody: no investigator's strip offers him an
/// option or a Pass, or says anything.
#[test]
fn a_viewer_has_no_strip() {
    for investigator in [ROLAND, DAISY, AGNES] {
        assert_eq!(
            strip_of(ALEX, three_reactions(), investigator),
            None,
            "{investigator:?}"
        );
    }
}

/// Once only Agnes still holds an option in a window several answer, hers is
/// Tal's one strip: it carries her option and a single Pass for her.
#[test]
fn a_window_one_still_answers_has_one_strip_with_a_pass_for_them() {
    let window = InputRequest::pick_single(
        "You may trigger",
        vec![ChoiceOption::new(OptionId(2), "Agnes's reaction").offered_to(AGNES)],
    )
    .skippable()
    .answered_by(Responder::Several);
    let agnes = strip_of(TAL, window.clone(), AGNES).expect("Agnes's strip");
    assert_eq!(labels(&agnes), ["Agnes's reaction"]);
    assert_eq!(
        agnes.pass,
        Some(Share::Own {
            investigator: AGNES,
            first: true,
        })
    );
    assert_eq!(strip_of(TAL, window, ROLAND), None);
}

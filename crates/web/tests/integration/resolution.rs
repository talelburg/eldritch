//! The resolution overlay: a finished scenario's story, instructions and What
//! happened, over its final board and again from the campaign page; and the
//! strip that stands in for it while its player looks at the board.
//!
//! Each board is The Gathering's, whose text is quoted from
//! `data/campaign-guides/night-of-the-zealot/the_gathering.md`.
#![cfg(target_arch = "wasm32")]

use game_core::engine::{EngineOutcome, InputRequest};
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioId};
use game_core::state::{GameState, GameStateBuilder, InvestigatorFate, InvestigatorId};
use game_core::test_support::{self, seat};
use leptos::prelude::*;
use leptos::task;
use protocol::campaign_page::CampaignPageView;
use protocol::event_log::Answered;
use protocol::logged_answer::LoggedResponse;
use protocol::{Applied, LogPosition, ServerMessage};
use wasm_bindgen_test::*;
use web::store::ConnStatus;

use crate::campaign_page::{after_the_gathering_with, mount_page, page_arrives};
use crate::common::{self, arrives, BoardHandle, Run, Style, YOU};
use crate::lobby::{click, texts, SAM};

/// Resolution 1: the house burns.
const R1: ScenarioEnding = ScenarioEnding::Resolution(ResolutionId::new(1));

/// The overlay.
const OVERLAY: &str = ".resolution-overlay";
/// The strip above the board.
const STRIP: &str = ".resolution-strip";

/// What the campaign page says happened at [`R1`].
const HAPPENED: [&str; 4] = [
    "Campaign log: your house has burned to the ground.",
    "Roland Banks: 1 mental trauma.",
    "Roland Banks earns 4 experience: Ghoul Priest 2, bonus 2.",
    "Daisy Walker was killed.",
];

/// Roland's board of The Gathering, at `ending`.
fn gathering(ending: Option<ScenarioEnding>) -> GameState {
    let mut state = GameStateBuilder::new()
        .with_registries(scenarios::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001"))
        .build();
    state.scenario_id = Some(ScenarioId::new("the-gathering"));
    state.ending = ending;
    state
}

/// A prompt Roland's player has to acknowledge.
fn a_prompt() -> EngineOutcome {
    test_support::awaiting_request(InputRequest::confirm("Continue"))
}

/// The board of The Gathering, with a prompt waiting and no ending reached.
async fn mount_playing() -> BoardHandle {
    common::mount_board(
        common::hello(gathering(None), a_prompt()),
        scenarios::TEST_REGISTRIES,
    )
    .await
}

/// The answer to the prompt at `answered` arrives, leaving the game at `ending`
/// with `outcome`.
async fn answered(
    handle: &BoardHandle,
    answered: i64,
    ending: ScenarioEnding,
    outcome: EngineOutcome,
) {
    arrives(
        handle,
        ServerMessage::Applied(Applied {
            answered: LogPosition(answered),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            what: Answered::Confirm,
            prompt: LogPosition(answered + 1),
            state: Box::new(gathering(Some(ending))),
            events: Vec::new(),
            outcome,
        }),
    )
    .await;
}

/// A board on which The Gathering has just finished at `ending`, before the
/// campaign page arrives.
async fn mount_finished(ending: ScenarioEnding) -> BoardHandle {
    let handle = mount_playing().await;
    answered(&handle, 0, ending, EngineOutcome::Done).await;
    handle
}

/// The campaign page after The Gathering's [`R1`].
fn page() -> CampaignPageView {
    after_the_gathering_with(InvestigatorFate::Killed)
}

/// [`mount_finished`] at [`R1`], with the page after it held.
async fn mount_finished_with_page() -> BoardHandle {
    let handle = mount_finished(R1).await;
    page_arrives(&handle, page(), YOU).await;
    handle
}

/// The texts `sel` matches in the overlay.
fn in_overlay(handle: &BoardHandle, sel: &str) -> Vec<String> {
    texts(handle, &format!("{OVERLAY} {sel}"))
}

/// Whether the overlay is up.
fn is_open(handle: &BoardHandle) -> bool {
    common::count(&handle.root, OVERLAY) == 1
}

#[wasm_bindgen_test]
async fn each_of_the_gatherings_endings_opens_with_its_own_story_and_instructions() {
    let endings = [
        (
            ScenarioEnding::NoResolution,
            "If no resolution was reached (each investigator resigned or was defeated)",
            "You barely manage to escape your house with your lives.",
            4,
            "In your Campaign Log, record that your house is still standing.",
        ),
        (
            R1,
            "Resolution 1",
            "You nod and allow the red-haired woman to set the walls and floor of your house \
             ablaze.",
            4,
            "In your Campaign Log, record that your house has burned to the ground.",
        ),
        (
            ScenarioEnding::Resolution(ResolutionId::new(2)),
            "Resolution 2",
            "You refuse to follow the overzealous woman’s order and kick her out of your home",
            3,
            "In your Campaign Log, record that your house is still standing.",
        ),
        (
            ScenarioEnding::Resolution(ResolutionId::new(3)),
            "Resolution 3",
            "You run to the hallway to try to find a way to escape the house,",
            5,
            "In your Campaign Log, record that Lita was forced to find others to help her cause.",
        ),
    ];
    for (ending, title, story, count, first) in endings {
        let handle = mount_finished(ending).await;

        assert_eq!(in_overlay(&handle, ".box-label"), ["The Gathering"]);
        assert_eq!(in_overlay(&handle, "h2"), [title]);
        let [paragraph] = &in_overlay(&handle, ".resolution-story p")[..] else {
            panic!("{title} has a story of one paragraph");
        };
        assert!(paragraph.starts_with(story), "{title}: {paragraph}");
        let instructions = in_overlay(&handle, ".resolution-instructions li");
        assert_eq!(instructions.len(), count, "{title}: {instructions:?}");
        assert_eq!(instructions[0], first);
        assert_eq!(
            in_overlay(&handle, "button"),
            ["Look at the board", "Continue to the campaign page"]
        );
    }
}

/// The runs of each instruction in the overlay.
fn instructions(handle: &BoardHandle) -> Vec<Vec<Run>> {
    common::all(
        &handle.root,
        &format!("{OVERLAY} .resolution-instructions li"),
    )
    .iter()
    .map(common::styled_runs)
    .collect()
}

#[wasm_bindgen_test]
async fn the_story_and_what_the_log_records_are_in_italics_and_killed_is_in_bold() {
    common::inject_style();
    let handle = mount_finished(ScenarioEnding::Resolution(ResolutionId::new(3))).await;

    let story = common::styled_runs(&common::one(
        &handle.root,
        &format!("{OVERLAY} .resolution-story p"),
    ));
    assert!(matches!(&story[..], [(_, Style::Italic)]), "{story:?}");

    let instructions = instructions(&handle);
    let records = "In your Campaign Log, record that ".to_owned();
    assert_eq!(
        instructions[0],
        [
            (records, Style::Upright),
            (
                "Lita was forced to find others to help her cause".to_owned(),
                Style::Italic
            ),
            (".".to_owned(), Style::Upright),
        ]
    );
    assert_eq!(
        instructions[3][..2],
        [
            (
                "Each investigator who has not resigned is ".to_owned(),
                Style::Upright
            ),
            ("killed".to_owned(), Style::Bold),
        ]
    );
    assert!(!in_overlay(&handle, ":is(h2, p, li)").concat().contains('*'));
}

/// A scenario whose guide's text isn't carried: The Midnight Masks isn't built.
#[wasm_bindgen_test]
async fn an_ending_with_no_text_shows_its_title_alone() {
    let handle = mount_finished(ScenarioEnding::NoResolution).await;
    handle.store.update(|s| {
        s.game.as_mut().expect("a game").scenario_id = Some(ScenarioId::new("the-midnight-masks"));
    });
    task::tick().await;

    assert_eq!(in_overlay(&handle, ".box-label"), ["The Midnight Masks"]);
    assert_eq!(in_overlay(&handle, "h2"), ["No resolution reached"]);
    assert!(in_overlay(&handle, "p, li").is_empty());
}

#[wasm_bindgen_test]
async fn what_happened_is_missing_until_the_page_arrives_and_then_fills_in() {
    let handle = mount_finished(R1).await;
    assert!(in_overlay(&handle, ".resolution-happened").is_empty());

    page_arrives(&handle, page(), YOU).await;

    assert!(is_open(&handle));
    assert_eq!(in_overlay(&handle, ".resolution-happened li"), HAPPENED);
}

/// The held page is of a later scenario: this client was away for all of it.
#[wasm_bindgen_test]
async fn a_page_telling_of_another_scenario_adds_nothing_to_this_ones_resolution() {
    let handle = mount_finished(R1).await;
    let mut later = page();
    later
        .what_happened
        .as_mut()
        .expect("it is after one")
        .scenario = ScenarioId::new("the-midnight-masks");

    page_arrives(&handle, later, YOU).await;

    assert!(in_overlay(&handle, ".resolution-happened").is_empty());
}

/// Roland's player still has Cover Up 01007 to answer for once the ending is
/// reached.
#[wasm_bindgen_test]
async fn while_the_ending_resolves_the_banner_is_up_and_the_overlay_waits() {
    let handle = mount_playing().await;

    answered(&handle, 0, R1, a_prompt()).await;
    assert!(!is_open(&handle));
    assert!(texts(&handle, STRIP).is_empty());
    assert_eq!(
        texts(&handle, ".resolution"),
        ["The scenario is ending: Resolution 1"]
    );

    answered(&handle, 1, R1, EngineOutcome::Done).await;
    assert!(is_open(&handle));
    assert!(texts(&handle, ".resolution").is_empty());
}

#[wasm_bindgen_test]
async fn a_player_looks_at_the_board_reads_again_and_continues() {
    let handle = mount_finished_with_page().await;
    assert!(texts(&handle, STRIP).is_empty(), "the overlay says it");

    common::press(&handle, OVERLAY, "Look at the board").await;
    assert!(!is_open(&handle));
    assert_eq!(
        texts(&handle, &format!("{STRIP} .strip-title")),
        ["The Gathering is over: Resolution 1."]
    );
    assert_eq!(texts(&handle, ".board .game").len(), 1);

    common::press(&handle, STRIP, "Read the resolution").await;
    assert!(is_open(&handle));

    common::press(&handle, OVERLAY, "Continue to the campaign page").await;
    assert!(!is_open(&handle));
    assert!(texts(&handle, STRIP).is_empty());
    assert!(texts(&handle, ".resolution").is_empty());
    assert_eq!(texts(&handle, ".campaign-page").len(), 1);
}

#[wasm_bindgen_test]
async fn the_strip_names_an_ending_with_no_resolution_and_continues_too() {
    let handle = mount_finished(ScenarioEnding::NoResolution).await;
    page_arrives(&handle, page(), YOU).await;

    common::press(&handle, OVERLAY, "Look at the board").await;
    assert_eq!(
        texts(&handle, &format!("{STRIP} .strip-title")),
        ["The Gathering is over: no resolution reached."]
    );
    common::press(&handle, STRIP, "Continue to the campaign page").await;
    assert_eq!(texts(&handle, ".campaign-page").len(), 1);
}

/// Somebody else marks ready, answers an offer or joins: each sends everyone a
/// page.
#[wasm_bindgen_test]
async fn a_later_page_leaves_a_reader_where_they_are() {
    let handle = mount_finished_with_page().await;

    page_arrives(&handle, page(), YOU).await;

    assert!(is_open(&handle));
    assert!(texts(&handle, ".campaign-page").is_empty());
}

#[wasm_bindgen_test]
async fn the_overlay_and_the_strip_work_while_the_connection_is_down() {
    let handle = mount_finished_with_page().await;
    handle.store.update(|s| s.status = ConnStatus::Reconnecting);
    task::tick().await;

    common::assert_live(&common::one(&handle.root, OVERLAY), "the overlay");
    common::press(&handle, OVERLAY, "Look at the board").await;
    common::assert_live(&common::one(&handle.root, STRIP), "the strip");
    common::press(&handle, STRIP, "Continue to the campaign page").await;
    assert_eq!(texts(&handle, ".campaign-page").len(), 1);
}

#[wasm_bindgen_test]
async fn a_board_opened_on_a_finished_game_shows_the_strip() {
    let handle = common::mount_board(
        common::hello(gathering(Some(R1)), EngineOutcome::Done),
        scenarios::TEST_REGISTRIES,
    )
    .await;

    assert!(!is_open(&handle));
    assert_eq!(texts(&handle, STRIP).len(), 1);
}

#[wasm_bindgen_test]
async fn the_overlay_is_on_top_of_the_board() {
    common::inject_style();
    let handle = mount_finished_with_page().await;
    let overlay = common::one(&handle.root, OVERLAY);

    let hit = common::hit_at_centre(&overlay).expect("the overlay is on screen");
    assert!(
        overlay.contains(Some(&hit)),
        "the overlay is on top at its centre, not <{}.{}>",
        hit.tag_name(),
        hit.class_name()
    );
}

/// The page tells it from what is stored, with no game held at all: the
/// finished game may no longer replay.
#[wasm_bindgen_test]
async fn the_campaign_page_opens_the_same_text_with_only_close() {
    common::inject_style();
    let handle = mount_page(page(), SAM, false).await;
    assert!(!is_open(&handle));

    common::press(&handle, ".what-happened", "Read the resolution").await;

    assert_eq!(in_overlay(&handle, "h2"), ["Resolution 1"]);
    assert_eq!(in_overlay(&handle, ".resolution-story p").len(), 1);
    let instructions = instructions(&handle);
    assert_eq!(instructions.len(), 4);
    assert_eq!(
        instructions[0][1],
        (
            "your house has burned to the ground".to_owned(),
            Style::Italic
        )
    );
    assert_eq!(in_overlay(&handle, ".resolution-happened li"), HAPPENED);
    assert_eq!(in_overlay(&handle, "button"), ["Close"]);

    click(&handle, &format!("{OVERLAY} button"));
    task::tick().await;
    assert!(!is_open(&handle));
    assert_eq!(texts(&handle, ".campaign-page").len(), 1);
}

/// The page names the ending in the client's words, and the overlay over it in
/// the guide's.
#[wasm_bindgen_test]
async fn the_campaign_page_keeps_the_short_name_of_an_ending_with_no_resolution() {
    let mut view = page();
    view.what_happened.as_mut().expect("it is after one").ending = ScenarioEnding::NoResolution;
    let handle = mount_page(view, SAM, false).await;

    common::press(&handle, ".what-happened", "Read the resolution").await;

    let [last_scenario] = &texts(&handle, ".what-happened")[..] else {
        panic!("the page tells of one scenario");
    };
    assert!(
        last_scenario.contains("The Gathering: No resolution reached"),
        "{last_scenario}"
    );
    assert_eq!(
        in_overlay(&handle, "h2"),
        ["If no resolution was reached (each investigator resigned or was defeated)"]
    );
}

#[wasm_bindgen_test]
async fn an_ended_campaigns_page_opens_its_last_resolution() {
    let mut view = page();
    view.ended = true;
    let handle = mount_page(view, SAM, false).await;

    common::press(&handle, ".what-happened", "Read the resolution").await;

    assert_eq!(in_overlay(&handle, "h2"), ["Resolution 1"]);
}

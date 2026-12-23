//! The scenario introduction's overlay: what the campaign guide prints before a scenario
//! is set up, opened by the last mulligan, with the lead's button that starts
//! setup, and read again from the lead's strip and the ⋯ menu.
//!
//! A guide that sends the reader from passage to passage has a page for each.
//!
//! Each game is Tal's, with Sam and Jo as members. Tal, [`YOU`], holds Roland
//! Banks, who leads, Sam holds Daisy Walker, and Jo is a viewer. The scenario is
//! The Gathering but where a test says otherwise.
#![cfg(target_arch = "wasm32")]

use game_core::action::InputResponse;
use game_core::creation::CreationInputs;
use game_core::engine::{self, EngineOutcome, InputRequest, Registries};
use game_core::event::Event;
use game_core::scenario::{
    GuideLine, Passage, ScenarioEnding, ScenarioId, ScenarioModule, ScenarioRegistry,
};
use game_core::state::{CampaignNote, GameState, InvestigatorId};
use game_core::test_support::{self, TestSession, NO_OP_MODULE};
use leptos::prelude::*;
use leptos::task;
use protocol::event_log::{Answered, LogBatch};
use protocol::lobby::Member;
use protocol::logged_answer::LoggedResponse;
use protocol::{AccountId, Applied, Assignment, LogPosition, Refusal, ServerMessage};
use scenarios::the_gathering;
use wasm_bindgen_test::*;
use web::store::{self, ClientState, ConnStatus};

use crate::common::{self, arrives, BoardHandle, Harness, Run, Style, YOU};
use crate::double_click::click_counted;
use crate::lobby::{texts, SAM};
use crate::more_menu::{choose, open_menu};
use crate::reassign::BOARD_MENU;

/// Jo, a member holding no investigator.
const JO: AccountId = AccountId(3);
/// Roland Banks, Tal's, who leads.
const ROLAND: InvestigatorId = InvestigatorId(1);
/// Daisy Walker, Sam's.
const DAISY: InvestigatorId = InvestigatorId(2);

/// The overlay.
const OVERLAY: &str = ".introduction-overlay";
/// The lead's strip.
const STRIP: &str = ".lead-strip";
const SET_UP: &str = "Set up the scenario";
const READ: &str = "Read the introduction";
const BACK: &str = "Back";
const CONTINUE: &str = "Continue";

/// What a game of `scenario` is created from, in a campaign with an empty log.
fn inputs_of(scenario: &str) -> CreationInputs {
    let roster = ["01001", "01002"].map(|code| test_support::roster_entry(code, vec![]));
    CreationInputs {
        scenario_id: ScenarioId::new(scenario),
        interactive_acknowledge: true,
        ..test_support::stock_inputs(roster.into())
    }
}

/// A game of `scenario` under `registries` at its last mulligan, Daisy's.
fn at_the_last_mulligan(scenario: &str, registries: Registries) -> TestSession {
    created_at_the_last_mulligan(&inputs_of(scenario), registries)
}

/// The game `inputs` create under `registries` at its last mulligan, Daisy's.
fn created_at_the_last_mulligan(inputs: &CreationInputs, registries: Registries) -> TestSession {
    let started = engine::start_game(inputs, registries).expect("the game starts");
    TestSession::new(started.state, registries).choose_from_hand(&[])
}

/// The Gathering, waiting for the lead to start setup.
fn awaiting_setup() -> TestSession {
    at_the_last_mulligan(the_gathering::ID, scenarios::TEST_REGISTRIES).choose_from_hand(&[])
}

/// The Gathering, set up.
fn in_round_one() -> TestSession {
    awaiting_setup().confirm()
}

/// What `session` rests at, as a frame carries it.
fn resting_at(session: &TestSession) -> EngineOutcome {
    test_support::awaiting_request(session.prompt().clone())
}

/// The `Hello` `you` connects with while the game is at `state` with `outcome`,
/// its event log holding only what Start emitted, `start`.
fn hello_to(
    you: AccountId,
    state: &GameState,
    outcome: EngineOutcome,
    start: Vec<Event>,
) -> ServerMessage {
    let members: Vec<Member> = [(YOU, "Tal"), (SAM, "Sam"), (JO, "Jo")]
        .into_iter()
        .map(|(account, name)| Member {
            account,
            display_name: name.to_string(),
        })
        .collect();
    ServerMessage::Hello {
        build: protocol::build_id().to_string(),
        you,
        creator: YOU,
        online: common::all_online(&members),
        members,
        assigned: Assignment::from_iter([(ROLAND, YOU), (DAISY, SAM)]),
        prompt: LogPosition(0),
        state: Box::new(state.clone()),
        outcome,
        log: vec![LogBatch::start(start)],
        campaign: common::a_campaign(),
    }
}

/// The board as `you` sees it on opening the link while the game is at `state`
/// with `outcome`.
async fn mount_as(
    you: AccountId,
    state: &GameState,
    outcome: EngineOutcome,
    registries: Registries,
) -> BoardHandle {
    let hello = hello_to(you, state, outcome, Vec::new());
    let frame = serde_json::to_string(&hello).expect("a Hello serializes");
    let mut client = ClientState::default();
    store::receive(&mut client, registries.cards, &frame);
    common::mount_board(client, registries).await
}

/// [`mount_as`], with The Gathering resting at `session`.
async fn opened_by(you: AccountId, session: &TestSession) -> BoardHandle {
    let outcome = resting_at(session);
    mount_as(you, session.state(), outcome, scenarios::TEST_REGISTRIES).await
}

/// An answer arrives, leaving the game at `session`.
async fn answer_reaches(handle: &BoardHandle, session: &TestSession) {
    let answered = handle.store.with_untracked(|s| s.prompt);
    arrives(
        handle,
        ServerMessage::Applied(Applied {
            answered,
            by: ROLAND,
            response: LoggedResponse::Confirm,
            what: Answered::Confirm,
            prompt: LogPosition(answered.0 + 1),
            state: Box::new(session.state().clone()),
            events: Vec::new(),
            outcome: resting_at(session),
        }),
    )
    .await;
}

/// Whether the overlay is up.
fn is_open(handle: &BoardHandle) -> bool {
    common::count(&handle.root, OVERLAY) == 1
}

/// The buttons `within` has, by label.
fn buttons(handle: &BoardHandle, within: &str) -> Vec<String> {
    texts(handle, &format!("{within} button"))
}

/// The locations on the map, by name.
fn on_the_map(handle: &BoardHandle) -> Vec<String> {
    common::all(&handle.root, ".map-location")
        .iter()
        .filter_map(|node| node.get_attribute("data-loc"))
        .collect()
}

#[wasm_bindgen_test]
async fn the_last_mulligan_opens_the_guides_page_over_an_empty_map() {
    let last = at_the_last_mulligan(the_gathering::ID, scenarios::TEST_REGISTRIES);
    let handle = opened_by(SAM, &last).await;
    assert!(!is_open(&handle), "Daisy's hand is still to be kept");

    answer_reaches(&handle, &awaiting_setup()).await;

    assert!(is_open(&handle));
    assert_eq!(
        texts(&handle, &format!("{OVERLAY} h2")),
        ["Part I: The Gathering", "Setup"]
    );
    let [story] = &texts(&handle, &format!("{OVERLAY} p"))[..] else {
        panic!("the introduction is one paragraph");
    };
    assert!(story.starts_with("You and your partners have been investigating strange events"));
    let bullets = texts(&handle, &format!("{OVERLAY} li"));
    assert_eq!(bullets.len(), 4, "{bullets:?}");
    assert_eq!(
        bullets[2],
        "Set the Ghoul Priest and Lita Chantler cards aside, out of play."
    );
    assert!(on_the_map(&handle).is_empty());
}

#[wasm_bindgen_test]
async fn the_lead_starts_setup_from_the_overlay_which_closes_once_the_board_is_there() {
    let waiting = awaiting_setup();
    let mut h = Harness::mount_with(
        waiting.state().clone(),
        resting_at(&waiting),
        scenarios::TEST_REGISTRIES,
    )
    .await;
    assert_eq!(buttons(&h.board, OVERLAY), ["Close", SET_UP]);

    common::press(&h.board, OVERLAY, SET_UP).await;
    assert!(is_open(&h.board), "the server hasn't answered yet");

    h.pump().await;
    assert!(!is_open(&h.board));
    assert_eq!(on_the_map(&h.board), ["Study"]);
}

#[wasm_bindgen_test]
async fn a_refused_setup_leaves_the_overlay_up_and_its_button_sends_again() {
    let mut handle = opened_by(YOU, &awaiting_setup()).await;
    common::press(&handle, OVERLAY, SET_UP).await;
    assert_eq!(common::submitted(&mut handle), InputResponse::Confirm);

    arrives(&handle, ServerMessage::Rejected(Refusal::Failed)).await;
    assert!(is_open(&handle));

    common::press(&handle, OVERLAY, SET_UP).await;
    assert_eq!(common::submitted(&mut handle), InputResponse::Confirm);
}

#[wasm_bindgen_test]
async fn sam_has_only_close_and_reads_on_when_the_lead_starts_setup() {
    let handle = opened_by(SAM, &awaiting_setup()).await;
    assert_eq!(buttons(&handle, OVERLAY), ["Close"]);

    answer_reaches(&handle, &in_round_one()).await;
    assert!(is_open(&handle));
    assert_eq!(on_the_map(&handle), ["Study"]);

    common::press(&handle, OVERLAY, "Close").await;
    assert!(!is_open(&handle));
}

#[wasm_bindgen_test]
async fn sam_closing_early_sees_the_game_wait_for_the_lead() {
    let mut handle = opened_by(SAM, &awaiting_setup()).await;

    common::press(&handle, OVERLAY, "Close").await;

    assert!(!is_open(&handle));
    assert!(handle.rx.try_recv().is_err(), "closing sends nothing");
    assert_eq!(
        texts(&handle, ".lead-waiting"),
        ["Waiting for the lead investigator, Roland Banks (Tal)"]
    );
}

#[wasm_bindgen_test]
async fn the_lead_closes_it_reads_it_again_and_starts_setup_from_the_strip() {
    let waiting = awaiting_setup();
    let mut h = Harness::mount_with(
        waiting.state().clone(),
        resting_at(&waiting),
        scenarios::TEST_REGISTRIES,
    )
    .await;

    common::press(&h.board, OVERLAY, "Close").await;
    assert!(!is_open(&h.board));
    assert!(on_the_map(&h.board).is_empty(), "setup hasn't started");
    assert_eq!(buttons(&h.board, STRIP), [SET_UP, READ]);
    assert!(h.absent(".lead-strip .prompt"), "the button says it");

    common::press(&h.board, STRIP, READ).await;
    assert!(is_open(&h.board));
    common::press(&h.board, OVERLAY, "Close").await;

    common::press(&h.board, STRIP, SET_UP).await;
    h.pump().await;
    assert!(!is_open(&h.board));
    assert_eq!(on_the_map(&h.board), ["Study"]);
}

#[wasm_bindgen_test]
async fn the_button_moves_with_the_lead_when_they_are_reassigned() {
    let sam = opened_by(SAM, &awaiting_setup()).await;
    let tal = opened_by(YOU, &awaiting_setup()).await;
    let sam_takes_roland = || ServerMessage::Assigned {
        by: YOU,
        investigator: ROLAND,
        assigned: Assignment::all_to(SAM, [ROLAND, DAISY]),
    };

    arrives(&sam, sam_takes_roland()).await;
    assert_eq!(buttons(&sam, OVERLAY), ["Close", SET_UP]);
    assert_eq!(buttons(&sam, STRIP), [SET_UP, READ]);

    arrives(&tal, sam_takes_roland()).await;
    assert!(is_open(&tal));
    assert_eq!(buttons(&tal, OVERLAY), ["Close"]);
    assert_eq!(texts(&tal, ".lead-waiting").len(), 1);
}

#[wasm_bindgen_test]
async fn a_viewer_reads_it_from_the_menu_during_the_scenario() {
    let handle = opened_by(JO, &in_round_one()).await;
    assert!(
        !is_open(&handle),
        "setup is over, so it doesn't open itself"
    );

    assert_eq!(open_menu(&handle, BOARD_MENU).await, [READ]);
    choose(&handle, BOARD_MENU, READ).await;

    assert!(is_open(&handle));
    assert_eq!(buttons(&handle, OVERLAY), ["Close"]);
}

/// A viewer's ⋯ menu has no other entry, so without this one it isn't there.
#[wasm_bindgen_test]
async fn the_menu_offers_it_neither_during_the_mulligans_nor_once_an_ending_is_reached() {
    let last = at_the_last_mulligan(the_gathering::ID, scenarios::TEST_REGISTRIES);
    let mut ended = in_round_one().state().clone();
    ended.ending = Some(ScenarioEnding::NoResolution);
    let resolving = test_support::awaiting_request(InputRequest::confirm("Continue"));

    for (state, outcome) in [(last.state(), resting_at(&last)), (&ended, resolving)] {
        let handle = mount_as(JO, state, outcome, scenarios::TEST_REGISTRIES).await;
        assert!(texts(&handle, ".board-menu .more-menu-toggle").is_empty());
    }
}

#[wasm_bindgen_test]
async fn while_disconnected_it_closes_and_does_not_start_setup() {
    let handle = opened_by(YOU, &awaiting_setup()).await;
    handle.store.update(|s| s.status = ConnStatus::Reconnecting);
    task::tick().await;

    assert!(is_open(&handle));
    common::assert_live(&common::one(&handle.root, OVERLAY), "the overlay");
    let disabled = texts(&handle, &format!("{OVERLAY} button:disabled"));
    assert_eq!(disabled, [SET_UP]);

    common::press(&handle, OVERLAY, "Close").await;
    assert!(!is_open(&handle));
}

/// The overlay opens under the pointer that kept the last hand.
#[wasm_bindgen_test]
async fn the_second_click_of_a_double_click_does_not_start_setup() {
    let mut handle = opened_by(YOU, &awaiting_setup()).await;

    click_counted(&common::one(&handle.root, &format!("{OVERLAY} .set-up")), 2).await;

    assert!(handle.rx.try_recv().is_err());
}

#[wasm_bindgen_test]
async fn the_overlay_is_on_top_of_the_board() {
    common::inject_style();
    let handle = opened_by(YOU, &awaiting_setup()).await;
    let overlay = common::one(&handle.root, OVERLAY);

    let hit = common::hit_at_centre(&overlay).expect("the overlay is on screen");
    assert!(
        overlay.contains(Some(&hit)),
        "the overlay is on top at its centre, not <{}.{}>",
        hit.tag_name(),
        hit.class_name()
    );
}

/// The stock scenario has no guide.
#[wasm_bindgen_test]
async fn a_scenario_with_no_introduction_has_no_overlay_and_no_entry() {
    let waiting = at_the_last_mulligan(test_support::STOCK_SCENARIO, cards::TEST_REGISTRIES)
        .choose_from_hand(&[]);
    let outcome = resting_at(&waiting);

    let tal = mount_as(
        YOU,
        waiting.state(),
        outcome.clone(),
        cards::TEST_REGISTRIES,
    )
    .await;
    assert!(!is_open(&tal));
    assert_eq!(buttons(&tal, STRIP), [SET_UP]);

    let jo = mount_as(JO, waiting.state(), outcome, cards::TEST_REGISTRIES).await;
    assert!(!is_open(&jo));
    assert!(texts(&jo, ".board-menu .more-menu-toggle").is_empty());
}

/// The id of a made-up scenario whose page mixes every kind of line and of
/// emphasis, and symbol tokens beside both. The skull glyph's codepoint is `m`.
const MIXED: &str = "_introduction_mixed";

static MIXED_MODULE: ScenarioModule = ScenarioModule {
    introduction: |_| {
        vec![&[
            GuideLine::Heading("Setup"),
            GuideLine::Bullet("Gather the sets."),
            GuideLine::Bullet("Choose a house:"),
            GuideLine::SubBullet("If it stands, yours."),
            GuideLine::Bullet("Shuffle."),
            GuideLine::Paragraph("Note: the deck is small."),
            GuideLine::Step("1. Draw the [skull]."),
            GuideLine::SubBullet("Then the rest."),
            GuideLine::Bullet("Begin."),
            GuideLine::Paragraph("*A story of **dread** and* [skull]*, told.*"),
            GuideLine::SubBullet("**Easy (*a story*):** +1, [skull]."),
            GuideLine::Bullet("Find a ***Madness*** weakness, **[skull] or *worse***."),
        ]]
    },
    ..NO_OP_MODULE
};

static MIXED_SCENARIOS: ScenarioRegistry = ScenarioRegistry {
    module_for: |id| (id.as_str() == MIXED).then_some(&MIXED_MODULE),
};

/// The board as Sam sees it on opening the link while the made-up scenario waits
/// for the lead to start setup.
async fn mount_mixed() -> BoardHandle {
    let registries = Registries {
        scenarios: &MIXED_SCENARIOS,
        ..cards::TEST_REGISTRIES
    };
    let waiting = at_the_last_mulligan(MIXED, registries).choose_from_hand(&[]);

    mount_as(SAM, waiting.state(), resting_at(&waiting), registries).await
}

#[wasm_bindgen_test]
async fn a_page_keeps_the_guides_order_and_each_lines_kind_and_draws_its_symbols() {
    let handle = mount_mixed().await;

    let lines: Vec<(String, String)> =
        common::all(&handle.root, &format!("{OVERLAY} :is(h2, p, li)"))
            .iter()
            .map(|line| {
                let kind = format!("{}.{}", line.tag_name(), line.class_name());
                (kind, line.text_content().unwrap_or_default())
            })
            .collect();
    let printed = [
        ("H2.", "Setup"),
        ("LI.", "Gather the sets."),
        ("LI.", "Choose a house:"),
        ("LI.sub-bullet", "If it stands, yours."),
        ("LI.", "Shuffle."),
        ("P.", "Note: the deck is small."),
        ("LI.guide-step", "1. Draw the m."),
        ("LI.sub-bullet", "Then the rest."),
        ("LI.", "Begin."),
        ("P.", "A story of dread and m, told."),
        ("LI.sub-bullet", "Easy (a story): +1, m."),
        ("LI.", "Find a Madness weakness, m or worse."),
    ]
    .map(|(kind, text)| (kind.to_owned(), text.to_owned()));
    assert_eq!(lines, printed);
}

#[wasm_bindgen_test]
async fn a_page_sets_its_bold_and_italics_one_inside_the_other_and_beside_symbols() {
    common::inject_style();
    let handle = mount_mixed().await;

    let lines = common::all(&handle.root, &format!("{OVERLAY} :is(p, li)"));
    let runs: Vec<Vec<Run>> = lines.iter().map(common::styled_runs).collect();
    let set = |line: &[(&str, Style)]| -> Vec<Run> {
        line.iter()
            .map(|&(text, style)| (text.to_owned(), style))
            .collect()
    };
    assert_eq!(
        runs[runs.len() - 3..],
        [
            set(&[
                ("A story of ", Style::Italic),
                ("dread", Style::BoldItalic),
                (" and", Style::Italic),
                (" m", Style::Upright),
                (", told.", Style::Italic),
            ]),
            set(&[
                ("Easy (", Style::Bold),
                ("a story", Style::BoldItalic),
                ("):", Style::Bold),
                (" +1, m.", Style::Upright),
            ]),
            set(&[
                ("Find a ", Style::Upright),
                ("Madness", Style::BoldItalic),
                (" weakness, m", Style::Upright),
                (" or ", Style::Bold),
                ("worse", Style::BoldItalic),
                (".", Style::Upright),
            ]),
        ]
    );
    let icons = common::all(&handle.root, &format!("{OVERLAY} .glyph"));
    assert_eq!(icons.len(), 4, "each symbol is drawn, in bold too");
}

/// The id of a made-up scenario with two introductions, of which the campaign
/// log picks one.
const TWO_ROADS: &str = "_introduction_two_roads";

/// The note that leads to the first introduction.
const BRIDGE_FELL: CampaignNote = CampaignNote::from_static("The bridge fell.");

const CHECK: Passage = &[
    GuideLine::Heading("Two Roads"),
    GuideLine::Paragraph("If the bridge fell, read Intro 1. Otherwise, skip to Intro 2."),
];
const BY_WATER: Passage = &[
    GuideLine::Heading("Intro 1"),
    GuideLine::Paragraph("You go by water. Continue to Setup."),
];
const BY_LAND: Passage = &[
    GuideLine::Heading("Intro 2"),
    GuideLine::Paragraph("You go by land. Continue to Setup."),
];
const TWO_ROADS_SETUP: Passage = &[GuideLine::Heading("Setup"), GuideLine::Bullet("Begin.")];

static TWO_ROADS_MODULE: ScenarioModule = ScenarioModule {
    introduction: |log| {
        let road = if log.is_recorded(&BRIDGE_FELL) {
            BY_WATER
        } else {
            BY_LAND
        };
        vec![CHECK, road, TWO_ROADS_SETUP]
    },
    ..NO_OP_MODULE
};

static TWO_ROADS_SCENARIOS: ScenarioRegistry = ScenarioRegistry {
    module_for: |id| (id.as_str() == TWO_ROADS).then_some(&TWO_ROADS_MODULE),
};

const TWO_ROADS_REGISTRIES: Registries = Registries {
    scenarios: &TWO_ROADS_SCENARIOS,
    ..cards::TEST_REGISTRIES
};

/// The made-up scenario, waiting for the lead to start setup, in a campaign
/// whose log is empty.
fn two_roads() -> TestSession {
    at_the_last_mulligan(TWO_ROADS, TWO_ROADS_REGISTRIES).choose_from_hand(&[])
}

/// The board as `you` sees it on opening the link while the made-up scenario
/// rests at `session`.
async fn two_roads_opened_by(you: AccountId, session: &TestSession) -> BoardHandle {
    let outcome = resting_at(session);
    mount_as(you, session.state(), outcome, TWO_ROADS_REGISTRIES).await
}

/// The headings on the overlay's page. Each page of the made-up scenario has
/// one.
fn headings(handle: &BoardHandle) -> Vec<String> {
    texts(handle, &format!("{OVERLAY} h2"))
}

#[wasm_bindgen_test]
async fn the_campaign_log_picks_the_introduction_and_the_other_is_not_shown() {
    let empty = inputs_of(TWO_ROADS);
    let fell = CreationInputs {
        campaign_record: empty.campaign_record.clone().with_note(BRIDGE_FELL),
        ..empty.clone()
    };
    for (inputs, picked) in [(empty, "Intro 2"), (fell, "Intro 1")] {
        let waiting =
            created_at_the_last_mulligan(&inputs, TWO_ROADS_REGISTRIES).choose_from_hand(&[]);
        let handle = two_roads_opened_by(SAM, &waiting).await;

        let mut read = headings(&handle);
        for _ in 0..2 {
            common::press(&handle, OVERLAY, CONTINUE).await;
            read.extend(headings(&handle));
        }

        assert_eq!(read, ["Two Roads", picked, "Setup"]);
    }
}

#[wasm_bindgen_test]
async fn continue_replaces_the_page_and_back_returns_to_it() {
    let handle = two_roads_opened_by(SAM, &two_roads()).await;
    assert_eq!(headings(&handle), ["Two Roads"]);
    assert_eq!(buttons(&handle, OVERLAY), ["Close", CONTINUE]);

    common::press(&handle, OVERLAY, CONTINUE).await;
    assert_eq!(headings(&handle), ["Intro 2"]);
    assert_eq!(buttons(&handle, OVERLAY), [BACK, "Close", CONTINUE]);

    common::press(&handle, OVERLAY, CONTINUE).await;
    assert_eq!(headings(&handle), ["Setup"]);
    assert_eq!(buttons(&handle, OVERLAY), [BACK, "Close"]);

    common::press(&handle, OVERLAY, BACK).await;
    assert_eq!(headings(&handle), ["Intro 2"]);
    common::press(&handle, OVERLAY, BACK).await;
    assert_eq!(headings(&handle), ["Two Roads"]);
}

#[wasm_bindgen_test]
async fn the_lead_starts_setup_from_the_last_page_and_no_other() {
    let waiting = two_roads();
    let mut h = Harness::mount_with(
        waiting.state().clone(),
        resting_at(&waiting),
        TWO_ROADS_REGISTRIES,
    )
    .await;
    assert_eq!(buttons(&h.board, OVERLAY), ["Close", CONTINUE]);
    common::press(&h.board, OVERLAY, CONTINUE).await;
    assert_eq!(buttons(&h.board, OVERLAY), [BACK, "Close", CONTINUE]);
    assert!(
        h.board.rx.try_recv().is_err(),
        "turning a page sends nothing"
    );

    common::press(&h.board, OVERLAY, CONTINUE).await;
    assert_eq!(buttons(&h.board, OVERLAY), [BACK, "Close", SET_UP]);
    common::press(&h.board, OVERLAY, SET_UP).await;
    h.pump().await;

    assert!(!is_open(&h.board));
    assert!(!h.state().awaits_setup());
}

#[wasm_bindgen_test]
async fn sam_stays_on_their_page_when_the_lead_starts_setup() {
    let waiting = two_roads();
    let handle = two_roads_opened_by(SAM, &waiting).await;
    common::press(&handle, OVERLAY, CONTINUE).await;

    answer_reaches(&handle, &waiting.confirm()).await;

    assert_eq!(headings(&handle), ["Intro 2"]);
    common::press(&handle, OVERLAY, CONTINUE).await;
    assert_eq!(headings(&handle), ["Setup"]);
}

#[wasm_bindgen_test]
async fn reopening_returns_to_the_page_last_read() {
    let handle = two_roads_opened_by(YOU, &two_roads()).await;
    common::press(&handle, OVERLAY, CONTINUE).await;
    common::press(&handle, OVERLAY, "Close").await;

    common::press(&handle, STRIP, READ).await;
    assert_eq!(headings(&handle), ["Intro 2"]);
    common::press(&handle, OVERLAY, "Close").await;

    open_menu(&handle, BOARD_MENU).await;
    choose(&handle, BOARD_MENU, READ).await;
    assert_eq!(headings(&handle), ["Intro 2"]);
}

#[wasm_bindgen_test]
async fn pages_turn_while_disconnected_and_the_reconnect_keeps_the_page() {
    let waiting = two_roads();
    let mut handle = two_roads_opened_by(SAM, &waiting).await;
    handle.store.update(|s| s.status = ConnStatus::Reconnecting);
    task::tick().await;

    common::press(&handle, OVERLAY, CONTINUE).await;
    common::press(&handle, OVERLAY, CONTINUE).await;
    assert_eq!(headings(&handle), ["Setup"]);
    common::press(&handle, OVERLAY, BACK).await;
    assert_eq!(headings(&handle), ["Intro 2"]);
    assert!(
        handle.rx.try_recv().is_err(),
        "turning a page sends nothing"
    );

    let hello = hello_to(SAM, waiting.state(), resting_at(&waiting), Vec::new());
    arrives(&handle, hello).await;
    assert_eq!(headings(&handle), ["Intro 2"]);
}

/// The game was abandoned and another started while Sam was away.
#[wasm_bindgen_test]
async fn another_games_introduction_starts_at_the_first_page() {
    let waiting = two_roads();
    let handle = two_roads_opened_by(SAM, &waiting).await;
    common::press(&handle, OVERLAY, CONTINUE).await;
    handle.store.update(|s| s.status = ConnStatus::Reconnecting);

    let another = vec![Event::ScenarioStarted];
    let hello = hello_to(SAM, waiting.state(), resting_at(&waiting), another);
    arrives(&handle, hello).await;

    assert_eq!(headings(&handle), ["Two Roads"]);
}

/// The next page's button comes up under the pointer that turned to it.
#[wasm_bindgen_test]
async fn a_double_click_on_continue_turns_one_page_and_does_not_start_setup() {
    let mut handle = two_roads_opened_by(YOU, &two_roads()).await;
    let last_button = format!("{OVERLAY} .introduction-choices button:last-child");
    for page in ["Intro 2", "Setup"] {
        click_counted(&common::one(&handle.root, &last_button), 1).await;
        click_counted(&common::one(&handle.root, &last_button), 2).await;
        assert_eq!(headings(&handle), [page]);
    }
    assert!(handle.rx.try_recv().is_err());
}

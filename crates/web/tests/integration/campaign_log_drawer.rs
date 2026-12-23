//! The campaign log drawer: what its two tabs say, over the board and over the
//! campaign page, and where it sits among the other surfaces.
//!
//! The campaign is Night of the Zealot. The guide's text is quoted from
//! `data/campaign-guides/night-of-the-zealot/`.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use cards::codes::{HERMAN_COLLINS, WOLF_MAN_DREW};
use cards::night_of_the_zealot_log::{
    CULTISTS_INTERROGATED, GHOUL_PRIEST_ALIVE, HOUSE_BURNED, HOUSE_STANDING,
};
use game_core::engine::{ChoiceOption, EngineOutcome, InputRequest, OptionId, Responder};
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioId};
use game_core::state::{
    CampaignRecord, GameState, GameStateBuilder, InvestigatorFate, InvestigatorId,
    InvestigatorRecord,
};
use game_core::test_support::{self, seat};
use leptos::prelude::*;
use leptos::task;
use protocol::campaign_page::CampaignPageView;
use protocol::campaign_so_far::{CampaignSoFar, HelloCampaign, InvestigatorSoFar};
use protocol::event_log::Answered;
use protocol::logged_answer::LoggedResponse;
use protocol::scenario_result::WhatHappened;
use protocol::{Applied, HowItEnded, LogPosition, ServerMessage};
use wasm_bindgen_test::*;
use web::store::{ClientState, ConnStatus, Screen};

use crate::campaign_page::{
    after_the_gathering_with, client_on_page, ended_page, page_arrives, stopped, tals_page_with,
    the_gathering, used_page, PICKS,
};
use crate::common::{self, BoardHandle, YOU};
use crate::lobby::connection::connection_becomes;
use crate::lobby::{click, texts, AGNES, DAISY, HEADER, ROLAND, SAM};
use crate::more_menu;

/// The header's button.
const BUTTON: &str = ".app-header .campaign-log-toggle";
/// The open drawer.
const DRAWER: &str = ".campaign-log-drawer";

/// Amnesia, a basic weakness.
pub(crate) const AMNESIA: &str = "01096";
/// Paranoia, a basic weakness.
pub(crate) const PARANOIA: &str = "01097";
/// Lita Chantler.
const LITA: &str = "01117";

/// Night of the Zealot's record before its first scenario.
fn new_record() -> CampaignRecord {
    scenarios::night_of_the_zealot::CAMPAIGN.new_standard_record()
}

/// `investigator` with `record`, first seated for `first_seated_for`.
fn so_far(
    investigator: &str,
    record: InvestigatorRecord,
    first_seated_for: &str,
) -> InvestigatorSoFar {
    InvestigatorSoFar {
        investigator: CardCode::new(investigator),
        record,
        first_seated_for: Some(ScenarioId::new(first_seated_for)),
    }
}

/// The record of an investigator dealt `weakness`, and nothing else.
fn dealt(weakness: &str) -> InvestigatorRecord {
    InvestigatorRecord {
        basic_weaknesses: vec![CardCode::new(weakness)],
        ..InvestigatorRecord::default()
    }
}

/// Night of the Zealot so far, with `finished` behind it.
fn campaign(finished: Vec<WhatHappened>, investigators: Vec<InvestigatorSoFar>) -> HelloCampaign {
    HelloCampaign::SoFar(CampaignSoFar {
        campaign: "night-of-the-zealot".to_owned(),
        finished,
        investigators,
    })
}

/// A game Roland plays alone, whose campaign record is `record`.
fn rolands_game(record: CampaignRecord) -> GameState {
    let mut game = GameStateBuilder::new()
        .with_registries(scenarios::TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND))
        .with_campaign_record(record)
        .build();
    game.scenario_id = Some(ScenarioId::new("the-midnight-masks"));
    game
}

/// Mount the whole screen on `client`, with the app's stylesheet.
async fn mount(client: ClientState) -> BoardHandle {
    common::inject_style();
    common::mount_shell(client, scenarios::TEST_REGISTRIES).await
}

/// [`rolands_game`] on the board, in `campaign`, with the drawer open.
async fn open_during_a_game(campaign: HelloCampaign, record: CampaignRecord) -> BoardHandle {
    let client = common::hello_in(campaign, rolands_game(record), EngineOutcome::Done);
    let handle = mount(client).await;
    press(&handle, BUTTON).await;
    handle
}

/// The campaign page of `view` on screen, with the drawer open.
async fn open_on_the_page(view: CampaignPageView) -> BoardHandle {
    let handle = mount(client_on_page(view, SAM, false)).await;
    press(&handle, BUTTON).await;
    handle
}

async fn press(handle: &BoardHandle, sel: &str) {
    click(handle, sel);
    task::tick().await;
}

/// Open the drawer's History tab.
async fn turn_to_history(handle: &BoardHandle) {
    common::press(handle, DRAWER, "History").await;
}

/// The texts `sel` matches in the drawer.
fn in_drawer(handle: &BoardHandle, sel: &str) -> Vec<String> {
    texts(handle, &format!("{DRAWER} {sel}"))
}

/// Each History entry's heading, or the line of weaknesses drawn.
fn told(handle: &BoardHandle) -> Vec<String> {
    in_drawer(
        handle,
        ":is(.history-entry h3, .drawn-line, .history-unreadable)",
    )
}

#[wasm_bindgen_test]
async fn during_a_game_the_log_shows_what_is_recorded_now() {
    let harmed = InvestigatorRecord {
        physical_trauma: 1,
        ..InvestigatorRecord::default()
    };
    let record = new_record()
        .with_crossed_out_note(&GHOUL_PRIEST_ALIVE)
        .with_note(HOUSE_BURNED)
        .with_listed_card(CULTISTS_INTERROGATED, WOLF_MAN_DREW)
        .with_listed_card(CULTISTS_INTERROGATED, HERMAN_COLLINS)
        .with_investigator(CardCode::new(ROLAND), harmed);
    let handle = open_during_a_game(
        campaign(
            vec![the_gathering()],
            vec![
                so_far(
                    AGNES,
                    InvestigatorRecord {
                        mental_trauma: 1,
                        earned_cards: vec![CardCode::new(LITA)],
                        ..InvestigatorRecord::default()
                    },
                    "the-gathering",
                ),
                so_far(ROLAND, InvestigatorRecord::default(), "the-gathering"),
                so_far(
                    DAISY,
                    InvestigatorRecord {
                        fate: InvestigatorFate::Killed,
                        ..InvestigatorRecord::default()
                    },
                    "the-gathering",
                ),
                so_far("01003", dealt(AMNESIA), "the-gathering"),
            ],
        ),
        record,
    )
    .await;

    assert_eq!(
        in_drawer(&handle, "h3"),
        [
            "Campaign notes",
            "Cultists We Interrogated",
            "Investigators"
        ],
        "a list with no card has no heading"
    );
    assert_eq!(
        in_drawer(&handle, ".logged-notes li"),
        [
            "the Ghoul Priest is still alive",
            "your house has burned to the ground"
        ]
    );
    assert_eq!(
        in_drawer(&handle, "s"),
        ["the Ghoul Priest is still alive"],
        "the crossed-out note alone is struck"
    );
    assert_eq!(
        in_drawer(&handle, ".logged-list li"),
        ["\"Wolf-Man\" Drew", "Herman Collins"]
    );
    assert_eq!(
        in_drawer(&handle, ".logged-investigators li"),
        [
            "Agnes Baker: 1 mental trauma, Lita Chantler",
            "Roland Banks: 1 physical trauma",
            "Daisy Walker: killed",
        ],
        "Agnes sits out; Roland was harmed in this game; Skids has nothing written"
    );
}

#[wasm_bindgen_test]
async fn a_log_with_nothing_in_it_says_so() {
    let handle = open_on_the_page(tals_page_with(&PICKS)).await;

    assert_eq!(
        in_drawer(&handle, ".drawer-body"),
        ["Nothing recorded yet."]
    );
}

#[wasm_bindgen_test]
async fn on_the_campaign_page_the_log_is_the_campaigns() {
    let view = after_the_gathering_with(InvestigatorFate::Killed);
    let handle = open_on_the_page(view).await;

    assert_eq!(
        in_drawer(&handle, ".logged-investigators li"),
        ["Roland Banks: 1 mental trauma", "Daisy Walker: killed"]
    );
}

/// The Midnight Masks, finished with nothing to tell.
pub(crate) fn the_midnight_masks() -> WhatHappened {
    WhatHappened {
        scenario: ScenarioId::new("the-midnight-masks"),
        ending: ScenarioEnding::Resolution(ResolutionId::new(1)),
        finished_at: 0,
        notes: Vec::new(),
        crossed_out: Vec::new(),
        lists: Vec::new(),
        investigators: Vec::new(),
    }
}

#[wasm_bindgen_test]
async fn history_tells_the_campaign_in_order_with_each_weakness_where_it_was_drawn() {
    let handle = open_during_a_game(
        campaign(
            vec![the_gathering(), the_midnight_masks()],
            vec![
                so_far(ROLAND, dealt(AMNESIA), "the-gathering"),
                so_far(AGNES, dealt(PARANOIA), "the-midnight-masks"),
                so_far(DAISY, dealt(AMNESIA), "the-devourer-below"),
            ],
        ),
        new_record(),
    )
    .await;

    turn_to_history(&handle).await;

    assert_eq!(
        told(&handle),
        [
            "The Ghouls Hunger…",
            "Roland Banks drew Amnesia.",
            "The Gathering: Resolution 1",
            "Agnes Baker drew Paranoia.",
            "The Midnight Masks: Resolution 1",
            "Daisy Walker drew Amnesia.",
        ]
    );
    assert_eq!(
        in_drawer(&handle, ".history-scenario > ul > li")[..2],
        [
            "Campaign log: your house has burned to the ground.",
            "Roland Banks: 1 mental trauma.",
        ],
        "What happened, without unfolding anything"
    );
}

#[wasm_bindgen_test]
async fn before_any_scenario_finishes_history_is_the_introduction_and_the_weaknesses() {
    let handle = open_on_the_page(tals_page_with(&PICKS)).await;
    turn_to_history(&handle).await;

    let told = told(&handle);
    assert_eq!(told.len(), 3);
    assert_eq!(told[0], "The Ghouls Hunger…");
    assert!(told[1].starts_with("Daisy Walker drew "), "{}", told[1]);
    assert!(told[2].starts_with("Roland Banks drew "), "{}", told[2]);
}

#[wasm_bindgen_test]
async fn the_long_texts_start_folded_and_unfold_where_they_stand() {
    let handle =
        open_during_a_game(campaign(vec![the_gathering()], Vec::new()), new_record()).await;
    turn_to_history(&handle).await;

    let texts = common::all(&handle.root, &format!("{DRAWER} details"));
    assert_eq!(texts.len(), 2, "the introduction's and the resolution's");
    let paragraphs = |at: usize| common::all(&texts[at], "p");
    for (at, folded) in texts.iter().enumerate() {
        assert!(!folded.has_attribute("open"));
        common::click(&common::one(folded, "summary"));
        assert!(folded.has_attribute("open"), "a press unfolds it");
        assert!(!paragraphs(at).is_empty());
    }
    assert!(paragraphs(0)[0]
        .text_content()
        .unwrap_or_default()
        .starts_with("Friday, September 18, 1925. Arkham, Massachusetts."));
    assert!(paragraphs(1)[0]
        .text_content()
        .unwrap_or_default()
        .starts_with("You nod and allow the red-haired woman"));
    assert!(
        common::texts_in(&texts[1], ".resolution-instructions li").contains(
            &"In your Campaign Log, record that your house has burned to the ground.".to_owned()
        )
    );
}

#[wasm_bindgen_test]
async fn a_drawn_weakness_enlarges_on_hover() {
    let handle = open_during_a_game(
        campaign(
            Vec::new(),
            vec![so_far(ROLAND, dealt(AMNESIA), "the-gathering")],
        ),
        new_record(),
    )
    .await;
    turn_to_history(&handle).await;

    let card = common::one(&handle.root, &format!("{DRAWER} .position-weakness"));
    common::hover(&card).await;

    assert_eq!(common::count(&card, ".popover .card-image--hover"), 1);
}

#[wasm_bindgen_test]
async fn a_campaign_this_build_cant_read_leaves_the_games_own_log_and_the_introduction() {
    let record = new_record().with_note(HOUSE_STANDING).with_investigator(
        CardCode::new(ROLAND),
        InvestigatorRecord {
            mental_trauma: 2,
            ..InvestigatorRecord::default()
        },
    );
    let unreadable = HelloCampaign::Unreadable {
        campaign: "night-of-the-zealot".to_owned(),
    };
    let handle = open_during_a_game(unreadable, record).await;

    assert_eq!(
        in_drawer(&handle, "li"),
        [
            "your house is still standing",
            "Roland Banks: 2 mental trauma"
        ]
    );
    turn_to_history(&handle).await;
    assert_eq!(
        told(&handle),
        [
            "The Ghouls Hunger…",
            "The earlier scenarios can't be read by this version."
        ]
    );
}

/// The answer that finishes [`rolands_game`] arrives, then the campaign page.
/// The board stays up over the page, and History has the scenario just
/// finished; what was unfolded stays so, and Continue leaves the drawer open.
#[wasm_bindgen_test]
async fn the_drawer_stays_open_through_a_finish_and_onto_the_campaign_page() {
    let mut handle = open_during_a_game(campaign(Vec::new(), Vec::new()), new_record()).await;
    turn_to_history(&handle).await;
    assert_eq!(told(&handle), ["The Ghouls Hunger…"]);
    click(&handle, &format!("{DRAWER} summary"));

    let mut finished = rolands_game(new_record());
    finished.scenario_id = Some(ScenarioId::new("the-gathering"));
    finished.ending = Some(ScenarioEnding::Resolution(ResolutionId::new(1)));
    common::arrives(
        &handle,
        ServerMessage::Applied(Applied {
            answered: LogPosition(0),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            what: Answered::Confirm,
            prompt: LogPosition(1),
            state: Box::new(finished),
            events: Vec::new(),
            outcome: EngineOutcome::Done,
        }),
    )
    .await;
    assert!(
        !reachable(&handle, &format!("{DRAWER} .close")),
        "the resolution opens over it"
    );
    let mut view = after_the_gathering_with(InvestigatorFate::Killed);
    for one in &mut view.so_far.investigators {
        one.record.basic_weaknesses.clear();
    }
    page_arrives(&handle, view, YOU).await;

    assert_eq!(handle.store.with_untracked(|s| s.screen), Screen::Board);
    let expected = ["The Ghouls Hunger…", "The Gathering: Resolution 1"];
    assert_eq!(told(&handle), expected);
    assert!(common::one(&handle.root, &format!("{DRAWER} details")).has_attribute("open"));

    handle.store.update(|s| _ = s.continue_to_page());
    task::tick().await;
    assert_eq!(
        handle.store.with_untracked(|s| s.screen),
        Screen::CampaignPage
    );
    assert_eq!(told(&handle), expected, "still open, on the same tab");
    assert!(handle.rx.try_recv().is_err(), "it sends nothing");
}

#[wasm_bindgen_test]
async fn the_drawer_stays_open_when_start_shows_the_board() {
    let handle = open_on_the_page(tals_page_with(&PICKS)).await;
    turn_to_history(&handle).await;

    let frame = common::hello_frame(
        protocol::build_id(),
        rolands_game(new_record()),
        EngineOutcome::Done,
        Vec::new(),
    );
    let hello = serde_json::from_str(&frame).expect("the frame parses");
    common::arrives(&handle, hello).await;

    assert_eq!(handle.store.with_untracked(|s| s.screen), Screen::Board);
    assert_eq!(told(&handle), ["The Ghouls Hunger…"], "still on History");
}

#[wasm_bindgen_test]
async fn someone_holding_no_investigator_reads_it_during_a_game() {
    let board = common::hello(
        rolands_game(new_record().with_note(HOUSE_STANDING)),
        EngineOutcome::Done,
    );
    let handle = mount(board).await;
    common::another_account_answers(&handle).await;

    press(&handle, BUTTON).await;

    assert_eq!(
        in_drawer(&handle, ".logged-notes li"),
        ["your house is still standing"]
    );
}

#[wasm_bindgen_test]
async fn the_page_of_an_unresumable_campaign_has_the_drawer() {
    let mut unresumable = after_the_gathering_with(InvestigatorFate::Killed);
    unresumable.unresumable = stopped().unresumable;
    let handle = open_on_the_page(unresumable).await;
    turn_to_history(&handle).await;

    assert!(told(&handle).contains(&"The Gathering: Resolution 1".to_owned()));
}

/// The Gathering finished, and the campaign ended with it.
fn ended_with_the_gathering() -> CampaignPageView {
    let view = after_the_gathering_with(InvestigatorFate::Killed);
    ended_page(view, HowItEnded::NobodyCanPlay)
}

#[wasm_bindgen_test]
async fn over_a_chronicle_the_drawer_is_the_log_alone_without_tabs() {
    let handle = open_on_the_page(ended_with_the_gathering()).await;

    assert!(in_drawer(&handle, ".drawer-tab").is_empty());
    assert_eq!(
        in_drawer(&handle, ".logged-investigators li"),
        ["Roland Banks: 1 mental trauma", "Daisy Walker: killed"]
    );
}

/// The campaign's last scenario has finished, and its player has History open
/// over the final board.
#[wasm_bindgen_test]
async fn left_on_history_the_drawer_turns_to_the_log_as_its_player_continues_to_a_chronicle() {
    let mut finished = rolands_game(new_record());
    finished.ending = Some(ScenarioEnding::Resolution(ResolutionId::new(1)));
    let client = common::hello_in(
        campaign(Vec::new(), Vec::new()),
        finished,
        EngineOutcome::Done,
    );
    let handle = mount(client).await;
    page_arrives(&handle, ended_with_the_gathering(), YOU).await;
    press(&handle, BUTTON).await;
    turn_to_history(&handle).await;
    assert_eq!(in_drawer(&handle, ".drawer-tab"), ["Log", "History"]);
    assert!(told(&handle).contains(&"The Gathering: Resolution 1".to_owned()));
    assert!(
        in_drawer(&handle, ".history-date").is_empty(),
        "the drawer's History shows no dates"
    );

    handle.store.update(|s| _ = s.continue_to_page());
    task::tick().await;

    assert!(in_drawer(&handle, ".drawer-tab").is_empty());
    assert!(told(&handle).is_empty());
    assert_eq!(
        in_drawer(&handle, ".logged-investigators li"),
        ["Roland Banks: 1 mental trauma", "Daisy Walker: killed"]
    );
}

/// End campaign's confirmation is the page's own dialog, not an in-game one.
#[wasm_bindgen_test]
async fn the_campaign_pages_dialogs_open_over_the_drawer() {
    let handle = mount(client_on_page(used_page(), YOU, false)).await;
    press(&handle, BUTTON).await;
    let close = format!("{DRAWER} .close");
    assert!(reachable(&handle, &close));

    more_menu::open_menu(&handle, HEADER).await;
    more_menu::choose(&handle, HEADER, "End campaign").await;

    assert!(reachable(&handle, ".confirm-dialog .confirm-cancel"));
    assert!(!reachable(&handle, &close), "the dialog's scrim covers it");
}

#[wasm_bindgen_test]
async fn reopened_the_drawer_is_back_on_the_log() {
    let handle = open_on_the_page(tals_page_with(&PICKS)).await;
    turn_to_history(&handle).await;

    common::press(&handle, DRAWER, "Close").await;
    assert!(common::absent(&handle.root, DRAWER));
    press(&handle, BUTTON).await;

    assert_eq!(
        in_drawer(&handle, ".drawer-body"),
        ["Nothing recorded yet."]
    );
}

#[wasm_bindgen_test]
async fn the_button_is_offered_on_the_board_and_the_campaign_page_alone() {
    let board = common::hello(rolands_game(new_record()), EngineOutcome::Done);
    let page = client_on_page(tals_page_with(&PICKS), SAM, false);
    for (client, screen, offered) in [
        (&board, Screen::Board, true),
        (&board, Screen::Lobby, false),
        (&page, Screen::CampaignPage, true),
        (&page, Screen::Home, false),
    ] {
        let mut client = client.clone();
        client.screen = screen;
        let handle = mount(client).await;
        assert_eq!(
            common::count(&handle.root, BUTTON),
            u32::from(offered),
            "on {screen:?}"
        );
    }
}

/// Whether the pointer over the middle of `sel` reaches it or something in it.
fn reachable(handle: &BoardHandle, sel: &str) -> bool {
    let el = common::one(&handle.root, sel);
    common::hit_at_centre(&el).is_some_and(|hit| el.contains(Some(&hit)))
}

#[wasm_bindgen_test]
async fn over_a_waiting_decision_both_logs_can_be_opened_and_read() {
    let decision = test_support::awaiting_request(
        InputRequest::pick_single(
            "Choose one",
            vec![
                ChoiceOption::new(OptionId(0), "Take 1 damage"),
                ChoiceOption::new(OptionId(1), "Take 1 horror"),
            ],
        )
        .deciding()
        .answered_by(Responder::Investigator(InvestigatorId(1))),
    );
    let client = common::hello(rolands_game(new_record()), decision);
    let handle = mount(client).await;
    assert_eq!(common::count(&handle.root, ".decision-backdrop"), 1);

    assert_eq!(texts(&handle, ".log-toggle"), ["▸ Event log"]);
    for button in [BUTTON, ".log-toggle"] {
        assert!(reachable(&handle, button), "{button} is above the scrim");
    }
    press(&handle, BUTTON).await;
    press(&handle, ".log-toggle").await;

    assert_eq!(common::count(&handle.root, ".event-log.open"), 1);
    for close in [&format!("{DRAWER} .close"), ".event-log.open .log-toggle"] {
        assert!(reachable(&handle, close), "{close} is above the scrim");
    }
}

#[wasm_bindgen_test]
async fn while_the_connection_is_down_the_drawer_opens_reads_and_closes() {
    let game = common::hello(rolands_game(new_record()), EngineOutcome::Done);
    let page = client_on_page(tals_page_with(&PICKS), SAM, false);
    for client in [game, page] {
        let handle = mount(client).await;
        connection_becomes(&handle, ConnStatus::Reconnecting).await;
        assert_eq!(common::count(&handle.root, ".lock-banner"), 1);

        let button = common::one(&handle.root, BUTTON);
        common::assert_live(&button, "the header's button");
        assert!(reachable(&handle, BUTTON), "the banner leaves it clear");
        press(&handle, BUTTON).await;
        let close = format!("{DRAWER} .close");
        assert!(reachable(&handle, &close), "and the drawer's Close");

        press(&handle, &close).await;
        assert!(common::absent(&handle.root, DRAWER));
    }
}

/// The drawer lies under the campaign introduction, opened over the page from
/// its box.
#[wasm_bindgen_test]
async fn an_introduction_opened_over_the_drawer_covers_it() {
    let handle = open_on_the_page(tals_page_with(&PICKS)).await;
    let close = format!("{DRAWER} .close");
    assert!(reachable(&handle, &close), "the page doesn't cover it");

    press(&handle, ".read-campaign-introduction").await;

    assert!(!reachable(&handle, &close));
}

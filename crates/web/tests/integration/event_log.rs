//! Headless tests for `EventLogView`: what the drawer renders from the store's
//! log batches, where it stacks, and that its scroll to the newest line logs
//! no Leptos warning.
//!
//! wasm32-only (browser DOM).
#![cfg(target_arch = "wasm32")]

use std::thread;

use card_dsl::card_data::{CardCode, SkillKind};
use game_core::engine::{ChoiceOption, EngineOutcome, InputRequest, OptionId, Responder};
use game_core::event::{Event, SuccessReason};
use game_core::state::{GameStateBuilder, InvestigatorId};
use game_core::test_support::{self, seat};
use js_sys::Promise;
use leptos::prelude::*;
use leptos::task;
use protocol::event_log::{Answered, BatchHeader, LogBatch};
use protocol::Assignment;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web::event_log::EventLogView;
use web::store::{self, ClientState};
use web_sys::{Element, HtmlElement, Node};

use crate::common::{self, ViewElement, WarnCapture};

/// A batch seat 1's move to the Cellar caused, carrying `ScenarioStarted`.
fn moved_to_cellar() -> LogBatch {
    LogBatch {
        header: BatchHeader::Answer {
            by: InvestigatorId(1),
            what: Answered::Pick {
                label: "Move to Cellar".into(),
                hidden: false,
            },
        },
        events: vec![Event::ScenarioStarted],
    }
}

/// Magnifying Glass, which a search puts into seat 1's hand in
/// [`searched_by_seat_1`].
const MAGNIFYING_GLASS: &str = "01030";

/// A batch in which a search put Magnifying Glass into seat 1's hand.
fn searched_by_seat_1() -> LogBatch {
    LogBatch {
        header: BatchHeader::Answer {
            by: InvestigatorId(1),
            what: Answered::Confirm,
        },
        events: vec![Event::CardSearchedToHand {
            investigator: InvestigatorId(1),
            code: CardCode::new(MAGNIFYING_GLASS),
        }],
    }
}

/// Every log row `container` renders, oldest first.
fn rows(container: &Element) -> Vec<Node> {
    let rows = container.query_selector_all(".log-batch").expect("query");
    (0..rows.length())
        .map(|i| rows.item(i).expect("a row"))
        .collect()
}

/// An appended batch gets its own row and every existing row stays in the
/// drawer, as the node it was.
///
/// The DOM can't tell a row rebuilt in place from one left alone (Leptos
/// reuses a re-run view's nodes and skips unchanged text), so this pins that
/// the rows survive, not how much work the update did.
#[wasm_bindgen_test]
async fn an_appended_batch_adds_its_row_beside_the_existing_ones() {
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    store.update(|s| s.log.push(moved_to_cellar()));
    task::tick().await;
    let before = rows(&container);
    assert_eq!(before.len(), 1);

    store.update(|s| s.log.push(searched_by_seat_1()));
    task::tick().await;

    let after = rows(&container);
    assert_eq!(after.len(), 2, "the new batch has its row");
    assert!(
        after[0].is_same_node(Some(&before[0])),
        "the existing row is the same node, not a rebuilt one"
    );
    assert!(
        after[1]
            .text_content()
            .unwrap_or_default()
            .contains("CardSearchedToHand"),
        "the new row shows its batch"
    );
}

/// An update that leaves the log alone leaves every row in place.
///
/// The DOM can't tell a row rebuilt in place from one left alone (Leptos
/// reuses a re-run view's nodes and skips unchanged text), so this pins that
/// the rows survive, not how much work the update did.
#[wasm_bindgen_test]
async fn an_update_that_leaves_the_log_alone_keeps_every_row() {
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    store.update(|s| {
        s.log.push(moved_to_cellar());
        s.log.push(searched_by_seat_1());
    });
    task::tick().await;
    let before = rows(&container);

    store.update(|s| s.outcome = Some(EngineOutcome::Done));
    task::tick().await;

    let after = rows(&container);
    assert_eq!(after.len(), before.len());
    for (after, before) in after.iter().zip(&before) {
        assert!(
            after.is_same_node(Some(before)),
            "every row is the node it was"
        );
    }
}

/// A row reading `<hidden>` for an account that doesn't hold the searcher
/// shows the card once a reassignment hands this account the searcher.
#[wasm_bindgen_test]
async fn a_reassignment_shows_a_hidden_card_to_its_new_holder() {
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    store.update(|s| {
        s.game = Some(
            GameStateBuilder::new()
                .with_investigator(test_support::test_investigator(1))
                .build(),
        );
        s.you = Some(common::YOU);
        s.log.push(searched_by_seat_1());
    });
    task::tick().await;
    let row = &rows(&container)[0];
    let text = row.text_content().unwrap_or_default();
    assert!(
        text.contains("<hidden>"),
        "hidden from a non-holder: {text}"
    );

    store.update(|s| s.assigned = Assignment::all_to(common::YOU, [InvestigatorId(1)]));
    task::tick().await;

    let text = row.text_content().unwrap_or_default();
    assert!(
        text.contains(MAGNIFYING_GLASS) && !text.contains("<hidden>"),
        "shown to the new holder: {text}"
    );
}

#[wasm_bindgen_test]
async fn renders_batches_with_headers_and_event_debug() {
    let store = RwSignal::new(ClientState::default());
    mount_to_body(move || {
        provide_context(store);
        leptos::view! { <EventLogView/> }
    });
    store.update(|s| s.log.push(moved_to_cellar()));
    task::tick().await;

    let logs = document().query_selector_all(".event-log").expect("query");
    assert!(logs.length() >= 1, "no .event-log element rendered");
    let panel = logs
        .item(logs.length() - 1)
        .expect("an .event-log panel")
        .dyn_into::<Element>()
        .expect("Element");
    let text = panel.text_content().unwrap_or_default();
    assert!(text.contains("Move to Cellar"), "header rendered: {text}");
    assert!(
        text.contains("ScenarioStarted"),
        "event Debug rendered: {text}"
    );
}

/// A batch whose pick names an option labelled with a card-text symbol token
/// draws the token as the game's glyph in its header, investigator's name
/// first.
#[wasm_bindgen_test]
async fn a_symbol_token_in_a_picked_label_renders_as_its_glyph() {
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    let mut daisy = test_support::test_investigator(3);
    daisy.name = "Daisy Walker".into();
    store.update(|s| {
        s.game = Some(GameStateBuilder::new().with_investigator(daisy).build());
        s.log.push(LogBatch {
            header: BatchHeader::Answer {
                by: InvestigatorId(3),
                what: Answered::Pick {
                    label: common::INTELLECT_LABEL.into(),
                    hidden: false,
                },
            },
            events: vec![Event::ScenarioStarted],
        });
    });
    task::tick().await;

    let header = common::one(&container, ".log-action");
    common::assert_shows_intellect_label(&header, "▸ Daisy Walker: ");
}

/// The one event line in the drawer after a batch carrying `event` is logged
/// over Roland Banks's game.
async fn logged_line(event: Event) -> ViewElement {
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    store.update(|s| {
        s.game = Some(
            GameStateBuilder::new()
                .with_registries(cards::TEST_REGISTRIES)
                .with_seat(seat(1).as_card("01001"))
                .build(),
        );
        s.log.push(LogBatch {
            header: BatchHeader::Answer {
                by: InvestigatorId(1),
                what: Answered::Confirm,
            },
            events: vec![event],
        });
    });
    task::tick().await;
    container.into_one(".log-event")
}

#[wasm_bindgen_test]
async fn a_tests_outcome_shows_the_skills_icon_between_the_performer_and_the_numbers() {
    let line = logged_line(Event::SkillTestSucceeded {
        investigator: InvestigatorId(1),
        skill: SkillKind::Combat,
        reason: SuccessReason::Total,
        total: 4,
        difficulty: 3,
        margin: 1,
    })
    .await;

    common::assert_shows_skill_icon(&line, "combat", "h");
    assert_eq!(
        line.text_content().unwrap_or_default(),
        "Roland Banks — h total 4 vs difficulty 3, succeeded by 1"
    );
}

/// An event's `Debug` form prints a list in square brackets, which are no
/// card-text symbol token: the line reads as it is.
#[wasm_bindgen_test]
async fn an_event_listing_cards_prints_its_square_brackets_unchanged() {
    let line = logged_line(Event::DiscardPileRemovedFromGame {
        investigator: InvestigatorId(1),
        cards: vec![CardCode::new(MAGNIFYING_GLASS)],
    })
    .await;

    assert_eq!(
        line.text_content().unwrap_or_default(),
        "DiscardPileRemovedFromGame { investigator: InvestigatorId(1), \
         cards: [CardCode(\"01030\")] }"
    );
    assert!(common::absent(&line, ".unknown-token"));
}

#[wasm_bindgen_test]
async fn log_drawer_starts_closed_and_opens_from_its_toggle() {
    let store = RwSignal::new(ClientState::default());
    mount_to_body(move || {
        provide_context(store);
        leptos::view! { <EventLogView/> }
    });
    task::tick().await;

    let logs = document()
        .query_selector_all(".event-log")
        .expect("query ok");
    let panel = logs
        .item(logs.length() - 1)
        .expect("an .event-log panel")
        .dyn_into::<Element>()
        .expect("Element");

    let scroll = panel
        .query_selector(".log-scroll")
        .expect("query ok")
        .expect(".log-scroll present");
    let open = |el: &Element| el.class_list().contains("open");
    let hidden = |el: &Element| el.class_list().contains("hidden");
    assert!(!open(&panel), "the drawer starts closed");
    assert!(hidden(&scroll), "a closed drawer hides its body");

    let toggle = panel
        .query_selector(".log-toggle")
        .expect("query ok")
        .expect(".log-toggle present")
        .dyn_into::<HtmlElement>()
        .expect("HtmlElement");
    toggle.click();
    task::tick().await;
    assert!(open(&panel), "the toggle opens the drawer");
    assert!(!hidden(&scroll), "an open drawer shows its body");

    toggle.click();
    task::tick().await;
    assert!(!open(&panel), "the toggle closes it again");
    assert!(hidden(&scroll), "and hides its body");
}

/// The event log's text after a socket hands the store a `Hello` from
/// `build` whose event log is Start's batch.
async fn log_after_a_hello_from(build: &str) -> String {
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    let frame = common::hello_frame(
        build,
        GameStateBuilder::new()
            .with_investigator(test_support::test_investigator(1))
            .build(),
        EngineOutcome::Done,
        vec![LogBatch::start(vec![Event::ScenarioStarted])],
    );
    store.update(|s| {
        store::receive(s, &cards::TEST_REGISTRY, &frame);
    });
    task::tick().await;
    container.text_content().unwrap_or_default()
}

/// A `Hello` whose log is as long as the one held replaces it: no row of the
/// old log survives.
#[wasm_bindgen_test]
async fn a_hello_replaces_a_log_of_the_same_length() {
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    let state = || {
        GameStateBuilder::new()
            .with_investigator(test_support::test_investigator(1))
            .build()
    };
    let hello = |log| common::hello_frame(protocol::build_id(), state(), EngineOutcome::Done, log);
    store.update(|s| {
        store::receive(s, &cards::TEST_REGISTRY, &hello(vec![moved_to_cellar()]));
    });
    task::tick().await;
    store.update(|s| {
        store::receive(s, &cards::TEST_REGISTRY, &hello(vec![searched_by_seat_1()]));
    });
    task::tick().await;

    let text = container.text_content().unwrap_or_default();
    assert!(
        text.contains("CardSearchedToHand") && !text.contains("Move to Cellar"),
        "only the new log shows: {text}"
    );
}

#[wasm_bindgen_test]
async fn a_hello_from_another_build_logs_none_of_its_setup() {
    let text = log_after_a_hello_from(&common::another_build()).await;
    assert!(
        !text.contains("ScenarioStarted"),
        "a mismatched Hello reaches the overlay, not the log: {text}"
    );
}

/// `el`'s stacking level among the page's fixed layers: its computed
/// `z-index`, or `None` when it isn't positioned, and so sits under every
/// layer that is.
fn stacking(el: &Element) -> Option<i32> {
    if common::computed(el, "position") == "static" {
        return None;
    }
    common::computed(el, "z-index").parse().ok()
}

/// The log, closed to its `▸ Event log` toggle or open as a drawer, stacks above a
/// decision modal's scrim, such as "A Lapse in Time"'s. Measured as stacking levels: the page is
/// shared, so another test's overlay may lie over any point a hit test reads.
#[wasm_bindgen_test]
async fn the_log_and_its_toggle_sit_above_a_decisions_scrim() {
    common::inject_style();
    let (_store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    let decision = test_support::awaiting_request(
        InputRequest::pick_single(
            "Choose one",
            vec![
                ChoiceOption::new(
                    OptionId(0),
                    "Each investigator discards 1 card at random from his or her hand",
                ),
                ChoiceOption::new(OptionId(1), "The lead investigator takes 2 horror"),
            ],
        )
        .deciding()
        .answered_by(Responder::Investigator(InvestigatorId(1))),
    );
    let state = GameStateBuilder::new()
        .with_investigator(test_support::test_investigator(1))
        .build();
    let board = common::mount_board(
        common::hello(state, decision),
        test_support::TEST_REGISTRIES,
    )
    .await;
    let scrim = board
        .root
        .query_selector(".decision-backdrop")
        .expect("query")
        .expect("the decision modal's scrim");
    let scrim_level = stacking(&scrim).expect("the scrim is positioned");

    let log = container
        .query_selector(".event-log")
        .expect("query")
        .expect("the event log");
    assert!(
        stacking(&log).is_some_and(|level| level > scrim_level),
        "the closed log's toggle sits above the scrim ({scrim_level})"
    );
    log.query_selector(".log-toggle")
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
        .expect("the toggle")
        .click();
    task::tick().await;
    assert!(log.class_list().contains("open"), "the toggle opens it");
    assert!(
        stacking(&log).is_some_and(|level| level > scrim_level),
        "the open drawer sits above the scrim ({scrim_level})"
    );
}

#[wasm_bindgen_test]
async fn a_hello_from_this_build_logs_its_start() {
    let text = log_after_a_hello_from(protocol::build_id()).await;
    // The header is followed by its event, whose name also holds "Start".
    assert!(
        text.contains("▸ StartScenarioStarted"),
        "Start's header, then its event: {text}"
    );
}

/// Resolve on the next animation frame, after every callback the page queued
/// for it before this one.
async fn next_animation_frame() {
    let frame = Promise::new(&mut |resolve, _| {
        window()
            .request_animation_frame(&resolve)
            .expect("request an animation frame");
    });
    JsFuture::from(frame).await.expect("the frame resolves");
}

/// Regression for #1362: the deferred scroll to the newest line reads its node
/// reference inside an animation-frame callback, outside any tracking context,
/// and must not log Leptos's untracked-read warning.
#[wasm_bindgen_test]
async fn the_scroll_to_the_newest_line_logs_no_untracked_read_warning() {
    let warnings = WarnCapture::start();
    let (store, _container) = common::mount(|| leptos::view! { <EventLogView/> });
    store.update(|s| s.log.push(moved_to_cellar()));
    task::tick().await;
    next_animation_frame().await;

    assert_eq!(warnings.untracked_reads(), Vec::<String>::new());
}

/// Regression for #1543: a log unmounted in the frame it grew in takes its
/// pending scroll with it, rather than leaving the scroll to read the log's
/// disposed node reference on the next frame.
///
/// A panic in an animation-frame callback belongs to no test, so the runner
/// fails none for it. Under wasm's abort-on-panic it never unwinds either: the
/// page's one thread stays panicking for the rest of the suite, which is what
/// this asserts against. When an earlier test has already failed, the thread is
/// panicking before this one starts and the assertion could say nothing about
/// the log, so the test stops there.
#[wasm_bindgen_test]
async fn a_log_unmounted_before_its_scroll_frame_reads_nothing_of_it() {
    if thread::panicking() {
        return;
    }
    let (store, container) = common::mount(|| leptos::view! { <EventLogView/> });
    store.update(|s| s.log.push(moved_to_cellar()));
    task::tick().await;
    drop(container);
    next_animation_frame().await;

    assert!(
        !thread::panicking(),
        "a callback panicked after the log was unmounted"
    );
}

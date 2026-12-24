//! Shared helpers for the web crate's browser tests.

pub(crate) mod harm_tokens;
pub(crate) mod skill_test;

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::Deref;
use std::rc::Rc;

use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use game_core::action::{InputResponse, PlayerAction};
use game_core::card_registry::CardRegistry;
use game_core::engine::{EngineOutcome, Registries, Responder};
use game_core::state::investigator::InvestigatorId;
use game_core::state::{
    GameState, GameStateBuilder, LocationId, MythosPhaseFrame, MythosResume, Phase,
};
use game_core::test_support::{location, seat, TestSession};
use js_sys::{Object, Promise, Reflect};
use leptos::html::Div;
use leptos::prelude::*;
use leptos::task;
use protocol::campaign_so_far::{CampaignSoFar, HelloCampaign};
use protocol::event_log::LogBatch;
use protocol::live::LiveGame;
use protocol::lobby::Member;
use protocol::membership::Membership;
use protocol::{AccountId, Assignment, CampaignId, ClientMessage, LogPosition, ServerMessage};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
use web::app::{self, AppHeader, AppShell, MainColumn};
use web::delete_campaign::DeleteCampaign;
use web::sender::Sender;
use web::store::{self, ClientState, ConnStatus};
use web::{card_image, registry};
use web_sys::{
    DomRect, Element, HtmlElement, HtmlIFrameElement, HtmlImageElement, MouseEvent, MouseEventInit,
    Node, PointerEvent, PointerEventInit,
};

/// Roland Banks 01001 holding `hand`, with nothing else on the board.
pub(crate) fn roland_holding(hand: &[&str]) -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001").hand(hand.iter().copied()))
        .build()
}

/// [`roland_about_to_draw_from`] an encounter deck of one card, Ancient Evils
/// 01166.
pub(crate) fn roland_about_to_draw() -> TestSession {
    roland_about_to_draw_from(&["01166"], cards::TEST_REGISTRIES)
}

/// Roland Banks 01001 in the Mythos phase, asked to draw the top card of
/// `encounter_deck`, with What's Going On?! 01105 the agenda. Confirming draws
/// it, and the engine then waits for the drawn card to be acknowledged.
pub(crate) fn roland_about_to_draw_from(
    encounter_deck: &[&str],
    registries: Registries,
) -> TestSession {
    const ROLAND: InvestigatorId = InvestigatorId(1);
    const HERE: LocationId = LocationId(10);
    let state = GameStateBuilder::new()
        .with_registries(registries)
        .with_location(location(HERE))
        .with_seat(seat(1).as_card("01001").at(HERE))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([ROLAND])
        .with_agenda_deck(["01105"])
        .with_encounter_deck(encounter_deck.iter().copied())
        .with_interactive_acknowledge(true)
        .build();
    TestSession::new(state, registries)
}

/// The last element matching `sel`: the browser tests share one page, where
/// views mounted with `mount_to_body` stay, so a test reads the last match.
pub(crate) fn last_mounted(sel: &str) -> Element {
    let nodes = document()
        .query_selector_all(sel)
        .expect("query_selector_all");
    nodes
        .item(nodes.length() - 1)
        .and_then(|n| n.dyn_into::<Element>().ok())
        .unwrap_or_else(|| panic!("at least one {sel}"))
}

/// The first element under `within` matching `sel`.
pub(crate) fn one(within: &Element, sel: &str) -> Element {
    within
        .query_selector(sel)
        .expect("query")
        .unwrap_or_else(|| panic!("no {sel} under the element"))
}

/// Every element under `within` matching `sel`, in document order.
pub(crate) fn all(within: &Element, sel: &str) -> Vec<Element> {
    let nodes = within.query_selector_all(sel).expect("query");
    (0..nodes.length())
        .filter_map(|i| nodes.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .collect()
}

/// The bounding box of the first element under `within` matching `sel`.
pub(crate) fn rect(within: &Element, sel: &str) -> DomRect {
    one(within, sel).get_bounding_client_rect()
}

/// The root font size, in pixels.
pub(crate) fn rem() -> f64 {
    let html = document().document_element().expect("the root element");
    computed(&html, "font-size")
        .trim_end_matches("px")
        .parse()
        .expect("a px font size")
}

/// The text of the first element under `within` matching `sel`.
///
/// Read as `text_content` rather than `inner_html`, which escapes: the
/// apostrophe in "What's Going On?!" arrives as an entity, and a substring test
/// against it would be testing the escaper.
pub(crate) fn text_of(within: &Element, sel: &str) -> String {
    one(within, sel).text_content().unwrap_or_default()
}

/// The text of every element `sel` matches inside `within`, in document order.
pub(crate) fn texts_in(within: &Element, sel: &str) -> Vec<String> {
    let nodes = within.query_selector_all(sel).expect("query");
    (0..nodes.length())
        .filter_map(|i| nodes.item(i))
        .map(|node| node.text_content().unwrap_or_default())
        .collect()
}

/// An option label carrying a card-text symbol token, as Hyperawareness
/// 01034's first ability is labelled.
pub(crate) const INTELLECT_LABEL: &str = "Activate Hyperawareness — +1 [intellect]";

/// Assert `el` shows `prefix` then [`INTELLECT_LABEL`], with the label's
/// `[intellect]` token drawn as the intellect glyph (codepoint `g`) and not
/// printed as the token. `prefix` is whatever `el` renders ahead of the label,
/// such as a log header's marker and investigator name, or `""`.
pub(crate) fn assert_shows_intellect_label(el: &Element, prefix: &str) {
    let glyph = one(el, ".glyph.glyph--intellect");
    assert_eq!(
        glyph.text_content().as_deref(),
        Some("g"),
        "the intellect glyph"
    );
    assert_eq!(
        el.text_content().unwrap_or_default(),
        format!("{prefix}Activate Hyperawareness — +1 g"),
        "the label's text around the glyph is kept, and no literal token"
    );
}

/// Assert `el` shows exactly one skill icon: the coloured one a card tile
/// shows for the skill called `name`, titled with that name, around a glyph
/// labelled with it and drawn by the font's `letter`.
pub(crate) fn assert_shows_skill_icon(el: &Element, name: &str, letter: &str) {
    assert_eq!(count(el, ".skill-icon"), 1, "one icon");
    let icon = one(el, &format!(".skill-icon.skill-icon--{name}"));
    assert_eq!(icon.get_attribute("title").as_deref(), Some(name));
    let glyph = one(&icon, ".glyph");
    assert_eq!(glyph.get_attribute("aria-label").as_deref(), Some(name));
    assert_eq!(glyph.text_content().as_deref(), Some(letter));
}

/// `names`, owned, to compare with what [`texts_in`] reads.
pub(crate) fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// How many elements under `root` match `sel`.
pub(crate) fn count(root: &Element, sel: &str) -> u32 {
    root.query_selector_all(sel).expect("query").length()
}

/// The docked investigator's hand slots under `root` matching `sel`, in hand
/// order.
pub(crate) fn hand_slots(root: &Element, sel: &str) -> Vec<HtmlElement> {
    let slots = root
        .query_selector_all(&format!(".dock .investigator {sel}"))
        .expect("query");
    (0..slots.length())
        .filter_map(|i| slots.item(i))
        .filter_map(|node| node.dyn_into::<HtmlElement>().ok())
        .collect()
}

/// Whether nothing under `root` matches `sel`.
pub(crate) fn absent(root: &Element, sel: &str) -> bool {
    count(root, sel) == 0
}

/// The name of each card in the card modal's own row that has a verb button,
/// with the button's text, in order. The "placed so far" row and the collapsed
/// cards are not the modal's own row, and a card shown there without a verb is
/// not offered.
pub(crate) fn offered(root: &Element) -> Vec<(String, String)> {
    let cards = root
        .query_selector_all(".card-modal > .card-modal-row > .card-modal-card")
        .expect("query");
    (0..cards.length())
        .filter_map(|i| cards.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .filter_map(|card| {
            let verb = card.query_selector(".card-modal-verb").expect("query")?;
            Some((
                text_of(&card, ".card-name"),
                verb.text_content().unwrap_or_default(),
            ))
        })
        .collect()
}

/// The tests' image base: an inline blank image, card-shaped, that every card
/// image loads without the network. The path the URL builder appends after the
/// `#` is the data URL's fragment, which the image ignores, so a card image's
/// `src` still ends in `/bundles/cards/<code>.png` for a test to read.
///
/// The image always loads, so the browser never fails one on its own: a card
/// image stands until a test drives the fallback with [`fail_image`].
pub(crate) const STUB_IMAGE_BASE: &str =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='300' height='419'/%3E#";

/// Provide [`STUB_IMAGE_BASE`] as the image base, beside `provide_registries` in
/// a mount closure.
pub(crate) fn provide_stub_images() {
    card_image::provide_image_base(STUB_IMAGE_BASE);
}

/// Assert `img` is the card image `file` (`<code>.png` for a front, `<code>b.png`
/// for a back side) under [`STUB_IMAGE_BASE`], named `name`.
pub(crate) fn assert_card_image(img: &Element, file: &str, name: &str) {
    let src = img.get_attribute("src").unwrap_or_default();
    assert!(
        src.starts_with(STUB_IMAGE_BASE),
        "from the provided base: {src}"
    );
    assert!(src.ends_with(&format!("/bundles/cards/{file}")), "{src}");
    assert_eq!(img.get_attribute("alt").as_deref(), Some(name), "{src}");
}

/// The Study's map node under `root`.
pub(crate) fn study_node(root: &Element) -> Element {
    one(root, ".map-location[data-loc=\"Study\"]")
}

/// Fail `img`'s load, as the browser does for a missing image, and let the page
/// react.
pub(crate) async fn fail_image(img: &Element) {
    let error = web_sys::Event::new("error").expect("an error event");
    img.dispatch_event(&error).expect("dispatch the error");
    task::tick().await;
}

/// Whether `img` loads and decodes: `false` once its load has failed.
pub(crate) async fn decodes(img: &Element) -> bool {
    let img: &HtmlImageElement = img.dyn_ref().expect("an <img>");
    JsFuture::from(img.decode()).await.is_ok()
}

/// The `alt` of each card image under `within` matching `sel`, in order: the
/// card names a row of card images reads as.
pub(crate) fn image_alts(within: &Element, sel: &str) -> Vec<String> {
    let nodes = within.query_selector_all(sel).expect("query");
    (0..nodes.length())
        .filter_map(|i| nodes.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .map(|img| img.get_attribute("alt").unwrap_or_default())
        .collect()
}

/// Whether `el` takes up any room on the page: `false` under a `display: none`
/// ancestor. Needs [`inject_style`].
pub(crate) fn shown(el: &Element) -> bool {
    let rect = el.get_bounding_client_rect();
    rect.width() > 0.0 && rect.height() > 0.0
}

/// Inject `style.css` once per browser session, so measurements are taken
/// against the stylesheet the app ships rather than an unstyled DOM.
///
/// Every browser test shares one page, so the stylesheet stays in force for
/// every test that runs after this one. A test that measures layout calls this
/// itself rather than depend on whether another test ran first.
pub(crate) fn inject_style() {
    let doc = document();
    if doc
        .query_selector("style[data-app-css]")
        .ok()
        .flatten()
        .is_some()
    {
        return;
    }
    let style = doc.create_element("style").expect("create style");
    style.set_attribute("data-app-css", "1").expect("attr");
    style.set_text_content(Some(include_str!("../../../style.css")));
    doc.head()
        .expect("head")
        .append_child(&style)
        .expect("append");
}

/// The computed value of `el`'s CSS `property`.
pub(crate) fn computed(el: &Element, property: &str) -> String {
    window()
        .get_computed_style(el)
        .expect("computed style")
        .expect("a style declaration")
        .get_property_value(property)
        .expect("the property")
}

/// How a run of text is set, as a reader sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Upright,
    Italic,
    Bold,
    BoldItalic,
}

/// A run of text in one style.
pub(crate) type Run = (String, Style);

/// The text under `el`, in runs of one style each.
///
/// Read from the computed style, so a test injects the stylesheet first.
pub(crate) fn styled_runs(el: &Element) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    add_styled_runs(el, &mut runs);
    runs
}

fn add_styled_runs(el: &Element, runs: &mut Vec<Run>) {
    let weight: f64 = computed(el, "font-weight").parse().expect("a number");
    let style = match (weight >= 600.0, computed(el, "font-style") == "italic") {
        (false, false) => Style::Upright,
        (false, true) => Style::Italic,
        (true, false) => Style::Bold,
        (true, true) => Style::BoldItalic,
    };
    let nodes = el.child_nodes();
    for node in (0..nodes.length()).filter_map(|i| nodes.item(i)) {
        if let Some(child) = node.dyn_ref::<Element>() {
            add_styled_runs(child, runs);
        } else if node.node_type() == Node::TEXT_NODE {
            let text = node.text_content().unwrap_or_default();
            match runs.last_mut() {
                _ if text.is_empty() => {}
                Some((run, set)) if *set == style => run.push_str(&text),
                _ => runs.push((text, style)),
            }
        }
    }
}

/// Point at `host` and let the popover it carries render.
///
/// CSS `:hover` can't be driven headless, so the popover is signal-driven and
/// this dispatches the `mouseenter` that opens it, then ticks.
pub(crate) async fn hover(host: &Element) {
    pointer(host, "mouseenter").await;
}

/// Point at `host` from `(x, y)` in the window, where its popover then opens.
pub(crate) async fn hover_at(host: &Element, x: i32, y: i32) {
    let init = MouseEventInit::new();
    init.set_client_x(x);
    init.set_client_y(y);
    let event =
        MouseEvent::new_with_mouse_event_init_dict("mouseenter", &init).expect("a mouse event");
    host.dispatch_event(&event)
        .expect("dispatch the mouse event");
    task::tick().await;
}

/// Move the pointer off `host`, closing its popover.
pub(crate) async fn unhover(host: &Element) {
    pointer(host, "mouseleave").await;
}

/// Move the pointer within `el`, bubbling as a real move does.
pub(crate) async fn move_over(el: &Element) {
    let init = MouseEventInit::new();
    init.set_bubbles(true);
    let event =
        MouseEvent::new_with_mouse_event_init_dict("mousemove", &init).expect("a mouse event");
    el.dispatch_event(&event).expect("dispatch the mouse event");
    task::tick().await;
}

/// Dispatch the mouse event `kind` on `host`, and let the page react.
async fn pointer(host: &Element, kind: &str) {
    let event = MouseEvent::new(kind).expect("a mouse event");
    host.dispatch_event(&event)
        .expect("dispatch the mouse event");
    task::tick().await;
}

/// Hover `host` and return the text of the popover that opens.
pub(crate) async fn hovered_popover(host: &Element) -> String {
    hover(host).await;
    popover_text(host).expect("hovering it opens its popover")
}

/// Click the investigator tab under `root` named `name`, and let the board
/// react.
pub(crate) async fn click_tab(root: &Element, name: &str) {
    click_named(root, ".inv-tab", ".tab-name", name);
    task::tick().await;
}

/// Click the one `sel` under `root` whose `name_sel` reads `name`.
pub(crate) fn click_named(root: &Element, sel: &str, name_sel: &str, name: &str) {
    click(&named(root, sel, name_sel, name));
}

/// The `sel` under `root` whose `name_sel` reads `name`.
pub(crate) fn named(root: &Element, sel: &str, name_sel: &str, name: &str) -> Element {
    let all = root.query_selector_all(sel).expect("query");
    (0..all.length())
        .filter_map(|i| all.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .find(|el| {
            el.query_selector(name_sel)
                .expect("query")
                .and_then(|n| n.text_content())
                .is_some_and(|text| text == name)
        })
        .unwrap_or_else(|| panic!("a {sel} named {name}"))
}

/// Dispatch one pointer event at `(x, y)` on `el`, bubbling as a real one
/// would.
///
/// The gesture itself is synthesised, but pointer *capture* is not exercised:
/// the capture call a drag handler makes on a synthetic pointer id is allowed
/// to fail. What is under test is the page's response to the gesture, not the
/// browser's plumbing.
pub(crate) fn pointer_at(el: &Element, kind: &str, x: i32, y: i32) {
    let init = PointerEventInit::new();
    init.set_bubbles(true);
    init.set_client_x(x);
    init.set_client_y(y);
    let ev =
        PointerEvent::new_with_event_init_dict(kind, &init).expect("construct a pointer event");
    el.dispatch_event(&ev).expect("dispatch");
}

/// Press on `el` at `from`, move the pointer to `to`, release it there, and let
/// the page react.
pub(crate) async fn drag(el: &Element, from: (i32, i32), to: (i32, i32)) {
    pointer_at(el, "pointerdown", from.0, from.1);
    pointer_at(el, "pointermove", to.0, to.1);
    pointer_at(el, "pointerup", to.0, to.1);
    task::tick().await;
}

/// The element the browser hit-tests at `el`'s centre, with `el`'s mount
/// [alone on the page](alone_on_the_page).
pub(crate) fn hit_at_centre(el: &Element) -> Option<Element> {
    alone_on_the_page(el, || hit_at(el))
}

/// The element the browser hit-tests at `el`'s centre, as the page stands.
pub(crate) fn hit_at(el: &Element) -> Option<Element> {
    let rect = el.get_bounding_client_rect();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a viewport coordinate fits an f32"
    )]
    let (x, y) = (
        f64::midpoint(rect.left(), rect.right()) as f32,
        f64::midpoint(rect.top(), rect.bottom()) as f32,
    );
    document().element_from_point(x, y)
}

/// Run `measure` with `el`'s mount alone on the page, laid out as the app lays
/// it out.
///
/// The page is shared, so a test's other boards, and what earlier tests left,
/// push this one down the page, and their fixed overlays (a panel, a modal's
/// scrim) cover the viewport. Every other child of the body is hidden while it
/// runs, and this mount is laid out as the app lays out its column, a
/// full-height flex column, rather than at its content's height, where the dock
/// would overlap the map. Both are undone before this returns, with no await in
/// between.
pub(crate) fn alone_on_the_page<T>(el: &Element, measure: impl FnOnce() -> T) -> T {
    let doc = document();
    let body: Element = doc.body().expect("body").into();
    let mut own = el.clone();
    while let Some(parent) = own.parent_element() {
        if parent == body {
            break;
        }
        own = parent;
    }
    let others = doc.query_selector_all("body > *").expect("query");
    let hidden: Vec<(Element, Option<String>)> = (0..others.length())
        .filter_map(|i| others.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .filter(|other| *other != own)
        .map(|other| {
            let style = other.get_attribute("style");
            let hide = format!("{};display:none !important", style.as_deref().unwrap_or(""));
            other.set_attribute("style", &hide).expect("hide");
            (other, style)
        })
        .collect();
    let own_style = own.get_attribute("style");
    own.set_attribute(
        "style",
        "height:100vh;display:flex;flex-direction:column;overflow:hidden",
    )
    .expect("lay out");
    window().scroll_to_with_x_and_y(0.0, 0.0);

    let measured = measure();

    match own_style {
        Some(style) => own.set_attribute("style", &style).expect("restore"),
        None => own.remove_attribute("style").expect("restore"),
    }
    for (other, style) in hidden {
        match style {
            Some(style) => other.set_attribute("style", &style).expect("restore"),
            None => other.remove_attribute("style").expect("restore"),
        }
    }
    measured
}

/// `style.css` with each file it names turned into a `data:` URL, which makes
/// no request.
///
/// An `<iframe>`'s `load` waits for the files its stylesheet names. The test
/// runner serves none of them, and a request it leaves unanswered would hang
/// the suite until its timeout.
fn style_without_requests() -> String {
    let style = include_str!("../../../style.css").replace("url(\"", "url(\"data:,");
    assert_eq!(
        style.matches("url(").count(),
        style.matches("url(\"data:,").count(),
        "style.css writes each file it names as url(\"…\")"
    );
    style
}

/// Run `measure` on a copy of `board` laid out by the app's own page, under its
/// [`AppHeader`], in a window of `size` (width, then height): an `<iframe>`,
/// whose size is what `vw` and `vh` in it are of. The copy is inert markup.
/// Needs [`inject_style`].
pub(crate) async fn in_a_window<T>(
    board: &BoardHandle,
    size: (u32, u32),
    measure: impl FnOnce(&Element) -> T,
) -> T {
    let doc = document();
    let header: HtmlElement = doc
        .create_element("div")
        .expect("create_element")
        .dyn_into()
        .expect("HtmlElement");
    let store = board.store;
    let mounted = mount_to(header.clone(), move || {
        provide_context(store);
        view! { <AppHeader/> }
    });
    task::tick().await;
    let frame = doc.create_element("iframe").expect("create an iframe");
    let (width, height) = size;
    frame
        .set_attribute(
            "style",
            &format!("border:0;width:{width}px;height:{height}px"),
        )
        .expect("size it");
    let page = format!(
        "<!doctype html><style>{}</style><main class=\"app-shell\"><div class=\"app-column\">\
         {}{}</div></main>",
        style_without_requests(),
        header.inner_html(),
        board.root.inner_html(),
    );
    // The header's markup is copied, so unmount it: its reactive work ends
    // with this window rather than running for the rest of the suite.
    drop(mounted);
    frame.set_attribute("srcdoc", &page).expect("fill it");
    let loaded = Promise::new(&mut |resolve, _| {
        frame
            .add_event_listener_with_callback("load", &resolve)
            .expect("listen for its load");
    });
    doc.body()
        .expect("body")
        .append_child(&frame)
        .expect("append");
    JsFuture::from(loaded).await.expect("the copy loads");
    let copy: Element = frame
        .dyn_ref::<HtmlIFrameElement>()
        .expect("an <iframe>")
        .content_document()
        .expect("its document")
        .document_element()
        .expect("its root");
    let measured = measure(&copy);
    frame.remove();
    measured
}

/// Check that `el` names itself `name`, with no native tooltip to show beside
/// a popover.
pub(crate) fn assert_named(el: &Element, name: &str) {
    assert_eq!(el.get_attribute("aria-label").as_deref(), Some(name));
    assert!(!el.has_attribute("title"), "{name}: no native title");
}

/// The text of the one popover open under `root`.
pub(crate) fn only_popover(root: &Element) -> String {
    assert_eq!(count(root, ".popover"), 1, "one popover is open");
    one(root, ".popover").text_content().unwrap_or_default()
}

/// Check that a player can read the popover of `badge`, on the card in `slot`:
/// the pointer reaches the badge, and while it is there the badge's popover,
/// which reads as the badge is named, is open in place of the slot's large
/// hover image, which opens again once the pointer moves back over the card.
pub(crate) async fn assert_badge_takes_the_pointer(slot: &Element, badge: &Element) {
    let hit = hit_at_centre(badge).expect("the badge's centre is on screen");
    assert_eq!(
        &hit,
        badge,
        "the pointer over the badge is on it, not on <{}.{}>",
        hit.tag_name(),
        hit.class_name()
    );

    let name = badge.get_attribute("aria-label").expect("a name");
    hover(slot).await;
    assert_eq!(count(slot, ".popover .card-image--hover"), 1, "the card's");
    hover(badge).await;
    assert_eq!(only_popover(slot), name, "the badge's alone");
    move_over(badge).await;
    assert_eq!(only_popover(slot), name, "as it moves there too");
    unhover(badge).await;
    move_over(&one(slot, ".card-image--slot > img")).await;
    only_popover(slot);
    assert_eq!(count(slot, ".popover .card-image--hover"), 1, "the card's");
    unhover(slot).await;
}

/// Click `el`. The page reacts on the next tick, which the caller awaits.
pub(crate) fn click(el: &Element) {
    el.clone()
        .dyn_into::<HtmlElement>()
        .expect("an HTML element")
        .click();
}

/// Click the button of `handle` under `within` labelled `label`.
pub(crate) async fn press(handle: &BoardHandle, within: &str, label: &str) {
    let button = all(&handle.root, &format!("{within} button"))
        .into_iter()
        .find(|button| button.text_content().as_deref() == Some(label))
        .unwrap_or_else(|| panic!("a button of {within} labelled {label}"));
    click(&button);
    task::tick().await;
}

/// The text of the open popover inside `host`, `None` while none is open.
pub(crate) fn popover_text(host: &Element) -> Option<String> {
    host.query_selector(".popover")
        .expect("query")
        .map(|el| el.text_content().unwrap_or_default())
}

/// The composition the one open popover under `root` lists: its heading, then
/// each row's label and number.
pub(crate) fn open_composition(root: &Element) -> (String, Vec<(String, String)>) {
    assert_eq!(count(root, ".popover"), 1, "one popover is open");
    let popover = one(root, ".popover");
    let rows = all(&popover, ".composition-row")
        .iter()
        .map(|row| {
            (
                text_of(row, ".composition-label"),
                text_of(row, ".composition-amount"),
            )
        })
        .collect();
    (text_of(&popover, ".popover-title"), rows)
}

/// An element of something mounted, which stays on the page as long as this
/// does: `M` is the mount, whose own drop takes it off.
pub(crate) struct MountedElement<M> {
    element: Element,
    mount: M,
}

/// An element of a view mounted by [`mount`].
pub(crate) type ViewElement = MountedElement<MountedView>;

/// An element of a board mounted by [`mount_board`].
pub(crate) type BoardElement = MountedElement<BoardHandle>;

impl<M> MountedElement<M> {
    /// The first element under this one matching `sel`, for a helper that
    /// hands back only that.
    pub(crate) fn into_one(self, sel: &str) -> Self {
        Self {
            element: one(&self.element, sel),
            mount: self.mount,
        }
    }
}

impl<M> Deref for MountedElement<M> {
    type Target = Element;

    fn deref(&self) -> &Element {
        &self.element
    }
}

/// What [`mount`] put on the page, taken off it when this is dropped.
pub(crate) struct MountedView {
    container: HtmlElement,
    /// The mount, whose own drop unmounts the view from `container`.
    mounted: Option<Box<dyn Any>>,
}

impl Drop for MountedView {
    fn drop(&mut self) {
        drop(self.mounted.take());
        self.container.remove();
    }
}

/// Mount `view` into a container of its own over a fresh store; return the
/// store and the container. The tests share one page, so every assertion is
/// scoped to this container.
pub(crate) fn mount<V: IntoView + 'static>(
    view: impl FnOnce() -> V + 'static,
) -> (RwSignal<ClientState>, ViewElement) {
    let container = document()
        .create_element("div")
        .expect("create_element")
        .dyn_into::<HtmlElement>()
        .expect("HtmlElement");
    document()
        .body()
        .expect("body")
        .append_child(&container)
        .expect("append_child");

    let store = RwSignal::new(ClientState::default());
    let mounted = mount_to(container.clone(), move || {
        provide_context(store);
        view()
    });
    let element = ViewElement {
        element: container.clone().into(),
        mount: MountedView {
            container,
            mounted: Some(Box::new(mounted)),
        },
    };
    (store, element)
}

/// A board mounted by [`mount_board`], on the page until this is dropped: a board
/// left there makes every later test's layout slower.
pub(crate) struct BoardHandle {
    /// The `.board-root` this mount put the board and its overlays in. Query
    /// from here: the page is shared, so a document-wide query can match
    /// another test's view.
    pub(crate) root: Element,
    /// The store the board renders from, for a test that feeds it frames.
    pub(crate) store: RwSignal<ClientState>,
    /// Every frame the board submitted, in order.
    pub(crate) rx: UnboundedReceiver<ClientMessage>,
    /// Every campaign a confirmed Delete deleted, in order: the recorder this
    /// mount provides as the [`DeleteCampaign`] context, in place of the wasm
    /// build's `DELETE /campaigns/{id}`.
    pub(crate) deleted: UnboundedReceiver<CampaignId>,
    /// The card registry this mount provided, for a test that decodes frames
    /// against the registry the board renders against.
    pub(crate) cards: &'static CardRegistry,
    /// The mount, whose own drop unmounts the board.
    mounted: Option<Box<dyn Any>>,
}

/// Written out, although dropping the fields would unmount the board too: a type
/// with a `Drop` can't have a field moved out of it, so `mount_game(..).await.root`
/// doesn't compile. It would keep the root of a board that has left the page.
impl Drop for BoardHandle {
    fn drop(&mut self) {
        drop(self.mounted.take());
    }
}

impl BoardHandle {
    /// The board's root, for a test that needs nothing else of the handle.
    pub(crate) fn into_root(self) -> BoardElement {
        self.into_element(Element::clone)
    }

    /// The element `find` picks under the board's root, for a test that needs
    /// nothing else of the handle.
    pub(crate) fn into_element(self, find: impl FnOnce(&Element) -> Element) -> BoardElement {
        BoardElement {
            element: find(&self.root),
            mount: self,
        }
    }

    /// The lockout wrapper this mount rendered: the board and its in-game
    /// modals sit in it, and it carries `inert` at every status but
    /// `Connected`, and while another screen is up.
    pub(crate) fn lock(&self) -> Element {
        self.root
            .query_selector(".board-lock")
            .expect("query")
            .expect("the board and its in-game modals sit in a .board-lock wrapper")
    }
}

/// Assert `el` has no `inert` ancestor, so it takes clicks while the board is
/// locked. `what` names it in the failure.
pub(crate) fn assert_live(el: &Element, what: &str) {
    assert!(
        el.closest("[inert]").expect("closest").is_none(),
        "{what} must sit outside the lockout wrapper, so it takes clicks"
    );
}

/// Every connection status, listed rather than sampled, for a test whose claim
/// is about *every* status, or every status but one. `SignedOut` lists no
/// sign-in method.
pub(crate) fn every_status() -> Vec<ConnStatus> {
    let all = vec![
        ConnStatus::Connecting,
        ConnStatus::Connected,
        ConnStatus::Reconnecting,
        ConnStatus::Restarting,
        ConnStatus::Failed,
        ConnStatus::VersionMismatch,
        ConnStatus::SignedOut(vec![]),
        ConnStatus::Unresumable,
    ];
    // Exhaustive, so a variant added later doesn't compile until it is
    // listed above.
    for status in &all {
        match status {
            ConnStatus::Connecting
            | ConnStatus::Connected
            | ConnStatus::Reconnecting
            | ConnStatus::Restarting
            | ConnStatus::Failed
            | ConnStatus::VersionMismatch
            | ConnStatus::SignedOut(_)
            | ConnStatus::Unresumable => {}
        }
    }
    all
}

/// What a mounted view sends through, in place of the transport's socket: it
/// hands every message to the receiver [`recorder`] made it with.
pub(crate) struct Recorder(UnboundedSender<ClientMessage>);

impl Recorder {
    /// Provide the [`Sender`] that records. Call inside the mount.
    pub(crate) fn provide(&self) {
        let tx = self.0.clone();
        provide_context(Sender(Callback::new(move |message| {
            let _ = tx.unbounded_send(message);
        })));
    }
}

/// A [`Recorder`], and every message sent through it, in order.
pub(crate) fn recorder() -> (Recorder, UnboundedReceiver<ClientMessage>) {
    let (tx, rx) = mpsc::unbounded();
    (Recorder(tx), rx)
}

/// Mount [`MainColumn`], the composition `App` mounts, rendering `client`
/// against `registries`, and tick once so render effects have flushed. The board
/// sits inside the real lockout wrapper, so it is `inert` unless `client` is
/// `Connected`.
///
/// The contexts come from `App`'s own [`app::provide_board_contexts`], so a board
/// test can't miss one the app provides.
pub(crate) async fn mount_board(client: ClientState, registries: Registries) -> BoardHandle {
    mount_as_the_app(client, registries, || view! { <MainColumn/> }).await
}

/// Mount [`AppShell`], the whole screen `App` shows, header and round band
/// included, as [`mount_board`] mounts its main column.
pub(crate) async fn mount_shell(client: ClientState, registries: Registries) -> BoardHandle {
    mount_as_the_app(client, registries, || view! { <AppShell/> }).await
}

/// Mount `view` over `client` and `registries`, with every context the app
/// provides, in a `.board-root` of its own, and tick once.
async fn mount_as_the_app<V: IntoView + 'static>(
    client: ClientState,
    registries: Registries,
    view: impl FnOnce() -> V + 'static,
) -> BoardHandle {
    let store = RwSignal::new(client);
    let (recorder, rx) = recorder();
    let (delete_tx, deleted) = mpsc::unbounded::<CampaignId>();
    let root = NodeRef::<Div>::new();
    let body = document().body().expect("body");
    let mounted = mount_to(body, move || {
        registry::provide_registries(registries);
        provide_stub_images();
        provide_context(store);
        app::provide_board_contexts(store.into());
        recorder.provide();
        let delete_tx = delete_tx.clone();
        provide_context(DeleteCampaign(Callback::new(move |campaign_id| {
            let _ = delete_tx.unbounded_send(campaign_id);
        })));
        view! { <div class="board-root" node_ref=root>{view()}</div> }
    });
    task::tick().await;
    BoardHandle {
        root: root.get_untracked().expect("the board root mounted").into(),
        store,
        rx,
        deleted,
        cards: registries.cards,
        mounted: Some(Box::new(mounted)),
    }
}

/// Mount the board on `game` with `outcome` live, as the account holding
/// every investigator, over the test registries.
pub(crate) async fn mount_game(game: GameState, outcome: EngineOutcome) -> BoardHandle {
    mount_board(hello(game, outcome), cards::TEST_REGISTRIES).await
}

/// The one response `board` submitted.
pub(crate) fn submitted(board: &mut BoardHandle) -> InputResponse {
    match board.rx.try_recv().expect("a frame after tick") {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => response,
        other => panic!("expected a ResolveInput, got {other:?}"),
    }
}

/// The account a browser test's client is signed in as.
pub(crate) const YOU: AccountId = AccountId(1);

/// [`YOU`] as a member of the game, which every `Hello` here names as its
/// creator and only member.
pub(crate) fn you_member() -> Member {
    Member {
        account: YOU,
        display_name: "You".to_string(),
    }
}

/// Every account of `members` online: what every `Hello` here says, so only a
/// test about presence has anyone offline.
pub(crate) fn all_online(members: &[Member]) -> BTreeSet<AccountId> {
    members.iter().map(|member| member.account).collect()
}

/// Every investigator `game` seats or `outcome` asks, held by [`YOU`].
pub(crate) fn you_hold(game: Option<&GameState>, outcome: Option<&EngineOutcome>) -> Assignment {
    let mut investigators: Vec<InvestigatorId> = game
        .iter()
        .flat_map(|game| game.investigators.keys().copied())
        .collect();
    if let Some(EngineOutcome::AwaitingInput { request, .. }) = outcome {
        if let Responder::Investigator(investigator) | Responder::Lead(investigator) =
            request.responder
        {
            investigators.push(investigator);
        }
        investigators.extend(request.holders());
    }
    Assignment::all_to(YOU, investigators)
}

/// Sign `client` in as [`YOU`], holding every investigator its game seats or
/// its prompt asks: what a `Hello` seeds, for a test that sets the prompt
/// directly. Call it once the prompt is in place.
pub(crate) fn you_hold_every_investigator(client: &mut ClientState) {
    client.you = Some(YOU);
    client.assigned = you_hold(client.game.as_ref(), client.outcome.as_ref());
}

/// Hand every investigator on `board` to an account other than [`YOU`], which
/// then answers the prompts while this client watches.
pub(crate) async fn another_account_answers(board: &BoardHandle) {
    board.store.update(|s| {
        let seated: Vec<InvestigatorId> = s
            .game
            .iter()
            .flat_map(|game| game.investigators.keys().copied())
            .collect();
        s.assigned = Assignment::all_to(AccountId(2), seated);
    });
    task::tick().await;
}

/// What a `Hello` here says of its campaign, unless the test is about that:
/// Night of the Zealot, with nothing finished.
pub(crate) fn a_campaign() -> HelloCampaign {
    HelloCampaign::SoFar(CampaignSoFar {
        campaign: scenarios::night_of_the_zealot::CAMPAIGN.id.to_owned(),
        finished: Vec::new(),
        investigators: Vec::new(),
    })
}

/// The client state a `Hello` carrying `state` and `outcome` leaves behind,
/// folded through the transport's own reducer, signed in as [`YOU`] holding
/// every investigator. The status is `Connected`, as the transport sets it when
/// the `Hello` arrives, so the board takes input.
pub(crate) fn hello(state: GameState, outcome: EngineOutcome) -> ClientState {
    hello_in(a_campaign(), state, outcome)
}

/// [`hello`], of a game played in `campaign`.
pub(crate) fn hello_in(
    campaign: HelloCampaign,
    state: GameState,
    outcome: EngineOutcome,
) -> ClientState {
    let mut client = ClientState {
        status: ConnStatus::Connected,
        ..ClientState::default()
    };
    let assigned = you_hold(Some(&state), Some(&outcome));
    store::reduce(
        &mut client,
        ServerMessage::Hello {
            build: protocol::build_id().to_string(),
            you: YOU,
            creator: YOU,
            members: vec![you_member()],
            assigned,
            online: all_online(&[you_member()]),
            prompt: LogPosition(0),
            state: Box::new(state),
            outcome,
            log: Vec::new(),
            campaign,
        },
    );
    client
}

/// The text frame of a `Hello` from build `build`, carrying `state`,
/// `outcome` and the event log `log`: what the transport hands
/// [`store::receive`].
pub(crate) fn hello_frame(
    build: &str,
    state: GameState,
    outcome: EngineOutcome,
    log: Vec<LogBatch>,
) -> String {
    let assigned = you_hold(Some(&state), Some(&outcome));
    serde_json::to_string(&ServerMessage::Hello {
        build: build.to_string(),
        you: YOU,
        creator: YOU,
        members: vec![you_member()],
        assigned,
        online: all_online(&[you_member()]),
        prompt: LogPosition(0),
        state: Box::new(state),
        outcome,
        log,
        campaign: a_campaign(),
    })
    .expect("a Hello serializes")
}

/// Feed `handle`'s store `message`, as the transport would, and let the page
/// react.
pub(crate) async fn arrives(handle: &BoardHandle, message: ServerMessage) {
    let frame = serde_json::to_string(&message).expect("a ServerMessage serializes");
    handle.store.update(|s| {
        store::receive(s, handle.cards, &frame);
    });
    task::tick().await;
}

/// A build id that is not this client's.
pub(crate) fn another_build() -> String {
    format!("not-{}", protocol::build_id())
}

/// The in-process server: holds the authoritative live game, submits whatever
/// the UI sends to it, and folds the result back into the store.
pub(crate) struct Harness {
    pub(crate) board: BoardHandle,
    pub(crate) live: LiveGame,
}

impl Harness {
    /// Mount the board plus the app's overlays against a fresh store seeded with
    /// `state` and the engine's opening outcome for it.
    pub(crate) async fn mount(state: GameState, outcome: EngineOutcome) -> Self {
        // The real corpus, not the synthetic registry: the engine runs the
        // real cards, and the board renders their faces.
        Self::mount_with(state, outcome, cards::TEST_REGISTRIES).await
    }

    /// [`mount`](Self::mount) over `registries`, for a test of a scenario.
    pub(crate) async fn mount_with(
        state: GameState,
        outcome: EngineOutcome,
        registries: Registries,
    ) -> Self {
        let board = mount_board(hello(state.clone(), outcome.clone()), registries).await;
        Self {
            board,
            live: LiveGame::new(
                state.clone(),
                outcome.clone(),
                Vec::new(),
                LogPosition::default(),
                you_hold(Some(&state), Some(&outcome)),
                Membership::new(YOU, Vec::new()),
                registries,
            ),
        }
    }

    /// Drain one submitted frame, submit it to the live game and commit it, and
    /// fold the `Applied` back in — the transport's round trip, in-process.
    pub(crate) async fn pump(&mut self) {
        let ClientMessage::Submit { prompt, action } = self
            .board
            .rx
            .try_recv()
            .expect("the click submitted a frame")
            .clone()
        else {
            panic!("the click submitted a frame other than a Submit");
        };
        let accepted = self
            .live
            .submit(YOU, prompt, action)
            .unwrap_or_else(|refusal| {
                panic!("the board offered something the server refuses: {refusal}")
            });
        let applied = self.live.commit(accepted).applied_for(YOU);
        let store = self.board.store;
        store.update(|s| store::reduce(s, ServerMessage::Applied(applied)));
        task::tick().await;
    }

    pub(crate) fn state(&self) -> &GameState {
        self.live.state()
    }

    pub(crate) fn find(&self, sel: &str) -> HtmlElement {
        self.board
            .root
            .query_selector(sel)
            .expect("query")
            .and_then(|n| n.dyn_into::<HtmlElement>().ok())
            .unwrap_or_else(|| panic!("no `{sel}` on the board"))
    }

    /// True iff nothing under the mounted root matches `sel`.
    pub(crate) fn absent(&self, sel: &str) -> bool {
        absent(&self.board.root, sel)
    }
}

/// The words every Leptos "signal read outside a reactive tracking context"
/// warning carries.
const UNTRACKED_READ_WARNING: &str = "outside a reactive tracking context";

/// A recorder standing in for the global `console.warn` until it is dropped,
/// which puts the original back.
///
/// Leptos raises its debug-build diagnostics through `console.warn`, so a test
/// that holds one sees every warning the views it mounts log.
pub(crate) struct WarnCapture {
    console: Object,
    original: JsValue,
    messages: Rc<RefCell<Vec<String>>>,
    _recorder: Closure<dyn Fn(JsValue)>,
}

impl WarnCapture {
    /// Swap the recorder in for `console.warn`.
    pub(crate) fn start() -> Self {
        let console: Object = Reflect::get(&js_sys::global(), &"console".into())
            .expect("a global console")
            .unchecked_into();
        let original = Reflect::get(&console, &"warn".into()).expect("console.warn exists");
        let messages = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&messages);
        let recorder = Closure::<dyn Fn(JsValue)>::new(move |message: JsValue| {
            sink.borrow_mut().push(
                message
                    .as_string()
                    .unwrap_or_else(|| format!("{message:?}")),
            );
        });
        Reflect::set(&console, &"warn".into(), recorder.as_ref()).expect("replace console.warn");
        Self {
            console,
            original,
            messages,
            _recorder: recorder,
        }
    }

    /// Every message recorded so far that reports a signal read outside a
    /// reactive tracking context, cut to its first sentence: where the read
    /// is, and where the signal was defined.
    pub(crate) fn untracked_reads(&self) -> Vec<String> {
        self.messages
            .borrow()
            .iter()
            .filter_map(|m| {
                let end = m.find(UNTRACKED_READ_WARNING)?;
                Some(m[..end].trim_end().to_owned())
            })
            .collect()
    }
}

impl Drop for WarnCapture {
    fn drop(&mut self) {
        let _ = Reflect::set(&self.console, &"warn".into(), &self.original);
    }
}

//! The root Leptos component for the Eldritch web client.

use std::collections::BTreeSet;

use leptos::ev::MouseEvent;
use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast as _;
use leptos::web_sys::Element;
use protocol::LogPosition;

#[cfg(target_arch = "wasm32")]
use crate::abandon::AbandonDialog;
use crate::assign_layout::AssignLayout;
use crate::board::BoardView;
use crate::campaign_introduction::CampaignIntroductionOverlay;
use crate::campaign_log_drawer::CampaignLogDrawer;
#[cfg(target_arch = "wasm32")]
use crate::campaign_page::CampaignPageScreen;
use crate::card_modal::CardModalView;
use crate::decision::{self, DecisionLive, DecisionView};
#[cfg(target_arch = "wasm32")]
use crate::delete_campaign::DeleteDialog;
use crate::drawn_card::DrawnCardView;
use crate::event_log::EventLogView;
#[cfg(target_arch = "wasm32")]
use crate::home::HomeView;
use crate::interaction::{self, ConfirmAnchor, MultiSelect, PendingOptions};
use crate::introduction_overlay::IntroductionOverlay;
#[cfg(target_arch = "wasm32")]
use crate::lobby::LobbyScreen;
use crate::prompt_layout::{OpenTab, OpenTabSignal, WaitingAboveBoard};
use crate::prompt_strip::LeadStrip;
use crate::resolution_overlay::{ResolutionOverlay, ResolutionStrip};
#[cfg(target_arch = "wasm32")]
use crate::sign_in::SignInView;
use crate::skill_test_panel::SkillTestPanel;
use crate::start_strip::StartStrip;
use crate::status_bar::StatusBarView;
use crate::store::{self, ClientState, Screen, Store};
#[cfg(target_arch = "wasm32")]
use crate::toast::Toast;
#[cfg(target_arch = "wasm32")]
use crate::transport;
use crate::turn_tracker::TurnTrackerView;
#[cfg(target_arch = "wasm32")]
use crate::unresumable::UnresumableView;
#[cfg(target_arch = "wasm32")]
use crate::version_mismatch::VersionMismatchView;

#[component]
pub fn App() -> impl IntoView {
    let store = store::provide_store();

    provide_board_contexts(store);

    // Spawn the browser transport only on wasm; native/headless-reducer
    // builds render from a signal that tests drive directly.
    #[cfg(target_arch = "wasm32")]
    {
        transport::start(store);
    }

    view! { <AppShell/> }
}

/// The app's one screen, which never scrolls: the header and the main column on
/// the left, the round band down the whole right edge. The event log and the
/// campaign log are drawers, so they take no column: closed, each is a button in
/// the header.
///
/// A component of its own, without the transport [`App`] starts, so a headless
/// test can mount the whole screen on a store it feeds.
#[component]
pub fn AppShell() -> impl IntoView {
    view! {
        <main class="app-shell">
            <div class="app-column">
                <AppHeader/>
                <MainColumn/>
            </div>
            <TurnTrackerView/>
        </main>
    }
}

/// The app's header: its title, the event log's drawer and toggle, the campaign
/// log's drawer and button, and the status bar.
///
/// A component rather than inline tags, as [`MainColumn`] is, so a headless test
/// can measure a board under the exact header the app puts over it.
#[component]
pub fn AppHeader() -> impl IntoView {
    view! {
        <header class="app-header">
            <h1>"Eldritch"</h1>
            <EventLogView/>
            <CampaignLogDrawer/>
            <StatusBarView/>
        </header>
    }
}

/// Provide the board's derived contexts from `store`.
///
/// They are the live prompt's options, the confirm anchor, whether a decision
/// modal is up, the multi-select state with the effect that clears it, the
/// layout of an assign prompt, and the open tab with the effect that settles
/// it. The store, the registries and the [`Sender`](crate::sender::Sender) are
/// the caller's.
///
/// `App` calls it, and so does the web tests' `mount_board`, so a context the
/// app adds here reaches every board test without a test being edited.
pub fn provide_board_contexts(store: Store) {
    // Derive the live prompt's options and expose them so board entities can
    // route each option to itself and open a context menu.
    let pending = Signal::derive(move || store.with(interaction::pending_options));
    provide_context(PendingOptions(pending));

    // The option-less counterpart: an anchored `Confirm` (the Mythos encounter
    // draw) has no option to route, so the encounter deck reads the *request*
    // anchor instead (ADR 0011).
    let confirm_anchor = Signal::derive(move || store.with(interaction::confirm_anchor));
    provide_context(ConfirmAnchor(confirm_anchor));

    // "A decision modal is up" — the board's cards read it to keep their glow
    // while giving up their context menu, since the modal is a decision's sole
    // surface.
    let decision_live = Signal::derive(move || store.with(decision::modal_is_live));
    provide_context(DecisionLive(decision_live));

    // Multi-select (PickMultiple) selection state, shared by the hand cards and
    // the prompt strips. It lasts as long as its prompt: cleared when the
    // prompt's log position moves (an `Applied`, or a `Hello` for a later
    // prompt) or no PickMultiple this account answers is live. Each prompt's
    // option ids index its own candidates, so a selection carried into the
    // next prompt would name different cards. A `Rejected` moves neither, so
    // the selection survives it for a retry.
    let selected = RwSignal::new(BTreeSet::<u32>::new());
    let multi_active = Signal::derive(move || store.with(interaction::is_multi_select));
    let prompt = Memo::new(move |_| store.with(|s| s.prompt));
    Effect::new(move |previous: Option<LogPosition>| {
        let now = prompt.get();
        let moved = previous.is_some_and(|previous| previous != now);
        if moved || !multi_active.get() {
            selected.set(BTreeSet::new());
        }
        now
    });
    provide_context(MultiSelect {
        active: multi_active,
        selected,
    });

    provide_context(AssignLayout::new(store));

    // The open tab, which a tab or a map token opens with a click. The effect
    // records what `layout` opens on each store change: an account holding
    // investigators settles there when the board first has a game, a viewer
    // follows the active investigator until a click, and a new prompt for one
    // of this account's investigators opens the first it asks.
    let open_tab = RwSignal::new(OpenTab::default());
    Effect::new(move |_| {
        let current = open_tab.get_untracked();
        let next = store.with(|s| current.settle(s));
        if next != current {
            open_tab.set(next);
        }
    });
    provide_context(OpenTabSignal(open_tab));
}

/// The main column: a finished game's strip and resolution overlay and the
/// scenario's and the campaign's introductions, then the board and its in-game
/// modals inside the lockout wrapper, then the lock banner, then the pre-game
/// screens and the overlays.
///
/// A component rather than inline tags so a headless test can mount the exact
/// composition the app does. The web tests' `mount_board` mounts it, so every
/// board test runs inside the real wrapper, and "`.action-bar` is absent from
/// the DOM" is asserted against the real composition rather than a copy of it.
///
/// The wrapper carries `inert` while [`ClientState::locks`] the board, so the
/// board and its modals take no input until a `Hello` says the client is
/// connected.
/// It is `display: contents` and creates no stacking context, so the modals
/// inside it stack against the screens outside it by z-index alone.
///
/// The wrapper also swallows the repeat clicks of a double-click on a button
/// (`swallow_repeat_button_click`), so every board test mounts that guard too.
/// The three story overlays have the same guard: the campaign introduction opens
/// under the pointer that pressed Begin campaign, the scenario's under the one
/// that kept the last opening hand, and the resolution under the one that gave
/// the game's last answer.
///
/// [`ClientState::locks`]: crate::store::ClientState::locks
#[component]
pub fn MainColumn() -> impl IntoView {
    let store = store::use_store();
    view! {
        <div class="main-column">
            <div class="story-layer" on:click:capture=|ev| swallow_repeat_button_click(&ev)>
                <ResolutionStrip/>
                <ResolutionOverlay/>
                <IntroductionOverlay/>
                <CampaignIntroductionOverlay/>
            </div>
            <div
                class="board-lock"
                inert=move || store.with(|s| s.locks(Screen::Board))
                on:click:capture=|ev| swallow_repeat_button_click(&ev)
            >
                <BoardStrip/>
                <BoardView/>
                <BoardOverlays/>
            </div>
            <LockBanner/>
            <Screens/>
        </div>
    }
}

/// Swallow the second (or later) click of a rapid series when it lands in a
/// `<button>`, so a double-click can't answer the prompt that replaced the one
/// its first click answered.
///
/// The first click's `Applied` routinely arrives before the second click, and
/// back-to-back prompts often put their control in the same place, so without
/// this the second click answers a prompt the player never read. Every board
/// surface that submits input is a `<button>`; the hand-card toggles are not,
/// so a fast select-then-deselect is untouched. The + and − of an assign prompt
/// (`.step`) submit nothing, so each press of a fast pair counts. Keyboard
/// activation reports a click count of 0 and passes. Bound in the capture phase
/// on the board's lock wrapper, so it runs before any control's own handler.
fn swallow_repeat_button_click(ev: &MouseEvent) {
    if ev.detail() < 2 {
        return;
    }
    let in_button = ev
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|el| el.closest("button:not(.step)").ok().flatten())
        .is_some();
    if in_button {
        ev.stop_propagation();
        ev.prevent_default();
    }
}

/// What sits above the board: the start strip, shown once, to a member present
/// at Start, then the waiting strip, when the live prompt asks none of this
/// account's investigators, or, when the lead decides for the table, the lead's
/// strip for the account holding the lead and the lead-waiting line for
/// everyone else.
#[component]
fn BoardStrip() -> impl IntoView {
    view! {
        <StartStrip/>
        <WaitingAboveBoard/>
        <LeadStrip/>
    }
}

/// The board's in-game overlays: the skill-test panel, the decision modal, the
/// card modal and the drawn encounter card. Each is its own overlay, the panel
/// placed in the main column and the rest in the window, and all of them sit
/// inside the lockout wrapper with the board. The panel comes first, and its
/// stylesheet band is below the modals', which can open during a test.
#[component]
fn BoardOverlays() -> impl IntoView {
    view! {
        <SkillTestPanel/>
        <DecisionView/>
        <CardModalView/>
        <DrawnCardView/>
    }
}

/// The banner that says why the lobby, the campaign page or the board is
/// locked. It sits outside the wrapper of each, and renders only while there is a
/// [`lock_banner`](crate::store::ClientState::lock_banner).
#[component]
fn LockBanner() -> impl IntoView {
    let store = store::use_store();
    move || {
        store
            .with(ClientState::lock_banner)
            .map(|text| view! { <div class="lock-banner">{text}</div> })
    }
}

/// The screens that take input while the board is locked: the home page, the
/// lobby, the campaign page, the sign-in screen, the unresumable-game overlay
/// and the version-mismatch overlay. All of them sit outside the lockout
/// wrapper, and the lobby and the campaign page lock themselves while the
/// connection is down.
///
/// The toast sits among them too, so it shows over the screen it is about: a
/// lobby or campaign page whose command was refused, or a page whose New
/// campaign or delete
/// failed. It is not a screen: it takes no input.
///
/// The home page, the lobby and the campaign page only render pre-game. The sign-in screen covers
/// whichever screen is up, since nothing behind it answers while signed out.
/// The unresumable overlay is terminal and covers the screen it can't resume.
/// The toast stacks above both, so a failed New campaign on the unresumable
/// overlay says so. The version-mismatch overlay is last, and stacks above
/// everything, the toast included: it is terminal, so nothing it covers can
/// still be acted on.
#[component]
fn Screens() -> impl IntoView {
    view! {
        {
            #[cfg(target_arch = "wasm32")]
            { view! {
                <HomeView/>
                <LobbyScreen/>
                <CampaignPageScreen/>
                <Toast/>
                <DeleteDialog/>
                <AbandonDialog/>
                <SignInView/>
                <UnresumableView/>
                <VersionMismatchView/>
            }.into_any() }
            #[cfg(not(target_arch = "wasm32"))]
            { ().into_any() }
        }
    }
}

//! Render of `GameState` into the DOM.
//!
//! Panels are plain helper fns, and `BoardView` and its dock are this module's
//! components; the interactive pieces (hand and in-play card images, the
//! anchored controls) are components from their own modules. Cards and
//! locations render as their card images, named from the registry provided at
//! mount ([`registry::use_cards`]).

use std::collections::BTreeMap;

use game_core::card_registry::CardRegistry;
use game_core::engine::{self, ActionsAvailable, ChoiceOption, HarmAmount, OptionTarget};
use game_core::scenario::ScenarioEnding;
use game_core::state::enemy::Enemy;
use game_core::state::investigator::{Investigator, InvestigatorId};
use game_core::state::{CardInPlay, CardInstanceId, GameState};
use leptos::prelude::*;

use crate::assign_layout;
use crate::assigned_harm::{self, CardDeal};
use crate::card::{HandCardView, InPlayCardView};
use crate::card_image::CardBack;
use crate::choice_row::{ChoiceRow, ChoiceRowView};
use crate::controls::{AnchoredControl, PlayerDeckView};
use crate::enemy_card::EnemyCard;
use crate::investigator_block::{skill_band, stat_ledger, InvestigatorCardView};
use crate::modified_stats::{self, ModifiedStats};
use crate::pile::Pile;
use crate::prompt_layout::{self, OpenTabSignal, Placement, PromptLayout, Tab};
use crate::store::{self, ClientState};
use crate::{decision, interaction, map, registry, scenario_row};

/// Read-only board. Always renders a status line (connection status +
/// last rejection); renders the map and the dock when a game is present, else
/// a placeholder.
///
/// Each part re-renders on its own as the store changes, rebuilding its DOM in
/// place, so the map keeps its pan and a card row its scroll across an update.
/// The dock's panel is the exception: it is keyed by the open tab, so each tab
/// opens on a panel of its own.
#[component]
pub fn BoardView() -> impl IntoView {
    let store = store::use_store();
    let has_game = Memo::new(move |_| store.with(|s| s.game.is_some()));

    let board = move || {
        if !has_game.get() {
            return view! { <p class="no-game">"<no game>"</p> }.into_any();
        }
        let header = move || {
            store.with(|s| {
                s.game.as_ref().map(|game| {
                    view! {
                        {board_menu()}
                        {resolution_banner(game)}
                        {scenario_row::scenario_row_view(game)}
                    }
                })
            })
        };
        let map = move || store.with(|s| s.game.as_ref().map(map::location_map));
        view! {
            <div class="game">
                // The scenario row, with the ⋯ menu beside it and the ending
                // banner floating over it, so neither takes a line of its own.
                <div class="board-header">{header}</div>
                <div class="board-main">
                    // The map pans by scrolling inside this box, never by
                    // scaling: a `transform` would misplace the fixed
                    // context menu and popover inside it.
                    <div class="map-box">{map}</div>
                    <Dock/>
                </div>
            </div>
        }
        .into_any()
    };

    view! {
        <section class="board">
            {board}
        </section>
    }
}

/// `investigator`'s prompt strip, on wasm, where it can send.
fn prompt_strip(investigator: InvestigatorId) -> AnyView {
    #[cfg(target_arch = "wasm32")]
    {
        view! { <crate::prompt_strip::PromptStrip investigator=investigator/> }.into_any()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = investigator;
        ().into_any()
    }
}

/// The board's ⋯ menu, on wasm, where it can send.
fn board_menu() -> impl IntoView {
    #[cfg(target_arch = "wasm32")]
    {
        view! { <crate::board_menu::BoardMenu/> }.into_any()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        ().into_any()
    }
}

/// The tabs and the dock: one tab per investigator in seating order, carrying
/// its marks (tinted when this account holds them, ▶ for whose turn it is, ★
/// for the lead, a spinner while another account answers for them, "needs
/// you" while the prompt asks one of yours whose tab isn't open, "offline"
/// while the account holding them is, and the card's glow while an option is
/// anchored to their investigator card), and
/// below them the open tab's investigator. A tab click opens it.
///
/// The panel is keyed by the open investigator: another tab opens on a panel
/// built for it, its rows scrolled to the start, rather than on the last tab's
/// rows refilled. It rebuilds only when what it shows changes
/// ([`PanelShown`]), so an action that leaves its investigator as they were
/// leaves the panel as it is.
#[component]
fn Dock() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let placed = Memo::new(move |_| {
        let open_tab = prompt_layout::use_open_tab();
        store.with(|s| prompt_layout::layout(s, open_tab))
    });
    let open = Memo::new(move |_| placed.with(|p| p.open_investigator));
    let tabs = Memo::new(move |_| {
        placed.with(|p| {
            store.with(|s| {
                let pending = interaction::pending_options(s);
                s.game.as_ref().map(|game| tabs_shown(game, p, &pending))
            })
        })
    });
    let panel = move |investigator: InvestigatorId| {
        let shown = Memo::new(move |_| {
            placed.with(|p| store.with(|s| panel_shown(s, cards, p, investigator)))
        });
        move || shown.get().map(investigator_panel)
    };
    let tabs = move || tabs.get().map(tabs_view);
    view! {
        <section class="dock">
            <nav class="inv-tabs">{tabs}</nav>
            <For each=move || open.get() key=|id| *id children=panel/>
        </section>
    }
}

/// One tab over the dock, as [`tabs_view`] draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TabShown {
    /// The tab's marks, from the layout.
    tab: Tab,
    /// The investigator's name.
    name: String,
    /// An option is anchored to their investigator card, so the tab glows.
    carries_option: bool,
    /// The prompt asks them, they are this account's, and their tab isn't
    /// open.
    needs_you: bool,
    /// Their tab is the open one.
    open: bool,
}

/// What the tabs over the dock show, from `placed`'s tabs, with `pending`
/// the live prompt's options this account may pick.
fn tabs_shown(game: &GameState, placed: &PromptLayout, pending: &[ChoiceOption]) -> Vec<TabShown> {
    placed
        .tabs
        .iter()
        .map(|&tab| {
            let investigator = tab.investigator;
            let inv = game.investigators.get(&investigator);
            TabShown {
                tab,
                name: inv.map(|inv| inv.name.clone()).unwrap_or_default(),
                carries_option: inv.is_some_and(|inv| {
                    !interaction::options_for(pending, &inv.card_anchor()).is_empty()
                }),
                needs_you: placed.needs_you(investigator),
                open: placed.open_investigator == Some(investigator),
            }
        })
        .collect()
}

/// The tabs over the dock: see [`Dock`].
fn tabs_view(tabs: Vec<TabShown>) -> impl IntoView {
    let open_tab_signal = use_context::<OpenTabSignal>();
    tabs.into_iter()
        .map(|shown| {
            let TabShown {
                tab,
                name,
                carries_option,
                needs_you,
                open,
            } = shown;
            let investigator = tab.investigator;
            let spinner = (tab.asked == Some(Placement::Spinner))
                .then(|| view! { <span class="spinner" role="img" aria-label="deciding"></span> });
            let needs_you_mark =
                needs_you.then(|| view! { <span class="tab-needs-you">"needs you"</span> });
            let offline_mark = tab
                .offline
                .then(|| view! { <span class="tab-offline">"offline"</span> });
            view! {
                <button
                    class="inv-tab"
                    class:held=tab.held
                    class:needs-you=needs_you
                    class:actionable=carries_option
                    class:open=open
                    class:offline=tab.offline
                    on:click=move |_| {
                        if let Some(signal) = open_tab_signal {
                            signal.click(investigator);
                        }
                    }
                >
                    {tab.active.then(|| view! { <span class="tab-active">"▶"</span> })}
                    <span class="tab-name">{name}</span>
                    {tab.lead.then(|| view! { <span class="tab-lead">"★"</span> })}
                    {spinner}
                    {needs_you_mark}
                    {offline_mark}
                </button>
            }
        })
        .collect::<Vec<_>>()
}

/// Everything one investigator's dock panel shows, so it rebuilds exactly when
/// one of these changes.
///
/// That includes what the panel's cards and controls read untracked as they
/// mount ([`ReadOnMount`]), since nothing else rebuilds them.
#[derive(Debug, Clone, PartialEq)]
struct PanelShown {
    /// The investigator.
    inv: Investigator,
    /// Their modified values, which cards outside their own area change too
    /// (a teammate's Lita Chantler 01117).
    stats: ModifiedStats,
    /// The damage and horror assigned to each of their cards and not yet
    /// placed.
    assigned: BTreeMap<CardInstanceId, HarmAmount>,
    /// The options of the assign prompt this account answers. The layout it
    /// makes of them is not here: the cards read it themselves, so a press of +
    /// rebuilds no panel.
    offers: Vec<ChoiceOption>,
    /// The enemies engaged with them, in their threat area.
    engaged: Vec<Enemy>,
    /// Their actions left, by kind.
    actions: ActionsAvailable,
    /// This account holds them, so their hand shows.
    held: bool,
    /// Their prompt strip is docked here.
    strip: bool,
    /// The row of a card choice they make that another account answers.
    row: Option<ChoiceRow>,
    /// What the panel's cards and controls read untracked.
    read_on_mount: ReadOnMount,
}

/// What a board component reads untracked as it mounts, so a panel holding
/// such components must rebuild when any of it changes.
#[derive(Debug, Clone, PartialEq)]
struct ReadOnMount {
    /// The live prompt's options this account may pick.
    pending: Vec<ChoiceOption>,
    /// A `PickMultiple` this account answers is live.
    multi_select: bool,
    /// A decision modal is up, taking the board's menus away.
    decision_live: bool,
}

/// What `investigator`'s dock panel shows, `None` while no game holds them.
fn panel_shown(
    s: &ClientState,
    cards: &CardRegistry,
    placed: &PromptLayout,
    investigator: InvestigatorId,
) -> Option<PanelShown> {
    let game = s.game.as_ref()?;
    let inv = game.investigators.get(&investigator)?;
    Some(PanelShown {
        inv: inv.clone(),
        stats: modified_stats::modified_stats(game, cards, investigator),
        assigned: assigned_harm::assigned_harm(game, investigator),
        offers: assign_layout::assign_options(s),
        engaged: game
            .enemies
            .values()
            .filter(|e| e.engaged_with == Some(investigator))
            .cloned()
            .collect(),
        actions: engine::actions_available(game, cards, investigator),
        held: placed.holds(investigator),
        strip: placed.dock_strip == Some(investigator),
        row: placed.choice_row_on(investigator).cloned(),
        read_on_mount: ReadOnMount {
            pending: interaction::pending_options(s),
            multi_select: interaction::is_multi_select(s),
            decision_live: decision::modal_is_live(s),
        },
    })
}

/// One investigator's panel in the dock, in two rows. Their prompt strip, when
/// it is docked, heads it, then the row of a card choice they make that
/// another account answers (`row`). The top row is the investigator: their
/// card image (which, with the tab, names them) over their skill band, with
/// their stat ledger beside it (`investigator_block.rs`), their deck,
/// discard and End turn, then their cards in play, then their threat area
/// with engaged enemies. The bottom row is their hand. Cards are card images.
fn investigator_panel(shown: PanelShown) -> impl IntoView {
    let inv = &shown.inv;
    let held = shown.held;
    let (engaged, strip, row) = (shown.engaged, shown.strip, shown.row);
    let strip = strip.then(|| prompt_strip(inv.id));
    let row = row.map(|row| view! { <ChoiceRowView row=row/> });
    let inv_id = inv.id;
    let deck_remaining = inv.deck.len();
    let discard = inv.discard.clone();
    let hand = hand_view(inv, held);
    let deal_to = |card: &CardInPlay| {
        let assigned = shown.assigned.get(&card.instance_id);
        let target = OptionTarget::CardInstance(card.instance_id);
        CardDeal {
            assigned: assigned.copied().unwrap_or_default(),
            offer: interaction::options_for(&shown.offers, &target).pop(),
        }
    };
    let in_play: Vec<_> = inv
        .cards_in_play
        .iter()
        .map(|c| view! { <InPlayCardView instance=c.clone() deal=deal_to(c)/> })
        .collect();
    let threat: Vec<_> = inv
        .threat_area
        .iter()
        .cloned()
        .map(|c| view! { <InPlayCardView instance=c/> })
        .collect();
    let engaged: Vec<_> = engaged
        .into_iter()
        .map(|e| view! { <EnemyCard enemy=e/> })
        .collect();
    view! {
        <article class="investigator">
            {strip}
            {row}
            <div class="inv-zones-top">
                <div class="investigator-block">
                    <div class="investigator-card">
                        <InvestigatorCardView
                            instance=inv.investigator_card.clone()
                            max_health=shown.stats.max_health.clone()
                            max_sanity=shown.stats.max_sanity.clone()
                            deal=deal_to(&inv.investigator_card)
                        />
                        {skill_band(&shown.stats)}
                    </div>
                    {stat_ledger(inv, &shown.actions)}
                    <div class="inv-piles">
                        // Each investigator shows their *own* deck, so a
                        // multiplayer board never leaves a count ambiguous.
                        <PlayerDeckView
                            investigator=inv_id
                            remaining=deck_remaining
                        />
                        // Open information, so every account and every
                        // viewer sees it. The top is the card discarded last,
                        // and a play from it (Wendy's Amulet 01014) is offered
                        // there.
                        <Pile
                            cards=discard
                            label="Discard"
                            empty_text="empty"
                            anchor=OptionTarget::DiscardPile(inv_id)
                        />
                        // End turn lives on the investigator's own panel, in
                        // the same place all game — greyed out off-turn
                        // rather than vanishing.
                        <AnchoredControl
                            label="End turn".to_string()
                            class="turn-control"
                            target=OptionTarget::TurnControl(inv_id)
                        />
                    </div>
                </div>
                <div class="in-play zone">
                    <span class="zone-label">"In play"</span>
                    <div class="card-row">{in_play}</div>
                </div>
                <div class="threat zone">
                    <span class="zone-label">"Threat area"</span>
                    <div class="card-row">{threat}{engaged}</div>
                </div>
            </div>
            <div class="inv-zones-bottom">
                <div class="hand zone"><span class="zone-label">"Hand"</span>{hand}</div>
            </div>
        </article>
    }
}

/// An investigator's hand: their cards when this account `held` them, and
/// otherwise a count of face-down cards, so no card of it reaches the DOM.
fn hand_view(inv: &Investigator, held: bool) -> AnyView {
    if !held {
        return view! {
            <div class="hand-hidden">
                {CardBack::Player.view()}
                <span class="hand-count">{inv.hand.len()}</span>
            </div>
        }
        .into_any();
    }
    let inv_id = inv.id;
    let slots: Vec<_> = inv
        .hand
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, code)| {
            let index = u8::try_from(i).unwrap_or(u8::MAX);
            view! {
                <HandCardView code=code investigator=inv_id index=index/>
            }
        })
        .collect();
    view! { <div class="card-row">{slots}</div> }.into_any()
}

/// Scenario-ending banner — rendered only once `GameState.ending` latches.
/// Read-only display of state, matching the pure-fn display pattern; keeps
/// `board.rs` read-only (no new interactivity).
///
/// It names the ending rather than declaring a win or a loss. A scenario ends
/// at a resolution point or at none, and that is what the player carries to the
/// campaign guide's "do not read until end of game" section. Win and loss are a
/// standalone-mode projection — *"they win if they complete a resolution on an
/// act card"* — and which resolutions are favorable is scenario-local knowledge
/// the campaign guide owns, not something this pure function can compute. See
/// `docs/adr/0012-a-scenario-ends-at-a-resolution-point-or-at-none.md`.
fn resolution_banner(game: &GameState) -> impl IntoView {
    game.ending.map(|ending| {
        let text = match ending {
            // `ResolutionId` renders as the campaign guide titles it,
            // e.g. "Resolution 3".
            ScenarioEnding::Resolution(id) => format!("Scenario ended — {id}"),
            ScenarioEnding::NoResolution => "Scenario ended — no resolution reached".to_string(),
            // `ScenarioEnding` is #[non_exhaustive]; a future variant gets a
            // generic banner until the client learns its shape.
            _ => "Scenario ended".to_string(),
        };
        view! { <section class="resolution">{text}</section> }
    })
}

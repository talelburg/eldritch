//! The event log: a read-only, accumulating view of the game's events, newest
//! at the bottom, grouped per submitted action, in a drawer that starts closed.

use game_core::state::investigator::InvestigatorId;
use leptos::html::Div;
use leptos::prelude::*;
use protocol::event_log::LogBatch;
use protocol::{AccountId, Assignment};

use crate::card;
use crate::skill_line;
use crate::store::{self, ClientState, LogLine};

/// Read-only event log in a drawer. Closed, it is only its toggle, so the board
/// keeps the whole screen; open, it lies over the board's left side. Renders
/// every accumulated `LogBatch` oldest-first (newest at the bottom); a header
/// line per batch then one line per event, each as this account may
/// read it ([`ClientState::log_header`](store::ClientState::log_header),
/// [`ClientState::log_line`](store::ClientState::log_line)). The body stays rendered while
/// closed, only hidden, so opening the drawer shows the log as it already is.
/// On wasm, auto-scrolls to the bottom as the log grows.
///
/// Each batch is a row keyed by the log's
/// [`log_epoch`](store::ClientState::log_epoch) and its index, so an appended
/// batch renders only its own row, and a `Hello`, which replaces the log,
/// renders every row afresh. A row's text follows who views it: a
/// reassignment re-renders every row, so a hidden card follows its
/// investigator's holder.
#[component]
pub fn EventLogView() -> impl IntoView {
    let store = store::use_store();
    let open = RwSignal::new(false);
    let scroll_ref = NodeRef::<Div>::new();
    let rows = Memo::new(move |_| store.with(|s| (s.log_epoch, s.log.len())));
    let viewer = Memo::new(move |_| store.with(Viewer::of));

    // Keep the panel pinned to the newest line. Re-runs whenever a batch is
    // appended; the scroll is deferred to the next animation frame so it reads
    // `scroll_height` *after* the new rows are laid out (reading it inline races
    // the reactive DOM update and lands short of the true bottom). The frame is
    // cancelled when the effect re-runs or the view is unmounted, so it never
    // reads `scroll_ref` after the view has disposed it (#1543).
    #[cfg(target_arch = "wasm32")]
    {
        Effect::new(move |_| {
            let _ = rows.get();
            open.track();
            let frame = request_animation_frame_with_handle(move || {
                // Untracked: a DOM handle, read outside any reactive scope, that
                // nothing should react to.
                if let Some(el) = scroll_ref.get_untracked() {
                    el.set_scroll_top(el.scroll_height());
                }
            });
            if let Ok(frame) = frame {
                on_cleanup(move || frame.cancel());
            }
        });
    }

    let keys = move || {
        let (epoch, len) = rows.get();
        (0..len).map(move |index| (epoch, index))
    };
    // A row tracks only the viewer: its batch never changes within an epoch,
    // so it is read untracked.
    let row = move |(_, index): (u64, usize)| {
        let text = move || {
            // Read, not just tracked: a memo no one has read never computes,
            // and so never hears of a reassignment.
            viewer.with(|_| ());
            store.with_untracked(|s| s.log.get(index).map(|batch| batch_view(s, batch)))
        };
        view! { <div class="log-batch">{text}</div> }
    };

    view! {
        <aside class="event-log" class:open=move || open.get()>
            <div class="event-log-head">
                <h2>"Event log"</h2>
                <button
                    class="log-toggle"
                    on:click=move |_| open.update(|o| *o = !*o)
                >
                    {move || if open.get() { "◂ hide" } else { "▸ log" }}
                </button>
            </div>
            <div
                class="log-scroll"
                class:hidden=move || !open.get()
                node_ref=scroll_ref
            >
                <For each=keys key=|key| *key children=row/>
            </div>
        </aside>
    }
}

/// What a log row's text depends on beyond its own batch: who this account
/// is, who holds each investigator, and the investigators' names.
#[derive(Debug, Clone, PartialEq)]
struct Viewer {
    you: Option<AccountId>,
    assigned: Assignment,
    names: Vec<(InvestigatorId, String)>,
}

impl Viewer {
    fn of(s: &ClientState) -> Self {
        Self {
            you: s.you,
            assigned: s.assigned.clone(),
            names: s.game.as_ref().map_or_else(Vec::new, |game| {
                game.investigators
                    .iter()
                    .map(|(id, inv)| (*id, inv.name.clone()))
                    .collect()
            }),
        }
    }
}

/// `batch`'s header line and one line per event, as `s`'s account reads them.
fn batch_view(s: &ClientState, batch: &LogBatch) -> impl IntoView {
    let header = s.log_header(&batch.header);
    let events: Vec<_> = batch
        .events
        .iter()
        .map(|e| {
            let line = match s.log_line(e) {
                LogLine::SkillTest(line) => skill_line::view(line).into_any(),
                LogLine::Text(text) => text.into_any(),
            };
            view! { <div class="log-event">{line}</div> }
        })
        .collect();
    view! {
        <div class="log-action">"▸ "{card::render_markup(&header)}</div>
        {events}
    }
}

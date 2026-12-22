//! The prompt's **strips**: where this account answers a live prompt for one
//! of its investigators.
//!
//! Which strips exist is [`prompt_layout::layout`]'s to say. The dock renders
//! the strip of the open tab's investigator, headed with their name, when the
//! prompt asks them and you hold them, and the lead strip renders above the
//! tabs, labelled "★ As lead investigator", when you hold the lead and the
//! lead decides for the table. This module renders what goes inside each.
//!
//! What each strip carries is [`option_home`]'s to say. This module renders
//! it: a `PickMultiple` commit's Confirm submits the `MultiSelect` selection,
//! an assign prompt's Confirm submits the `AssignLayout`, and a Pass in a
//! window several answer passes for its strip's investigator alone (ADR
//! 0019). A strip with nothing to say and nothing to offer renders nothing.

use std::collections::BTreeSet;

use card_dsl::dsl::HarmKind;
use game_core::action::InputResponse;
use game_core::engine::{ChoiceOption, OptionId, PickCount};
use game_core::state::investigator::InvestigatorId;
use leptos::prelude::*;

use crate::assign_layout::AssignLayout;
use crate::badge::BadgeKind;
use crate::interaction::MultiSelect;
use crate::introduction_overlay::{ReadTheIntroduction, SET_UP};
use crate::option_home::{self, ConfirmFallback, Share, StripContents};
use crate::popover::{Hover, TextPopover};
use crate::prompt_layout::{self, AboveBoard, OpenTab};
use crate::{card, controls, store};

/// `investigator`'s strip, headed with their name: the dock renders it while
/// their tab is open. It renders nothing unless the live prompt asks them and
/// this account holds them, or when it has nothing to carry.
#[component]
pub fn PromptStrip(investigator: InvestigatorId) -> impl IntoView {
    let store = store::use_store();
    let ms = use_context::<MultiSelect>();
    let layout = use_context::<AssignLayout>();
    let multi_select = ms.is_some();
    let strip = Memo::new(move |_| {
        store.with(|state| {
            let contents = option_home::investigator_strip(state, investigator, multi_select)?;
            Some((state.investigator_name(investigator), contents))
        })
    });
    move || {
        let (name, contents) = strip.get()?;
        Some(view! {
            <div class="prompt-strip">
                <span class="strip-name">{name}</span>
                {strip_view(contents, ms.clone(), layout)}
            </div>
        })
    }
}

/// The lead's strip, above the board: the account holding the lead
/// investigator answers here when the lead decides for the table.
#[component]
pub fn LeadStrip() -> impl IntoView {
    let store = store::use_store();
    let ms = use_context::<MultiSelect>();
    let layout = use_context::<AssignLayout>();
    let multi_select = ms.is_some();
    let strip = Memo::new(move |_| {
        store.with(|state| {
            let Some(AboveBoard::LeadStrip(_)) =
                prompt_layout::layout(state, OpenTab::default()).above_board
            else {
                return None;
            };
            // `layout` decided the lead strip exists; `answerable_request` only
            // supplies its contents. The two agree, because a lead strip means
            // this account holds the lead, so it can answer the prompt.
            let request = state.answerable_request()?;
            option_home::strip_contents(state, &request, multi_select, Share::All)
        })
    });
    move || {
        let contents = strip.get()?;
        Some(view! {
            <div class="lead-strip">
                <span class="strip-name">"★ As lead investigator"</span>
                {strip_view(contents, ms.clone(), layout)}
            </div>
        })
    }
}

/// The controls `contents` carries, `ms` holding the selection a
/// `PickMultiple`'s Confirm submits, and `layout` the one an assign prompt's
/// does.
fn strip_view(
    contents: StripContents,
    ms: Option<MultiSelect>,
    layout: Option<AssignLayout>,
) -> AnyView {
    let StripContents {
        prompt,
        options,
        multi_confirm,
        assign,
        confirm_fallback,
        pass,
    } = contents;
    let option_btns: Vec<_> = options
        .into_iter()
        .map(|opt: ChoiceOption| {
            let ChoiceOption { id, label, .. } = opt;
            let pick = move |_| controls::submit(InputResponse::PickSingle(id));
            let label = card::render_markup(&label);
            view! { <button class="strip-option" on:click=pick>{label}</button> }
        })
        .collect();
    let confirm_btn = multi_confirm
        .zip(ms)
        .map(|(count, ms)| multi_select_confirm(count, ms.selected));
    let assign = layout.filter(|_| assign).map(assign_controls);
    let confirm_fallback = confirm_fallback.map(|fallback| {
        let confirm = move |_| controls::submit(InputResponse::Confirm);
        let (label, read) = match fallback {
            ConfirmFallback::Plain => ("Confirm", None),
            ConfirmFallback::StartSetup => (SET_UP, Some(view! { <ReadTheIntroduction/> })),
        };
        view! {
            <button class="confirm" on:click=confirm>{label}</button>
            {read}
        }
    });
    // In a window several answer, each investigator holding an option passes
    // separately (ADR 0019), so the Pass names this strip's investigator;
    // anywhere else the store names the one investigator the prompt asks.
    let pass_btn = pass.map(|share| {
        let pass = move |_| match share {
            Share::Own { investigator, .. } => {
                controls::submit_as(investigator, InputResponse::Skip);
            }
            Share::All => controls::submit(InputResponse::Skip),
        };
        view! { <button class="pass" on:click=pass>"Pass"</button> }
    });
    view! {
        {prompt.map(|p| view! { <span class="prompt">{card::render_markup(&p)}</span> })}
        {option_btns}
        {confirm_btn}
        {assign}
        {confirm_fallback}
        {pass_btn}
    }
    .into_any()
}

/// A `PickMultiple`'s Confirm: submits the `selected` options, and is disabled
/// until the selection is a size `count` admits. The engine rejects any other
/// size (a hand-size discard of exactly the excess), so an enabled Confirm
/// there would only bounce.
///
/// It leaves the selection in place, so a `Rejected` answer can be corrected
/// or retried without re-picking. The selection clears when its prompt is
/// replaced ([`provide_board_contexts`](crate::app::provide_board_contexts)).
fn multi_select_confirm(count: PickCount, selected: RwSignal<BTreeSet<u32>>) -> impl IntoView {
    let confirm = move |_| {
        let sel: Vec<OptionId> = selected.get_untracked().into_iter().map(OptionId).collect();
        controls::submit(InputResponse::PickMultiple { selected: sel });
    };
    let out_of_range = move || !count.admits(selected.with(BTreeSet::len));
    view! { <button class="confirm" disabled=out_of_range on:click=confirm>"Confirm"</button> }
}

/// An assign prompt's controls: a loose token for each point `layout` has still
/// to assign, with a popover of what it is, and a Confirm that submits it,
/// disabled until none are left.
///
/// Like a selection's, its Confirm leaves the layout in place for a `Rejected`.
fn assign_controls(layout: AssignLayout) -> impl IntoView {
    let left = move || {
        let left = layout.left();
        if left.is_zero() {
            return view! { <small>"All assigned"</small> }.into_any();
        }
        let tokens = |kind: HarmKind| {
            let kind_left = left.of(kind);
            let noun = BadgeKind::from(kind).noun();
            (0..kind_left).map(move |_| {
                let class = format!("loose-token loose-token--{noun}");
                let name = format!("1 {noun}");
                let hover = Hover::new();
                view! {
                    <span class=class role="img" aria-label=name.clone() {..hover.handlers()}></span>
                    <TextPopover hover=hover text=name/>
                }
            })
        };
        let tokens: Vec<_> = tokens(HarmKind::Damage)
            .chain(tokens(HarmKind::Horror))
            .collect();
        view! { <small>"Left"</small> {tokens} }.into_any()
    };
    let unfinished = move || !layout.left().is_zero();
    let confirm = move |_| controls::submit(layout.answer());
    view! {
        <span class="left-to-assign">{left}</span>
        <button class="confirm" disabled=unfinished on:click=confirm>"Confirm"</button>
    }
}

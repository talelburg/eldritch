//! The prompt's **strips**: where this account answers a live prompt for one
//! of its investigators.
//!
//! Which strips exist is [`prompt_layout::layout`]'s to say. The dock renders
//! the strip of the open tab's investigator, headed with their name, when the
//! prompt asks them and you hold them, and the lead strip renders above the
//! tabs, labelled "★ As lead investigator", when you hold the lead and the
//! lead decides for the table. This module renders what goes inside each.
//!
//! A strip names the prompt, unless it is the open-turn menu, which the engine
//! anchors to [`TurnControl`](game_core::engine::OptionTarget::TurnControl) so a
//! strip can suppress its "Choose an action" noise **structurally** rather than
//! by matching the prompt string (ADR 0011), or a decision whose modal shows
//! the text itself.
//!
//! It carries the controls that belong nowhere on the board: a live prompt's
//! **un-anchored** options, a `PickMultiple` commit's Confirm
//! (submitting the `MultiSelect` selection), an assign prompt's tokens left to
//! assign and its Confirm (submitting the `AssignLayout`), a skippable prompt's
//! Pass, and a fallback Confirm for an un-anchored `Confirm` the skill-test
//! panel is not already carrying. In a window several answer, each strip
//! carries only its own investigator's options and a Pass for them alone (ADR
//! 0019). A strip with nothing to say and nothing to offer renders nothing.
//! wasm-only — submits via `OutboundTx`.

use std::collections::BTreeSet;

use card_dsl::dsl::HarmKind;
use game_core::action::InputResponse;
use game_core::engine::{ChoiceOption, InputKind, InputRequest, OptionId, PickCount, Responder};
use game_core::state::investigator::InvestigatorId;
use leptos::prelude::*;

use crate::assign_layout::AssignLayout;
use crate::badge::BadgeKind;
use crate::interaction::MultiSelect;
use crate::popover::{Hover, TextPopover};
use crate::prompt_layout::{self, AboveBoard, OpenTab};
use crate::store::ClientState;
use crate::{card, card_modal, controls, decision, skill_test_panel, store};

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
            // `layout` decides which strips exist; `answerable_request` only
            // supplies what goes in them. The two agree, because a strip means
            // this account holds the investigator, so it can answer the prompt.
            let request = state.answerable_request()?;
            // In prompt order across all of this account's strips, so the first
            // carries what the store answers as the first, whichever tab is open.
            let strips = prompt_layout::layout(state, OpenTab::default()).strips();
            let place = strips.iter().position(|&id| id == investigator)?;
            let share = match request.responder {
                Responder::Several => Share::Own {
                    investigator,
                    first: place == 0,
                },
                _ => Share::All,
            };
            let contents = strip_contents(state, &request, multi_select, share)?;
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
            strip_contents(state, &request, multi_select, Share::All)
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

/// Which of the prompt's controls one strip carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Share {
    /// All of them: the strip is the prompt's only one on this client.
    All,
    /// In a window several answer, `investigator`'s options and a Pass for
    /// them alone. The `first` strip also carries the options naming no
    /// investigator and any Confirm, which the store answers as the first of
    /// your investigators holding an option.
    Own {
        investigator: InvestigatorId,
        first: bool,
    },
}

impl Share {
    /// Whether this strip carries `option`.
    fn carries(self, option: &ChoiceOption) -> bool {
        match self {
            Share::All => true,
            Share::Own {
                investigator,
                first,
            } => option.investigator.map_or(first, |own| own == investigator),
        }
    }

    /// Whether this strip carries the prompt's Confirm.
    fn carries_confirm(self) -> bool {
        match self {
            Share::All => true,
            Share::Own { first, .. } => first,
        }
    }
}

/// What one strip carries of a prompt, as [`strip_contents`] decides it and
/// [`strip_view`] renders it.
#[derive(Debug, Clone, PartialEq)]
struct StripContents {
    /// The prompt's text, unless the strip swallows it.
    prompt: Option<String>,
    /// The un-anchored options the strip carries a button for.
    options: Vec<ChoiceOption>,
    /// A `PickMultiple`'s Confirm, with the count it admits.
    multi_confirm: Option<PickCount>,
    /// An assign prompt's tokens left to assign, and its Confirm.
    assign: bool,
    /// The fallback Confirm for an un-anchored `Confirm`.
    confirm_fallback: bool,
    /// The Pass, and which investigators it passes for.
    pass: Option<Share>,
}

/// What one strip carries of `request`, the live prompt as this account may
/// answer it, or `None` when it has nothing to say and nothing to offer.
/// `multi_select` is whether the board provides the `MultiSelect` a
/// `PickMultiple`'s Confirm submits.
fn strip_contents(
    state: &ClientState,
    request: &InputRequest,
    multi_select: bool,
    share: Share,
) -> Option<StripContents> {
    // A decision has its own modal, and that modal is its *sole* surface: the
    // strip renders neither its text nor its branches. The predicate lives
    // with the view it governs, exactly as the skill-test panel's does below.
    // The strip's other controls stay — a Pass with nowhere else to go must not
    // vanish with the text.
    let decision_is_live = decision::modal_is_live(state);
    // The open-turn menu is the one prompt whose *text* the strip swallows —
    // identified by its anchor rather than by its string (ADR 0011), because
    // "Choose an action" every turn would spend the one persistent surface on
    // noise.
    //
    // Only the text. Its controls stay: a turn action whose anchor is `None` —
    // Investigate with no current location, EndTurn off-frame — has no board
    // home, and suppressing the whole strip would make it unreachable rather
    // than merely misplaced.
    //
    // `suppresses_text` is the one definition of both cases, which the waiting
    // strip reads too.
    let suppress_text = prompt_layout::suppresses_text(state, request);
    let prompt = (!suppress_text).then(|| request.prompt.clone());

    // Option buttons — the live prompt's **un-anchored** options only; an
    // anchored option renders on its board card and must not render twice.
    // This is the only home an un-anchored option has: evaluator `ChooseOne`
    // branches and the skill-substitution pick.
    //
    // A decision's branches are excluded whatever their anchor: they are
    // un-anchored whenever their source has left play and the engine degrades
    // the anchor, and the modal is carrying them regardless.
    //
    // A card outside play, anchored by its position, never homes here: the
    // card modal carries a search's cards, Scrying's looked-at cards and a
    // discard pile's, and is then their sole surface, as the decision modal is.
    let card_modal_is_live = card_modal::modal_is_live(state);
    let options: Vec<_> = request
        .options
        .iter()
        .filter(|opt| {
            !decision_is_live && !card_modal_is_live && share.carries(opt) && opt.target.is_none()
        })
        .cloned()
        .collect();

    // Confirm — PickMultiple only (submits the MultiSelect selection).
    let multi_confirm = match request.kind {
        InputKind::PickMultiple(count) if share.carries_confirm() && multi_select => Some(count),
        _ => None,
    };

    // The tokens left to assign, and the Confirm that sends the layout.
    let assign = matches!(request.kind, InputKind::Assign(_)) && share.carries_confirm();

    // Confirm — a fallback for an un-anchored `Confirm` the skill-test panel
    // is not already carrying its own button for. The acknowledge pause
    // renders on the panel (which is what makes it un-dismissible except by
    // that button); anything *else* un-anchored and option-less would
    // otherwise be unreachable.
    let confirm_fallback = share.carries_confirm()
        && request.kind == InputKind::Confirm
        && request.target.is_none()
        && !skill_test_panel::acknowledge_is_live(state);

    // Pass — whenever the request is skippable.
    let pass = request.skippable.then_some(share);

    // Nothing to say and nothing to offer — the ordinary open turn, where
    // every option sits on a board surface. Render no strip at all rather than
    // a heading alone.
    if prompt.is_none()
        && options.is_empty()
        && multi_confirm.is_none()
        && !assign
        && !confirm_fallback
        && pass.is_none()
    {
        return None;
    }

    Some(StripContents {
        prompt,
        options,
        multi_confirm,
        assign,
        confirm_fallback,
        pass,
    })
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
    let confirm_fallback = confirm_fallback.then(|| {
        let confirm = move |_| controls::submit(InputResponse::Confirm);
        view! { <button class="confirm" on:click=confirm>"Confirm"</button> }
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

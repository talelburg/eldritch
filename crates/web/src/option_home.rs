//! What a prompt **strip** carries of the live prompt's controls.
//!
//! The host compiles it, so `cargo test` checks it natively. The strip
//! components that render it, and submit, are `prompt_strip`'s, which only the
//! browser build has.
//!
//! A strip names the prompt, unless it is the open-turn menu, which the engine
//! anchors to [`TurnControl`](game_core::engine::OptionTarget::TurnControl) so a
//! strip can suppress its "Choose an action" noise **structurally** rather than
//! by matching the prompt string (ADR 0011), or a decision whose modal shows
//! the text itself.
//!
//! It carries the controls that belong nowhere on the board: a live prompt's
//! **un-anchored** options, a `PickMultiple` commit's Confirm, an assign
//! prompt's tokens left to assign and its Confirm, a skippable prompt's Pass,
//! and a fallback Confirm for an un-anchored `Confirm` the skill-test panel is
//! not already carrying. In a window several answer, each strip carries only
//! its own investigator's options and a Pass for them alone (ADR 0019). A
//! strip with nothing to say and nothing to offer is no strip at all.

use game_core::engine::{ChoiceOption, InputKind, InputRequest, PickCount, Responder};
use game_core::state::investigator::InvestigatorId;

use crate::prompt_layout::{self, OpenTab};
use crate::store::ClientState;
use crate::{card_modal, decision, skill_test_panel};

/// Which of the prompt's controls one strip carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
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
/// the strip components render it.
#[derive(Debug, Clone, PartialEq)]
pub struct StripContents {
    /// The prompt's text, unless the strip swallows it.
    pub prompt: Option<String>,
    /// The un-anchored options the strip carries a button for.
    pub options: Vec<ChoiceOption>,
    /// A `PickMultiple`'s Confirm, with the count it admits.
    pub multi_confirm: Option<PickCount>,
    /// An assign prompt's tokens left to assign, and its Confirm.
    pub assign: bool,
    /// The fallback Confirm for an un-anchored `Confirm`.
    pub confirm_fallback: bool,
    /// The Pass, and which investigators it passes for.
    pub pass: Option<Share>,
}

/// What `investigator`'s strip carries of the live prompt.
///
/// `None` when they have no strip, or it has nothing to say and nothing to
/// offer. `multi_select` is whether the board provides the `MultiSelect` a
/// `PickMultiple`'s Confirm submits.
#[must_use]
pub fn investigator_strip(
    state: &ClientState,
    investigator: InvestigatorId,
    multi_select: bool,
) -> Option<StripContents> {
    // `layout` decides which strips exist; `answerable_request` only supplies
    // what goes in them. The two agree, because a strip means this account
    // holds the investigator, so it can answer the prompt.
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
    strip_contents(state, &request, multi_select, share)
}

/// What one strip carries of `request`, the live prompt as this account may
/// answer it.
///
/// `None` when it has nothing to say and nothing to offer. `multi_select` is whether the board provides the `MultiSelect` a
/// `PickMultiple`'s Confirm submits.
#[must_use]
pub fn strip_contents(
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

#[cfg(test)]
mod tests;

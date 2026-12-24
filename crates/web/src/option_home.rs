//! Where each control of the live prompt is drawn: its **home**, and what a
//! prompt **strip** carries of them.
//!
//! The host compiles it, so `cargo test` checks it natively. The strip
//! components that render it, and submit, are `prompt_strip`'s, which only the
//! browser build has.
//!
//! Every option has one home, which [`home`] reads off its **anchor**, and so
//! do the prompt's own Confirm and Pass. [`controls`] says, for the account
//! answering, whether each home is drawn, **signposted** by a closed tab, or
//! hidden. A closed tab glows when an option this account may pick homes in
//! that investigator's panel ([`tab_glows`]), and says "needs you" when their
//! strip has something for this account.
//!
//! A strip names the prompt, unless it is the open-turn menu, which the engine
//! anchors to [`TurnControl`](game_core::engine::OptionTarget::TurnControl) so a
//! strip can suppress its "Choose an action" noise **structurally** rather than
//! by matching the prompt string (ADR 0011), a decision whose modal shows
//! the text itself, or the lead's prompt to start setup, whose button says it.
//!
//! It carries the controls that belong nowhere on the board: a live prompt's
//! **un-anchored** options, a `PickMultiple` commit's Confirm, an assign
//! prompt's tokens left to assign and its Confirm, a skippable prompt's Pass,
//! and a fallback Confirm for an un-anchored `Confirm` the skill-test panel is
//! not already carrying. In a window several answer, each strip carries only
//! its own investigator's options and a Pass for them alone (ADR 0019). A
//! strip with nothing to say and nothing to offer is no strip at all.

use game_core::engine::board::{self, find_instance};
use game_core::engine::{
    ChoiceOption, EngineOutcome, InputKind, InputRequest, OptionId, OptionTarget, PickCount,
    Responder,
};
use game_core::state::investigator::InvestigatorId;

use crate::prompt_layout::{self, AboveBoard, OpenTab, PromptLayout};
use crate::store::ClientState;
use crate::{card_modal, decision, drawn_card, interaction, skill_test_panel};

/// Where a control of the live prompt is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    /// On the map: a location, an unengaged enemy, or a card at a location.
    Map,
    /// In the dock panel of the investigator, shown while their tab is open.
    Panel(InvestigatorId),
    /// On the scenario row: the act, the agenda, the encounter deck.
    ScenarioRow,
    /// In the card modal, among cards outside play.
    CardModal,
    /// In the modal of the encounter card just drawn.
    DrawnCardModal,
    /// On the skill-test panel.
    SkillTestPanel,
    /// In the decision modal.
    DecisionModal,
    /// On the investigator's prompt strip: docked in their panel, or above the
    /// board when they lead.
    Strip(InvestigatorId),
}

/// One control of the live prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// An option, picked or (in an assign prompt) given a share.
    Option(OptionId),
    /// The prompt's Confirm: an option-less `Confirm`'s, a `PickMultiple`'s,
    /// or an assign prompt's.
    Confirm,
    /// A skippable prompt's Pass, for the investigator.
    Pass(InvestigatorId),
}

/// Whether the account answering can reach a control's home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The home is on screen.
    Drawn,
    /// The home is behind a closed tab that glows or says "needs you".
    Signposted,
    /// Nothing on screen leads to it.
    Hidden,
}

/// A control of the live prompt, with its home and whether it is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlHome {
    /// Drawn at `home`, which the account answering reaches as `reach`.
    At {
        /// The control.
        control: Control,
        /// Where it is drawn.
        home: Home,
        /// Whether the account answering can reach it.
        reach: Reach,
    },
    /// Drawn nowhere, so hidden.
    Nowhere(Control),
}

impl ControlHome {
    /// Whether the account answering can reach it: `Hidden` when it has no
    /// home.
    #[must_use]
    pub fn reach(self) -> Reach {
        match self {
            ControlHome::At { reach, .. } => reach,
            ControlHome::Nowhere(_) => Reach::Hidden,
        }
    }
}

/// Where `option` of the live prompt is drawn, for the account answering:
/// read off its anchor, or `None` when nothing draws it.
///
/// A decision has its own modal, and that modal is its *sole* surface: while it
/// is up, every option homes on it whatever its anchor, which for a decision
/// only says what card the branches are printed on (ADR 0015). The card modal
/// is likewise the sole surface of its choice. Any other option with no anchor
/// homes on its investigator's strip: in a window several answer, the one it is
/// offered to, else the first this account holds, which the store answers it
/// as.
#[must_use]
pub fn home(option: &ChoiceOption, state: &ClientState) -> Option<Home> {
    if decision::modal_is_live(state) {
        return Some(Home::DecisionModal);
    }
    let Some(target) = &option.target else {
        if card_modal::modal_is_live(state) {
            return Some(Home::CardModal);
        }
        return strip_home(state, option.investigator);
    };
    match target {
        OptionTarget::Location(_) => Some(Home::Map),
        OptionTarget::Enemy(id) => {
            let game = state.game.as_ref()?;
            if !game.enemies.contains_key(id) {
                return None;
            }
            Some(
                game.engaged_investigator(*id)
                    .map_or(Home::Map, Home::Panel),
            )
        }
        OptionTarget::CardInstance(id) => {
            let (_, placement) = find_instance(state.game.as_ref()?, *id)?;
            match placement {
                board::Placement::InvestigatorCard(investigator)
                | board::Placement::PlayArea(investigator)
                | board::Placement::ThreatArea(investigator) => Some(Home::Panel(investigator)),
                board::Placement::LocationAttachment(_) | board::Placement::AtLocation(_) => {
                    Some(Home::Map)
                }
                // Drawn nowhere: an enemy's attachments, today, and the
                // board's own cards, which `find_instance` never answers with.
                board::Placement::EnemyAttachment(_)
                | board::Placement::Location(_)
                | board::Placement::Enemy(_)
                | board::Placement::Act
                | board::Placement::Agenda => None,
            }
        }
        OptionTarget::HandCard { investigator, .. }
        | OptionTarget::HandCardByCode { investigator, .. }
        | OptionTarget::TurnControl(investigator)
        | OptionTarget::ResourcePool(investigator)
        | OptionTarget::PlayerDeck(investigator)
        | OptionTarget::DiscardPile(investigator) => Some(Home::Panel(*investigator)),
        OptionTarget::Act | OptionTarget::Agenda => Some(Home::ScenarioRow),
        OptionTarget::DeckCard { .. }
        | OptionTarget::EncounterDeckCard { .. }
        | OptionTarget::DiscardCard { .. }
        | OptionTarget::EncounterDiscardCard { .. } => Some(Home::CardModal),
        OptionTarget::DrawnEncounterCard => Some(Home::DrawnCardModal),
        OptionTarget::CommittedCard { .. } => Some(Home::SkillTestPanel),
        // No home. The encounter deck draws the Mythos draw's Confirm, which
        // is no option, and opens no menu. The engine anchors a prompt's area
        // to the others, never an option.
        OptionTarget::EncounterDeck
        | OptionTarget::SearchedTopOfDeck { .. }
        | OptionTarget::LookedAtTopOfDeck { .. }
        | OptionTarget::LookedAtTopOfEncounterDeck { .. }
        | OptionTarget::SearchedEncounterDeckAndDiscard => None,
    }
}

/// The strip of `investigator`, or of the first investigator this account
/// holds that the live prompt asks, when the prompt names none to answer it.
fn strip_home(state: &ClientState, investigator: Option<InvestigatorId>) -> Option<Home> {
    let Some(EngineOutcome::AwaitingInput { request, .. }) = &state.outcome else {
        return None;
    };
    // Only a window several answer offers an option to one of them; the
    // first asked is the one the store answers for when an answer names no
    // one.
    investigator
        .filter(|_| request.responder == Responder::Several)
        .or_else(|| asked(state, request).first().copied())
        .map(Home::Strip)
}

/// This account's investigators that `request` asks, in prompt order: its
/// one responder, or in a window several answer, every holder of an option
/// this account holds.
fn asked(state: &ClientState, request: &InputRequest) -> Vec<InvestigatorId> {
    match request.responder {
        Responder::Investigator(id) | Responder::Lead(id) => vec![id],
        Responder::Several => request
            .holders()
            .into_iter()
            .filter(|holder| state.holds(*holder))
            .collect(),
    }
}

/// Every control of the live prompt this account may answer, with its home
/// and whether that home is drawn, signposted or hidden.
///
/// `open_tab` is the tab as this client has it. Empty when the prompt asks
/// none of this account's investigators.
///
/// A panel is drawn while its tab is open, and signposted while its tab is
/// closed but glows or says "needs you". A strip is drawn while it is docked
/// or above the board, and signposted while its closed tab says "needs you".
/// Every other surface is drawn while it is mounted for this account.
#[must_use]
pub fn controls(state: &ClientState, open_tab: OpenTab) -> Vec<ControlHome> {
    let Some(request) = state.answerable_request() else {
        return Vec::new();
    };
    let placed = prompt_layout::layout(state, open_tab);
    let first_strip = strip_home(state, None);
    let mut homes: Vec<(Control, Option<Home>)> = request
        .options
        .iter()
        .map(|option| (Control::Option(option.id), home(option, state)))
        .collect();
    match (request.kind, &request.target) {
        (InputKind::Confirm, None) if skill_test_panel::acknowledge_is_live(state) => {
            homes.push((Control::Confirm, Some(Home::SkillTestPanel)));
        }
        (InputKind::PickMultiple(_) | InputKind::Assign(_), _) | (InputKind::Confirm, None) => {
            homes.push((Control::Confirm, first_strip));
        }
        (InputKind::Confirm, Some(OptionTarget::EncounterDeck)) => {
            homes.push((Control::Confirm, Some(Home::ScenarioRow)));
        }
        // No other surface draws a Confirm's button.
        (InputKind::Confirm, Some(_)) => homes.push((Control::Confirm, None)),
        // A single pick has no Confirm.
        (InputKind::PickSingle, _) => {}
    }
    if request.skippable {
        homes.extend(
            asked(state, &request)
                .into_iter()
                .map(|id| (Control::Pass(id), Some(Home::Strip(id)))),
        );
    }
    homes
        .into_iter()
        .map(|(control, home)| match home {
            Some(home) => ControlHome::At {
                control,
                home,
                reach: reach(state, &placed, home),
            },
            None => ControlHome::Nowhere(control),
        })
        .collect()
}

/// Whether the account answering can reach `home`, with the prompt `placed`.
fn reach(state: &ClientState, placed: &PromptLayout, home: Home) -> Reach {
    let drawn_if = |mounted: bool| if mounted { Reach::Drawn } else { Reach::Hidden };
    match home {
        Home::Panel(investigator) if placed.open_investigator == Some(investigator) => Reach::Drawn,
        Home::Panel(investigator) => {
            if tab_glows(state, placed, investigator) || placed.needs_you(investigator) {
                Reach::Signposted
            } else {
                Reach::Hidden
            }
        }
        Home::Strip(investigator)
            if placed.dock_strip == Some(investigator)
                || placed.above_board == Some(AboveBoard::LeadStrip(investigator)) =>
        {
            Reach::Drawn
        }
        Home::Strip(investigator) => {
            if placed.needs_you(investigator) {
                Reach::Signposted
            } else {
                Reach::Hidden
            }
        }
        Home::Map | Home::ScenarioRow => drawn_if(state.game.is_some()),
        Home::CardModal => drawn_if(card_modal::modal_is_live(state)),
        Home::DrawnCardModal => drawn_if(drawn_card::modal_is_live(state)),
        Home::SkillTestPanel => drawn_if(skill_test_panel::is_shown(state)),
        Home::DecisionModal => drawn_if(decision::modal_is_live(state)),
    }
}

/// Whether `investigator`'s tab glows, with the prompt `placed`.
///
/// It glows while it is closed and an option this account may pick homes in
/// their panel. The open tab's options are on screen already, glowing on their
/// own cards.
#[must_use]
pub fn tab_glows(state: &ClientState, placed: &PromptLayout, investigator: InvestigatorId) -> bool {
    placed.open_investigator != Some(investigator)
        && interaction::pending_options(state)
            .iter()
            .any(|option| home(option, state) == Some(Home::Panel(investigator)))
}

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

/// Which button a strip's fallback Confirm is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmFallback {
    /// A plain Confirm, under the prompt's text.
    Plain,
    /// The lead's button that starts the scenario's setup, which says so in
    /// place of the prompt's text.
    StartSetup,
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
    pub confirm_fallback: Option<ConfirmFallback>,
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
/// `None` when it has nothing to say and nothing to offer. `multi_select` is
/// whether the board provides the `MultiSelect` a `PickMultiple`'s Confirm
/// submits.
#[must_use]
pub fn strip_contents(
    state: &ClientState,
    request: &InputRequest,
    multi_select: bool,
    share: Share,
) -> Option<StripContents> {
    // A decision has its own modal, and that modal is its *sole* surface: the
    // strip renders neither its text nor its branches ([`home`]). The strip's
    // other controls stay — a Pass with nowhere else to go must not vanish
    // with the text.
    //
    // Two other prompts lose only their *text*, neither identified by its
    // string (ADR 0011). The open-turn menu is recognised by its anchor,
    // because "Choose an action" every turn would spend the one persistent
    // surface on noise. The lead's prompt to start setup is recognised from the
    // game state, because its button says the same.
    //
    // Only the text. The controls stay: a turn action whose anchor is `None` —
    // Investigate with no current location, EndTurn off-frame — has no board
    // home, and suppressing the whole strip would make it unreachable rather
    // than merely misplaced.
    //
    // `suppresses_text` is the one definition of every case, which the waiting
    // strip reads too.
    let suppress_text = prompt_layout::suppresses_text(state, request);
    let prompt = (!suppress_text).then(|| request.prompt.clone());

    // Option buttons — the options whose home is a strip, which are
    // un-anchored ones no modal carries ([`home`]); an anchored option renders
    // on its board card and must not render twice.
    let options: Vec<_> = request
        .options
        .iter()
        .filter(|opt| share.carries(opt) && matches!(home(opt, state), Some(Home::Strip(_))))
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
    let needs_fallback = share.carries_confirm()
        && request.kind == InputKind::Confirm
        && request.target.is_none()
        && !skill_test_panel::acknowledge_is_live(state);
    let confirm_fallback = needs_fallback.then(|| {
        if state.starts_setup() {
            ConfirmFallback::StartSetup
        } else {
            ConfirmFallback::Plain
        }
    });

    // Pass — whenever the request is skippable.
    let pass = request.skippable.then_some(share);

    // Nothing to say and nothing to offer — the ordinary open turn, where
    // every option sits on a board surface. Render no strip at all rather than
    // a heading alone.
    if prompt.is_none()
        && options.is_empty()
        && multi_confirm.is_none()
        && !assign
        && confirm_fallback.is_none()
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

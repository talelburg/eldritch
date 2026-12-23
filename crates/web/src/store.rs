//! Reactive client store: `ClientState` + the pure `ServerMessage` reducer.

use std::collections::BTreeSet;

use card_dsl::card_data::CardCode;
use cards::decklist::ImportRefusal;
use cards::weakness_pool::PoolShortfall;
use game_core::action::{InputResponse, PlayerAction};
use game_core::card_registry::CardRegistry;
use game_core::engine::{self, EngineOutcome, InputRequest, Responder};
use game_core::event::Event;
use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::investigator::InvestigatorId;
use game_core::state::GameState;
use leptos::prelude::*;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::campaign_so_far::HelloCampaign;
use protocol::deck_update::CheckNumber;
use protocol::event_log::{Answered, BatchHeader, LogBatch, MultiPick};
use protocol::live;
use protocol::lobby::{DeckRefusal, LobbyRefusal, LobbyView, Member, MAX_PICKS};
use protocol::membership::Membership;
use protocol::permission::{self, Command, RefusalKind, Stage, Standing};
use protocol::{
    AbandonRefusal, AccountId, Applied, Assignment, CampaignEntry, CampaignId, LogPosition,
    Refusal, ServerMessage, SignInMethod, SignedIn,
};

use crate::names;
use crate::skill_line::SkillLine;
use crate::socket_ending::SocketEnding;
use crate::update_dialog::{self, UpdateDialog};

/// Which screen is up. The connection's state is [`ConnStatus`], whose
/// sign-in, version-mismatch and can't-resume overlays cover any of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    /// "Your campaigns", with its New campaign button: the page's address
    /// names no campaign, and nothing is connected. Set by the transport.
    Home,
    /// The campaign's lobby. Set by each `Lobby` frame.
    Lobby,
    /// The campaign page, between Begin campaign and Start. Set by a
    /// `CampaignPage` frame, unless the board shows a finished game, and by
    /// Continue there.
    CampaignPage,
    /// The board. Set by each `Hello`, and up, empty, until the first frame
    /// says which screen the game is at.
    #[default]
    Board,
}

/// Connection lifecycle, set by the transport and by [`receive`] (not by
/// `reduce`). Which screen it is the connection of is [`Screen`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ConnStatus {
    /// No frame has arrived yet. The home page, which has no connection,
    /// stays here.
    #[default]
    Connecting,
    Connected,
    Reconnecting,
    /// The server closed the socket for a restart. Held through the reconnect
    /// attempts that follow, however they fail, until the next first frame:
    /// a `Hello`, a `Lobby` or a `CampaignPage`.
    Restarting,
    /// The transport stopped for good without an overlay to say why: only a
    /// reload tries again.
    Failed,
    /// The server's first frame named another build, or a server frame failed
    /// to deserialize: the client and server binaries disagree on the wire
    /// format. Terminal: nothing more is sent, and the player reloads.
    VersionMismatch,
    /// Not signed in: render the sign-in screen, offering these methods.
    SignedOut(Vec<SignInMethod>),
    /// The server can't read this campaign on its current build. Terminal: the
    /// transport stops retrying. The campaign's link still names it, so a
    /// rollback to an earlier build can open it.
    Unresumable,
}

impl ConnStatus {
    /// Whether the transport is between attempts to get a lost connection
    /// back: the statuses a connect attempt keeps rather than overwriting with
    /// `Connecting`.
    #[must_use]
    pub fn is_retrying(&self) -> bool {
        matches!(self, ConnStatus::Reconnecting | ConnStatus::Restarting)
    }

    /// The status to wait at before the next connect attempt, after a socket
    /// ended `ending` at this status. A restart says so until the next first
    /// frame: the refused connects while the server is down are
    /// plain disconnects, and mustn't turn it into `Reconnecting`.
    #[must_use]
    pub fn retrying_after(&self, ending: SocketEnding) -> ConnStatus {
        if ending == SocketEnding::Restarting || *self == ConnStatus::Restarting {
            ConnStatus::Restarting
        } else {
            ConnStatus::Reconnecting
        }
    }
}

/// What the status bar says for a [`Refusal::Failed`]: the answer didn't take
/// effect, and trying again may work.
const SAVE_ERROR: &str = "Couldn't save, try again.";

/// What the status bar says for a refusal that means this client has a bug
/// ([`Refusal::Malformed`], [`Refusal::NotYours`]), or that the server has
/// one ([`Refusal::Unrecordable`], [`Refusal::Panicked`]). The detail goes to
/// the console.
const CLIENT_BUG: &str = "Something went wrong. Reload if it keeps happening.";

/// One client's copy of the scenario's introduction.
///
/// It says nothing of whether the scenario has an introduction, which its
/// module does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Introduction {
    /// Whether it is open over the board. Set by the `Applied` that leaves the
    /// game awaiting setup, by the `Hello` of a game awaiting it that this
    /// client hadn't seen await it, and by each Read the introduction. Cleared
    /// by its Close, for the account that held the lead before setup started and
    /// still does once it starts, and for everyone by an ending, by a
    /// `CampaignPage` and by the `Hello` of another game that isn't awaiting
    /// setup.
    pub open: bool,
    /// The page it is on, counted from 0, whether or not it is open. Set by the
    /// overlay's Back and Continue, and returned to the first page by the
    /// `Hello` of another game.
    pub page: usize,
}

/// Everything the UI renders. `game`/`outcome`/`last_rejection` come
/// from `reduce`; `screen` and `status` are driven by the transport, and by
/// [`receive`] as a frame arrives.
#[derive(Debug, Clone, PartialEq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says whether one overlay is open or one banner shows, independently of the others"
)]
pub struct ClientState {
    /// The campaign the page's address names, which its invite link sends.
    /// Set by the transport, not by `reduce`.
    pub campaign_id: Option<CampaignId>,
    /// The "Your campaigns" listing `GET /campaigns` returned, once the home
    /// page fetched it. Set by the transport, not by `reduce`.
    pub campaigns: Option<Vec<CampaignEntry>>,
    /// The campaign a Delete entry asked to delete, while its confirmation is
    /// open. Set by the entry and cleared by the confirmation, not by
    /// `reduce`.
    pub delete_asked: Option<CampaignId>,
    /// Whether the confirmation to abandon the campaign's unfinished game is
    /// open. Set by the board's Abandon entry and the campaign page's notice,
    /// cleared by the confirmation, and by `reduce` once the game it asks
    /// about is over or the screen it was opened on is replaced.
    pub abandon_asked: bool,
    /// The campaign's lobby, from the last `Lobby`, while it is in one.
    /// Cleared by `CampaignPage` and `Hello`.
    pub lobby: Option<LobbyView>,
    /// The campaign page, from the last `CampaignPage`, while the campaign is
    /// between Begin campaign and Start, or its game can't be resumed. Held
    /// behind the board, and kept up to date, while the board shows a finished
    /// game. Cleared by `Hello`.
    pub campaign_page: Option<CampaignPageView>,
    /// Whether the resolution overlay is open: over the board, for the
    /// finished game it shows, or over the campaign page, for the last scenario
    /// finished. Set by the `Applied` that finishes the game and by each Read
    /// the resolution, cleared by the overlay's buttons and by the `Hello` of
    /// a game that isn't finished.
    pub resolution_open: bool,
    /// This client's copy of the scenario's introduction, returned to its
    /// default by the `Hello` of another game before that game's own rule opens
    /// it.
    pub introduction: Introduction,
    /// Whether this client's copy of the campaign introduction is open over the
    /// campaign page. Set by the `CampaignPage` that ends the lobby this client
    /// held, unless a scenario has finished by then, and by each Read the
    /// campaign introduction. Cleared by its Close, by a `Hello`, whose game has
    /// started, and by a `CampaignPage` with a finished scenario, whose game
    /// started and finished while this client was away.
    pub campaign_introduction_open: bool,
    /// Whether opening this page is what made this account a member of the
    /// campaign, which the lobby's and the campaign page's banner says. Set
    /// by the `Lobby` or `CampaignPage` that says so, and kept through the
    /// ones after it, which don't. The campaign page's first frame sets it
    /// afresh, so the page doesn't repeat a join the lobby already showed.
    pub joined: bool,
    /// What the toast says: why the last lobby or campaign page command this
    /// client sent was refused, who reassigned an investigator to whom, who
    /// else abandoned the game, or that an abandon, a delete or a New campaign
    /// didn't go through. Set by `LobbyRefused`, `CampaignPageRefused`,
    /// `Assigned`, `GameAbandoned` and `AbandonRefused`, by
    /// [`Self::delete_answered`] and [`Self::create_failed`], cleared by
    /// `Hello`, and dismissed by the toast itself after a while.
    pub toast: Option<String>,
    /// Why the last deck this client imported wasn't, shown under the import
    /// box that sent it rather than in the toast. Set by a `LobbyRefused` or
    /// a `CampaignPageRefused` refusing a deck, and by the box itself for
    /// pasted text that isn't JSON; cleared by the next import any box sends.
    pub deck_refusal: Option<DeckRefused>,
    /// The dialog that updates an investigator's deck, while it is open. Set by
    /// the button on their row, changed by the dialog itself and by each
    /// `DeckUpdate` it waits for, and closed by its Cancel, by the answer that
    /// confirms, by `Hello`, and by a `CampaignPage` on which the investigator
    /// is no longer this account's to update.
    pub update_dialog: Option<UpdateDialog>,
    /// The number of the last deck check this client sent. No check reuses
    /// one, so an answer to a closed dialog's is told from an open one's.
    pub last_check: CheckNumber,
    /// The roster Start seated, for the one-off strip on the board: set by the
    /// `Hello` that ends the campaign page this client was showing, and so
    /// absent on a
    /// connection that opened straight onto a started game. Replaced by every
    /// `Hello`, so a reconnect clears it, and dismissed by the strip itself.
    pub start_strip: Option<Vec<StripEntry>>,
    pub game: Option<GameState>,
    pub outcome: Option<EngineOutcome>,
    /// The campaign `game` is played in, as its Start left it: from the last
    /// `Hello`. The campaign log drawer reads it while no campaign page is held.
    pub game_campaign: Option<HelloCampaign>,
    /// The log position of the prompt `outcome` holds, which every submit
    /// sends back. From `Hello`, then each `Applied`; the start of the log
    /// before the first `Hello`, while the board is still locked.
    pub prompt: LogPosition,
    /// Which screen is up. A dropped connection leaves it, and so does an
    /// overlay.
    pub screen: Screen,
    pub status: ConnStatus,
    /// The account this client is signed in as, once the server has said.
    /// Set by the transport, not by `reduce`.
    pub account: Option<SignedIn>,
    /// The account this connection answers as, from `Hello`. `None` before
    /// the first `Hello`, when the client answers for nobody.
    pub you: Option<AccountId>,
    /// Which account holds each investigator, from `Hello`. The client offers
    /// a prompt, and a Pass, only for the investigators [`you`](Self::you)
    /// hold.
    pub assigned: Assignment,
    /// The started game's creator and members, from `Hello`, its members
    /// then replaced by each `Members`. `None` before the first `Hello`.
    pub membership: Option<Membership>,
    /// The accounts with a live connection to the started game: from
    /// `Hello`, then replaced by each `Presence`. An account not in it is
    /// offline.
    pub online: BTreeSet<AccountId>,
    /// The investigator the last answer this client sent answered for. Set by
    /// the submit itself, and cleared by `Hello`. A `NotYours` for it once a
    /// reassignment took them from this account lost a race, not a bug.
    pub last_submit: Option<InvestigatorId>,
    pub last_rejection: Option<String>,
    /// The **event log**: Start's batch, then one batch per applied answer,
    /// oldest first. Replaced by `Hello`'s, then extended by each `Applied`.
    /// The event-log panel renders this.
    pub log: Vec<LogBatch>,
    /// Which of the logs this client has held [`log`](Self::log) is: bumped
    /// by each `Hello`, which replaces the log, and kept by `Applied`, which
    /// extends it. The event log keys its rows by it with their index, so a
    /// row is rebuilt only when the log it belongs to is replaced.
    pub log_epoch: u64,
}

impl ClientState {
    /// Whether `screen`, the lobby, the campaign page or the board, refuses
    /// input: unless it is
    /// up and the status is `Connected`, so a status added later is locked
    /// unless it says otherwise. Between a socket opening and its first frame
    /// the status isn't `Connected` yet, so a screen still showing pre-drop
    /// state stays locked. The home page has no connection, so nothing here
    /// locks it.
    #[must_use]
    pub fn locks(&self, screen: Screen) -> bool {
        self.screen != screen || self.status != ConnStatus::Connected
    }

    /// The ending of the **finished game** the board shows, while the board is
    /// up and its game is finished.
    #[must_use]
    pub fn finished_on_the_board(&self) -> Option<ScenarioEnding> {
        self.finished().filter(|_| self.screen == Screen::Board)
    }

    /// The ending of the game this client holds, if it is a **finished game**,
    /// whichever screen is up.
    #[must_use]
    pub fn finished(&self) -> Option<ScenarioEnding> {
        live::finished(self.game.as_ref()?, self.outcome.as_ref()?)
    }

    /// Whether the game on the board has reached its introduction and no ending:
    /// from the last mulligan on. An ending's resolution can change the campaign
    /// log that picks the introduction, so a later read could show another one.
    #[must_use]
    pub fn introduction_is_readable(&self) -> bool {
        self.screen == Screen::Board
            && self
                .game
                .as_ref()
                .is_some_and(|game| game.current_mulligan().is_none() && game.ending.is_none())
    }

    /// Whether the game awaits this account to start the scenario's setup: it
    /// holds the lead investigator, and the game is at that prompt.
    #[must_use]
    pub fn starts_setup(&self) -> bool {
        self.game
            .as_ref()
            .is_some_and(|game| game.awaits_setup() && self.holds_the_lead(game))
    }

    /// Whether this account holds the investigator leading `game`.
    fn holds_the_lead(&self, game: &GameState) -> bool {
        engine::the_lead(game).is_some_and(|lead| self.holds(lead))
    }

    /// Leave the finished game for the campaign page held behind it. `false`,
    /// with nothing changed, when no page is held.
    pub fn continue_to_page(&mut self) -> bool {
        if self.campaign_page.is_none() {
            return false;
        }
        self.screen = Screen::CampaignPage;
        self.resolution_open = false;
        true
    }

    /// The banner that says why the screen that is up is locked, at the
    /// statuses that have one. The overlays explain themselves, and the first
    /// connect has nothing to explain yet. The home page has no connection,
    /// so it has none.
    #[must_use]
    pub fn lock_banner(&self) -> Option<&'static str> {
        if self.screen == Screen::Home {
            return None;
        }
        match self.status {
            ConnStatus::Reconnecting => Some("Reconnecting…"),
            ConnStatus::Restarting => Some("Server restarting…"),
            ConnStatus::Failed => Some("Connection failed. Reload to try again."),
            ConnStatus::Connecting
            | ConnStatus::Connected
            | ConnStatus::VersionMismatch
            | ConnStatus::SignedOut(_)
            | ConnStatus::Unresumable => None,
        }
    }

    /// Whether this connection's account holds `investigator`, so answers
    /// for them.
    #[must_use]
    pub fn holds(&self, investigator: InvestigatorId) -> bool {
        self.you
            .is_some_and(|you| self.assigned.holds(you, investigator))
    }

    /// The action answering the live prompt with `response`, named for the
    /// investigator who answers it: the responder's, or in a window several
    /// answer, the picked option's. A pass there, or a pick of an option
    /// offered to no one in particular, names the first investigator holding
    /// an option whom this account holds.
    ///
    /// `None` when no prompt is live, or when the investigator answering is
    /// not one this account holds: the client answers only for its own
    /// investigators.
    #[must_use]
    pub fn answer(&self, response: InputResponse) -> Option<PlayerAction> {
        let Some(EngineOutcome::AwaitingInput { request, .. }) = &self.outcome else {
            return None;
        };
        let investigator = match request.responder {
            Responder::Several => match request.picked_investigator(&response) {
                Some(investigator) => investigator,
                None => request
                    .holders()
                    .into_iter()
                    .find(|holder| self.holds(*holder))?,
            },
            _ => request.answerer(&response)?,
        };
        self.holds(investigator)
            .then_some(PlayerAction::ResolveInput {
                investigator,
                response,
            })
    }

    /// The live prompt as this account may answer it: its options cut to
    /// those [`answer`](Self::answer) would send. `None` when no prompt is
    /// live or this account answers none of it: a viewer, or an account
    /// none of whose investigators the prompt asks. Every surface that offers
    /// an answer reads the prompt through here.
    #[must_use]
    pub fn answerable_request(&self) -> Option<InputRequest> {
        let Some(EngineOutcome::AwaitingInput { request, .. }) = &self.outcome else {
            return None;
        };
        self.answer(InputResponse::Confirm)?;
        let mut own = request.clone();
        own.options
            .retain(|option| self.answer(InputResponse::PickSingle(option.id)).is_some());
        Some(own)
    }

    /// The display name of the member `account`, of the campaign page while
    /// this client shows one and of the started game otherwise, or [`SOMEONE`]
    /// for an account this client doesn't know as one.
    fn member_name(&self, account: AccountId) -> &str {
        self.campaign_page
            .as_ref()
            .map(|page| &page.membership)
            .or(self.membership.as_ref())
            .and_then(|membership| membership.member_name(account))
            .unwrap_or(SOMEONE)
    }

    /// The display name of `holder`, the account holding an investigator, or
    /// "someone" when no account holds them or this client doesn't know the
    /// one that does.
    #[must_use]
    pub fn holder_name(&self, holder: Option<AccountId>) -> &str {
        holder.map_or(SOMEONE, |account| self.member_name(account))
    }

    /// Whether `account` has a live connection to the started game, as the
    /// last `Hello` or `Presence` said.
    #[must_use]
    pub fn is_online(&self, account: AccountId) -> bool {
        self.online.contains(&account)
    }

    /// Whether the account holding `investigator` is offline. An
    /// investigator nobody holds has nobody to be offline.
    #[must_use]
    pub fn holder_offline(&self, investigator: InvestigatorId) -> bool {
        self.assigned
            .holder(investigator)
            .is_some_and(|account| !self.is_online(account))
    }

    /// Fold the server's `answer` to this client's delete of `campaign_id` into
    /// the state: a campaign deleted, or already gone, leaves the "Your
    /// campaigns"
    /// listing, and a toast says why a delete didn't go through. An
    /// [`DeleteAnswer::Unauthorized`] changes nothing: the sign-in screen
    /// stands in for the page instead.
    pub fn delete_answered(&mut self, campaign_id: &CampaignId, answer: DeleteAnswer) {
        let (gone, toast) = match answer {
            DeleteAnswer::Deleted => (true, None),
            DeleteAnswer::NotFound => (true, Some("This campaign was already deleted")),
            DeleteAnswer::Failed => (false, Some("Couldn't delete the campaign, try again.")),
            DeleteAnswer::Unauthorized => (false, None),
        };
        if gone {
            if let Some(games) = &mut self.campaigns {
                games.retain(|entry| entry.campaign_id != *campaign_id);
            }
        }
        if let Some(toast) = toast {
            self.toast = Some(toast.to_owned());
        }
    }

    /// Fold a failed create of this client's ([`CreateAnswer::Failed`]) into
    /// the state: a toast says so, and the status stays what it was, so
    /// "Your campaigns" stays up and a board stays unlocked.
    pub fn create_failed(&mut self) {
        self.toast = Some("Couldn't create a campaign, try again.".to_owned());
    }

    /// What the permission check reads of the started game this client
    /// shows: `None` before the first `Hello`.
    #[must_use]
    pub fn standing(&self) -> Option<Standing<'_>> {
        Some(Standing {
            membership: self.membership.as_ref()?,
            stage: Stage::Playing {
                assigned: &self.assigned,
                prompt_waiting: matches!(self.outcome, Some(EngineOutcome::AwaitingInput { .. })),
            },
        })
    }

    /// Each investigator this account may **reassign**, with the members they
    /// may go to, as [`permission::check`] allows: an investigator is listed
    /// unless reassigning them isn't this account's to do, with every member
    /// they may go to now.
    #[must_use]
    pub fn reassignments(&self) -> Vec<(InvestigatorId, Vec<&Member>)> {
        let (Some(you), Some(standing)) = (self.you, self.standing()) else {
            return Vec::new();
        };
        let verdict = |investigator, to| {
            permission::check(standing, you, Command::Reassign { investigator, to })
        };
        self.assigned
            .iter()
            .filter(|(investigator, holder)| {
                // Asked of the holder, the one member it can't go to now, so
                // a refusal of the other kind says it isn't this account's.
                !verdict(*investigator, *holder)
                    .is_err_and(|refused| refused.kind() == RefusalKind::NotYours)
            })
            .map(|(investigator, _)| {
                let to = standing
                    .membership
                    .members
                    .iter()
                    .filter(|member| verdict(investigator, member.account).is_ok())
                    .collect();
                (investigator, to)
            })
            .collect()
    }

    /// An investigator's name, or their seat's id if no game holding them is
    /// loaded.
    #[must_use]
    pub fn investigator_name(&self, id: InvestigatorId) -> String {
        self.game
            .as_ref()
            .and_then(|game| game.investigators.get(&id))
            .map_or_else(|| format!("Investigator {}", id.0), |inv| inv.name.clone())
    }
}

/// What the server answered a delete of a game with, as
/// [`ClientState::delete_answered`] folds it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteAnswer {
    /// The game was deleted.
    Deleted,
    /// The server has no such game: it was deleted already, from another tab
    /// or by another device.
    NotFound,
    /// The request wasn't signed in: the session ended since boot. The
    /// transport shows the sign-in screen rather than folding this in.
    Unauthorized,
    /// Anything else: no response, refused, or the server failed.
    Failed,
}

impl DeleteAnswer {
    /// Sort the answer to a `DELETE /campaigns/{id}` from the `status`, if a
    /// response arrived at all.
    #[must_use]
    pub fn from_status(status: Option<u16>) -> Self {
        match status {
            Some(NO_CONTENT) => Self::Deleted,
            Some(NOT_FOUND) => Self::NotFound,
            Some(UNAUTHORIZED) => Self::Unauthorized,
            _ => Self::Failed,
        }
    }
}

/// What came of this client's `POST /campaigns`, sorted from what arrived by
/// [`CreateAnswer::from_response`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateAnswer {
    /// The campaign was created, with this id.
    Created(CampaignId),
    /// The request wasn't signed in: the session ended since boot.
    Unauthorized,
    /// Anything else: no response, a status other than success, or a body
    /// that didn't decode.
    Failed,
}

/// HTTP 401, which the server answers when the request isn't signed in.
pub(crate) const UNAUTHORIZED: u16 = 401;
/// HTTP 204, which the server answers a delete it carried out with.
const NO_CONTENT: u16 = 204;
/// HTTP 404, which the server answers a delete of a campaign it has no row of
/// with.
const NOT_FOUND: u16 = 404;

impl CreateAnswer {
    /// Sort the answer to a `POST /campaigns` from the `status`, if a response
    /// arrived at all, and the `campaign_id` its body decoded to, if it did.
    #[must_use]
    pub fn from_response(status: Option<u16>, campaign_id: Option<CampaignId>) -> Self {
        match (status, campaign_id) {
            (Some(UNAUTHORIZED), _) => Self::Unauthorized,
            (Some(200..=299), Some(campaign_id)) => Self::Created(campaign_id),
            _ => Self::Failed,
        }
    }
}

/// What the client calls an account it doesn't know as a member.
const SOMEONE: &str = "someone";

#[cfg(test)]
impl ClientState {
    /// The account a unit test that never sends a `Hello` answers as.
    pub(crate) const TEST_ACCOUNT: AccountId = AccountId(1);

    /// This state, signed in as [`Self::TEST_ACCOUNT`] and holding every
    /// investigator its game seats or its prompt names: what a `Hello` would
    /// have seeded, for a unit test that sets the prompt directly.
    #[must_use]
    pub(crate) fn you_hold_every_investigator(mut self) -> Self {
        let mut investigators: Vec<InvestigatorId> = self
            .game
            .iter()
            .flat_map(|game| game.investigators.keys().copied())
            .collect();
        if let Some(EngineOutcome::AwaitingInput { request, .. }) = &self.outcome {
            if let Responder::Investigator(investigator) | Responder::Lead(investigator) =
                request.responder
            {
                investigators.push(investigator);
            }
            investigators.extend(request.holders());
        }
        self.you = Some(Self::TEST_ACCOUNT);
        self.assigned = Assignment::all_to(Self::TEST_ACCOUNT, investigators);
        self
    }
}

/// One investigator on the start strip, in seating order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripEntry {
    /// The investigator's name.
    pub investigator: String,
    /// The display name of the member holding them.
    pub member: String,
    /// Whether they are the lead investigator.
    pub lead: bool,
}

/// The start strip for `game`, the game a `Hello` seated, naming each holder
/// from the members and the assignment `state` took from that `Hello`.
fn start_strip(state: &ClientState, game: &GameState) -> Vec<StripEntry> {
    game.seating
        .iter()
        .map(|id| StripEntry {
            investigator: game
                .investigators
                .get(id)
                .map_or_else(|| format!("Investigator {}", id.0), |inv| inv.name.clone()),
            member: state.holder_name(state.assigned.holder(*id)).to_string(),
            lead: game.lead == Some(*id),
        })
        .collect()
}

/// What [`receive`] made of one server frame, for the transport to act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Received {
    /// A `Hello` from this client's build: the board is up, `Connected`.
    Hello,
    /// A `Lobby` from this client's build: the lobby is up, `Connected`.
    Lobby,
    /// A `CampaignPage` from this client's build: the campaign page is up, or
    /// held behind a finished game's board, `Connected`.
    CampaignPage,
    /// Any other frame, reduced in.
    Message,
    /// A `Hello` from another build or seating an investigator this client's
    /// cards don't know, or a frame that didn't parse: the status is
    /// `VersionMismatch`, nothing was reduced, and the transport stops.
    VersionMismatch,
}

/// The one field of a `{"hello": {...}}`, `{"lobby": {...}}` or
/// `{"campaign_page": {...}}` frame read before the rest: every other field is
/// skipped unparsed, so it reads each first frame of any shape. Any other
/// frame reads with none.
#[derive(serde::Deserialize)]
struct FirstFrameBuild {
    hello: Option<BuildOnly>,
    lobby: Option<BuildOnly>,
    campaign_page: Option<BuildOnly>,
}

#[derive(serde::Deserialize)]
struct BuildOnly {
    build: String,
}

/// Take one text frame from the server: the transport's whole decode.
///
/// A `Hello`, a `Lobby` or a `CampaignPage`, the frames a socket opens with,
/// is checked for its
/// build before anything else is parsed, since the rest of it from another
/// build may not deserialize here; a mismatch sets
/// [`ConnStatus::VersionMismatch`] and reduces nothing. Any other frame, or
/// one from this build, is parsed in full and [`reduce`]d. A `Hello` also opens
/// the board, a `Lobby` the lobby and a `CampaignPage` the campaign page, each
/// setting the status `Connected`, in the same update as what they carry. A
/// `CampaignPage` leaves up a board showing a finished game, which its player
/// leaves when they are ready. A frame that doesn't parse is a wire-format skew too, and so is a `Hello` seating an investigator whose
/// card `cards` doesn't resolve to an investigator: the server's corpus isn't
/// this client's.
pub fn receive(state: &mut ClientState, cards: &CardRegistry, frame: &str) -> Received {
    if let Ok(FirstFrameBuild {
        hello,
        lobby,
        campaign_page,
    }) = serde_json::from_str(frame)
    {
        if hello
            .or(lobby)
            .or(campaign_page)
            .is_some_and(|first| first.build != protocol::build_id())
        {
            state.status = ConnStatus::VersionMismatch;
            return Received::VersionMismatch;
        }
    }
    let Ok(msg) = serde_json::from_str::<ServerMessage>(frame) else {
        state.status = ConnStatus::VersionMismatch;
        return Received::VersionMismatch;
    };
    if let ServerMessage::Hello { state: game, .. } = &msg {
        if !seats_only_known_investigators(game, cards) {
            state.status = ConnStatus::VersionMismatch;
            return Received::VersionMismatch;
        }
    }
    let received = match msg {
        ServerMessage::Hello { .. } => Received::Hello,
        ServerMessage::Lobby { .. } => Received::Lobby,
        ServerMessage::CampaignPage { .. } => Received::CampaignPage,
        _ => Received::Message,
    };
    reduce(state, msg);
    match received {
        Received::Hello => {
            state.screen = Screen::Board;
            state.status = ConnStatus::Connected;
        }
        Received::Lobby => {
            state.screen = Screen::Lobby;
            state.status = ConnStatus::Connected;
        }
        Received::CampaignPage => {
            if state.finished_on_the_board().is_none() {
                state.screen = Screen::CampaignPage;
            }
            state.status = ConnStatus::Connected;
        }
        Received::Message | Received::VersionMismatch => {}
    }
    received
}

/// Whether every investigator `game` seats has a capacity `cards` resolves.
/// One that doesn't is corpus skew: a server whose corpus has a card this
/// client's lacks, which the build id can't see when both say `"dev"`. The
/// board's `max_health` / `max_sanity` panic on such a seat, so the `Hello`
/// carrying it is refused rather than rendered.
///
/// This guard *is* the engine's capacity lookup, [`Investigator::capacity`],
/// not a copy of it: a new way for that lookup to fail refuses the `Hello`
/// here too.
///
/// [`Investigator::capacity`]: game_core::state::Investigator::capacity
fn seats_only_known_investigators(game: &GameState, cards: &CardRegistry) -> bool {
    game.investigators
        .values()
        .all(|investigator| investigator.capacity(cards).is_some())
}

/// Fold one server message into the client state. Data only — never
/// touches `screen` or `status`. Mirrors the server: a `Rejected` leaves
/// `game`/`outcome` unchanged (the rejection was sender-only).
pub fn reduce(state: &mut ClientState, msg: ServerMessage) {
    match msg {
        ServerMessage::Hello {
            build: _,
            you,
            creator,
            members,
            assigned,
            online,
            prompt,
            state: s,
            outcome,
            log,
            campaign,
        } => {
            let from_page = state.campaign_page.take().is_some();
            state.campaign_introduction_open = false;
            // The event log only grows, so a log that doesn't continue the one
            // held is another game's.
            let same_game = !from_page && log.starts_with(&state.log);
            // Read before this frame's account and assignment replace the ones
            // it was seen under.
            let last_seen = if same_game {
                SetupWait::seen_by(state)
            } else {
                SetupWait::NotWaiting
            };
            state.you = Some(you);
            state.membership = Some(Membership::new(creator, members));
            state.assigned = assigned;
            state.lobby = None;
            if !same_game {
                state.introduction = Introduction::default();
            }
            settle_introduction(state, &s, last_seen);
            state.start_strip = from_page.then(|| start_strip(state, &s));
            state.online = online;
            state.last_submit = None;
            state.toast = None;
            state.abandon_asked = false;
            state.update_dialog = None;
            // A finished game here is the one already being read: a new game
            // has just started.
            state.resolution_open &= live::finished(&s, &outcome).is_some();
            state.game = Some(*s);
            state.outcome = Some(outcome);
            state.prompt = prompt;
            state.last_rejection = None;
            state.log = log;
            state.log_epoch += 1;
            state.game_campaign = Some(campaign);
        }
        ServerMessage::Lobby {
            build: _,
            you,
            view,
            joined,
        } => {
            state.you = Some(you);
            state.lobby = Some(view);
            state.joined |= joined;
        }
        ServerMessage::CampaignPage {
            build: _,
            you,
            view,
            joined,
        } => {
            state.you = Some(you);
            reduce_page(state, view, joined);
        }
        ServerMessage::LobbyRefused {
            reason: LobbyRefusal::DeckRefused { replaces, reason },
        } => {
            state.deck_refusal = Some(DeckRefused { replaces, reason });
        }
        ServerMessage::LobbyRefused { reason } => {
            state.toast = Some(lobby_refusal_text(state.lobby.as_ref(), reason));
        }
        ServerMessage::CampaignPageRefused { reason } => page_refused(state, reason),
        ServerMessage::DeckUpdate { check, answer } => {
            update_dialog::answered(state, check, answer);
        }
        // An answer to a position before the current one is already in this
        // state: a socket attaching can be sent an `Applied` its `Hello`
        // already includes.
        ServerMessage::Applied(Applied { answered, .. }) if answered < state.prompt => {}
        ServerMessage::Applied(applied) => reduce_applied(state, applied),
        ServerMessage::GameAbandoned { by, scenario_id } => {
            reduce_abandoned(state, by, &scenario_id);
        }
        ServerMessage::AbandonRefused { reason } => {
            state.toast = Some(abandon_refusal_text(state, reason));
        }
        ServerMessage::Members(members) => {
            if let Some(membership) = &mut state.membership {
                membership.members = members;
            }
        }
        ServerMessage::Presence(online) => state.online = online,
        ServerMessage::Assigned {
            by,
            investigator,
            assigned,
        } => reduce_assigned(state, by, investigator, assigned),
        ServerMessage::Rejected(refusal) => reduce_refusal(state, refusal),
        // Proof of life only, which the transport counts before reducing.
        ServerMessage::Pong => {}
    }
}

/// Fold an `Applied` into the client state: the game after the answer, and the
/// answer's batch of the event log. The answer that finishes the game opens its
/// resolution, and the one that leaves it awaiting setup opens its introduction.
fn reduce_applied(state: &mut ClientState, applied: Applied) {
    let Applied {
        by,
        what,
        prompt,
        state: game,
        events,
        outcome,
        ..
    } = applied;
    state.resolution_open = live::finished(&game, &outcome).is_some();
    let last_seen = SetupWait::seen_by(state);
    settle_introduction(state, &game, last_seen);
    state.outcome = Some(outcome);
    state.game = Some(*game);
    state.prompt = prompt;
    let header = BatchHeader::Answer { by, what };
    state.log.push(LogBatch { header, events });
    state.abandon_asked &= matches!(state.outcome, Some(EngineOutcome::AwaitingInput { .. }));
}

/// Whom the game this client last saw was waiting for to start setup.
#[derive(Clone, Copy, PartialEq)]
enum SetupWait {
    /// No one: it wasn't awaiting setup, or this client held no such game.
    NotWaiting,
    /// This account, which held the lead.
    ForYou,
    /// Another account.
    ForAnother,
}

impl SetupWait {
    fn seen_by(state: &ClientState) -> Self {
        if state.starts_setup() {
            SetupWait::ForYou
        } else if state.game.as_ref().is_some_and(GameState::awaits_setup) {
            SetupWait::ForAnother
        } else {
            SetupWait::NotWaiting
        }
    }
}

/// Open or close `state`'s copy of the introduction as `game` arrives,
/// `last_seen` being what this client last saw of the same game.
///
/// It opens when the game comes to await setup. Once setup starts it closes for
/// the account that held the lead before and still does, and stays as it was
/// for everyone else: an account given the lead since may be mid-page. An
/// ending closes every copy.
fn settle_introduction(state: &mut ClientState, game: &GameState, last_seen: SetupWait) {
    let awaits = game.awaits_setup();
    if awaits && last_seen == SetupWait::NotWaiting {
        state.introduction.open = true;
    }
    let you_started = !awaits && last_seen == SetupWait::ForYou && state.holds_the_lead(game);
    if game.ending.is_some() || you_started {
        state.introduction.open = false;
    }
}

/// Fold a `CampaignPage`'s `view` into the client state, `joined` if opening
/// it made this account a member. The one that ends the lobby this client held
/// opens the campaign introduction. An open confirmation to abandon the game
/// stays only over the page it was opened on, while that game is still there.
/// The status is still the one before this frame, so any but `Connected` says
/// a new connection sent it.
fn reduce_page(state: &mut ClientState, view: CampaignPageView, joined: bool) {
    let begun = state.lobby.take().is_some();
    state.introduction.open = false;
    state.campaign_introduction_open =
        (state.campaign_introduction_open || begun) && view.so_far.finished.is_empty();
    let unresumable = view.unresumable.is_some();
    // The page's first frame says whether opening it joined: one that ends a
    // lobby doesn't, whatever the lobby's said.
    if state.campaign_page.replace(view).is_none() {
        state.joined = joined;
        state.abandon_asked = false;
    } else {
        state.joined |= joined;
        state.abandon_asked &= unresumable;
    }
    let reconnected = state.status != ConnStatus::Connected;
    update_dialog::page_arrived(state, reconnected);
}

/// Fold a `GameAbandoned` into the client state: `by` abandoned the game of
/// `scenario_id`, and the toast says so to everyone else. The `CampaignPage`
/// after it replaces the screen.
fn reduce_abandoned(state: &mut ClientState, by: AccountId, scenario_id: &ScenarioId) {
    state.abandon_asked = false;
    if state.you != Some(by) {
        state.toast = Some(format!(
            "{} abandoned {}.",
            state.member_name(by),
            names::scenario_name(scenario_id)
        ));
    }
}

/// Fold an `Assigned` into the client state: `by` reassigned `investigator`,
/// leaving `assigned`, which replaces the assignment, and the toast says so.
fn reduce_assigned(
    state: &mut ClientState,
    by: AccountId,
    investigator: InvestigatorId,
    assigned: Assignment,
) {
    let holder = assigned.holder(investigator);
    state.assigned = assigned;
    state.toast = Some(format!(
        "{} gave {} to {}",
        state.member_name(by),
        state.investigator_name(investigator),
        state.holder_name(holder),
    ));
}

/// Fold a `Rejected` into the client state: what the status bar says of it.
fn reduce_refusal(state: &mut ClientState, refusal: Refusal) {
    match refusal {
        // The newer state is already here, or on its way.
        Refusal::StalePrompt => {}
        Refusal::Engine(reason) => state.last_rejection = Some(reason),
        Refusal::Failed => {
            leptos::logging::warn!("the server couldn't save an answer");
            state.last_rejection = Some(SAVE_ERROR.into());
        }
        Refusal::Unrecordable => {
            leptos::logging::error!("the server couldn't record an answer it accepted");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        Refusal::Panicked => {
            leptos::logging::error!("the server's engine panicked applying an answer");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        Refusal::Malformed => {
            leptos::logging::error!("the server couldn't parse a frame this client sent");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        // An answer that crossed the abandon or the finish of its game: the
        // campaign page it left behind arrived first.
        Refusal::NotStarted if state.campaign_page.is_some() => {}
        Refusal::NotStarted => {
            leptos::logging::error!("this client answered with no game being played");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        // A reassignment took the investigator this answer was for: its
        // `Assigned` arrived first, so the prompt has already moved on.
        Refusal::NotYours
            if state
                .last_submit
                .is_some_and(|investigator| !state.holds(investigator)) => {}
        Refusal::NotYours => {
            leptos::logging::error!(
                "this client answered for an investigator its account doesn't hold"
            );
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        // The board offers only the reassignments this account may make.
        Refusal::Reassign(reason) => {
            leptos::logging::error!("this client sent a reassignment the server refused: {reason}");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
    }
}

/// Why `refusal`, a lobby command's that is not possible now, is so.
///
/// In words that name members from `lobby`: what a toast says of it, and the
/// line under a disabled control. `None` for a refusal of the other kind,
/// whose control a client leaves out, and for a store failure, which says
/// nothing of the lobby.
#[must_use]
pub fn not_now_reason(lobby: Option<&LobbyView>, refusal: &LobbyRefusal) -> Option<String> {
    let name = |investigator: &CardCode| names::card_name(&cards::REGISTRY, investigator);
    Some(match refusal {
        LobbyRefusal::Taken { investigator, by } => {
            let holder = lobby
                .and_then(|lobby| lobby.membership.member_name(*by))
                .unwrap_or("another member");
            format!("{} was just taken by {holder}.", name(investigator))
        }
        LobbyRefusal::LobbyFull => {
            format!("The lobby is full: {MAX_PICKS} investigators are picked.")
        }
        LobbyRefusal::NoPicks => "Nobody has picked an investigator yet.".into(),
        LobbyRefusal::NotReady { investigators } => not_ready_lines(investigators, |investigator| {
            let lobby = lobby?;
            let pick = lobby
                .picks
                .iter()
                .find(|pick| pick.investigator == *investigator)?;
            lobby.membership.member_name(pick.account)
        })
        .join(" "),
        LobbyRefusal::WeaknessPoolShortfall(PoolShortfall { needed, available }) => format!(
            "The weakness pool has too few cards: {needed} random basic weaknesses needed, {available} left."
        ),
        LobbyRefusal::Begun => "The campaign has begun, so its investigators can't change.".into(),
        // A Remove that crossed the member's own Leave.
        LobbyRefusal::NotAMember => "That member has already left.".into(),
        // A refused deck is shown under its box.
        LobbyRefusal::DeckRefused { .. }
        | LobbyRefusal::Failed
        | LobbyRefusal::NotYourPick { .. }
        | LobbyRefusal::NotCreator
        | LobbyRefusal::CreatorStays
        | LobbyRefusal::SenderNotAMember => return None,
    })
}

/// One line per investigator of `investigators` saying they aren't ready,
/// naming their holder as `holder` gives them: "Daisy Walker isn't ready
/// (Sam)." A line for each, so a checklist can list them.
fn not_ready_lines<'a>(
    investigators: &[CardCode],
    holder: impl Fn(&CardCode) -> Option<&'a str>,
) -> Vec<String> {
    investigators
        .iter()
        .map(|investigator| {
            let name = names::card_name(&cards::REGISTRY, investigator);
            match holder(investigator) {
                Some(holder) => format!("{name} isn't ready ({holder})."),
                None => format!("{name} isn't ready."),
            }
        })
        .collect()
}

/// What Begin campaign waits for in `lobby`, one line each, as its checklist
/// lists them: [`permission::begin_waits`], with a line per investigator not
/// ready. Empty once it can be pressed.
#[must_use]
pub fn begin_checklist(lobby: &LobbyView) -> Vec<String> {
    permission::begin_waits(&lobby.picks)
        .iter()
        .flat_map(|wait| match wait {
            LobbyRefusal::NotReady { investigators } => {
                not_ready_lines(investigators, |investigator| {
                    let pick = lobby
                        .picks
                        .iter()
                        .find(|pick| pick.investigator == *investigator)?;
                    lobby.membership.member_name(pick.account)
                })
            }
            wait => not_now_reason(Some(lobby), wait).into_iter().collect(),
        })
        .collect()
}

/// What Start waits for on `page`, one line each, as its checklist lists
/// them.
///
/// It is [`permission::start_waits`], with a line per investigator not ready,
/// and empty once Start can be pressed or the campaign has ended.
#[must_use]
pub fn start_checklist(page: &CampaignPageView) -> Vec<String> {
    let Some(next) = page.next() else {
        return Vec::new();
    };
    permission::start_waits(&page.investigators, &page.offers, next.built)
        .iter()
        .flat_map(|wait| match wait {
            CampaignPageRefusal::NotReady { investigators } => {
                not_ready_lines(investigators, |investigator| {
                    page_holder(page, investigator)
                })
            }
            wait => page_not_now_reason(Some(page), wait).into_iter().collect(),
        })
        .collect()
}

/// The checklist's line for the unanswered offer of `card` on `page`.
///
/// It names who answers the offer: the holder of `investigator`, whom it
/// names, or the creator for an offer naming nobody. A holder who has left
/// can't answer, so the line says so: handing the investigator to a member
/// lets them.
#[must_use]
pub fn offer_unanswered_line(
    page: &CampaignPageView,
    card: &CardCode,
    investigator: Option<&CardCode>,
) -> String {
    let answerer = match investigator {
        Some(investigator) => page_holder(page, investigator).unwrap_or("holder has left"),
        None => page
            .membership
            .member_name(page.membership.creator)
            .unwrap_or_default(),
    };
    format!(
        "{}'s offer is unanswered ({answerer}).",
        names::card_name(&cards::REGISTRY, card)
    )
}

/// The display name of the holder of `page`'s `investigator`.
fn page_holder<'a>(page: &'a CampaignPageView, investigator: &CardCode) -> Option<&'a str> {
    let seated = page.investigator(investigator)?;
    page.membership.member_name(seated.holder)
}

/// A deck an import box sent that wasn't imported: which box, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckRefused {
    /// The pick whose replace box sent it, or `None` for the box that picks a
    /// new investigator.
    pub replaces: Option<CardCode>,
    /// Why.
    pub reason: DeckRefusal,
}

/// What an import box says under itself of a deck refused for `reason`.
///
/// A sentence, then, for a deck holding cards that can't be played, each of
/// them with its count, by name and any level above 0, or by code for a card
/// the corpus doesn't hold.
#[must_use]
pub fn deck_refusal_text(reason: &DeckRefusal) -> (String, Vec<String>) {
    let name = |investigator: &CardCode| names::card_name(&cards::REGISTRY, investigator);
    let sentence = match reason {
        DeckRefusal::NotALink => {
            "That isn't a link to an arkham.build deck. Paste the address of the deck's page, \
             or the JSON its Export JSON saves."
                .to_string()
        }
        DeckRefusal::NotADeck => "That isn't an arkham.build deck.".to_string(),
        DeckRefusal::NotFound => "arkham.build has no deck at that link: either it doesn't \
             exist, or it isn't saved to an arkham.build account. If the deck's page says it is \
             stored on this device, press Upload there, then try again."
            .to_string(),
        DeckRefusal::Unreachable {
            status: Some(status),
        } => {
            format!("arkham.build couldn't be reached (status {status}), try again.")
        }
        DeckRefusal::Unreachable { status: None } => {
            "arkham.build couldn't be reached (it timed out), try again.".to_string()
        }
        DeckRefusal::Import(ImportRefusal::Parallel { investigator }) => format!(
            "This deck plays a parallel investigator ({}), which Eldritch can't play yet.",
            name(investigator)
        ),
        DeckRefusal::OtherInvestigator { investigator } => format!(
            "This deck is for {}. To play them, import it as a new investigator.",
            name(investigator)
        ),
        DeckRefusal::Import(ImportRefusal::Unplayable { .. }) => {
            "Eldritch can't play every card in this deck yet. Swap these out:".to_string()
        }
    };
    let cards = match reason {
        DeckRefusal::Import(ImportRefusal::Unplayable { cards }) => cards
            .iter()
            .map(|card| {
                let name = card.name.clone().unwrap_or_else(|| card.code.to_string());
                let name = names::with_level(&cards::REGISTRY, &card.code, name);
                format!("{}× {name}", card.count)
            })
            .collect(),
        _ => Vec::new(),
    };
    (sentence, cards)
}

/// What the toast says of a `LobbyRefused` for `reason`, naming members from
/// `lobby`, the lobby the refused command was sent to.
fn lobby_refusal_text(lobby: Option<&LobbyView>, reason: LobbyRefusal) -> String {
    if let Some(text) = not_now_reason(lobby, &reason) {
        return text;
    }
    match reason {
        LobbyRefusal::Failed => {
            leptos::logging::warn!("the server couldn't save a lobby change");
            SAVE_ERROR.into()
        }
        // A command that crossed this account's removal: the socket closes
        // with it.
        LobbyRefusal::SenderNotAMember => crate::url::NO_LONGER_A_MEMBER.into(),
        // The lobby offers a control only where `permission::check` allows its
        // command, or refuses it as not possible now, and offers only the
        // pool's investigators.
        reason => {
            leptos::logging::error!(
                "this client sent a lobby command it isn't offered: {reason:?}"
            );
            CLIENT_BUG.into()
        }
    }
}

/// Why `refusal`, of a campaign page command not possible now, is so.
///
/// In words that name members and the next scenario from `page`: what a toast
/// says of it, and the title of a disabled control. `None` for a refusal of
/// the other kind, whose control a client leaves out, and for a store failure,
/// which says nothing of the page.
#[must_use]
pub fn page_not_now_reason(
    page: Option<&CampaignPageView>,
    refusal: &CampaignPageRefusal,
) -> Option<String> {
    let name = |investigator: &CardCode| names::card_name(&cards::REGISTRY, investigator);
    Some(match refusal {
        CampaignPageRefusal::NotReady { investigators } => {
            not_ready_lines(investigators, |investigator| {
                page_holder(page?, investigator)
            })
            .join(" ")
        }
        CampaignPageRefusal::OfferUnanswered { card, investigator } => match page {
            Some(page) => offer_unanswered_line(page, card, investigator.as_ref()),
            None => format!("{}'s offer is unanswered.", name(card)),
        },
        CampaignPageRefusal::NoSuchOffer { .. } => "That offer isn't asked any more.".into(),
        CampaignPageRefusal::NotOffered { investigator } => {
            format!("The offer isn't to {}.", name(investigator))
        }
        CampaignPageRefusal::NotBuilt => match page.and_then(CampaignPageView::next) {
            Some(next) => format!("{} isn't built yet.", names::scenario_name(&next.scenario)),
            None => "The next scenario isn't built yet.".into(),
        },
        CampaignPageRefusal::NoNeighbour { investigator } => format!(
            "{} is already at that end of the seating.",
            name(investigator)
        ),
        CampaignPageRefusal::NobodyPlaying => "Nobody is playing.".into(),
        CampaignPageRefusal::NotUsed { investigator } => {
            format!("{} hasn't played a scenario yet.", name(investigator))
        }
        CampaignPageRefusal::Killed { investigator } => {
            format!("{} was killed.", name(investigator))
        }
        CampaignPageRefusal::Insane { investigator } => {
            format!("{} went insane.", name(investigator))
        }
        CampaignPageRefusal::SittingOut { investigator } => {
            format!("{} is sitting out.", name(investigator))
        }
        CampaignPageRefusal::AlreadyPlaying { investigator } => {
            format!("{} is already playing.", name(investigator))
        }
        CampaignPageRefusal::HolderLeft { investigator } => {
            format!("{}'s holder has left the campaign.", name(investigator))
        }
        CampaignPageRefusal::Full => "Four investigators are playing already.".into(),
        CampaignPageRefusal::Used { investigator } => format!(
            "{} has played in this campaign already, so can't be added again.",
            name(investigator)
        ),
        CampaignPageRefusal::Taken { investigator, by } => {
            let holder = page
                .and_then(|page| page.membership.member_name(*by))
                .unwrap_or("another member");
            format!("{} is in the campaign already, held by {holder}.", name(investigator))
        }
        CampaignPageRefusal::WeaknessPoolShortfall(PoolShortfall { needed, available }) => format!(
            "The weakness pool has too few cards: {needed} random basic weakness needed, {available} left."
        ),
        CampaignPageRefusal::NotAMember => "That member has already left.".into(),
        CampaignPageRefusal::AlreadyHolds { investigator } => {
            format!("{} is theirs already.", name(investigator))
        }
        CampaignPageRefusal::Seating(reason) => format!("The game couldn't start: {reason}"),
        CampaignPageRefusal::Started => "The game has started.".into(),
        CampaignPageRefusal::Ended => "The campaign has ended.".into(),
        CampaignPageRefusal::NotStartedYet => "No scenario has been played yet.".into(),
        CampaignPageRefusal::CheckAgain => "Check the deck again before using it.".into(),
        // A refused deck is shown where it was pasted. The page offers only its
        // own investigators, and only once begun, and hands the creator's
        // role only to another member.
        CampaignPageRefusal::DeckRefused(_)
        | CampaignPageRefusal::AlreadyCreator
        | CampaignPageRefusal::CreatorStays
        | CampaignPageRefusal::NotSeated { .. }
        | CampaignPageRefusal::NotBegun
        | CampaignPageRefusal::Failed
        | CampaignPageRefusal::NotCreator
        | CampaignPageRefusal::NotHolder { .. }
        | CampaignPageRefusal::SenderNotAMember => return None,
    })
}

/// Fold a `CampaignPageRefused` for `reason` into `state`: a refused deck under
/// the add box that sent it, and anything else in the toast.
fn page_refused(state: &mut ClientState, reason: CampaignPageRefusal) {
    match reason {
        CampaignPageRefusal::DeckRefused(reason) => {
            state.deck_refusal = Some(DeckRefused {
                replaces: None,
                reason,
            });
        }
        reason => state.toast = Some(page_refusal_text(state.campaign_page.as_ref(), reason)),
    }
}

/// What the update dialog says of a check or a confirm refused for `reason`: as
/// [`deck_refusal_text`] for a deck, and otherwise as the toast says it, naming
/// members from `page`.
pub(crate) fn update_refusal_text(
    page: Option<&CampaignPageView>,
    reason: CampaignPageRefusal,
) -> (String, Vec<String>) {
    match reason {
        CampaignPageRefusal::DeckRefused(reason) => deck_refusal_text(&reason),
        reason => (page_refusal_text(page, reason), Vec::new()),
    }
}

/// What the toast says of a `CampaignPageRefused` for `reason`, naming
/// members from `page`, the page the refused command was sent to.
fn page_refusal_text(page: Option<&CampaignPageView>, reason: CampaignPageRefusal) -> String {
    if let Some(text) = page_not_now_reason(page, &reason) {
        return text;
    }
    match reason {
        CampaignPageRefusal::Failed => {
            leptos::logging::warn!("the server couldn't save a campaign page change");
            SAVE_ERROR.into()
        }
        CampaignPageRefusal::SenderNotAMember => crate::url::NO_LONGER_A_MEMBER.into(),
        // The page offers a control only where `permission::check` allows its
        // command, or refuses it as not possible now.
        reason => {
            leptos::logging::error!(
                "this client sent a campaign page command it isn't offered: {reason:?}"
            );
            CLIENT_BUG.into()
        }
    }
}

/// What the toast says of an `AbandonRefused` for `reason`, received at
/// `state`.
fn abandon_refusal_text(state: &ClientState, reason: AbandonRefusal) -> String {
    match reason {
        // The answer that finished the game landed first, and its `Applied`
        // arrived before this.
        AbandonRefusal::NoUnfinishedGame if state.finished_on_the_board().is_some() => {
            "The game had already finished, so nothing was deleted."
        }
        // Another tab of this account's abandoned it first.
        AbandonRefusal::NoUnfinishedGame => "The game had already been abandoned.",
        AbandonRefusal::CampaignUnreadable => {
            "This server version can't read the campaign the game would go back to, so nothing \
             was deleted."
        }
        AbandonRefusal::Failed => {
            leptos::logging::warn!("the server couldn't abandon a game");
            "Couldn't abandon the game, try again."
        }
        AbandonRefusal::SenderNotAMember => crate::url::NO_LONGER_A_MEMBER,
        // Abandon is offered only where `permission::check` allows it.
        AbandonRefusal::NotCreator => {
            leptos::logging::error!("this client abandoned a game its account didn't create");
            CLIENT_BUG
        }
    }
    .to_owned()
}

/// `what` as the log prints it to a reader who `sees_hidden` cards or
/// doesn't. Unseen, a hidden pick reads "a card", and a hidden multi-pick
/// counts its cards, e.g. "Mulligan 2 cards".
fn printed(what: &Answered, sees_hidden: bool) -> String {
    match what {
        Answered::Pick { hidden: true, .. } if !sees_hidden => "a card".into(),
        Answered::Pick { label, .. } => label.clone(),
        Answered::PickMultiple {
            picking,
            labels,
            hidden,
        } => {
            let names = if *hidden && !sees_hidden {
                match labels.len() {
                    1 => "1 card".into(),
                    n => format!("{n} cards"),
                }
            } else {
                labels.join(", ")
            };
            match (picking, labels.is_empty()) {
                (MultiPick::Commit, true) => "Commit no cards".into(),
                (MultiPick::Mulligan, true) => "Keep opening hand".into(),
                (MultiPick::Commit, false) => format!("Commit {names}"),
                (MultiPick::Mulligan, false) => format!("Mulligan {names}"),
                // Never empty: the engine asks for exactly the excess,
                // which is at least one card.
                (MultiPick::HandSizeDiscard, _) => format!("Discard {names}"),
                (MultiPick::Unrecognised, true) => "Pick no cards".into(),
                (MultiPick::Unrecognised, false) => format!("Pick {names}"),
            }
        }
        Answered::Assign { shares } => {
            let shares: Vec<_> = shares
                .iter()
                .map(|share| format!("{} to {}", share.amount, share.label))
                .collect();
            format!("Assign {}", shares.join(", "))
        }
        Answered::Pass => "Pass".into(),
        Answered::DrawEncounterCard => "Draw encounter card".into(),
        Answered::Confirm => "Confirm".into(),
    }
}

/// One event as the event log prints it ([`ClientState::log_line`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogLine {
    /// A skill test's outcome.
    SkillTest(SkillLine),
    /// Any other event, to be drawn as it is. It is no card text: a list in an
    /// event's `Debug` form prints in square brackets, which card text would
    /// read as a symbol token.
    Text(String),
}

impl ClientState {
    /// `header` as this account's event log prints it: "Start", or who
    /// answered then what they answered, e.g. "Agnes Baker: Fight: Ghoul
    /// Priest".
    ///
    /// A hidden pick names its card, and a mulligan the cards it set aside,
    /// only when this account holds the investigator who answered. Otherwise
    /// a hidden pick reads "a card", and a mulligan counts its cards, e.g.
    /// "Mulligan 2 cards": the other accounts see that hand face down.
    #[must_use]
    pub fn log_header(&self, header: &BatchHeader) -> String {
        match header {
            BatchHeader::Start => "Start".into(),
            BatchHeader::Answer { by, what } => format!(
                "{}: {}",
                self.investigator_name(*by),
                printed(what, self.holds(*by))
            ),
        }
    }

    /// `event` as this account's event log prints it. A skill test's outcome
    /// reads, e.g., "Roland Banks — `[combat]` total 3 vs difficulty 2,
    /// succeeded by 1", with the skill as its icon. Every other event is its
    /// `Debug` form, with the code of a card searched into the hand of an
    /// investigator this account doesn't hold masked as `<hidden>`, and so too
    /// a weakness set aside from such an investigator's opening hand, which
    /// goes back into their deck unseen.
    #[must_use]
    pub fn log_line(&self, event: &Event) -> LogLine {
        if let Some(line) = self.test_outcome_line(event) {
            return LogLine::SkillTest(line);
        }
        let line = format!("{event:?}");
        LogLine::Text(match event {
            Event::CardSearchedToHand { investigator, code }
            | Event::WeaknessSetAside { investigator, code }
                if !self.holds(*investigator) =>
            {
                line.replace(&format!("{code:?}"), "<hidden>")
            }
            _ => line,
        })
    }

    /// The event log's line for a skill test's outcome: who performed it, the
    /// skill's icon, the two numbers ST.6 compared and how it came out. `None` for
    /// any other event.
    fn test_outcome_line(&self, event: &Event) -> Option<SkillLine> {
        let (Event::SkillTestSucceeded {
            investigator,
            skill,
            total,
            difficulty,
            ..
        }
        | Event::SkillTestFailed {
            investigator,
            skill,
            total,
            difficulty,
            ..
        }) = event
        else {
            return None;
        };
        Some(SkillLine::new(
            format!("{} — ", self.investigator_name(*investigator)),
            *skill,
            format!(
                " total {total} vs difficulty {difficulty}, {}",
                names::outcome_words(event)?
            ),
        ))
    }
}

/// The store, as the components read and write it: the context's
/// `RwSignal<ClientState>`, without a whole-state `get`.
///
/// A reader takes what it needs inside [`with`](Self::with), so its cost
/// stays independent of the event log's length, and a `Memo` over that
/// projection keeps it from re-rendering when the value hasn't changed.
#[derive(Debug, Clone, Copy)]
pub struct Store(RwSignal<ClientState>);

impl From<RwSignal<ClientState>> for Store {
    fn from(signal: RwSignal<ClientState>) -> Self {
        Self(signal)
    }
}

impl Store {
    /// Read the state through `f`, tracked.
    pub fn with<U>(self, f: impl FnOnce(&ClientState) -> U) -> U {
        self.0.with(f)
    }

    /// Read the state through `f`, untracked.
    pub fn with_untracked<U>(self, f: impl FnOnce(&ClientState) -> U) -> U {
        self.0.with_untracked(f)
    }

    /// Change the state through `f`, notifying every reader.
    pub fn update(self, f: impl FnOnce(&mut ClientState)) {
        self.0.update(f);
    }

    /// Change the state through `f`, notifying no reader.
    pub fn update_untracked(self, f: impl FnOnce(&mut ClientState)) {
        self.0.update_untracked(f);
    }

    /// [`update`](Self::update), or `None` if the store has been disposed.
    pub fn try_update<U>(self, f: impl FnOnce(&mut ClientState) -> U) -> Option<U> {
        self.0.try_update(f)
    }
}

/// Provide a fresh store signal into context and return the store over it.
pub fn provide_store() -> Store {
    let signal = RwSignal::new(ClientState::default());
    provide_context(signal);
    Store(signal)
}

/// The store over the context's signal.
///
/// # Panics
///
/// Panics if no store signal is in context — a programmer error (every view
/// lives under [`provide_store`]).
pub fn use_store() -> Store {
    Store(use_context::<RwSignal<ClientState>>().expect("store signal provided at App root"))
}

#[cfg(test)]
mod tests;

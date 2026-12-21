//! Campaign lifecycle HTTP: create a campaign, list the signed-in account's
//! campaigns, and delete one.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use protocol::campaign_page::CampaignInvestigator;
use protocol::lobby::Member;
use protocol::membership::Membership;
use protocol::{
    AccountId, CampaignEntry, CampaignEntryState, CampaignId, CreateCampaignRequest,
    CreateCampaignResponse, EntryInvestigator, ListedCampaign, UnresumableCause,
    UnresumableSummary,
};
use serde_json::Value;

use crate::auth::SignedInAccount;
use crate::campaign::RowStage;
use crate::room::DeleteError;
use crate::rooms::LoadFailure;
use crate::session::UnresumableReason;
use crate::store::{self, StartedGame};
use crate::{auth, campaign, db, id, AppState};

/// `POST /campaigns`: create a campaign of one the server knows, in its lobby,
/// with the signed-in account as its creator and first member, and return its
/// id. Nothing is seated until the creator presses Begin campaign in the
/// lobby.
///
/// `201 Created` with the `campaign_id` on success; `401 Unauthorized` when
/// not signed in, whatever the body; `400 Bad Request` for a campaign the
/// server doesn't know; `500` on a persistence failure.
pub(crate) async fn create_campaign(
    State(state): State<AppState>,
    account: SignedInAccount,
    Json(request): Json<CreateCampaignRequest>,
) -> Result<(StatusCode, Json<CreateCampaignResponse>), StatusCode> {
    let Some(campaign) = state.campaigns.find(&request.campaign) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let campaign_id = id::random_campaign_id();
    campaign::create(
        &state.db,
        &campaign_id,
        &campaign,
        account.id,
        db::unix_millis(),
    )
    .await
    .map_err(|error| {
        tracing::error!(
            campaign_id = campaign_id.as_str(),
            %error,
            "refusing to create a campaign: it couldn't be stored",
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok((
        StatusCode::CREATED,
        Json(CreateCampaignResponse { campaign_id }),
    ))
}

/// `GET /campaigns`: the "Your campaigns" listing, one [`CampaignEntry`] per
/// campaign the signed-in account is a member of, in no particular order.
///
/// A campaign in its lobby or on its campaign page is listed from its rows,
/// and one this build can't read as unresumable. One with a current game is
/// loaded through the room registry, as a socket's attach loads it, and
/// summarised from the live game: nothing derived from its state is stored
/// (ADR 0022). A loaded room stays for its usual idle grace. A game this
/// build can't replay is listed as unresumable, with the reason its room
/// holds and what its stored rows still say; a campaign that fails to load,
/// such as on a database error, is left out and logged, and the next listing
/// tries again.
///
/// `200 OK` with the entries; `401 Unauthorized` when not signed in; `500` on
/// a persistence failure.
pub(crate) async fn list_campaigns(
    State(state): State<AppState>,
    account: SignedInAccount,
) -> Result<Json<Vec<CampaignEntry>>, StatusCode> {
    let without_a_game = campaign::without_a_game_of(&state.db, account.id)
        .await
        .map_err(|error| auth::internal_error("listing campaigns", &error))?;
    let mut entries = Vec::new();
    for (campaign_id, row) in without_a_game {
        let found = row.find_campaign(state.campaigns);
        let (mut entry, unreadable) = match row.stage() {
            RowStage::CampaignPage(record) => {
                let page = match found {
                    Ok(campaign) => campaign::read_page(
                        &state.db,
                        &campaign_id,
                        &campaign,
                        state.registries,
                        row.creator,
                        record,
                    )
                    .await
                    .map_err(|error| auth::internal_error("reading a campaign page", &error))?,
                    Err(reason) => Err(reason),
                };
                let (view, unreadable) = match page {
                    Ok(page) => (page.view(), None),
                    Err(reason) => {
                        let unknown = ScenarioId::new(UNKNOWN_SCENARIO);
                        let view = campaign::page_view(
                            &state.db,
                            &campaign_id,
                            unknown,
                            state.registries.scenarios,
                            row.creator,
                        )
                        .await
                        .map_err(|error| auth::internal_error("reading a campaign page", &error))?;
                        (view, Some(reason))
                    }
                };
                let entry = CampaignEntry::of_campaign_page(campaign_id, &view, row.created_at);
                (entry, unreadable)
            }
            RowStage::Lobby => {
                let scenario = found.and_then(|campaign| campaign::first_scenario(&campaign));
                let (scenario_id, unreadable) = match scenario {
                    Ok(scenario_id) => (scenario_id, None),
                    Err(reason) => (ScenarioId::new(UNKNOWN_SCENARIO), Some(reason)),
                };
                let lobby = campaign::lobby(&state.db, &campaign_id, scenario_id, row.creator)
                    .await
                    .map_err(|error| auth::internal_error("reading a lobby", &error))?;
                let entry = CampaignEntry::of_lobby(campaign_id, &lobby.view(), row.created_at);
                (entry, unreadable)
            }
            RowStage::Game(_) => {
                unreachable!("list_campaigns: a campaign without a game has no current game")
            }
        };
        // A campaign its players ended lists as ended whatever comes next in
        // its sequence, since it takes no command either way.
        let ended_by_players = row.ended_at.is_some();
        if let Some(reason) = unreadable.filter(|reason| {
            !(ended_by_players && matches!(reason, UnresumableReason::NoNextScenario { .. }))
        }) {
            entry.state = CampaignEntryState::Unresumable(UnresumableSummary {
                reason: reason.cause(),
                logged_answers: 0,
                created_build: None,
                server_build: protocol::build_id().to_owned(),
            });
        }
        entries.push(entry);
    }
    for game in store::started_games_of(&state.db, account.id)
        .await
        .map_err(|error| auth::internal_error("listing started games", &error))?
    {
        if let Some(entry) = started_entry(&state, account.id, game).await? {
            entries.push(entry);
        }
    }
    Ok(Json(entries))
}

/// `DELETE /campaigns/{campaign_id}`: the creator deletes the campaign, at
/// any stage, and every row stored under it.
///
/// The campaign is got through the room registry, as a socket gets it, whether
/// its game can be resumed or not. Its room is deleted under its lock, which
/// closes every connection to it, and is then evicted, so a later connection
/// finds no campaign.
///
/// `204 No Content` on success; `401 Unauthorized` when not signed in; `403
/// Forbidden` for any account but the creator, deleting nothing; `404 Not
/// Found` for no such campaign; `500` on a persistence failure.
pub(crate) async fn delete_campaign(
    State(state): State<AppState>,
    account: SignedInAccount,
    Path(campaign_id): Path<CampaignId>,
) -> StatusCode {
    let deleted = match state.rooms.get_or_load(&campaign_id).await {
        Ok(connection) => {
            let deleted = connection
                .room()
                .delete(account.id)
                .await
                .map_err(|error| match error {
                    DeleteError::NotCreator => StatusCode::FORBIDDEN,
                    DeleteError::Deleted => StatusCode::NOT_FOUND,
                    DeleteError::Db(error) => auth::internal_error("deleting a campaign", &error),
                });
            if deleted.is_ok() {
                state.rooms.forget(&campaign_id);
            }
            deleted
        }
        Err(LoadFailure::NotFound) => Err(StatusCode::NOT_FOUND),
        Err(LoadFailure::Failed(err)) => {
            tracing::error!(
                campaign_id = campaign_id.as_str(),
                error = %err,
                "refusing to delete: this campaign failed to load",
            );
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    };
    match deleted {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(status) => status,
    }
}

/// The entry `account` is shown for the started game `game`, loaded through
/// the room registry: live, or unresumable with the reason its room holds;
/// `None` if it is neither.
///
/// # Errors
///
/// `500` if its campaign's members or holders can't be read.
async fn started_entry(
    state: &AppState,
    account: AccountId,
    game: StartedGame,
) -> Result<Option<CampaignEntry>, StatusCode> {
    let connection = match state.rooms.get_or_load(&game.campaign_id).await {
        Ok(connection) => connection,
        // Gone since the query above.
        Err(LoadFailure::NotFound) => return Ok(None),
        Err(LoadFailure::Failed(err)) => {
            tracing::error!(
                campaign_id = game.campaign_id.as_str(),
                game_id = game.game_id.as_str(),
                error = %err,
                "leaving a campaign out of the listing: it failed to load",
            );
            return Ok(None);
        }
    };
    let members = campaign::named_members(&state.db, &game.campaign_id)
        .await
        .map_err(|error| auth::internal_error("reading a campaign's members", &error))?;
    let inputs = ListedInputs::read(&game.inputs);
    let entry = connection
        .room()
        .current_game(|live| {
            let listed = listed(&game, inputs.scenario_id.clone(), members.clone());
            CampaignEntry::of_live(listed, live, account)
        })
        .await;
    match entry {
        Some(Ok(entry)) => Ok(Some(entry)),
        Some(Err(cause)) => unresumable_entry(state, game, inputs, members, cause)
            .await
            .map(Some),
        None => Ok(None),
    }
}

/// The entry for the started game `game`, with its `inputs` and its campaign's
/// `members`, which this build can't replay for `cause`. Its investigators
/// come from its stored inputs, each with the holder its campaign stores for
/// it, so the row reads like any other.
///
/// # Errors
///
/// `500` if its campaign's investigators can't be read.
async fn unresumable_entry(
    state: &AppState,
    game: StartedGame,
    inputs: ListedInputs,
    members: Vec<Member>,
    cause: UnresumableCause,
) -> Result<CampaignEntry, StatusCode> {
    let campaign_investigators = campaign::investigators(&state.db, &game.campaign_id)
        .await
        .map_err(|error| auth::internal_error("reading a campaign's investigators", &error))?;
    let investigators = inputs.investigators(&campaign_investigators);
    let summary = UnresumableSummary {
        reason: cause,
        logged_answers: game.logged_answers,
        created_build: Some(game.created_build.clone()),
        server_build: protocol::build_id().to_owned(),
    };
    Ok(CampaignEntry::of_unresumable(
        listed(&game, inputs.scenario_id, members),
        investigators,
        summary,
    ))
}

/// The started game `game` of `scenario_id` as its entry lists it, with its
/// `members`.
fn listed(game: &StartedGame, scenario_id: ScenarioId, members: Vec<Member>) -> ListedCampaign {
    ListedCampaign {
        campaign_id: game.campaign_id.clone(),
        scenario_id,
        membership: Membership::new(game.creator, members),
        last_activity: game.last_activity,
    }
}

/// The scenario id listed for a game whose inputs name none. The client shows
/// an id it doesn't know as it stands, so it reads as words.
const UNKNOWN_SCENARIO: &str = "unknown scenario";

/// What "Your campaigns" shows of a started game's creation inputs.
///
/// Read leniently, since an unresumable game may be stored in another shape:
/// each part is read on its own, so one that is missing or of another shape
/// doesn't hide the rest.
struct ListedInputs {
    /// The scenario, or [`UNKNOWN_SCENARIO`].
    scenario_id: ScenarioId,
    /// Each roster entry's investigator, in seating order. Empty if the roster
    /// isn't an array of entries each naming one.
    investigators: Vec<CardCode>,
    /// The roster index of the lead investigator.
    lead: Option<u64>,
}

impl ListedInputs {
    /// Read the stored `inputs` JSON.
    fn read(inputs: &str) -> Self {
        // Text that isn't JSON reads as `null`, which holds no part.
        let inputs: Value = serde_json::from_str(inputs).unwrap_or_default();
        let scenario_id = inputs
            .get("scenario_id")
            .and_then(Value::as_str)
            .unwrap_or(UNKNOWN_SCENARIO);
        let investigators: Option<Vec<CardCode>> = inputs
            .get("roster")
            .and_then(Value::as_array)
            .and_then(|entries| {
                entries
                    .iter()
                    .map(|entry| entry.get("investigator")?.as_str().map(CardCode::new))
                    .collect()
            });
        Self {
            scenario_id: ScenarioId::new(scenario_id),
            investigators: investigators.unwrap_or_default(),
            lead: inputs.get("lead").and_then(Value::as_u64),
        }
    }

    /// The investigators as an entry lists them, each held by the holder of
    /// the campaign's investigator among `campaign` with its card code
    /// ([`campaign::holder_of`]).
    fn investigators(&self, campaign: &[CampaignInvestigator]) -> Vec<EntryInvestigator> {
        (0..)
            .zip(&self.investigators)
            .map(|(index, code)| EntryInvestigator {
                investigator: code.clone(),
                holder: campaign::holder_of(campaign, code),
                lead: self.lead == Some(index),
            })
            .collect()
    }
}

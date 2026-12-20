//! Campaign lifecycle HTTP: create a campaign, list the signed-in account's
//! campaigns, and delete one.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use protocol::lobby::Member;
use protocol::{
    AccountId, CampaignId, CreateCampaignRequest, CreateCampaignResponse, EntryInvestigator,
    GameEntry, ListedGame, UnresumableSummary,
};
use serde_json::Value;

use crate::auth::SignedInAccount;
use crate::room::{DeleteError, RoomGame};
use crate::rooms::LoadFailure;
use crate::session::{SessionError, UnresumableReason};
use crate::store::{self, StartedGame};
use crate::{auth, campaign, db, id, AppState};

/// `POST /campaigns`: create a campaign of one the server knows, in its lobby,
/// with the signed-in account as its creator and first member, and return its
/// id. Nothing is seated until the creator presses Start in the lobby.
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

/// `GET /campaigns`: the "Your campaigns" listing, one [`GameEntry`] per
/// campaign the signed-in account is a member of, in no particular order.
///
/// A campaign in its lobby is listed from its rows. One with a current game is
/// loaded through the room registry, as a socket's attach loads it, and
/// summarised from the live game: nothing derived from its state is stored
/// (ADR 0022). A loaded room stays for its usual idle grace. A game this
/// build can't replay is listed as unresumable, from its stored rows; a
/// campaign that fails to load for another reason, such as a database error,
/// is left out and logged, and the next listing tries again.
///
/// `200 OK` with the entries; `401 Unauthorized` when not signed in; `500` on
/// a persistence failure.
pub(crate) async fn list_campaigns(
    State(state): State<AppState>,
    account: SignedInAccount,
) -> Result<Json<Vec<GameEntry>>, StatusCode> {
    let lobbies = campaign::lobbies_of(&state.db, account.id)
        .await
        .map_err(|error| auth::internal_error("listing lobbies", &error))?;
    let mut entries = Vec::new();
    for (campaign_id, row) in lobbies {
        let Some(campaign) = state.campaigns.find(&row.campaign) else {
            tracing::error!(
                campaign_id = campaign_id.as_str(),
                campaign = row.campaign,
                "leaving a campaign out of the listing: this build doesn't know it",
            );
            continue;
        };
        let lobby = campaign::lobby(
            &state.db,
            &campaign_id,
            campaign::first_scenario(&campaign),
            row.creator,
        )
        .await
        .map_err(|error| auth::internal_error("reading a lobby", &error))?;
        entries.push(GameEntry::of_lobby(
            campaign_id,
            &lobby.view(),
            row.created_at,
        ));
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

/// `DELETE /campaigns/{campaign_id}`: the creator deletes the campaign, in
/// its lobby or with a game, and every row stored under it.
///
/// The campaign is got through the room registry, as a socket gets it. A room
/// is deleted under its lock, which closes every connection to it, and is
/// then evicted. A campaign whose game is unresumable has no room: its rows
/// are deleted through the registry, which holds the campaign's place while
/// they go, so a connection arriving meanwhile waits for the delete. Either
/// way, a later connection finds no campaign. The creator is read from the
/// lobby, the live game, or for an unresumable game the campaign's row.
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
        Err(LoadFailure::Failed(err)) if matches!(*err, SessionError::Unresumable { .. }) => {
            state
                .rooms
                .delete_with(
                    &campaign_id,
                    delete_unresumable(&state, &campaign_id, account.id),
                )
                .await
        }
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

/// Delete the rows of the campaign `campaign_id`, whose game is
/// unresumable, if `account` created it, as the campaign's row says.
///
/// # Errors
///
/// `403` for any other account, `404` if the rows are gone, `500` on a
/// persistence failure.
async fn delete_unresumable(
    state: &AppState,
    campaign_id: &CampaignId,
    account: AccountId,
) -> Result<(), StatusCode> {
    match campaign::creator_of(&state.db, campaign_id)
        .await
        .map_err(|error| auth::internal_error("reading a campaign's creator", &error))?
    {
        None => Err(StatusCode::NOT_FOUND),
        Some(creator) if creator == account => campaign::delete(&state.db, campaign_id)
            .await
            .map_err(|error| auth::internal_error("deleting a campaign", &error)),
        Some(_) => Err(StatusCode::FORBIDDEN),
    }
}

/// The entry `account` is shown for the started game `game`, loaded through
/// the room registry: live, or unresumable; `None` if it is neither.
///
/// # Errors
///
/// `500` if its campaign's members can't be read.
async fn started_entry(
    state: &AppState,
    account: AccountId,
    game: StartedGame,
) -> Result<Option<GameEntry>, StatusCode> {
    let connection = match state.rooms.get_or_load(&game.campaign_id).await {
        Ok(connection) => connection,
        // Gone since the query above.
        Err(LoadFailure::NotFound) => return Ok(None),
        Err(LoadFailure::Failed(err)) => {
            if let SessionError::Unresumable { reason, .. } = &*err {
                return unresumable_entry(state, game, reason).await.map(Some);
            }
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
    let room_state = connection.room().state.lock().await;
    let RoomGame::Live(session) = &room_state.game else {
        return Ok(None);
    };
    Ok(Some(GameEntry::of_live(
        listed(game, inputs.scenario_id, members),
        session.live(),
        account,
    )))
}

/// The entry for the started game `game`, which this build can't replay for
/// `reason`. Its investigators come from its stored inputs, each with the
/// holder its campaign stores for it, so the row reads like any other.
///
/// # Errors
///
/// `500` if its campaign's members or holders can't be read.
async fn unresumable_entry(
    state: &AppState,
    game: StartedGame,
    reason: &UnresumableReason,
) -> Result<GameEntry, StatusCode> {
    let members = campaign::named_members(&state.db, &game.campaign_id)
        .await
        .map_err(|error| auth::internal_error("reading a campaign's members", &error))?;
    let holders = campaign::holders(&state.db, &game.campaign_id)
        .await
        .map_err(|error| auth::internal_error("reading a campaign's holders", &error))?;
    let inputs = ListedInputs::read(&game.inputs);
    let investigators = inputs.investigators(&holders);
    let summary = UnresumableSummary {
        reason: reason.cause(),
        logged_answers: game.logged_answers,
        created_build: game.created_build.clone(),
        server_build: protocol::build_id().to_owned(),
    };
    Ok(GameEntry::of_unresumable(
        listed(game, inputs.scenario_id, members),
        investigators,
        summary,
    ))
}

/// The started game `game` of `scenario_id` as its entry lists it, with its
/// `members`.
fn listed(game: StartedGame, scenario_id: ScenarioId, members: Vec<Member>) -> ListedGame {
    ListedGame {
        campaign_id: game.campaign_id,
        scenario_id,
        creator: game.creator,
        members,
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

    /// The investigators as an entry lists them, each held by the account
    /// `holders` names for its card code.
    fn investigators(&self, holders: &[(CardCode, AccountId)]) -> Vec<EntryInvestigator> {
        (0..)
            .zip(&self.investigators)
            .map(|(index, code)| EntryInvestigator {
                investigator: code.clone(),
                holder: holders
                    .iter()
                    .find(|(held, _)| held == code)
                    .map(|(_, holder)| *holder),
                lead: self.lead == Some(index),
            })
            .collect()
    }
}

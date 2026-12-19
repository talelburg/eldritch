//! Game lifecycle HTTP: create a game, list the signed-in account's games,
//! and delete one.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use game_core::state::InvestigatorId;
use protocol::lobby::Member;
use protocol::{
    AccountId, Assignment, CreateGameRequest, CreateGameResponse, EntryInvestigator, GameEntry,
    GameId, ListedGame, UnresumableSummary,
};
use serde_json::Value;

use crate::auth::SignedInAccount;
use crate::room::{DeleteError, RoomGame};
use crate::rooms::LoadFailure;
use crate::session::{SessionError, UnresumableReason};
use crate::store::{self, StartedGame};
use crate::{auth, db, id, lobby, AppState};

/// `POST /games`: create a game of a scenario as a lobby, with the signed-in
/// account as its creator and first member, and return its id. Nothing is
/// seated until the creator presses Start in the lobby.
///
/// `201 Created` with the `game_id` on success; `401 Unauthorized` when not
/// signed in, whatever the body; `400 Bad Request` for an unknown scenario;
/// `500` on a persistence failure.
pub(crate) async fn create_game(
    State(state): State<AppState>,
    account: SignedInAccount,
    Json(request): Json<CreateGameRequest>,
) -> Result<(StatusCode, Json<CreateGameResponse>), StatusCode> {
    // Nothing is seated until Start, so the scenario is checked here.
    if (state.registries.scenarios.module_for)(&request.scenario_id).is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let game_id = id::random_game_id();
    lobby::create(
        &state.db,
        &game_id,
        &request.scenario_id,
        account.id,
        db::unix_millis(),
    )
    .await
    .map_err(|error| {
        tracing::error!(
            game_id = game_id.as_str(),
            %error,
            "refusing to create a game: it couldn't be stored",
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok((StatusCode::CREATED, Json(CreateGameResponse { game_id })))
}

/// `GET /games`: the "Your games" listing, one [`GameEntry`] per game the
/// signed-in account is a member of, in no particular order.
///
/// A started game is loaded through the room registry, as a socket's attach
/// loads it, and summarised from the live game: nothing derived from its
/// state is stored (ADR 0022). A loaded room stays for its usual idle grace.
/// A started game this build can't replay is listed as unresumable, from its
/// stored rows; one that fails to load for another reason, such as a
/// database error, is left out and logged, and the next listing tries again.
///
/// `200 OK` with the entries; `401 Unauthorized` when not signed in; `500` on
/// a persistence failure.
pub(crate) async fn list_games(
    State(state): State<AppState>,
    account: SignedInAccount,
) -> Result<Json<Vec<GameEntry>>, StatusCode> {
    let lobbies = lobby::of_member(&state.db, account.id)
        .await
        .map_err(|error| auth::internal_error("listing lobbies", &error))?;
    let mut entries: Vec<GameEntry> = lobbies
        .into_iter()
        .map(|(game_id, view, created_at)| GameEntry::of_lobby(game_id, &view, created_at))
        .collect();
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

/// `DELETE /games/{game_id}`: the creator deletes the game, lobby or started,
/// and every row stored under it.
///
/// The game is got through the room registry, as a socket gets it. A room is
/// deleted under its lock, which closes every connection to it, and is then
/// evicted. An unresumable game has no room: its rows are deleted through the
/// registry, which holds the game's place while they go, so a connection
/// arriving meanwhile waits for the delete. Either way, a later connection
/// finds no game.
/// The creator is read from the lobby, the live game, or for an unresumable
/// game its stored row.
///
/// `204 No Content` on success; `401 Unauthorized` when not signed in; `403
/// Forbidden` for any account but the creator, deleting nothing; `404 Not
/// Found` for no such game; `500` on a persistence failure.
pub(crate) async fn delete_game(
    State(state): State<AppState>,
    account: SignedInAccount,
    Path(game_id): Path<GameId>,
) -> StatusCode {
    let deleted = match state.rooms.get_or_load(&game_id).await {
        Ok(connection) => {
            let deleted = connection
                .room()
                .delete(account.id)
                .await
                .map_err(|error| match error {
                    DeleteError::NotCreator => StatusCode::FORBIDDEN,
                    DeleteError::Deleted => StatusCode::NOT_FOUND,
                    DeleteError::Db(error) => auth::internal_error("deleting a game", &error),
                });
            if deleted.is_ok() {
                state.rooms.forget(&game_id);
            }
            deleted
        }
        Err(LoadFailure::NotFound) => Err(StatusCode::NOT_FOUND),
        Err(LoadFailure::Failed(err)) if matches!(*err, SessionError::Unresumable { .. }) => {
            state
                .rooms
                .delete_with(&game_id, delete_unresumable(&state, &game_id, account.id))
                .await
        }
        Err(LoadFailure::Failed(err)) => {
            tracing::error!(
                game_id = game_id.as_str(),
                error = %err,
                "refusing to delete: this game failed to load",
            );
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    };
    match deleted {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(status) => status,
    }
}

/// Delete the unresumable game `game_id`'s rows if `account` created it, as
/// its stored row says.
///
/// # Errors
///
/// `403` for any other account, `404` if the rows are gone, `500` on a
/// persistence failure.
async fn delete_unresumable(
    state: &AppState,
    game_id: &GameId,
    account: AccountId,
) -> Result<(), StatusCode> {
    match store::creator_of(&state.db, game_id)
        .await
        .map_err(|error| auth::internal_error("reading a game's creator", &error))?
    {
        None => Err(StatusCode::NOT_FOUND),
        Some(creator) if creator == account => store::delete_game(&state.db, game_id)
            .await
            .map_err(|error| auth::internal_error("deleting a game", &error)),
        Some(_) => Err(StatusCode::FORBIDDEN),
    }
}

/// The entry `account` is shown for the started game `game`, loaded through
/// the room registry: live, or unresumable; `None` if it is neither.
///
/// # Errors
///
/// `500` if its members or its assignment can't be read.
async fn started_entry(
    state: &AppState,
    account: AccountId,
    game: StartedGame,
) -> Result<Option<GameEntry>, StatusCode> {
    let connection = match state.rooms.get_or_load(&game.game_id).await {
        Ok(connection) => connection,
        // Gone since the query above.
        Err(LoadFailure::NotFound) => return Ok(None),
        Err(LoadFailure::Failed(err)) => {
            if let SessionError::Unresumable { reason, .. } = &*err {
                return unresumable_entry(state, game, reason).await.map(Some);
            }
            tracing::error!(
                game_id = game.game_id.as_str(),
                error = %err,
                "leaving a game out of the listing: it failed to load",
            );
            return Ok(None);
        }
    };
    let members = lobby::named_members(&state.db, &game.game_id)
        .await
        .map_err(|error| auth::internal_error("reading a game's members", &error))?;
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
/// `reason`. Its investigators come from its stored inputs and assignment,
/// so the row reads like any other.
///
/// # Errors
///
/// `500` if its members or its assignment can't be read.
async fn unresumable_entry(
    state: &AppState,
    game: StartedGame,
    reason: &UnresumableReason,
) -> Result<GameEntry, StatusCode> {
    let members = lobby::named_members(&state.db, &game.game_id)
        .await
        .map_err(|error| auth::internal_error("reading a game's members", &error))?;
    let assignment = store::load_assignment(&state.db, &game.game_id)
        .await
        .map_err(|error| auth::internal_error("reading a game's assignment", &error))?;
    let inputs = ListedInputs::read(&game.inputs);
    let investigators = inputs.investigators(&assignment);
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
        game_id: game.game_id,
        scenario_id,
        creator: Some(game.creator),
        members,
        last_activity: game.last_activity,
    }
}

/// The scenario id listed for a game whose inputs name none. The client shows
/// an id it doesn't know as it stands, so it reads as words.
const UNKNOWN_SCENARIO: &str = "unknown scenario";

/// What "Your games" shows of a started game's creation inputs.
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

    /// The investigators as an entry lists them, each held as `assignment`
    /// says.
    fn investigators(&self, assignment: &Assignment) -> Vec<EntryInvestigator> {
        // Seating gives the entry at roster index `i` `InvestigatorId(i + 1)`.
        (1..)
            .zip(&self.investigators)
            .map(|(id, code)| EntryInvestigator {
                investigator: code.clone(),
                holder: assignment.holder(InvestigatorId(id)),
                lead: self.lead == Some(u64::from(id) - 1),
            })
            .collect()
    }
}

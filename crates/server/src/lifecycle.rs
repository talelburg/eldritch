//! Campaign lifecycle HTTP: create a campaign, list the signed-in account's
//! campaigns, and delete one.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, Difficulty, InvestigatorFate};
use protocol::campaign_page::{Ahead, Ended, NextScenario};
use protocol::membership::Membership;
use protocol::{
    waiting, AccountId, CampaignEntry, CampaignEntryState, CampaignId, CreateCampaignRequest,
    CreateCampaignResponse, EntryInvestigator, GameId, HowItEnded, ListedCampaign,
};
use serde_json::Value;

use crate::auth::SignedInAccount;
use crate::campaign::{MemberCampaign, RowStage, StoredRecord};
use crate::room::DeleteError;
use crate::rooms::LoadFailure;
use crate::session::{self, UnresumableReason};
use crate::{auth, campaign, db, id, store, AppState};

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
/// A campaign without a current game is listed from its rows. One with a
/// current game is loaded through the room registry, as a socket's attach
/// loads it, and summarised from the live game: nothing derived from its state
/// is stored (ADR 0022). A loaded room stays for its usual idle grace. A game
/// this build can't replay, and a campaign it can't read, are listed as
/// unresumable, with what their stored rows still say; a campaign that fails to
/// load, such as on a database error, is left out and logged, and the next
/// listing tries again.
///
/// `200 OK` with the entries; `401 Unauthorized` when not signed in; `500` on
/// a persistence failure.
pub(crate) async fn list_campaigns(
    State(state): State<AppState>,
    account: SignedInAccount,
) -> Result<Json<Vec<CampaignEntry>>, StatusCode> {
    let campaigns = campaign::all_of(&state.db, account.id)
        .await
        .map_err(|error| auth::internal_error("listing campaigns", &error))?;
    let mut entries = Vec::with_capacity(campaigns.len());
    for campaign in campaigns {
        if let Some(entry) = entry(&state, account.id, campaign).await? {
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

/// The entry `account` is shown for `campaign`, or `None` if it is gone, or its
/// game fails to load.
///
/// # Errors
///
/// `500` if the database failed.
async fn entry(
    state: &AppState,
    account: AccountId,
    campaign: MemberCampaign,
) -> Result<Option<CampaignEntry>, StatusCode> {
    let Some(Standing {
        state: stands_at,
        lead,
    }) = standing(state, account, &campaign).await?
    else {
        return Ok(None);
    };
    let MemberCampaign {
        campaign_id,
        row,
        last_activity,
        ..
    } = campaign;
    let members = campaign::named_members(&state.db, &campaign_id)
        .await
        .map_err(|error| auth::internal_error("reading a campaign's members", &error))?;
    let investigators = campaign::listed_investigators(&state.db, &campaign_id)
        .await
        .map_err(|error| auth::internal_error("reading a campaign's investigators", &error))?;
    // A lobby stores no record: nobody in it has a fate yet, and it will be
    // played at Standard. TODO(#862): the difficulty chosen for it.
    let record = row.record.as_ref().map(StoredRecord::read);
    let fate = |investigator: &CardCode| match &record {
        None => Some(InvestigatorFate::Alive),
        Some(record) => {
            let record = record.as_ref().ok()?;
            Some(record.investigator_entry(investigator).fate)
        }
    };
    let investigators = investigators
        .into_iter()
        .map(|seated| {
            let investigator = CardCode::new(seated.investigator);
            EntryInvestigator {
                fate: fate(&investigator),
                lead: lead.as_ref() == Some(&investigator),
                investigator,
                holder: AccountId(seated.holder),
                sitting_out: seated.sitting_out,
            }
        })
        .collect();
    let difficulty = match &record {
        None => Some(Difficulty::Standard),
        Some(record) => record.as_ref().ok().map(CampaignRecord::difficulty),
    };
    Ok(Some(CampaignEntry::new(
        ListedCampaign {
            campaign_id,
            campaign: row.campaign,
            difficulty,
            membership: Membership::new(row.creator, members),
            investigators,
            last_activity,
        },
        stands_at,
    )))
}

/// Where a listed campaign stands, and who leads it.
struct Standing {
    state: CampaignEntryState,
    /// `None` in a lobby, and for a game that doesn't load.
    lead: Option<CardCode>,
}

/// Where `campaign` stands, as `account` is told it: `None` if its current game is gone, or fails to load.
///
/// A campaign its players ended stays ended whatever else is true of it, so
/// nothing more of it is read, and no deploy moves it.
///
/// # Errors
///
/// `500` if the database failed.
async fn standing(
    state: &AppState,
    account: AccountId,
    campaign: &MemberCampaign,
) -> Result<Option<Standing>, StatusCode> {
    let MemberCampaign {
        campaign_id,
        row,
        lead,
        last_finished,
        ..
    } = campaign;
    let ended = |how| CampaignEntryState::Ended {
        after: last_finished.clone(),
        how,
    };
    let unreadable = |reason: &UnresumableReason| CampaignEntryState::Unresumable {
        scenario: None,
        summary: session::unresumable_summary(reason.cause(), 0, None),
    };
    if row.ended_at.is_some() {
        return Ok(Some(Standing {
            state: ended(HowItEnded::ByThePlayers),
            lead: lead.clone(),
        }));
    }
    let found = row.find_campaign(state.campaigns);
    let (state, lead) = match row.stage() {
        RowStage::Lobby => {
            let state = match found {
                Ok(_) => {
                    let picks = campaign::picks(&state.db, campaign_id)
                        .await
                        .map_err(|error| auth::internal_error("reading a lobby", &error))?;
                    CampaignEntryState::Lobby(waiting::in_lobby(row.creator, &picks, account))
                }
                Err(reason) => unreadable(&reason),
            };
            (state, None)
        }
        RowStage::CampaignPage => {
            let page = match found {
                Ok(campaign) => campaign::read_row_page(
                    &state.db,
                    campaign_id,
                    &campaign,
                    state.registries,
                    row,
                )
                .await
                .map_err(|error| auth::internal_error("reading a campaign page", &error))?,
                Err(reason) => Err(reason),
            };
            match page.map(|page| page.view()) {
                Ok(page) => match page.ahead {
                    Ahead::Ended(Ended { how, .. }) => (ended(how), lead.clone()),
                    Ahead::Next(NextScenario { scenario, built }) => {
                        let waits_on = waiting::between_scenarios(
                            &page.membership,
                            &page.investigators,
                            &page.offers,
                            built,
                            account,
                        );
                        // The page's lead, which is the stored one unless they
                        // no longer play.
                        (
                            CampaignEntryState::BetweenScenarios {
                                next: scenario,
                                waits_on,
                            },
                            page.lead,
                        )
                    }
                },
                Err(reason) => (unreadable(&reason), lead.clone()),
            }
        }
        RowStage::Game(game_id) => {
            return Ok(playing(state, account, campaign_id, game_id)
                .await?
                .map(|standing| Standing {
                    lead: standing.lead.or_else(|| lead.clone()),
                    ..standing
                }));
        }
    };
    Ok(Some(Standing { state, lead }))
}

/// [`standing`] for a campaign whose current game is `game_id`, loaded through
/// the room registry: being played, with who leads it, or unresumable with the
/// reason its room holds and the scenario its stored inputs name.
///
/// # Errors
///
/// `500` if an unresumable game's row can't be read.
async fn playing(
    state: &AppState,
    account: AccountId,
    campaign_id: &CampaignId,
    game_id: &GameId,
) -> Result<Option<Standing>, StatusCode> {
    let connection = match state.rooms.get_or_load(campaign_id).await {
        Ok(connection) => connection,
        // Gone since the listing was read.
        Err(LoadFailure::NotFound) => return Ok(None),
        Err(LoadFailure::Failed(err)) => {
            tracing::error!(
                campaign_id = campaign_id.as_str(),
                game_id = game_id.as_str(),
                error = %err,
                "leaving a campaign out of the listing: it failed to load",
            );
            return Ok(None);
        }
    };
    let live = connection
        .room()
        .current_game(|live| {
            let scenario = live.state().scenario_id.clone();
            let scenario =
                scenario.expect("playing: a game started from its inputs has a scenario");
            Standing {
                state: CampaignEntryState::Playing {
                    scenario,
                    summary: live.summary_for(account),
                },
                lead: live.lead().cloned(),
            }
        })
        .await;
    let cause = match live {
        Some(Ok(live)) => return Ok(Some(live)),
        Some(Err(cause)) => cause,
        // Finished or abandoned since the listing was read.
        None => return Ok(None),
    };
    let game = store::started_game(&state.db, game_id)
        .await
        .map_err(|error| auth::internal_error("reading an unresumable game", &error))?;
    Ok(game.map(|game| Standing {
        state: CampaignEntryState::Unresumable {
            scenario: scenario_of(&game.inputs),
            summary: session::unresumable_summary(
                cause,
                game.logged_answers,
                Some(game.created_build),
            ),
        },
        lead: None,
    }))
}

/// The scenario a game's stored creation `inputs` name, if they name one.
///
/// Read leniently, since an unresumable game may be stored in another shape.
fn scenario_of(inputs: &str) -> Option<ScenarioId> {
    let inputs: Value = serde_json::from_str(inputs).ok()?;
    Some(ScenarioId::new(inputs.get("scenario_id")?.as_str()?))
}

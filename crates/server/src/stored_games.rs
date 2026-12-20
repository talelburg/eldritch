//! What the room registry loads from: [`StoredGames`] reads what the database
//! holds under a campaign id, its lobby, its campaign page or its current
//! game, and builds its room.

use std::sync::Arc;

use game_core::engine::Registries;
use protocol::campaign_page::CampaignPage;
use protocol::lobby::Lobby;
use protocol::{AccountId, CampaignId};
use scenarios::campaign::Campaign;
use sqlx::SqlitePool;

use crate::campaign;
use crate::room::{self, GameRoom, RoomGame};
use crate::rooms::{Loader, RoomRegistry};
use crate::session::{GameSession, SessionError, StoredGame};
use crate::Campaigns;

/// The production [`Loader`]: a campaign's room is loaded from its stored
/// lobby or campaign page, or from its current game, read from `db` and
/// rebuilt against
/// `registries`. Which campaign a stored one plays is looked up in
/// `campaigns`.
pub(crate) struct StoredGames {
    db: SqlitePool,
    registries: Registries,
    campaigns: Campaigns,
}

/// What is stored under a campaign id: which campaign it plays, and its lobby,
/// its campaign page or its current game.
pub(crate) struct Stored {
    campaign_id: CampaignId,
    campaign: Campaign,
    creator: AccountId,
    stage: StoredStage,
}

/// A stored campaign's lobby, its campaign page or its current game.
enum StoredStage {
    /// Its lobby, read whole.
    Lobby(Lobby),
    /// Its campaign page, read whole. Boxed: the record dwarfs a lobby.
    CampaignPage(Box<CampaignPage>),
    /// Its current game's rows, to rebuild.
    Game(StoredGame),
}

impl Loader for StoredGames {
    type Stored = Stored;
    type Room = GameRoom;

    /// The campaign's row is read first: it names the current game, if there
    /// is one, and holds the campaign record from Begin campaign.
    ///
    /// # Errors
    ///
    /// [`SessionError::UnknownCampaign`] if the campaign it plays isn't one
    /// this build knows; [`SessionError::RecordFormat`] or
    /// [`SessionError::Serde`] if its record can't be read;
    /// [`SessionError::Db`] if a query fails.
    async fn read(&self, campaign_id: &CampaignId) -> Result<Option<Stored>, SessionError> {
        let Some(row) = campaign::read(&self.db, campaign_id).await? else {
            return Ok(None);
        };
        let campaign = self
            .campaigns
            .find(&row.campaign)
            .ok_or_else(|| SessionError::UnknownCampaign(row.campaign.clone()))?;
        let stage = match (&row.current_game, &row.record) {
            // The campaign's row references its current game's, so it is
            // there.
            (Some(game_id), _) => StoredStage::Game(
                GameSession::read(&self.db, game_id)
                    .await?
                    .ok_or(sqlx::Error::RowNotFound)?,
            ),
            (None, Some(record)) => StoredStage::CampaignPage(Box::new(
                campaign::campaign_page(
                    &self.db,
                    campaign_id,
                    campaign::first_scenario(&campaign),
                    row.creator,
                    record.read()?,
                )
                .await?,
            )),
            (None, None) => StoredStage::Lobby(
                campaign::lobby(
                    &self.db,
                    campaign_id,
                    campaign::first_scenario(&campaign),
                    row.creator,
                )
                .await?,
            ),
        };
        Ok(Some(Stored {
            campaign_id: campaign_id.clone(),
            campaign,
            creator: row.creator,
            stage,
        }))
    }

    /// A current game this build can't resume still makes a room, which
    /// holds the reason: the campaign is listed and can be deleted whatever
    /// its game is.
    ///
    /// # Errors
    ///
    /// Any other error [`GameSession::rebuild`] fails with, such as a row
    /// that doesn't parse. The registry keeps no such failure, so the next
    /// get loads again.
    fn rebuild(&self, stored: Stored) -> Result<GameRoom, SessionError> {
        let game = match stored.stage {
            StoredStage::Game(game) => {
                match GameSession::rebuild(self.db.clone(), self.registries, game) {
                    Ok(session) => RoomGame::Live(Box::new(session)),
                    Err(SessionError::Unresumable { game_id, reason }) => {
                        RoomGame::Unresumable { game_id, reason }
                    }
                    Err(error) => return Err(error),
                }
            }
            StoredStage::Lobby(lobby) => RoomGame::Lobby(lobby),
            StoredStage::CampaignPage(page) => RoomGame::CampaignPage(page),
        };
        Ok(GameRoom::new(
            stored.campaign_id,
            stored.campaign,
            stored.creator,
            game,
            self.db.clone(),
            self.registries,
            room::BROADCAST_CAPACITY,
        ))
    }
}

/// The server's campaigns' rooms, loaded from their stored lobbies, campaign
/// pages and games.
pub(crate) type Rooms = Arc<RoomRegistry<StoredGames>>;

/// Build an empty room registry for [`AppState`](crate::AppState), loading from
/// `db` against `registries`, for the campaigns in `campaigns`.
pub(crate) fn rooms(db: SqlitePool, registries: Registries, campaigns: Campaigns) -> Rooms {
    Arc::new(RoomRegistry::new(StoredGames {
        db,
        registries,
        campaigns,
    }))
}

//! What the room registry loads from: the campaigns the database stores.
//!
//! [`StoredCampaigns`] reads what the database holds under a campaign id, its
//! lobby, its campaign page or its current game, and builds its room.

use std::sync::Arc;

use game_core::engine::Registries;
use protocol::campaign_page::CampaignPage;
use protocol::lobby::Lobby;
use protocol::{AccountId, CampaignId};
use scenarios::campaign::Campaign;
use sqlx::SqlitePool;

use crate::campaign::{self, RowStage};
use crate::room::{self, CampaignRoom, RoomStage};
use crate::rooms::{Loader, RoomRegistry};
use crate::session::{GameSession, SessionError, StoredGame, UnresumableReason};
use crate::Campaigns;

/// The production [`Loader`]: a campaign's room is loaded from its stored
/// lobby or campaign page, or from its current game, read from `db` and
/// rebuilt against `registries`. Which campaign a stored one plays is looked
/// up in `campaigns`.
pub(crate) struct StoredCampaigns {
    db: SqlitePool,
    registries: Registries,
    campaigns: Campaigns,
}

/// What is stored under a campaign id: which campaign it plays, and its lobby,
/// its campaign page or its current game.
pub(crate) struct Stored {
    campaign_id: CampaignId,
    /// `None` for a campaign this build doesn't know, which is unresumable.
    campaign: Option<Campaign>,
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
    /// Why this build can't read it: the campaign it plays, its record or a
    /// result, or no next scenario for its page.
    Unreadable(UnresumableReason),
}

impl Loader for StoredCampaigns {
    type Stored = Stored;
    type Room = CampaignRoom;

    /// The campaign's row is read first: it names the current game, if there
    /// is one, and holds the campaign record from Begin campaign. A campaign
    /// this build doesn't know, or whose record it can't read, is stored as
    /// [`StoredStage::Unreadable`], whatever its stage. A campaign page's
    /// next scenario is named from the stored results and the record's log,
    /// and a result this build can't read, or no next scenario, is
    /// unreadable too.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`] if a query fails.
    async fn read(&self, campaign_id: &CampaignId) -> Result<Option<Stored>, SessionError> {
        let Some(row) = campaign::read(&self.db, campaign_id).await? else {
            return Ok(None);
        };
        let campaign = match row.find_campaign(self.campaigns) {
            Ok(campaign) => campaign,
            Err(reason) => {
                return Ok(Some(Stored {
                    campaign_id: campaign_id.clone(),
                    campaign: None,
                    creator: row.creator,
                    stage: StoredStage::Unreadable(reason),
                }))
            }
        };
        let stage = match row.stage() {
            // The campaign's row references its current game's, so it is
            // there.
            RowStage::Game(game_id) => StoredStage::Game(
                GameSession::read(&self.db, game_id)
                    .await?
                    .ok_or(sqlx::Error::RowNotFound)?,
            ),
            RowStage::CampaignPage(record) => match record.read() {
                Ok(record) => {
                    match campaign::page_scenario(&self.db, campaign_id, &campaign, &record).await?
                    {
                        Ok(scenario_id) => StoredStage::CampaignPage(Box::new(
                            campaign::campaign_page(
                                &self.db,
                                campaign_id,
                                scenario_id,
                                row.creator,
                                record,
                            )
                            .await?,
                        )),
                        Err(reason) => StoredStage::Unreadable(reason),
                    }
                }
                Err(reason) => StoredStage::Unreadable(reason),
            },
            RowStage::Lobby => match campaign::first_scenario(&campaign) {
                Ok(scenario_id) => StoredStage::Lobby(
                    campaign::lobby(&self.db, campaign_id, scenario_id, row.creator).await?,
                ),
                Err(reason) => StoredStage::Unreadable(reason),
            },
        };
        Ok(Some(Stored {
            campaign_id: campaign_id.clone(),
            campaign: Some(campaign),
            creator: row.creator,
            stage,
        }))
    }

    /// A current game this build can't resume, or a campaign it can't read,
    /// still makes a room, which holds the reason: the campaign is listed and
    /// can be deleted whatever its game is.
    ///
    /// # Errors
    ///
    /// Any other error [`GameSession::rebuild`] fails with, such as a row
    /// that doesn't parse. The registry keeps no such failure, so the next
    /// get loads again.
    fn rebuild(&self, stored: Stored) -> Result<CampaignRoom, SessionError> {
        let game = match stored.stage {
            StoredStage::Game(game) => {
                match GameSession::rebuild(self.db.clone(), self.registries, game) {
                    Ok(session) => RoomStage::Live(Box::new(session)),
                    Err(SessionError::Unresumable { game_id, reason }) => RoomStage::Unresumable {
                        game_id: Some(game_id),
                        reason,
                    },
                    Err(error) => return Err(error),
                }
            }
            StoredStage::Lobby(lobby) => RoomStage::Lobby(lobby),
            StoredStage::CampaignPage(page) => RoomStage::CampaignPage(page),
            StoredStage::Unreadable(reason) => RoomStage::Unresumable {
                game_id: None,
                reason: Box::new(reason),
            },
        };
        Ok(CampaignRoom::new(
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
pub(crate) type Rooms = Arc<RoomRegistry<StoredCampaigns>>;

/// Build an empty room registry for [`AppState`](crate::AppState), loading from
/// `db` against `registries`, for the campaigns in `campaigns`.
pub(crate) fn rooms(db: SqlitePool, registries: Registries, campaigns: Campaigns) -> Rooms {
    Arc::new(RoomRegistry::new(StoredCampaigns {
        db,
        registries,
        campaigns,
    }))
}

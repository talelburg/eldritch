//! What the room registry loads from: [`StoredGames`] reads what the database
//! holds under a game id, a started game or a lobby, and builds its room.

use std::sync::Arc;

use game_core::engine::Registries;
use protocol::lobby::Lobby;
use protocol::GameId;
use sqlx::SqlitePool;

use crate::lobby;
use crate::room::{self, GameRoom, RoomGame};
use crate::rooms::{Loader, RoomRegistry};
use crate::session::{GameSession, SessionError, StoredGame};

/// The production [`Loader`]: a game's room is loaded from its stored game,
/// read from `db` and rebuilt against `registries`, or from its stored lobby.
pub(crate) struct StoredGames {
    db: SqlitePool,
    registries: Registries,
}

/// What is stored under a game id: a started game, or a lobby.
pub(crate) enum Stored {
    /// A started game's rows, to rebuild.
    Game(StoredGame),
    /// A lobby, read whole.
    Lobby(GameId, Lobby),
}

impl Loader for StoredGames {
    type Stored = Stored;
    type Room = GameRoom;

    /// A started game is looked for first: Start writes its row under the
    /// lobby's id.
    async fn read(&self, game_id: &GameId) -> Result<Option<Stored>, SessionError> {
        if let Some(game) = GameSession::read(&self.db, game_id).await? {
            return Ok(Some(Stored::Game(game)));
        }
        Ok(lobby::read(&self.db, game_id)
            .await?
            .map(|lobby| Stored::Lobby(game_id.clone(), lobby)))
    }

    fn rebuild(&self, stored: Stored) -> Result<GameRoom, SessionError> {
        let (game_id, game) = match stored {
            Stored::Game(stored) => {
                let session = GameSession::rebuild(self.db.clone(), self.registries, stored)?;
                (session.game_id.clone(), RoomGame::Live(Box::new(session)))
            }
            Stored::Lobby(game_id, lobby) => (game_id, RoomGame::Lobby(lobby)),
        };
        Ok(GameRoom::new(
            game_id,
            game,
            self.db.clone(),
            self.registries,
            room::BROADCAST_CAPACITY,
        ))
    }

    /// An unresumable game fails the same way on every load until the build
    /// changes, which restarts the process. Every other failure is retried
    /// by the next get.
    fn is_permanent(&self, error: &SessionError) -> bool {
        matches!(error, SessionError::Unresumable { .. })
    }
}

/// The server's games' rooms, loaded from their stored games and lobbies.
pub(crate) type Rooms = Arc<RoomRegistry<StoredGames>>;

/// Build an empty room registry for [`AppState`](crate::AppState), loading from `db` against
/// `registries`.
pub(crate) fn rooms(db: SqlitePool, registries: Registries) -> Rooms {
    Arc::new(RoomRegistry::new(StoredGames { db, registries }))
}

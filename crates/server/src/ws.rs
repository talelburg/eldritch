//! Websocket hub: one [`GameRoom`] per game, fanning each change out to every
//! connection while serializing changes through the room's mutex. Each
//! connection keeps the account it signed in as: it submits as that account,
//! and turns each [`RoomEvent`] into what it does for that account, a message
//! sent or the socket closed, through [`outbound`].

use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{close_code, CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum_extra::extract::cookie::CookieJar;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt as _, StreamExt as _};
use game_core::engine::Registries;
use protocol::live::Refused;
use protocol::lobby::{Lobby, LobbyRefusal, Member};
use protocol::{
    AccountId, ClientMessage, GameId, Refusal, ServerMessage, CLOSE_GAME_NOT_FOUND,
    CLOSE_SERVER_RESTARTING, CLOSE_UNAUTHENTICATED, CLOSE_UNRESUMABLE,
};
use sqlx::SqlitePool;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::broadcast::Receiver;
use tokio::time::{self, Instant};
use url::Origin;

use crate::auth::SignedInAccount;
use crate::room::{self, AttachError, Attached, Close, GameRoom, Resync, RoomEvent, RoomGame};
use crate::rooms::{LoadFailure, Loader, RoomRegistry};
use crate::session::{ApplyError, GameSession, SessionError, StoredGame};
use crate::{auth, lobby, AppState};

/// How long a close may take, its frame's send and the wait for the client's
/// reply together, before the socket is dropped. A peer that stopped reading
/// can't stall a close past it, and a restart's closes end inside the
/// binary's `SHUTDOWN_GRACE`.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// How long one outbound frame may take to send before the socket is dropped.
/// A peer that stopped reading fills its TCP buffer, and a send to it would
/// otherwise wait until the OS gives up on the connection, many minutes later.
const SEND_TIMEOUT: Duration = Duration::from_secs(2);

/// The largest inbound message, and frame, the game socket reads: 64 KiB,
/// down from axum's default of about 64 MiB, so a client can't make the
/// server buffer and parse a huge one. The largest legitimate
/// [`ClientMessage`] is well under 1 KiB. A larger one is a read error, and
/// ends the socket the way any read error does.
const MAX_INBOUND_SIZE: usize = 64 * 1024;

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

/// Build an empty room registry for [`AppState`], loading from `db` against
/// `registries`.
pub(crate) fn rooms(db: SqlitePool, registries: Registries) -> Rooms {
    Arc::new(RoomRegistry::new(StoredGames { db, registries }))
}

/// Axum handler: upgrade a `GET /ws/{game_id}` request to a
/// websocket attached to that game's broadcast group.
///
/// The session is resolved before the game. Without one, the socket is
/// upgraded and then closed with [`CLOSE_UNAUTHENTICATED`] before any
/// message, rather than refused: a refused upgrade reaches script only as
/// close code 1006, which reads the same as a network drop.
///
/// An unknown game id is closed with [`CLOSE_GAME_NOT_FOUND`] and an
/// unresumable game with [`CLOSE_UNRESUMABLE`], the same way. Any other id,
/// lobby or started game, makes the account a member of it.
///
/// Before any of that, an upgrade opened by a page from another origin than
/// the public one is refused with a bare `403`, and never upgraded: the
/// close codes above exist so a legitimate client can read why, and a
/// cross-origin caller isn't one.
pub(crate) async fn game_ws(
    State(state): State<AppState>,
    Path(game_id): Path<GameId>,
    headers: HeaderMap,
    jar: CookieJar,
    ws: WebSocketUpgrade,
) -> Response {
    if !origin_allowed(state.public_origin.as_ref(), &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ws = ws
        .max_message_size(MAX_INBOUND_SIZE)
        .max_frame_size(MAX_INBOUND_SIZE);
    match auth::signed_in(&state.db, &jar).await {
        Ok(Some(account)) => {
            ws.on_upgrade(move |socket| handle_socket(socket, state, game_id, account))
        }
        Ok(None) => {
            ws.on_upgrade(|socket| close_with(socket, CLOSE_UNAUTHENTICATED, "not signed in"))
        }
        Err(error) => auth::internal_error("session lookup", &error).into_response(),
    }
}

/// Whether an upgrade carrying `headers` may open a game socket on a server
/// served from `public_origin`.
///
/// With no public origin, every upgrade may. With one, an upgrade with no
/// `Origin` header may too: non-browser clients send none, and a page in
/// another origin can only reach the socket through a browser, which always
/// sends one. An `Origin` must otherwise name the public origin, in the form
/// a browser sends it.
fn origin_allowed(public_origin: Option<&Origin>, headers: &HeaderMap) -> bool {
    let (Some(public_origin), Some(origin)) = (public_origin, headers.get(header::ORIGIN)) else {
        return true;
    };
    origin.as_bytes() == public_origin.ascii_serialization().as_bytes()
}

/// Close `socket` with `code` before any message, awaiting the client's reply
/// so it sees the code.
async fn close_with(socket: WebSocket, code: u16, reason: &'static str) {
    let (mut sink, mut stream) = socket.split();
    close(&mut sink, Some(&mut stream), code, reason).await;
}

/// Send a close frame with `code` and `reason`. With `reply_from`, then read it
/// until the client's closing frame, so the close handshake completes and the
/// client sees the code. The whole close is bounded by [`CLOSE_TIMEOUT`]; a
/// client that hasn't finished it by then is dropped.
async fn close(
    sink: &mut SplitSink<WebSocket, Message>,
    reply_from: Option<&mut SplitStream<WebSocket>>,
    code: u16,
    reason: &'static str,
) {
    let closing = async {
        let frame = CloseFrame {
            code,
            reason: reason.into(),
        };
        if sink.send(Message::Close(Some(frame))).await.is_err() {
            return;
        }
        if let Some(stream) = reply_from {
            while let Some(Ok(_)) = stream.next().await {}
        }
    };
    let _ = time::timeout(CLOSE_TIMEOUT, closing).await;
}

/// Serve one connection, signed in as `signed_in`, to the game `game_id`.
async fn handle_socket(
    socket: WebSocket,
    state: AppState,
    game_id: GameId,
    signed_in: SignedInAccount,
) {
    let account = signed_in.id;
    // Counted as open until this task returns, so shutdown waits for it.
    let _open = state.shutdown.track();
    // The connection lives as long as this socket does, however the socket
    // ends, so the room's idle grace starts only once its last socket has gone.
    let connection = match state.rooms.get_or_load(&game_id).await {
        Ok(connection) => connection,
        // No such game: the one ending that tells the client its id is stale.
        Err(LoadFailure::NotFound) => {
            close_with(socket, CLOSE_GAME_NOT_FOUND, "no such game").await;
            return;
        }
        // A game that can't be rebuilt is never served half-built, nor passed
        // off as absent. An unresumable one says so: it fails the same way on
        // every attempt, so the client stops retrying.
        Err(LoadFailure::Failed(err)) if matches!(*err, SessionError::Unresumable { .. }) => {
            tracing::error!(
                game_id = game_id.as_str(),
                error = %err,
                "refusing to attach: this game is unresumable",
            );
            close_with(socket, CLOSE_UNRESUMABLE, "unresumable game").await;
            return;
        }
        // Any other failure is retried by the next get, so the socket is
        // dropped bare and the client reconnects.
        Err(LoadFailure::Failed(err)) => {
            tracing::error!(
                game_id = game_id.as_str(),
                error = %err,
                "refusing to attach: this game failed to load",
            );
            return;
        }
    };
    let room = connection.room();
    let member = Member {
        account,
        display_name: signed_in.display_name,
    };
    // Every event this socket receives is one its first message doesn't
    // already include (see `GameRoom::attach`).
    let attached = match room.attach(member).await {
        Ok(attached) => attached,
        Err(error) => {
            refuse_attach(socket, &game_id, error).await;
            return;
        }
    };
    let (mut sink, mut stream) = socket.split();
    serve(
        &state,
        room,
        &game_id,
        account,
        attached,
        &mut sink,
        &mut stream,
    )
    .await;
    // However the connection ended, it no longer counts towards its account
    // being online. Detached before the socket drops, so a client that reads
    // its socket to the end knows the room has already let it go. A panic in
    // `serve` skips this: the registry's connection guard still lets go of
    // the room on unwind, and an idle room is evicted, counts and all.
    room.detach(account).await;
}

/// Serve the connection of `account`'s that `room` `attached`, over `sink`
/// and `stream`, until it ends: send its first message, then forward the
/// room's events and handle its frames.
async fn serve(
    state: &AppState,
    room: &GameRoom,
    game_id: &GameId,
    account: AccountId,
    attached: Attached,
    sink: &mut SplitSink<WebSocket, Message>,
    stream: &mut SplitStream<WebSocket>,
) {
    let Attached { mut rx, first } = attached;

    // Send the render baseline before streaming events.
    if send_msg(sink, &first).await.is_err() {
        return;
    }

    // Every inbound frame pushes the deadline back. A select arm runs to
    // completion before the loop polls again, so it can't pass mid-apply.
    let silence = time::sleep(state.silence_timeout);
    tokio::pin!(silence);
    // Resolves at once if shutdown fired while this socket was attaching.
    let shutting_down = state.shutdown.triggered();
    tokio::pin!(shutting_down);

    loop {
        // Polled in order, so when several arms are ready at once the first
        // wins. Shutdown comes first, so a `Submit` that arrives with the
        // signal isn't applied after it. The deadline comes last, so a frame
        // that has already arrived counts as the client being alive.
        tokio::select! {
            biased;

            // Like the deadline, this can't pass mid-apply: a `Submit` being
            // applied finishes, and persists, before the loop polls again.
            () = &mut shutting_down => {
                close(sink, Some(stream), CLOSE_SERVER_RESTARTING, "server restarting").await;
                break;
            }
            broadcasted = rx.recv() => match broadcasted {
                Ok(event) => {
                    if forward(sink, stream, account, event).await.is_break() {
                        break;
                    }
                },
                Err(RecvError::Lagged(skipped)) => {
                    let resynced = resync(room, game_id, account, skipped, &mut rx, sink, stream);
                    if resynced.await.is_break() {
                        break;
                    }
                }
                Err(RecvError::Closed) => break,
            },
            incoming = stream.next() => {
                let Some(Ok(message)) = incoming else { break };
                silence.as_mut().reset(Instant::now() + state.silence_timeout);
                if let Some(direct) = handle_client_message(room, game_id, account, message).await {
                    let ends = matches!(direct, Disposition::Close);
                    if let Disposition::Reply(msg) = direct {
                        // A refusal never overtakes a broadcast: everything the
                        // room sent before the reply was built goes first.
                        let forwarded =
                            forward_waiting(room, game_id, account, &mut rx, sink, stream);
                        if forwarded.await.is_break() {
                            break;
                        }
                        if send_msg(sink, &msg).await.is_err() {
                            break;
                        }
                    }
                    if ends {
                        break;
                    }
                }
            }
            () = &mut silence => {
                // Best-effort: a client this silent is likely gone, so its
                // close reply isn't awaited.
                close(sink, None, close_code::AWAY, "no frame within the silence timeout").await;
                break;
            }
        }
    }
}

/// End `socket`, which [`GameRoom::attach`] refused with `error`.
async fn refuse_attach(socket: WebSocket, game_id: &GameId, error: AttachError) {
    match error {
        // Deleted since the room was got: the game is gone, as if never found.
        AttachError::Deleted => close_with(socket, CLOSE_GAME_NOT_FOUND, "no such game").await,
        // Dropped bare, so the client reconnects and the membership is tried
        // again.
        AttachError::Db(err) => tracing::error!(
            game_id = game_id.as_str(),
            error = %err,
            "refusing to attach: the membership couldn't be stored",
        ),
    }
}

/// What one room event makes a connection signed in as some account do.
enum Outbound {
    /// Send it this message. Boxed for the reason [`Disposition::Reply`] is.
    Send(Box<ServerMessage>),
    /// Close it with this, sending nothing more.
    Close(Close),
}

/// What `event` makes a connection signed in as `account` do: the message
/// built for its account, or its close.
fn outbound(event: RoomEvent, account: AccountId) -> Outbound {
    let message = match event {
        RoomEvent::Applied(committed) => ServerMessage::Applied(committed.applied_for(account)),
        RoomEvent::Started { live, online } => live.hello_for(account, (*online).clone()),
        RoomEvent::Members(members) => ServerMessage::Members((*members).clone()),
        RoomEvent::Assigned(assigned) => (*assigned).clone(),
        RoomEvent::Presence(online) => ServerMessage::Presence((*online).clone()),
        RoomEvent::Deleted => return Outbound::Close(Close::GAME_DELETED),
        RoomEvent::Departed {
            account: departing, ..
        } if departing == account => return Outbound::Close(Close::NO_LONGER_A_MEMBER),
        // Every other connection is sent the lobby without the departed.
        RoomEvent::Lobby(view) | RoomEvent::Departed { view, .. } => {
            room::lobby_message(account, (*view).clone(), false)
        }
    };
    Outbound::Send(Box::new(message))
}

/// Do with `event` what [`outbound`] says a connection signed in as `account`
/// does: send its message, or close. Breaks once the socket is done.
async fn forward(
    sink: &mut SplitSink<WebSocket, Message>,
    stream: &mut SplitStream<WebSocket>,
    account: AccountId,
    event: RoomEvent,
) -> ControlFlow<()> {
    match outbound(event, account) {
        Outbound::Send(message) => match send_msg(sink, &message).await {
            Ok(()) => ControlFlow::Continue(()),
            Err(SendFailed) => ControlFlow::Break(()),
        },
        Outbound::Close(Close { code, reason }) => {
            close(sink, Some(stream), code, reason).await;
            ControlFlow::Break(())
        }
    }
}

/// [`forward`] every event already waiting on `rx`, before a direct reply.
///
/// The room broadcasts under its lock, and a reply is built under it too, so
/// every event broadcast before the reply was built is already queued here.
/// Forwarding them first means a refusal never reaches the client ahead of
/// the broadcast that caused it: a `NotYours` arrives after the `Assigned`
/// that moved the investigator, and a `StalePrompt` after the `Applied` that
/// moved the prompt on. A queued close closes the socket, and the reply is
/// never sent. A lagged `rx` is [`resync`]ed, and the drain carries on with
/// the new subscription, so the reply still goes after everything the room
/// sent before it was built. Breaks once the socket is done.
async fn forward_waiting(
    room: &GameRoom,
    game_id: &GameId,
    account: AccountId,
    rx: &mut Receiver<RoomEvent>,
    sink: &mut SplitSink<WebSocket, Message>,
    stream: &mut SplitStream<WebSocket>,
) -> ControlFlow<()> {
    loop {
        match rx.try_recv() {
            Ok(event) => forward(sink, stream, account, event).await?,
            Err(TryRecvError::Lagged(skipped)) => {
                resync(room, game_id, account, skipped, rx, sink, stream).await?;
            }
            Err(TryRecvError::Empty) => return ControlFlow::Continue(()),
            Err(TryRecvError::Closed) => return ControlFlow::Break(()),
        }
    }
}

/// Resync a connection signed in as `account` to `room`, whose subscription
/// `rx` lagged and skipped `skipped` events: log it, then do what
/// [`GameRoom::resync`] says. On a new subscription, `rx` becomes it and its
/// first message is sent; on a close, the socket closes. Breaks once the
/// socket is done.
async fn resync(
    room: &GameRoom,
    game_id: &GameId,
    account: AccountId,
    skipped: u64,
    rx: &mut Receiver<RoomEvent>,
    sink: &mut SplitSink<WebSocket, Message>,
    stream: &mut SplitStream<WebSocket>,
) -> ControlFlow<()> {
    tracing::warn!(
        game_id = game_id.as_str(),
        account = account.0,
        skipped,
        "a connection fell behind the room's broadcasts; resyncing it",
    );
    match room.resync(account).await {
        Resync::Attached(attached) => {
            let Attached {
                rx: resubscribed,
                first,
            } = *attached;
            *rx = resubscribed;
            match send_msg(sink, &first).await {
                Ok(()) => ControlFlow::Continue(()),
                Err(SendFailed) => ControlFlow::Break(()),
            }
        }
        Resync::Close(Close { code, reason }) => {
            close(sink, Some(stream), code, reason).await;
            ControlFlow::Break(())
        }
    }
}

/// What to do with `sink` after handling one inbound frame.
enum Disposition {
    /// Send this message directly to the submitting client only. Boxed because
    /// a `ServerMessage` is as large as its `Applied`, though a reply is only
    /// ever a refusal or a pong.
    Reply(Box<ServerMessage>),
    /// Close the connection.
    Close,
}

/// Apply one inbound frame from a connection signed in as `account` to
/// `room`, the game `game_id`'s. An accepted action's commit is broadcast to
/// the whole room (returning `None` here — the sender receives its `Applied`
/// via its own subscription), and so is an accepted lobby command's lobby;
/// rejections, lobby refusals and malformed frames reply to the sender only.
///
/// Each lobby command is one arm, mapping it to its [`Lobby`] function through
/// [`GameRoom::change_lobby`]. An accepted command's lobby is broadcast to the
/// whole room, the sender's connection included, so nothing is replied; a
/// refusal goes to the sender only.
async fn handle_client_message(
    room: &GameRoom,
    game_id: &GameId,
    account: AccountId,
    message: Message,
) -> Option<Disposition> {
    match message {
        Message::Text(text) => match serde_json::from_str::<ClientMessage>(text.as_str()) {
            Ok(ClientMessage::Submit { prompt, action }) => {
                let mut state = room.state.lock().await;
                let RoomGame::Live(session) = &mut state.game else {
                    // A deleted room is refused here too. Its connection never
                    // sees this refusal: `forward_waiting` forwards the queued
                    // `Deleted`, which closes the socket, before the reply.
                    return Some(Disposition::Reply(Box::new(ServerMessage::Rejected(
                        Refusal::NotStarted,
                    ))));
                };
                match session.apply(account, prompt, action).await {
                    Ok(committed) => {
                        // Sent under the session lock, which a socket attaching
                        // also holds while it subscribes and takes its `Hello`.
                        // A broadcast send fails only when no receiver exists.
                        // This task subscribed before its loop and holds that
                        // receiver throughout, so the send cannot fail here, and
                        // `apply` has already persisted the action either way.
                        let _ = room.tx.send(RoomEvent::Applied(Arc::new(committed)));
                        None
                    }
                    Err(e) => Some(Disposition::Reply(Box::new(ServerMessage::Rejected(
                        refusal(game_id, e),
                    )))),
                }
            }
            Ok(ClientMessage::Ping) => Some(Disposition::Reply(Box::new(ServerMessage::Pong))),
            Ok(ClientMessage::Take { investigator }) => room
                .change_lobby(|lobby| lobby.take(account, investigator))
                .await
                .err()
                .map(lobby_refused),
            Ok(ClientMessage::GiveUp { investigator }) => room
                .change_lobby(|lobby| lobby.give_up(account, &investigator))
                .await
                .err()
                .map(lobby_refused),
            Ok(ClientMessage::Start) => room.start(account).await.err().map(lobby_refused),
            Ok(ClientMessage::Reassign { investigator, to }) => room
                .reassign(account, investigator, to)
                .await
                .err()
                .map(|refusal| Disposition::Reply(Box::new(ServerMessage::Rejected(refusal)))),
            Ok(ClientMessage::SetWeakness {
                investigator,
                choice,
            }) => room
                .change_lobby(|lobby| lobby.set_weakness(account, &investigator, choice))
                .await
                .err()
                .map(lobby_refused),
            Ok(ClientMessage::MoveInSeating {
                investigator,
                direction,
            }) => room
                .change_lobby(|lobby| lobby.move_in_seating(account, &investigator, direction))
                .await
                .err()
                .map(lobby_refused),
            Ok(ClientMessage::SetLead { investigator }) => room
                .change_lobby(|lobby| lobby.set_lead(account, &investigator))
                .await
                .err()
                .map(lobby_refused),
            // Accepted, the departing account's own connections close, this
            // one among them, through the room's `Departed`.
            Ok(ClientMessage::Leave) => room
                .depart(account, |lobby| lobby.leave(account))
                .await
                .err()
                .map(lobby_refused),
            Ok(ClientMessage::Remove { member }) => room
                .depart(member, |lobby| lobby.remove(account, member))
                .await
                .err()
                .map(lobby_refused),
            Err(_) => Some(Disposition::Reply(Box::new(ServerMessage::Rejected(
                Refusal::Malformed,
            )))),
        },
        Message::Close(_) => Some(Disposition::Close),
        // WebSocket-level ping/pong and binary frames are not part of the
        // protocol; ignore them. They still reset the silence deadline.
        _ => None,
    }
}

/// The reply refusing a lobby command for `reason`, to its sender alone.
fn lobby_refused(reason: LobbyRefusal) -> Disposition {
    Disposition::Reply(Box::new(ServerMessage::LobbyRefused { reason }))
}

/// The refusal a client is sent for an answer [`GameSession::apply`] didn't
/// apply to the game `game_id`. One the live game accepted but the store
/// couldn't save is [`Refusal::Failed`]; one the action log can't record is
/// [`Refusal::Unrecordable`]. Both are logged with their full cause, which
/// the refusal doesn't carry.
fn refusal(game_id: &GameId, error: ApplyError) -> Refusal {
    match error {
        ApplyError::Refused(unrecordable @ Refused::Unrecordable(_)) => {
            tracing::error!(
                game_id = game_id.as_str(),
                error = %unrecordable,
                "refusing an answer: the engine accepted it but the action log can't record it",
            );
            unrecordable.into()
        }
        ApplyError::Refused(refused) => refused.into(),
        ApplyError::Session(error) => {
            tracing::error!(
                game_id = game_id.as_str(),
                %error,
                "refusing an answer: it couldn't be stored",
            );
            Refusal::Failed
        }
    }
}

/// A send to the client that failed or didn't complete within
/// [`SEND_TIMEOUT`]. Either way the socket is dropped.
struct SendFailed;

/// Send `msg` to the client as JSON text, within [`SEND_TIMEOUT`]. A message
/// that doesn't serialize is logged and fails the send like any other.
async fn send_msg(
    sink: &mut SplitSink<WebSocket, Message>,
    msg: &ServerMessage,
) -> Result<(), SendFailed> {
    let json = serde_json::to_string(msg).map_err(|error| {
        tracing::error!(%error, "dropping the socket: a server message didn't serialize");
        SendFailed
    })?;
    match time::timeout(SEND_TIMEOUT, sink.send(Message::Text(json.into()))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(_) => Err(SendFailed),
    }
}

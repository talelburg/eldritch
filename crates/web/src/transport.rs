//! Browser transport (wasm only): the client's connection to its campaign.
//!
//! It checks sign-in, reads the campaign from the page's address, connects its
//! WebSocket, folds inbound frames into the store, forwards outbound actions,
//! and reconnects on close with backoff. A page whose address names no
//! campaign is the "Your campaigns" page, whose listing it fetches once.

use std::time::Duration;

use futures::channel::mpsc::{self, UnboundedReceiver};
use futures::future::Fuse;
use futures::stream::SplitSink;
use futures::{select, FutureExt as _, SinkExt as _, StreamExt as _};
use game_core::card_registry::CardRegistry;
use gloo_net::http::{Request, Response};
use gloo_net::websocket::futures::WebSocket;
use gloo_net::websocket::{Message, WebSocketError};
use gloo_timers::future::{IntervalStream, TimeoutFuture};
use leptos::prelude::*;
use protocol::{
    CampaignEntry, CampaignId, ClientMessage, CreateCampaignRequest, CreateCampaignResponse,
    SignInRequired, SignedIn,
};
use scenarios::night_of_the_zealot;
use wasm_bindgen_futures::spawn_local;

use crate::delete_campaign::DeleteCampaign;
use crate::registry;
use crate::sender::Sender;
use crate::socket_ending::{self, NextStep, SocketEnding};
use crate::store::{
    self, ClientState, ConnStatus, CreateAnswer, DeleteAnswer, Received, Screen, Store,
    UNAUTHORIZED,
};
use crate::url::{self, CampaignInPath};

/// Start the transport: provide the [`Sender`] the views send through and
/// the HTTP [`DeleteCampaign`] into context, then spawn the connect loop. Call once
/// from `App` (wasm only).
///
/// The `Sender` feeds one channel the loop reads, so it survives reconnects.
///
/// The loop decodes every frame against the card registry provided at mount.
pub fn start(store: Store) {
    let (tx, rx) = mpsc::unbounded::<ClientMessage>();
    // A tab brought back to the front pings at once, rather than waiting on a
    // ping timer the browser may have throttled while the tab was hidden. A
    // dead socket then ends when that ping's send fails, or through the
    // silence timeout if the send goes through. The listener lasts as
    // long as the page, so its handle is never used to remove it.
    let ping_tx = tx.clone();
    let _ = window_event_listener_untyped("visibilitychange", move |_| {
        if !document().hidden() {
            let _ = ping_tx.unbounded_send(ClientMessage::Ping);
        }
    });
    provide_context(Sender(Callback::new(move |message| {
        let _ = tx.unbounded_send(message);
    })));
    provide_context(DeleteCampaign(Callback::new(move |campaign_id| {
        spawn_local(delete_campaign(store, campaign_id));
    })));
    spawn_local(run(store, registry::use_cards(), rx));
}

async fn run(store: Store, cards: &'static CardRegistry, mut rx: UnboundedReceiver<ClientMessage>) {
    // Signed out, the sign-in screen is up and a sign-in reloads the page.
    if !check_sign_in(store).await {
        return;
    }
    let campaign_id = match url::current_campaign() {
        CampaignInPath::Campaign(campaign_id) => campaign_id,
        // The "Your campaigns" page, listing what [`fetch_campaigns`]
        // returns once; its New campaign button creates a campaign through
        // [`new_campaign`] and goes to it. A campaign that sent this client
        // here says why, in a toast.
        CampaignInPath::NoCampaign => {
            let ended = url::take_current_ended();
            store.update(|s| {
                s.screen = Screen::Home;
                s.toast = ended.map(|ended| ended.toast().to_string());
            });
            fetch_campaigns(store).await;
            return;
        }
        // A mangled link the server would refuse before any socket opened,
        // which would read as a disconnect and retry forever. Go home in
        // place of it, as a stale id does, without opening a socket.
        CampaignInPath::Malformed => {
            go_to(&url::home_path(None), Navigation::Replace);
            return;
        }
    };
    store.update(|s| s.campaign_id = Some(campaign_id.clone()));

    // Reconnect attempts since the last first frame, which sets it back to
    // 0. A socket that opens and fails before one doesn't reset it, so a
    // half-working server can't hold the client in a 1 s retry loop.
    let mut attempt: u32 = 0;
    loop {
        let outcome = connect_once(&store, cards, &campaign_id, &mut rx, &mut attempt).await;
        // A socket that never opened ended the way a refused connect does.
        let ending = match outcome {
            ConnectOutcome::Ended(ending) => ending,
            ConnectOutcome::Unreachable => SocketEnding::Disconnected,
            // A wire-format skew: the status is already set to VersionMismatch.
            // Stop the loop entirely — retrying just hits the same stale server.
            ConnectOutcome::VersionMismatch => return,
        };
        match ending.next_step() {
            // The session is gone. Show the sign-in screen and stop.
            NextStep::SignIn => {
                // If `/auth/me` still signs us in, the server refused the
                // socket a session it accepts over HTTP, which only a server
                // bug does. Nothing is live, so say so rather than leave the
                // status where the socket left it.
                if check_sign_in(store).await {
                    store.update(|s| s.status = ConnStatus::Failed);
                }
                return;
            }
            // This server's build can't rebuild the game, and every attempt
            // would fail the same way. Say so and stop: the link still names
            // the game, and a rollback to an earlier build can resume it. The
            // listing's entry for the game says where it stopped and why.
            NextStep::Unresumable => {
                store.update(|s| s.status = ConnStatus::Unresumable);
                fetch_campaigns(store).await;
                return;
            }
            // The server has no game at this link (a typo, or a DB reset),
            // this account is no longer a member of it, or its creator
            // deleted it. Go to the home page, which offers a new one, in
            // place of it, naming the ending for its toast.
            NextStep::GoHome(ended) => {
                go_to(&url::home_path(ended), Navigation::Replace);
                return;
            }
            // Couldn't reach the server, a disconnect, or a server shutting
            // down for a restart — keep the SAME game and just retry. A
            // restart says so until the next first frame, through
            // however many refused connects it takes.
            NextStep::Reconnect => {}
        }

        store.update(|s| s.status = s.status.retrying_after(ending));
        TimeoutFuture::new(millis(socket_ending::backoff(attempt))).await;
        attempt = attempt.saturating_add(1);
    }
}

/// Outcome of one socket lifetime — the reconnect loop treats each case
/// differently.
enum ConnectOutcome {
    /// `WebSocket::open` failed: the server is unreachable (down or
    /// restarting). Keep the id and retry.
    Unreachable,
    /// Opened, then closed, sorted by [`socket_ending::sort`].
    Ended(SocketEnding),
    /// The `Hello` named another build or seated an investigator this
    /// client's cards don't know, or a server frame failed to deserialize
    /// ([`store::receive`]) — the client and server binaries disagree on the
    /// wire format or the corpus. Terminal: do not retry (a retry hits the
    /// same stale server). The status is set to `VersionMismatch` before this
    /// is returned.
    VersionMismatch,
}

/// Ask the server who this client is signed in as. Signed in, record the
/// account and return `true`. Signed out, show the sign-in screen with the
/// methods the server listed and return `false`; any other answer sets
/// `Failed` and returns `false` too.
async fn check_sign_in(store: Store) -> bool {
    let Ok(resp) = Request::get("/auth/me").send().await else {
        store.update(|s| s.status = ConnStatus::Failed);
        return false;
    };
    if resp.ok() {
        if let Ok(account) = resp.json::<SignedIn>().await {
            store.update(|s| s.account = Some(account));
            return true;
        }
    } else if resp.status() == UNAUTHORIZED {
        if let Ok(required) = resp.json::<SignInRequired>().await {
            store.update(|s| {
                s.account = None;
                s.status = ConnStatus::SignedOut(required.methods);
            });
            return false;
        }
    }
    store.update(|s| s.status = ConnStatus::Failed);
    false
}

/// `GET /campaigns`, the "Your campaigns" listing, into the store. Signed out
/// since boot, show the sign-in screen instead. Any other failure leaves the
/// listing absent and says why on the console.
async fn fetch_campaigns(store: Store) {
    let resp = match Request::get("/campaigns").send().await {
        Ok(resp) => resp,
        Err(error) => {
            leptos::logging::warn!("GET /campaigns failed: {error}");
            return;
        }
    };
    if resp.status() == UNAUTHORIZED {
        check_sign_in(store).await;
        return;
    }
    match resp.json::<Vec<CampaignEntry>>().await {
        Ok(games) => store.update(|s| s.campaigns = Some(games)),
        Err(error) => {
            leptos::logging::warn!("GET /campaigns answered {}: {error}", resp.status());
        }
    }
}

/// `POST /campaigns` with `request`; return the new campaign's id. Signed
/// out since boot, show the sign-in screen instead. Any other failure (no
/// response, an unexpected status, a body that won't decode) says so in a
/// toast ([`ClientState::create_failed`]). No outcome touches the status:
/// creating a campaign is a one-off request, not the connection.
async fn create_campaign(store: Store, request: CreateCampaignRequest) -> Option<CampaignId> {
    let (status, campaign_id) = match post_campaigns(&request).await {
        Some(resp) => {
            let campaign_id = resp
                .json::<CreateCampaignResponse>()
                .await
                .ok()
                .map(|r| r.campaign_id);
            (Some(resp.status()), campaign_id)
        }
        None => (None, None),
    };
    match CreateAnswer::from_response(status, campaign_id) {
        CreateAnswer::Created(campaign_id) => Some(campaign_id),
        CreateAnswer::Unauthorized => {
            check_sign_in(store).await;
            None
        }
        CreateAnswer::Failed => {
            store.update(ClientState::create_failed);
            None
        }
    }
}

/// Send `POST /campaigns` with `request` as its body, and return the
/// response, or `None` if none arrived: the body wouldn't build or the request
/// didn't go through.
async fn post_campaigns(request: &CreateCampaignRequest) -> Option<Response> {
    Request::post("/campaigns")
        .json(request)
        .ok()?
        .send()
        .await
        .ok()
}

/// `DELETE /campaigns/{id}` of `campaign_id`, which the creator confirmed.
/// Deleted, or already gone, its row leaves the "Your campaigns" listing; a
/// lobby or board this page shows leaves when the server closes the socket as
/// deleted. Signed out since boot, show the sign-in screen instead. Every
/// answer but a delete says so in a toast ([`ClientState::delete_answered`]).
async fn delete_campaign(store: Store, campaign_id: CampaignId) {
    let path = format!("/campaigns/{}", campaign_id.as_str());
    let status = Request::delete(&path)
        .send()
        .await
        .ok()
        .map(|resp| resp.status());
    match DeleteAnswer::from_status(status) {
        DeleteAnswer::Unauthorized => {
            check_sign_in(store).await;
        }
        answer => store.update(|s| s.delete_answered(&campaign_id, answer)),
    }
}

/// One socket lifetime: open, pump inbound->reduce and outbound->sink,
/// pinging every [`protocol::PING_INTERVAL`], until close, until a send fails,
/// or until the server is silent for [`protocol::CLIENT_SILENCE_TIMEOUT`].
/// The first frame the socket opens with, a `Hello`, `Lobby` or
/// `CampaignPage`, sets the screen and the status, and `attempt` back to 0. The returned [`ConnectOutcome`] tells the reconnect loop whether
/// the server is unreachable, the frames were skewed, or how the socket ended.
///
/// Until that first frame, the screen still shows the state from before
/// the drop, so the status stays what it was and the screen stays locked. A `Reconnecting`
/// or `Restarting` status holds through the attempt, so its banner doesn't
/// flicker away. At the end of the lifetime the outbound channel is drained
/// unsent, so nothing clicked while disconnected goes out on the next socket.
async fn connect_once(
    store: &Store,
    cards: &CardRegistry,
    campaign_id: &CampaignId,
    rx: &mut UnboundedReceiver<ClientMessage>,
    attempt: &mut u32,
) -> ConnectOutcome {
    store.update(|s| {
        if !s.status.is_retrying() {
            s.status = ConnStatus::Connecting;
        }
    });
    let Ok(ws) = WebSocket::open(&url::current_ws_url(campaign_id)) else {
        return ConnectOutcome::Unreachable;
    };

    let (mut write, read) = ws.split();
    let mut read = read.fuse();
    let mut close_code = None;
    let mut version_mismatch = false;
    let mut ping = IntervalStream::new(millis(protocol::PING_INTERVAL)).fuse();
    let mut silence = silence_deadline();
    // A silent server, or a send the socket refused: either way the socket is
    // dead without a close code to sort it by.
    let mut dead = false;

    loop {
        select! {
            () = silence => {
                dead = true;
                break;
            }
            _ = ping.next() => {
                if !send(&mut write, &ClientMessage::Ping).await {
                    dead = true;
                    break;
                }
            }
            incoming = read.next() => match incoming {
                Some(Ok(Message::Text(txt))) => {
                    // Any server frame proves the connection alive.
                    silence = silence_deadline();
                    // One update, so the board unlocks with the fresh state
                    // already in it.
                    let mut received = Received::Message;
                    store.update(|s| received = store::receive(s, cards, &txt));
                    match received {
                        Received::Hello | Received::Lobby | Received::CampaignPage => {
                            *attempt = 0;
                        }
                        Received::Message => {}
                        // Another build's server, or a frame we can't parse
                        // from a server that IS talking to us: a wire-format
                        // skew, not a transient glitch. Nothing more is sent.
                        Received::VersionMismatch => {
                            version_mismatch = true;
                            break;
                        }
                    }
                }
                // The close event carries the code the ending is sorted by.
                Some(Err(WebSocketError::ConnectionClose(event))) => {
                    close_code = Some(event.code);
                    break;
                }
                // Binary frames aren't part of the protocol. An error event
                // comes before the close event that ends the stream, so read
                // on to the close for its code.
                Some(Ok(Message::Bytes(_)) | Err(_)) => {}
                None => break,
            },
            outbound = rx.next() => {
                // A refused send loses the click; the reconnect's `Hello`
                // re-renders the prompt for the player to click again.
                if let Some(message) = outbound {
                    if !send(&mut write, &message).await {
                        dead = true;
                        break;
                    }
                }
            }
        }
    }
    // Whatever was queued is for a socket that's gone, so it's dropped unsent.
    while rx.try_recv().is_ok() {}
    if version_mismatch {
        ConnectOutcome::VersionMismatch
    } else if dead {
        // Dropping the socket's halves closes it. Sorted directly rather than
        // by close code: a silent server or a refused send is a disconnect,
        // before or after `Hello`, and never a reason to leave the game.
        ConnectOutcome::Ended(SocketEnding::Disconnected)
    } else {
        ConnectOutcome::Ended(socket_ending::sort(close_code))
    }
}

/// Send `message` on the socket, returning whether the socket took it. A
/// `false` means the socket is failing, and [`connect_once`] ends the lifetime
/// on it rather than waiting for the silence timeout.
///
/// A message that won't serialize isn't a socket failure, so it reports
/// success; a [`ClientMessage`] always serializes.
async fn send(write: &mut SplitSink<WebSocket, Message>, message: &ClientMessage) -> bool {
    let Ok(json) = serde_json::to_string(message) else {
        return true;
    };
    write.send(Message::Text(json)).await.is_ok()
}

/// A timer that fires once the server has been silent for
/// [`protocol::CLIENT_SILENCE_TIMEOUT`]. Restarted on every inbound frame.
fn silence_deadline() -> Fuse<TimeoutFuture> {
    TimeoutFuture::new(millis(protocol::CLIENT_SILENCE_TIMEOUT)).fuse()
}

/// `duration` in the whole milliseconds the browser's timers take.
fn millis(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).expect("a liveness timing fits a browser timer")
}

/// How [`go_to`] moves the page.
#[derive(Clone, Copy)]
enum Navigation {
    /// As a link does: the page left stays in the history.
    Assign,
    /// In place of the page left, which the back button then skips.
    Replace,
}

/// Move the page to the same-origin `path`.
fn go_to(path: &str, navigation: Navigation) {
    if let Some(w) = web_sys::window() {
        let location = w.location();
        let _ = match navigation {
            Navigation::Assign => location.assign(path),
            Navigation::Replace => location.replace(path),
        };
    }
}

/// Reload the page, which reopens the game its address names.
///
/// Drives the version-mismatch overlay's button: the server-side game persists
/// across a server restart, so the fix for a skew is to pick the same game back
/// up with a freshly-loaded client, not to abandon it.
pub fn reload() {
    if let Some(w) = web_sys::window() {
        let _ = w.location().reload();
    }
}

/// Sign out, then reload: boot finds no session and shows the sign-in screen.
///
/// The reload happens even if the request fails, and the boot then shows
/// whatever the server says.
pub fn sign_out() {
    spawn_local(async {
        let _ = Request::post("/auth/sign-out").send().await;
        reload();
    });
}

/// Create a campaign of Night of the Zealot, the one campaign that is built,
/// in its lobby, then go to its address.
///
/// Every New campaign button calls this: the home page's, the status bar's
/// and the unresumable-game overlay's. A failure leaves the page where it was
/// and says so in a toast ([`create_campaign`]).
pub fn new_campaign(store: Store) {
    spawn_local(async move {
        let request = CreateCampaignRequest {
            campaign: night_of_the_zealot::CAMPAIGN.id.to_owned(),
        };
        if let Some(campaign_id) = create_campaign(store, request).await {
            go_to(&url::campaign_path(&campaign_id), Navigation::Assign);
        }
    });
}

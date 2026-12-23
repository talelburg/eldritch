//! The lobby view: what a member sees of a campaign in its lobby, rendered
//! from the `Lobby` the server sent, folded into the store by the transport's
//! own decode. One file per part of the view; the helpers and card codes they
//! share, with the campaign page's tests too, live here.
#![cfg(target_arch = "wasm32")]

mod banner;
mod begin;
pub(crate) mod connection;
mod header;
mod import;
pub(crate) mod more_menu;
pub(crate) mod notes;
mod picks;
mod ready;
pub(crate) mod taboo_lists;
mod toast;

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::Decklist;
use game_core::scenario::ScenarioId;
use leptos::task;
use protocol::lobby::{ImportedDeck, Lobby, LobbyView, Member, Pick};
use protocol::membership::Membership;
use protocol::{AccountId, CampaignId, ClientMessage, ServerMessage};
use web::store::{self, ClientState};

use crate::common::{self, BoardHandle, YOU};

/// The id of the campaign every lobby and campaign page test opens.
pub(crate) const CAMPAIGN_ID: &str = "0b6f3f9e-lobby";

/// The account Sam signs in as, a member beside [`YOU`].
pub(crate) const SAM: AccountId = AccountId(2);

/// Roland Banks 01001.
pub(crate) const ROLAND: &str = "01001";
/// Daisy Walker 01002.
pub(crate) const DAISY: &str = "01002";
/// "Skids" O'Toole 01003.
pub(crate) const SKIDS: &str = "01003";
/// Agnes Baker 01004.
pub(crate) const AGNES: &str = "01004";

/// The entry of the pick of `investigator`, then `sel` within it.
pub(crate) fn entry(investigator: &str, sel: &str) -> String {
    format!(r#".pool-entry[data-investigator="{investigator}"] {sel}"#)
}

/// Tal's lobby of Night of the Zealot, whose first scenario is The Gathering,
/// signed in as [`YOU`], which Sam has joined.
pub(crate) fn tals_lobby_with_sam() -> LobbyView {
    tals_lobby_with_picks(&[])
}

/// [`tals_lobby_with_sam`], with `picks` made in order: each an
/// investigator's card code and the member who picks it, importing
/// [`imported`] for them, named "A deck".
pub(crate) fn tals_lobby_with_picks(picks: &[(&str, AccountId)]) -> LobbyView {
    tals_lobby(picks).view()
}

/// The lobby [`tals_lobby_with_picks`] shows.
pub(crate) fn tals_lobby(picks: &[(&str, AccountId)]) -> Lobby {
    let mut lobby = Lobby::new(
        scenarios::night_of_the_zealot::CAMPAIGN.id.to_string(),
        ScenarioId::new("the-gathering"),
        Membership::new(
            YOU,
            vec![
                Member {
                    account: YOU,
                    display_name: "Tal".to_string(),
                },
                Member {
                    account: SAM,
                    display_name: "Sam".to_string(),
                },
            ],
        ),
    );
    for (investigator, account) in picks {
        lobby
            .import(*account, None, imported(investigator, "A deck"))
            .expect("each test pick is free");
    }
    lobby
}

/// [`tals_lobby`], with every pick marked ready by the member who took it.
pub(crate) fn tals_ready_lobby(picks: &[(&str, AccountId)]) -> Lobby {
    let mut lobby = tals_lobby(picks);
    for (investigator, account) in picks {
        lobby
            .set_ready(*account, &CardCode::new(*investigator), true)
            .expect("each test pick's member marks it ready");
    }
    lobby
}

/// [`tals_lobby_with_picks`], with every pick marked ready.
pub(crate) fn tals_ready_lobby_with_picks(picks: &[(&str, AccountId)]) -> LobbyView {
    tals_ready_lobby(picks).view()
}

/// A deck for `investigator` named `name`, imported from a link: Roland's .38
/// Special 01006 and two Knives 01086.
pub(crate) fn imported(investigator: &str, name: &str) -> ImportedDeck {
    ImportedDeck {
        name: name.to_string(),
        link: Some("https://arkham.build/deck/view/abc".to_string()),
        decklist: Decklist {
            investigator: CardCode::new(investigator),
            cards: BTreeMap::from([(CardCode::new("01006"), 1), (CardCode::new("01086"), 2)]),
            taboo: None,
            notes: Vec::new(),
            warnings: Vec::new(),
        },
    }
}

/// `view`'s pick of `investigator`.
///
/// # Panics
///
/// If nobody has picked `investigator`.
pub(crate) fn pick_of<'a>(view: &'a mut LobbyView, investigator: &str) -> &'a mut Pick {
    view.picks
        .iter_mut()
        .find(|pick| pick.investigator.as_str() == investigator)
        .expect("the investigator is picked")
}

/// `view` with `investigator`'s pick holding the [`imported`] deck named
/// `name`.
pub(crate) fn with_imported(mut view: LobbyView, investigator: &str, name: &str) -> LobbyView {
    pick_of(&mut view, investigator).deck = imported(investigator, name);
    view
}

/// Where the lobby's ⋯ menu sits, for [`crate::more_menu`]'s helpers.
pub(crate) const HEADER: &str = ".lobby-header";

/// Click the one `sel` under `handle`'s root.
pub(crate) fn click(handle: &BoardHandle, sel: &str) {
    common::click(&common::one(&handle.root, sel));
}

/// The frame the lobby sent, which must be the only one.
pub(crate) fn sent(handle: &mut BoardHandle) -> ClientMessage {
    let frame = handle.rx.try_recv().expect("a frame was sent");
    assert!(handle.rx.try_recv().is_err(), "only one frame was sent");
    frame
}

/// Mount the app's main column at the game [`CAMPAIGN_ID`], signed in as `you`,
/// after the `Lobby` frame carrying `view` and `joined` arrived.
pub(crate) async fn mount_lobby(view: LobbyView, you: AccountId, joined: bool) -> BoardHandle {
    let mut client = ClientState {
        campaign_id: Some(CampaignId::new(CAMPAIGN_ID)),
        ..ClientState::default()
    };
    let frame = serde_json::to_string(&ServerMessage::Lobby {
        build: protocol::build_id().to_string(),
        you,
        view,
        joined,
    })
    .expect("a Lobby serializes");
    store::receive(&mut client, &cards::TEST_REGISTRY, &frame);
    let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
    task::tick().await;
    handle
}

/// The text of every `sel` under `handle`'s root, in document order.
pub(crate) fn texts(handle: &BoardHandle, sel: &str) -> Vec<String> {
    common::texts_in(&handle.root, sel)
}

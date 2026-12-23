//! Reading a deck a member pasted, or whose link the campaign keeps: an
//! arkham.build link, whose deck is fetched from arkham.build's public API, or
//! the JSON the site exports.
//!
//! From a link only the path and the id are read, and the request goes to the
//! one API base this was built with, so a pasted link can't make the server
//! fetch any other address. An all-digit id is an `ArkhamDB` deck or decklist,
//! fetched with `share/<id>`; any other is arkham.build's own, fetched with
//! `share_history/<id>`, whose first element is the newest version, so an old
//! link finds an upgrade. The endpoints are undocumented: the facts are in
//! the phase 9 deck-sources research.

use std::time::Duration;

use cards::decklist::{self, ArkhamBuildDeck};
use game_core::card_registry::CardRegistry;
use protocol::deck_json::DeckJson;
use protocol::lobby::{DeckRefusal, ImportedDeck};
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use serde_json::Value;
use url::Url;

/// arkham.build's API, which production fetches decks from.
const API: &str = "https://api.arkham.build";

/// How long one fetch may take before it counts as arkham.build being
/// unreachable.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The user agent every fetch sends: the project's name, and nothing that
/// identifies the server or its players.
const USER_AGENT: &str = "eldritch";

/// The client that fetches decks from arkham.build's API.
#[derive(Debug, Clone)]
pub struct ArkhamBuild {
    client: Client,
    api: Url,
}

impl Default for ArkhamBuild {
    fn default() -> Self {
        Self::with_base_url(&Url::parse(API).expect("arkham.build's API URL parses"))
    }
}

impl ArkhamBuild {
    /// Fetch from the API at `api` in place of arkham.build's: how a test
    /// points the server at a fake.
    ///
    /// # Panics
    ///
    /// If the HTTP client can't be built, which only a broken TLS backend
    /// does.
    #[must_use]
    pub fn with_base_url(api: &Url) -> Self {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .expect("the HTTP client builds");
        Self {
            client,
            api: api.clone(),
        }
    }

    /// The deck `pasted` names: the JSON itself when it starts with `{`, and
    /// otherwise the deck at the arkham.build link, fetched.
    ///
    /// # Errors
    ///
    /// [`DeckRefusal::NotALink`] for text that is neither;
    /// [`DeckRefusal::NotFound`] when arkham.build answers 404, or has no
    /// version; [`DeckRefusal::Unreachable`] when it times out or answers
    /// with any other status but 200; and [`DeckRefusal::NotADeck`] when what
    /// was pasted or served isn't a deck.
    pub(crate) async fn read(&self, pasted: &str) -> Result<FetchedDeck, DeckRefusal> {
        let pasted = pasted.trim();
        if pasted.starts_with('{') {
            let json = serde_json::from_str(pasted).map_err(|_| DeckRefusal::NotADeck)?;
            return Ok(fetched(json, None));
        }
        let link = DeckLink::parse(pasted).ok_or(DeckRefusal::NotALink)?;
        let body = self.fetch(&link).await?;
        let json: Value = serde_json::from_slice(&body).map_err(|_| DeckRefusal::NotADeck)?;
        let deck = match (link.endpoint(), json) {
            // Newest first.
            (Endpoint::History, Value::Array(versions)) => {
                versions.into_iter().next().ok_or(DeckRefusal::NotFound)?
            }
            (Endpoint::History, _) => return Err(DeckRefusal::NotADeck),
            (_, deck) => deck,
        };
        let json = serde_json::from_value(deck).map_err(|_| DeckRefusal::NotADeck)?;
        Ok(fetched(json, Some(&link)))
    }

    /// The deck `pasted` names, [read](Self::read) and then
    /// [imported](FetchedDeck::import) into `cards`.
    ///
    /// # Errors
    ///
    /// As those two.
    pub(crate) async fn import(
        &self,
        pasted: &str,
        cards: &CardRegistry,
    ) -> Result<ImportedDeck, DeckRefusal> {
        self.read(pasted).await?.import(cards)
    }

    /// The body of the API's answer for `link`.
    async fn fetch(&self, link: &DeckLink) -> Result<Vec<u8>, DeckRefusal> {
        let mut url = self.api.clone();
        url.path_segments_mut()
            .expect("an http(s) base URL has a path")
            .pop_if_empty()
            .extend(["v1", "public", link.endpoint().path(), link.id.as_str()]);
        if link.endpoint() == Endpoint::Decklist {
            url.set_query(Some("type=decklist"));
        }
        let unreachable = |status: Option<StatusCode>| DeckRefusal::Unreachable {
            status: status.map(|status| status.as_u16()),
        };
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| unreachable(error.status()))?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::NOT_FOUND => return Err(DeckRefusal::NotFound),
            status => return Err(unreachable(Some(status))),
        }
        let body = response
            .bytes()
            .await
            .map_err(|error| unreachable(error.status()))?;
        Ok(body.to_vec())
    }
}

/// A deck read from a paste: what the importer reads of it, with its name
/// and, when it was fetched, its link.
#[derive(Debug, Clone)]
pub(crate) struct FetchedDeck {
    /// What the importer reads.
    pub(crate) deck: ArkhamBuildDeck,
    /// Its name on arkham.build.
    pub(crate) name: String,
    /// The link it was fetched from, or `None` for pasted JSON.
    pub(crate) link: Option<String>,
    /// Whether that link always finds this version, so an upgrade needs
    /// another link. Never for pasted JSON.
    pub(crate) fixed_link: bool,
}

impl FetchedDeck {
    /// This deck mapped and checked against `cards` ([`decklist::import`]),
    /// with its name and link.
    ///
    /// # Errors
    ///
    /// [`DeckRefusal::Import`] for a deck the importer refuses.
    pub(crate) fn import(self, cards: &CardRegistry) -> Result<ImportedDeck, DeckRefusal> {
        let decklist = decklist::import(&self.deck, cards).map_err(DeckRefusal::Import)?;
        Ok(ImportedDeck {
            name: self.name,
            link: self.link,
            decklist,
        })
    }
}

/// Which API path, and which kind of `share`, fetches a link's deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    /// `share/<id>`: an `ArkhamDB` deck, by its number.
    Deck,
    /// `share/<id>?type=decklist`: a published `ArkhamDB` decklist.
    Decklist,
    /// `share_history/<id>`: an arkham.build deck's versions, newest first.
    History,
}

impl Endpoint {
    /// The path segment after `v1/public/`.
    fn path(self) -> &'static str {
        match self {
            Self::Deck | Self::Decklist => "share",
            Self::History => "share_history",
        }
    }
}

/// The path a pasted arkham.build link came by, before its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkPath {
    /// `deck/view/<id>`: a deck, arkham.build's own or an `ArkhamDB` one.
    DeckView,
    /// `decklist/view/<id>`: a published `ArkhamDB` decklist.
    DecklistView,
    /// `share/<id>`: an old share link.
    Share,
}

impl LinkPath {
    /// The path as the link writes it, before the id.
    fn prefix(self) -> &'static str {
        match self {
            Self::DeckView => "deck/view",
            Self::DecklistView => "decklist/view",
            Self::Share => "share",
        }
    }
}

/// What a pasted arkham.build link names: the path it came by and the id.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeckLink {
    path: LinkPath,
    id: String,
}

impl DeckLink {
    /// The deck `text` links to, if it is a link to one on arkham.build:
    /// `arkham.build/deck/view/<id>` or `arkham.build/decklist/view/<id>`,
    /// each with an optional trailing slug, or an old
    /// `arkham.build/share/<id>`. The scheme may be left off.
    fn parse(text: &str) -> Option<Self> {
        let url = Url::parse(text)
            .ok()
            .filter(Url::has_host)
            .or_else(|| Url::parse(&format!("https://{text}")).ok())?;
        if !matches!(url.scheme(), "http" | "https")
            || !matches!(url.host_str(), Some("arkham.build" | "www.arkham.build"))
        {
            return None;
        }
        let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
        let (path, id) = match segments.as_slice() {
            ["deck", "view", id] | ["deck", "view", id, _] => (LinkPath::DeckView, *id),
            ["decklist", "view", id] | ["decklist", "view", id, _] => (LinkPath::DecklistView, *id),
            ["share", id] => (LinkPath::Share, *id),
            _ => return None,
        };
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return None;
        }
        Some(Self {
            path,
            id: id.to_string(),
        })
    }

    /// Which API path, and which kind of `share`, fetches the deck: any id
    /// but a number is arkham.build's own deck, and a number is an
    /// `ArkhamDB` deck, or decklist by the decklist path.
    fn endpoint(&self) -> Endpoint {
        if !self.id.chars().all(|c| c.is_ascii_digit()) {
            Endpoint::History
        } else if self.path == LinkPath::DecklistView {
            Endpoint::Decklist
        } else {
            Endpoint::Deck
        }
    }

    /// Whether the link stays on one version. Only a deck's own arkham.build
    /// link finds its upgrades: each version of an `ArkhamDB` deck has its own
    /// number, and an old share is one version, though its id is fetched from
    /// the same API path as a deck's.
    fn is_fixed(&self) -> bool {
        self.path == LinkPath::Share || self.endpoint() != Endpoint::History
    }

    /// The link as the lobby shows and stores it: arkham.build's own, with
    /// no slug.
    fn canonical(&self) -> String {
        format!("https://arkham.build/{}/{}", self.path.prefix(), self.id)
    }
}

/// The deck `json` holds, fetched from `link` if it was. A deck with no
/// name is named `""`.
fn fetched(json: DeckJson, link: Option<&DeckLink>) -> FetchedDeck {
    FetchedDeck {
        deck: json.deck(),
        name: json.name.unwrap_or_default(),
        link: link.map(DeckLink::canonical),
        fixed_link: link.is_some_and(DeckLink::is_fixed),
    }
}

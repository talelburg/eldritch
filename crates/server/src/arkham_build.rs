//! Reading a deck a member pasted into the lobby: an arkham.build link, whose
//! deck is fetched from arkham.build's public API, or the JSON the site
//! exports.
//!
//! From a link only the kind and the id are read, and the request goes to the
//! one API base this was built with, so a pasted link can't make the server
//! fetch any other address. An all-digit id is an `ArkhamDB` deck or decklist,
//! fetched with `share/<id>`; any other is arkham.build's own, fetched with
//! `share_history/<id>`, whose first element is the newest version, so an old
//! link finds an upgrade. The endpoints are undocumented: the facts are in
//! the phase 9 deck-sources research (#1630).

use std::time::Duration;

use card_dsl::card_data::CardCode;
use cards::decklist::ArkhamBuildDeck;
use protocol::lobby::DeckRefusal;
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use serde_json::{Map, Value};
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
            let json: Value = serde_json::from_str(pasted).map_err(|_| DeckRefusal::NotADeck)?;
            return fetched(&json, None);
        }
        let link = DeckLink::parse(pasted).ok_or(DeckRefusal::NotALink)?;
        let body = self.fetch(&link).await?;
        let json: Value = serde_json::from_slice(&body).map_err(|_| DeckRefusal::NotADeck)?;
        let deck = match (&link.endpoint, json) {
            // Newest first.
            (Endpoint::History, Value::Array(versions)) => {
                versions.into_iter().next().ok_or(DeckRefusal::NotFound)?
            }
            (Endpoint::History, _) => return Err(DeckRefusal::NotADeck),
            (_, deck) => deck,
        };
        fetched(&deck, Some(link.canonical()))
    }

    /// The body of the API's answer for `link`.
    async fn fetch(&self, link: &DeckLink) -> Result<Vec<u8>, DeckRefusal> {
        let mut url = self.api.clone();
        url.path_segments_mut()
            .expect("an http(s) base URL has a path")
            .pop_if_empty()
            .extend(["v1", "public", link.endpoint.path(), link.id.as_str()]);
        if link.endpoint == Endpoint::Decklist {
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

/// What a pasted arkham.build link names: the path it came by, the id, and
/// where to fetch it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeckLink {
    /// The link's path before the id: `deck/view`, `decklist/view` or
    /// `share`.
    kind: &'static str,
    id: String,
    endpoint: Endpoint,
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
        let (kind, id) = match segments.as_slice() {
            ["deck", "view", id] | ["deck", "view", id, _] => ("deck/view", *id),
            ["decklist", "view", id] | ["decklist", "view", id, _] => ("decklist/view", *id),
            ["share", id] => ("share", *id),
            _ => return None,
        };
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return None;
        }
        let endpoint = if !id.chars().all(|c| c.is_ascii_digit()) {
            Endpoint::History
        } else if kind == "decklist/view" {
            Endpoint::Decklist
        } else {
            Endpoint::Deck
        };
        Some(Self {
            kind,
            id: id.to_string(),
            endpoint,
        })
    }

    /// The link as the lobby shows and stores it: arkham.build's own, with
    /// no slug.
    fn canonical(&self) -> String {
        format!("https://arkham.build/{}/{}", self.kind, self.id)
    }
}

/// The deck `json` holds, as arkham.build serves or exports one, fetched from
/// `link` if it was.
///
/// `investigator_code` and `slots` are needed; `name`, `taboo_id` and
/// `problem` are read when set. `meta` is a string holding
/// JSON, parsed a second time for its `alternate_front` and
/// `alternate_back`; anything else it holds, and `sideSlots`, experience and
/// `exile_string`, are ignored. A count that isn't a whole number is left
/// out.
fn fetched(json: &Value, link: Option<String>) -> Result<FetchedDeck, DeckRefusal> {
    let deck = json.as_object().ok_or(DeckRefusal::NotADeck)?;
    let investigator = deck
        .get("investigator_code")
        .and_then(Value::as_str)
        .ok_or(DeckRefusal::NotADeck)?;
    let slots = deck
        .get("slots")
        .and_then(Value::as_object)
        .ok_or(DeckRefusal::NotADeck)?
        .iter()
        .filter_map(|(code, count)| Some((CardCode::new(code.clone()), count.as_i64()?)))
        .collect();
    let meta: Option<Map<String, Value>> = match deck.get("meta") {
        Some(Value::String(meta)) => serde_json::from_str(meta).ok(),
        Some(Value::Object(meta)) => Some(meta.clone()),
        _ => None,
    };
    let sides = ["alternate_front", "alternate_back"]
        .iter()
        .filter_map(|side| meta.as_ref()?.get(*side)?.as_str())
        .filter(|code| !code.is_empty())
        .map(|code| CardCode::new(code.to_string()))
        .collect();
    let taboo = deck
        .get("taboo_id")
        .and_then(Value::as_u64)
        .and_then(|taboo| u32::try_from(taboo).ok());
    let problem = deck
        .get("problem")
        .and_then(Value::as_str)
        .filter(|problem| !problem.is_empty())
        .map(str::to_string);
    let name = deck
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok(FetchedDeck {
        deck: ArkhamBuildDeck {
            investigator: CardCode::new(investigator.to_string()),
            slots,
            sides,
            taboo,
            problem,
        },
        name,
        link,
    })
}

//! The client's addresses: a campaign's link, the home page's, a sign-in
//! method's, and a campaign's WebSocket URL.
//!
//! A campaign's link is read from and written to the page's path. The home
//! page's `?ended=` query names the [`Ended`] that sent a client there. A
//! sign-in method's link names the page to return to. The WebSocket URL is
//! same-origin, never a hardcoded port, so one client build works both behind
//! Trunk's dev proxy and from the single-port server that serves it in
//! production.

use form_urlencoded::Serializer;
use protocol::{CampaignId, RETURN_TO_PARAM};
use uuid::Uuid;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;
#[cfg(target_arch = "wasm32")]
use web_sys::Location;

/// The path every campaign's address starts with: a campaign's link is
/// `/campaigns/{id}`.
const CAMPAIGNS_PREFIX: &str = "/campaigns/";

/// What a page path says about the campaign it's a link to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CampaignInPath {
    /// The path is no campaign's link: the "Your campaigns" page.
    NoCampaign,
    /// The path is the link to this campaign.
    Campaign(CampaignId),
    /// The path is a campaign's link, but its id isn't one the server could
    /// have minted: a mangled or truncated link.
    Malformed,
}

/// The campaign a page path names.
///
/// [`CampaignInPath::Campaign`] for `/campaigns/{id}` (a trailing `/`
/// allowed), [`CampaignInPath::Malformed`] when that `{id}` isn't a UUID, and
/// [`CampaignInPath::NoCampaign`] for any other path, `/` and an old game's
/// `/games/{id}` included.
///
/// The client assumes a campaign id is a UUID because the server mints every
/// one as a v4 UUID. A change to how ids are minted revisits this check.
#[must_use]
pub fn campaign_from_path(path: &str) -> CampaignInPath {
    let Some(id) = path
        .strip_prefix(CAMPAIGNS_PREFIX)
        .map(|rest| rest.trim_end_matches('/'))
    else {
        return CampaignInPath::NoCampaign;
    };
    if id.is_empty() || id.contains('/') {
        CampaignInPath::NoCampaign
    } else if Uuid::try_parse(id).is_ok() {
        CampaignInPath::Campaign(CampaignId::new(id))
    } else {
        CampaignInPath::Malformed
    }
}

/// A campaign's address, as a same-origin path.
#[must_use]
pub fn campaign_path(campaign_id: &CampaignId) -> String {
    format!("{CAMPAIGNS_PREFIX}{}", campaign_id.as_str())
}

/// A campaign's link, the one an invitation sends: its [`campaign_path`]
/// under `origin` (`window.location.origin`, scheme, host and port).
#[must_use]
pub fn campaign_link(origin: &str, campaign_id: &CampaignId) -> String {
    format!("{origin}{}", campaign_path(campaign_id))
}

/// The query key naming the ending "Your campaigns" was reached after.
const ENDED_KEY: &str = "ended";

/// An ending that sends a client from its campaign to "Your campaigns".
///
/// "Your campaigns" then says why. It travels in the home page's address,
/// `/?ended=…`, because the move is a page load, which starts a fresh store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The account left the lobby, or the creator removed it.
    NoLongerMember,
    /// The creator deleted the campaign.
    Deleted,
}

impl Ended {
    /// Every ending.
    const ALL: [Ended; 2] = [Ended::NoLongerMember, Ended::Deleted];

    /// The query value naming this ending.
    fn query_value(self) -> &'static str {
        match self {
            Ended::NoLongerMember => "not-member",
            Ended::Deleted => "deleted",
        }
    }

    /// The toast "Your campaigns" shows after this ending.
    #[must_use]
    pub fn toast(self) -> &'static str {
        match self {
            Ended::NoLongerMember => NO_LONGER_A_MEMBER,
            Ended::Deleted => "This campaign was deleted",
        }
    }
}

/// The home page's path, naming `ended` if a client is sent there after one.
#[must_use]
pub fn home_path(ended: Option<Ended>) -> String {
    match ended {
        Some(ended) => format!("/?{ENDED_KEY}={}", ended.query_value()),
        None => "/".to_string(),
    }
}

/// The ending a page's query (`window.location.search`, `?` included) names,
/// if it names one.
#[must_use]
pub fn ended_from_query(query: &str) -> Option<Ended> {
    let value = query
        .strip_prefix('?')
        .unwrap_or(query)
        .split('&')
        .find_map(|pair| pair.strip_prefix(ENDED_KEY)?.strip_prefix('='))?;
    Ended::ALL
        .into_iter()
        .find(|ended| ended.query_value() == value)
}

/// The link to a sign-in method at `method_url` that returns to `page` (the
/// page's path and query) once it succeeds. From `/`, where a sign-in lands
/// anyway, it is `method_url` unchanged.
#[must_use]
pub fn sign_in_link(method_url: &str, page: &str) -> String {
    if page == "/" {
        return method_url.to_string();
    }
    let query = Serializer::new(String::new())
        .append_pair(RETURN_TO_PARAM, page)
        .finish();
    format!("{method_url}?{query}")
}

/// What an account is told once it is no longer a member of the campaign it
/// had open: the toast its ending shows, and a command it sent too late.
pub const NO_LONGER_A_MEMBER: &str = "You're no longer a member of this campaign";

/// Build the same-origin WebSocket URL for a campaign. `location_protocol`
/// is `window.location.protocol` (`"http:"` / `"https:"`); `host`
/// includes the port. Upgrades to `wss` under TLS; otherwise `ws`.
pub fn ws_url(location_protocol: &str, host: &str, campaign_id: &CampaignId) -> String {
    let scheme = if location_protocol == "https:" {
        "wss"
    } else {
        "ws"
    };
    format!("{scheme}://{host}/ws/{}", campaign_id.as_str())
}

/// The browser's `window.location`.
///
/// # Panics
///
/// Panics if there is no browser `window` (e.g. called outside a DOM context) —
/// always present in the wasm client this targets.
#[cfg(target_arch = "wasm32")]
fn location() -> Location {
    web_sys::window().expect("a browser window").location()
}

/// Read `window.location` and build this campaign's WebSocket URL.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn current_ws_url(campaign_id: &CampaignId) -> String {
    let loc = location();
    let protocol = loc.protocol().unwrap_or_else(|_| "http:".to_string());
    let host = loc.host().unwrap_or_default();
    ws_url(&protocol, &host, campaign_id)
}

/// What this page's path says about the campaign it's a link to. An
/// unreadable path names no campaign.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn current_campaign() -> CampaignInPath {
    location()
        .pathname()
        .map_or(CampaignInPath::NoCampaign, |path| campaign_from_path(&path))
}

/// The ending this page's address names, if it names one. Reading it takes it
/// out of the address, in place, so a reload or a later visit to this history
/// entry doesn't say it again.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn take_current_ended() -> Option<Ended> {
    let ended = ended_from_query(&location().search().ok()?)?;
    let path = location().pathname().ok()?;
    if let Some(history) = web_sys::window().and_then(|w| w.history().ok()) {
        let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&path));
    }
    Some(ended)
}

/// The link to a sign-in method at `method_url` that returns to this page.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn current_sign_in_link(method_url: &str) -> String {
    let location = location();
    let page = format!(
        "{}{}",
        location.pathname().unwrap_or_else(|_| "/".to_string()),
        location.search().unwrap_or_default()
    );
    sign_in_link(method_url, &page)
}

/// This page's link to `campaign_id`, under the page's own origin.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn current_campaign_link(campaign_id: &CampaignId) -> String {
    campaign_link(&location().origin().unwrap_or_default(), campaign_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_uses_ws_and_keeps_port() {
        assert_eq!(
            ws_url("http:", "localhost:3000", &CampaignId::new("abc")),
            "ws://localhost:3000/ws/abc"
        );
    }

    #[test]
    fn https_upgrades_to_wss() {
        assert_eq!(
            ws_url("https:", "play.example.com", &CampaignId::new("c1")),
            "wss://play.example.com/ws/c1"
        );
    }

    #[test]
    fn a_campaigns_path_names_its_campaign() {
        assert_eq!(
            campaign_from_path("/campaigns/0b6f3f9e-2d1c-4c8e-9a51-7f3e2b1d0c4a"),
            CampaignInPath::Campaign(CampaignId::new("0b6f3f9e-2d1c-4c8e-9a51-7f3e2b1d0c4a"))
        );
        assert_eq!(
            campaign_from_path("/campaigns/5d2a7c10-8e4b-4f61-b3a9-2c7e9f0a1b6d/"),
            CampaignInPath::Campaign(CampaignId::new("5d2a7c10-8e4b-4f61-b3a9-2c7e9f0a1b6d"))
        );
    }

    #[test]
    fn any_other_path_names_no_campaign() {
        for path in [
            "/",
            "",
            "/campaigns",
            "/campaigns/",
            "/campaigns/c1/more",
            "/campaign/c1",
        ] {
            assert_eq!(
                campaign_from_path(path),
                CampaignInPath::NoCampaign,
                "{path}"
            );
        }
    }

    /// A link sent before a link named a campaign opens the home page.
    #[test]
    fn an_old_games_path_names_no_campaign() {
        for path in ["/games/0b6f3f9e-2d1c-4c8e-9a51-7f3e2b1d0c4a", "/games/g1"] {
            assert_eq!(
                campaign_from_path(path),
                CampaignInPath::NoCampaign,
                "{path}"
            );
        }
    }

    #[test]
    fn a_campaigns_path_whose_id_is_not_a_uuid_is_malformed() {
        for path in [
            "/campaigns/c1",
            "/campaigns/%FF",
            "/campaigns/c1/",
            "/campaigns/0b6f3f9e-2d1c",
        ] {
            assert_eq!(
                campaign_from_path(path),
                CampaignInPath::Malformed,
                "{path}"
            );
        }
    }

    #[test]
    fn home_after_an_ending_names_it_in_the_query() {
        assert_eq!(home_path(Some(Ended::NoLongerMember)), "/?ended=not-member");
        assert_eq!(home_path(Some(Ended::Deleted)), "/?ended=deleted");
        assert_eq!(home_path(None), "/");
    }

    #[test]
    fn the_query_names_the_ending_home_was_reached_after() {
        assert_eq!(
            ended_from_query("?ended=not-member"),
            Some(Ended::NoLongerMember)
        );
        assert_eq!(
            ended_from_query("?x=1&ended=not-member"),
            Some(Ended::NoLongerMember)
        );
        assert_eq!(ended_from_query("?ended=deleted"), Some(Ended::Deleted));
        for query in ["", "?", "?ended=", "?ended=bogus", "?not-member", "?x=1"] {
            assert_eq!(ended_from_query(query), None, "{query}");
        }
    }

    #[test]
    fn not_a_member_says_so() {
        assert_eq!(
            Ended::NoLongerMember.toast(),
            "You're no longer a member of this campaign"
        );
    }

    #[test]
    fn deleted_says_so() {
        assert_eq!(Ended::Deleted.toast(), "This campaign was deleted");
    }

    #[test]
    fn a_sign_in_link_names_the_page_it_started_from() {
        assert_eq!(
            sign_in_link("/auth/github/login", "/campaigns/abc"),
            "/auth/github/login?return_to=%2Fcampaigns%2Fabc"
        );
        assert_eq!(
            sign_in_link("/auth/dev", "/campaigns/abc?x=1"),
            "/auth/dev?return_to=%2Fcampaigns%2Fabc%3Fx%3D1"
        );
    }

    #[test]
    fn a_sign_in_link_from_home_is_the_method_s_own() {
        assert_eq!(
            sign_in_link("/auth/github/login", "/"),
            "/auth/github/login"
        );
    }

    #[test]
    fn a_campaigns_link_is_its_path_under_the_origin() {
        let id = CampaignId::new("0b6f3f9e-2d1c-4c8e-9a51-7f3e2b1d0c4a");
        assert_eq!(
            campaign_path(&id),
            "/campaigns/0b6f3f9e-2d1c-4c8e-9a51-7f3e2b1d0c4a"
        );
        assert_eq!(
            campaign_link("https://play.example.com", &id),
            "https://play.example.com/campaigns/0b6f3f9e-2d1c-4c8e-9a51-7f3e2b1d0c4a"
        );
        assert_eq!(
            campaign_from_path(&campaign_path(&id)),
            CampaignInPath::Campaign(id)
        );
    }
}

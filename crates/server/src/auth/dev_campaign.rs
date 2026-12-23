//! `/auth/dev/campaign`: the page a developer creates a
//! [dev campaign](crate::dev_campaign) on, from the JSON in its text box.
//!
//! It is guarded as the dev picker is, and needs an account signed in: the
//! campaign is that account's.

use std::fmt::Write as _;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse as _, Redirect, Response};
use axum::Form;
use axum_extra::extract::cookie::CookieJar;
use card_dsl::card_data::CardCode;
use cards::impls::{
    agnes_baker, daisy_walker, lita_chantler, roland_banks, skids_otoole, wendy_adams,
};
use cards::night_of_the_zealot_log;
use form_urlencoded::Serializer;
use protocol::{card_names, RETURN_TO_PARAM};
use scenarios::{night_of_the_zealot, the_gathering};
use serde::Deserialize;

use crate::auth::{self, LoopbackDevAuth, SignedInAccount, DEV_PICKER};
use crate::dev_campaign::{self, CreateError};
use crate::AppState;

/// The page's path.
const PAGE: &str = "/auth/dev/campaign";

/// The link of each Core investigator's starter deck. The [`example`] plays the
/// first two.
const STARTERS: [(CardCode, &str); 5] = [
    (roland_banks::CODE, "https://arkham.build/deck/view/2624931"),
    (daisy_walker::CODE, "https://arkham.build/deck/view/2624938"),
    (skids_otoole::CODE, "https://arkham.build/deck/view/2624940"),
    (agnes_baker::CODE, "https://arkham.build/deck/view/2624944"),
    (wendy_adams::CODE, "https://arkham.build/deck/view/2624949"),
];

/// The page's form.
#[derive(Deserialize)]
pub(super) struct CampaignForm {
    /// The campaign, as [`dev_campaign::create`] reads it.
    json: String,
}

/// `GET /auth/dev/campaign`: the page, with a working example in its text
/// box. Signed out, it goes to the dev picker, which returns to it.
pub(super) async fn show(
    _: LoopbackDevAuth,
    State(state): State<AppState>,
    jar: CookieJar,
) -> Response {
    match auth::signed_in(&state.db, &jar).await {
        Ok(Some(_)) => Html(campaign_page(&example(), None)).into_response(),
        Ok(None) => {
            let query = Serializer::new(String::new())
                .append_pair(RETURN_TO_PARAM, PAGE)
                .finish();
            Redirect::to(&format!("{DEV_PICKER}?{query}")).into_response()
        }
        Err(error) => auth::internal_error("session lookup", &error).into_response(),
    }
}

/// `POST /auth/dev/campaign`: create the campaign the form's JSON describes
/// for the signed-in account, then go to its link. Refused JSON is a `400`
/// with the page again, holding the text as it was typed and the reason.
pub(super) async fn create(
    _: LoopbackDevAuth,
    State(state): State<AppState>,
    account: SignedInAccount,
    Form(form): Form<CampaignForm>,
) -> Response {
    match dev_campaign::create(&state, account.id, &form.json).await {
        Ok(campaign_id) => {
            Redirect::to(&format!("/campaigns/{}", campaign_id.as_str())).into_response()
        }
        Err(CreateError::Refused(refusal)) => (
            StatusCode::BAD_REQUEST,
            Html(campaign_page(&form.json, Some(&refusal.to_string()))),
        )
            .into_response(),
        Err(CreateError::Failed(error)) => {
            auth::internal_error("creating a dev campaign", &error).into_response()
        }
    }
}

/// A campaign to edit, which can be created as it stands: Night of the Zealot
/// before The Midnight Masks, with what The Gathering's Resolution 1 can leave:
/// a note, and the lead's mental trauma and earned card. The lead is Roland, the
/// first of the two.
fn example() -> String {
    let [(_, roland), (_, daisy), ..] = STARTERS;
    format!(
        r#"{{
  "campaign": "{campaign}",
  "finished": [{{ "scenario": "{gathering}", "ending": 1 }}],
  "notes": ["{note}"],
  "investigators": [
    {{ "deck": "{roland}", "mental_trauma": 1, "earned_cards": ["{lita}"] }},
    {{ "deck": "{daisy}" }}
  ]
}}"#,
        campaign = night_of_the_zealot::CAMPAIGN.id,
        gathering = the_gathering::ID,
        note = night_of_the_zealot_log::HOUSE_BURNED.as_str(),
        lita = lita_chantler::CODE,
    )
}

/// The page with `json` in its text box, and above it why that was refused if
/// it was.
fn campaign_page(json: &str, refusal: Option<&str>) -> String {
    let refusal = refusal.map_or_else(String::new, |reason| {
        format!(r#"<p role="alert">{}</p>"#, auth::escape(reason))
    });
    let mut starters = String::new();
    for (investigator, link) in STARTERS {
        let name = card_names::card_name(&cards::REGISTRY, &investigator);
        let _ = write!(
            starters,
            r#"<li>{}: <a href="{link}">{link}</a></li>"#,
            auth::escape(&name)
        );
    }
    // A browser drops a line break right after `<textarea>`, so the one
    // written there keeps a first one that was typed.
    auth::page(
        "Dev campaign",
        &format!(
            "{refusal}<form method=\"post\" action=\"{PAGE}\">\
             <p><textarea name=\"json\" rows=\"24\" cols=\"100\" spellcheck=\"false\">\n{json}</textarea></p>\
             <p><button>Create</button></p></form>\
             <p>Only <code>campaign</code> and <code>investigators</code>, each with a \
             <code>deck</code>, are required. The campaign may also have:</p>\
             <ul><li><code>finished</code>: the scenarios it has finished, in order from its \
             first, each a <code>scenario</code> and its <code>ending</code>, the resolution's \
             number. Leave <code>ending</code> out for no resolution.</li>\
             <li><code>notes</code> and <code>crossed_out</code>: notes of its log.</li>\
             <li><code>lists</code>: card codes by the list's name.</li></ul>\
             <p>And each investigator:</p>\
             <ul><li><code>physical_trauma</code>, <code>mental_trauma</code> and \
             <code>experience</code>: numbers.</li>\
             <li><code>earned_cards</code>: codes of assets, events or skills.</li>\
             <li><code>basic_weakness</code>: a card code. One is dealt if it is left out.</li></ul>\
             <p>A <code>deck</code> is an arkham.build link or its exported JSON. \
             The Core starter decks:</p><ul>{starters}</ul>",
            json = auth::escape(json),
        ),
    )
}

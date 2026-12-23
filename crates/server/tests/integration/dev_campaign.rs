//! `/auth/dev/campaign`: the dev page that creates a campaign from JSON. A
//! test posts the page's form to a server fetching decks from the fake
//! arkham.build, then reads the campaign over its socket and presses Start, as
//! a player's client does.

use std::net::SocketAddr;

use axum::body::Body;
use axum::http::Request;
use card_dsl::card_data::CardCode;
use cards::codes::{UNIMPLEMENTED_FIRE_AXE, UNIMPLEMENTED_SHOTGUN};
use cards::impls::{
    agnes_baker, amnesia, daisy_walker, lita_chantler, roland_banks, silver_twilight_acolyte,
    skids_otoole, wendy_adams,
};
use cards::night_of_the_zealot_log::{CULTISTS_WHO_GOT_AWAY, GHOUL_PRIEST_ALIVE, HOUSE_BURNED};
use game_core::engine::Registries;
use game_core::state::{
    CampaignLog, Difficulty, InvestigatorFate, InvestigatorRecord, LoggedList, LoggedNote,
};
use protocol::campaign_page::CampaignPageView;
use protocol::ClientMessage;
use reqwest::{header, Response, StatusCode};
use scenarios::{night_of_the_zealot, the_gathering};
use serde_json::{json, Value};
use tower::ServiceExt as _;

use crate::common::arkham_build::{
    self, FakeArkhamBuild, AGNES_STARTER, DAISY_STARTER, ROLAND_STARTER, SKIDS_STARTER, STARTERS,
    WENDY_STARTER,
};
use crate::common::finishing::{self, EVERYONE_RESIGNED, FINISHING_CAMPAIGN};
use crate::common::{self, Client, TEST_ACCOUNT, TEST_CAMPAIGN};
use crate::lobby::{self, deck_link};
use crate::{scenario_result, your_games};

/// A code that is no card.
const UNKNOWN_CODE: CardCode = CardCode::from_static("99999");

/// The page's path.
const PAGE: &str = "/auth/dev/campaign";

/// A server with the dev page, and the developer signed in to it as the
/// [`TEST_ACCOUNT`].
struct Developer {
    addr: SocketAddr,
    cookie: String,
}

impl Developer {
    /// Signed in to a server playing against `registries`.
    async fn at(registries: Registries) -> Self {
        let arkham_build = FakeArkhamBuild::serve().await;
        let pool = common::memory_pool().await;
        let addr = common::spawn_server_importing(pool, registries, arkham_build.base()).await;
        let cookie = common::sign_in_over_http(addr, TEST_ACCOUNT).await;
        Self { addr, cookie }
    }

    /// Press **Create** with `typed` in the text box.
    async fn post(&self, typed: &str) -> Response {
        common::send_with_cookie(
            common::http()
                .post(format!("http://{}{PAGE}", self.addr))
                .form(&[("json", typed)]),
            Some(&self.cookie),
        )
        .await
    }

    /// Create a campaign from `typed`, which must be accepted; return the id
    /// in the link the browser is sent to.
    async fn create_typed(&self, typed: &str) -> String {
        let response = self.post(typed).await;
        let status = response.status();
        let location = response
            .headers()
            .get(header::LOCATION)
            .map(|location| location.to_str().expect("an ASCII Location").to_owned());
        let body = response.text().await.expect("a body");
        assert_eq!(status, StatusCode::SEE_OTHER, "{body}");
        location
            .as_deref()
            .and_then(|location| location.strip_prefix("/campaigns/"))
            .unwrap_or_else(|| panic!("a campaign's link: {location:?}"))
            .to_owned()
    }

    /// Open the campaign `campaign_id`'s link: the socket, and the campaign
    /// page it is sent.
    async fn open(&self, campaign_id: &str) -> (Client, CampaignPageView) {
        let mut ws = common::connect_with(self.addr, campaign_id, Some(&self.cookie)).await;
        let (_, view, _) = lobby::recv_page(&mut ws).await;
        (ws, view)
    }

    /// Create a campaign from `typed`, which must be refused with the page
    /// holding it still, and leave the account with no campaign. Returns the
    /// reason shown.
    async fn refused_typed(&self, typed: &str) -> String {
        let response = self.post(typed).await;
        let status = response.status();
        let page = response.text().await.expect("a body");
        assert_eq!(status, StatusCode::BAD_REQUEST, "{typed}: {page}");
        assert_eq!(typed_text(&page), typed);
        assert_eq!(
            your_games::listing_for(self.addr, TEST_ACCOUNT).await,
            [],
            "{typed}"
        );
        unescaped(between(&page, r#"<p role="alert">"#, "</p>"))
    }

    /// [`refused_typed`](Self::refused_typed) of `json`.
    async fn refused(&self, json: &Value) -> String {
        self.refused_typed(&json.to_string()).await
    }

    /// Create a campaign from `json` and open its link.
    async fn create(&self, json: &Value) -> (Client, CampaignPageView) {
        let campaign_id = self.create_typed(&json.to_string()).await;
        self.open(&campaign_id).await
    }
}

/// What `page` holds between the first `start` and the `end` after it.
fn between<'a>(page: &'a str, start: &str, end: &str) -> &'a str {
    page.split_once(start)
        .and_then(|(_, rest)| rest.split_once(end))
        .unwrap_or_else(|| panic!("{start}…{end} in {page}"))
        .0
}

/// `html`'s text, as a browser reads the entities in it.
fn unescaped(html: &str) -> String {
    html.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// The text in `page`'s text box, as a browser shows it: less the line break
/// right after the tag, if there is one.
fn typed_text(page: &str) -> String {
    let (_, text) = between(page, "<textarea", "</textarea>")
        .split_once('>')
        .expect("the tag ends");
    unescaped(text.strip_prefix('\n').unwrap_or(text))
}

/// The JSON of a Night of the Zealot campaign of `investigators`, with
/// nothing else said.
fn night_of_the_zealot_of(investigators: &Value) -> Value {
    json!({ "campaign": night_of_the_zealot::CAMPAIGN.id, "investigators": investigators })
}

/// The JSON of a finishing campaign of `investigators`, whose weakness pool is
/// Silver Twilight Acolyte 01102 and Amnesia 01096.
fn two_weaknesses_of(investigators: &Value) -> Value {
    json!({ "campaign": FINISHING_CAMPAIGN.id, "investigators": investigators })
}

/// The campaign record's entry of the investigator `code`, as `page` shows it.
fn record_of<'a>(page: &'a CampaignPageView, code: &CardCode) -> &'a InvestigatorRecord {
    page.so_far
        .record_of(code)
        .unwrap_or_else(|| panic!("{code} is in the campaign"))
}

/// Each investigator of `page` in seating order, with their fate and whether
/// they are ready.
fn fates(page: &CampaignPageView) -> Vec<(CardCode, InvestigatorFate, bool)> {
    page.investigators
        .iter()
        .map(|one| (one.investigator.clone(), one.fate, one.ready))
        .collect()
}

#[tokio::test]
async fn a_campaign_begins_the_gathering_with_the_trauma_note_and_earned_card_of_its_json() {
    let developer = Developer::at(server::REGISTRIES).await;

    let (mut ws, page) = developer
        .create(&json!({
            "campaign": night_of_the_zealot::CAMPAIGN.id,
            "notes": [HOUSE_BURNED.as_str()],
            "investigators": [{
                "deck": deck_link(ROLAND_STARTER),
                "mental_trauma": 1,
                "earned_cards": [lita_chantler::CODE],
            }],
        }))
        .await;

    assert_eq!(lobby::next_scenario(&page), the_gathering::ID);
    let [roland] = page.investigators.as_slice() else {
        panic!("Roland alone: {:?}", page.investigators);
    };
    assert_eq!(roland.investigator, roland_banks::CODE);
    assert!(roland.ready);
    assert!(!roland.is_used());

    common::send(&mut ws, &ClientMessage::Start).await;
    let state = scenario_result::recv_board(&mut ws).await.state;

    let [roland] = state.investigators.values().collect::<Vec<_>>()[..] else {
        panic!("Roland alone: {:?}", state.investigators);
    };
    assert_eq!((roland.damage(), roland.horror()), (0, 1));
    assert!(roland
        .deck
        .iter()
        .chain(&roland.hand)
        .any(|card| *card == lita_chantler::CODE));
    assert!(state.campaign_record().log().is_recorded(&HOUSE_BURNED));
}

#[tokio::test]
async fn a_crossed_out_note_and_a_card_in_a_list_are_in_the_campaign_log() {
    let developer = Developer::at(server::REGISTRIES).await;

    let (_, page) = developer
        .create(&json!({
            "campaign": night_of_the_zealot::CAMPAIGN.id,
            "notes": [HOUSE_BURNED.as_str()],
            "crossed_out": [GHOUL_PRIEST_ALIVE.as_str()],
            "lists": { CULTISTS_WHO_GOT_AWAY.as_str(): [silver_twilight_acolyte::CODE] },
            "investigators": [{ "deck": deck_link(ROLAND_STARTER) }],
        }))
        .await;

    assert_eq!(
        page.log.notes(),
        [
            LoggedNote {
                note: HOUSE_BURNED,
                crossed_out: false,
            },
            LoggedNote {
                note: GHOUL_PRIEST_ALIVE,
                crossed_out: true,
            },
        ]
    );
    assert_eq!(
        page.log.lists(),
        [LoggedList {
            name: CULTISTS_WHO_GOT_AWAY,
            cards: vec![silver_twilight_acolyte::CODE],
        }]
    );
}

#[tokio::test]
async fn everything_left_out_is_what_begin_campaign_gives() {
    let developer = Developer::at(server::REGISTRIES).await;

    let (mut ws, page) = developer
        .create(&night_of_the_zealot_of(
            &json!([{ "deck": deck_link(ROLAND_STARTER) }]),
        ))
        .await;

    assert_eq!(page.log, CampaignLog::default());
    let roland = record_of(&page, &roland_banks::CODE);
    let [weakness] = roland.basic_weaknesses.as_slice() else {
        panic!("one basic weakness is dealt: {roland:?}");
    };
    assert!(cards::REGISTRY.weakness_pool().contains(weakness));
    assert_eq!(
        *roland,
        InvestigatorRecord {
            basic_weaknesses: vec![weakness.clone()],
            ..InvestigatorRecord::default()
        }
    );
    assert_eq!(page.membership.creator, page.investigators[0].holder);
    assert_eq!(page.membership.members.len(), 1);

    common::send(&mut ws, &ClientMessage::Start).await;
    let state = scenario_result::recv_board(&mut ws).await.state;
    let record = state.campaign_record();
    assert_eq!(record.difficulty(), Difficulty::Standard);
    assert_eq!(
        record.chaos_bag(),
        night_of_the_zealot::CAMPAIGN
            .new_standard_record()
            .chaos_bag()
    );
}

/// The one named is taken out of the pool before any is dealt, though the
/// investigator it is dealt to is written first.
#[tokio::test]
async fn a_named_basic_weakness_is_kept_and_the_rest_are_dealt_from_what_it_leaves() {
    let developer = Developer::at(finishing::finishing_registries()).await;

    for (named, left) in [
        (amnesia::CODE, silver_twilight_acolyte::CODE),
        (silver_twilight_acolyte::CODE, amnesia::CODE),
    ] {
        let (_, page) = developer
            .create(&two_weaknesses_of(&json!([
                { "deck": deck_link(DAISY_STARTER) },
                { "deck": deck_link(ROLAND_STARTER), "basic_weakness": named },
            ])))
            .await;

        assert_eq!(
            record_of(&page, &roland_banks::CODE).basic_weaknesses,
            [named]
        );
        assert_eq!(
            record_of(&page, &daisy_walker::CODE).basic_weaknesses,
            [left]
        );
    }
}

/// Roland prints 9 health and 5 sanity, Daisy 5 and 9, Agnes 6 and 8. Five
/// investigators are in the campaign, and the four a scenario seats at most
/// needn't count the dead.
#[tokio::test]
async fn trauma_that_reaches_the_printed_value_kills_or_drives_insane() {
    let developer = Developer::at(server::REGISTRIES).await;

    let (mut ws, page) = developer
        .create(&night_of_the_zealot_of(&json!([
            { "deck": deck_link(ROLAND_STARTER), "physical_trauma": 9 },
            { "deck": deck_link(DAISY_STARTER), "mental_trauma": 9 },
            { "deck": deck_link(AGNES_STARTER), "physical_trauma": 6, "mental_trauma": 8 },
            { "deck": deck_link(SKIDS_STARTER), "physical_trauma": 7, "mental_trauma": 5 },
            { "deck": deck_link(WENDY_STARTER), "experience": 3 },
        ])))
        .await;

    assert_eq!(
        fates(&page),
        [
            (roland_banks::CODE, InvestigatorFate::Killed, false),
            (daisy_walker::CODE, InvestigatorFate::Insane, false),
            (agnes_baker::CODE, InvestigatorFate::Killed, false),
            (skids_otoole::CODE, InvestigatorFate::Alive, true),
            (wendy_adams::CODE, InvestigatorFate::Alive, true),
        ]
    );
    assert_eq!(page.lead, Some(skids_otoole::CODE));
    assert_eq!(record_of(&page, &wendy_adams::CODE).experience_earned, 3);
    let listing = your_games::listing_for(developer.addr, TEST_ACCOUNT).await;
    let leads: Vec<&CardCode> = listing[0]
        .investigators
        .iter()
        .filter(|one| one.lead)
        .map(|one| &one.investigator)
        .collect();
    assert_eq!(leads, [&skids_otoole::CODE], "the listing names them too");

    common::send(&mut ws, &ClientMessage::Start).await;
    let state = scenario_result::recv_board(&mut ws).await.state;
    assert_eq!(state.investigators.len(), 2);
}

#[tokio::test]
async fn a_campaign_whose_one_investigator_is_killed_opens_with_nobody_leading() {
    let developer = Developer::at(server::REGISTRIES).await;

    let (_, page) = developer
        .create(&night_of_the_zealot_of(
            &json!([{ "deck": deck_link(ROLAND_STARTER), "physical_trauma": 9 }]),
        ))
        .await;

    assert_eq!(
        fates(&page),
        [(roland_banks::CODE, InvestigatorFate::Killed, false)]
    );
    assert_eq!(page.lead, None);
    assert_eq!(lobby::next_scenario(&page), the_gathering::ID);
}

#[tokio::test]
async fn a_deck_is_a_link_or_the_exported_json_as_a_string_or_an_object() {
    let developer = Developer::at(server::REGISTRIES).await;
    let exported = arkham_build::starter(DAISY_STARTER);

    for (deck, link) in [
        (
            json!(deck_link(DAISY_STARTER)),
            Some(deck_link(DAISY_STARTER)),
        ),
        (json!(exported.to_string()), None),
        (exported, None),
    ] {
        let (_, page) = developer
            .create(&night_of_the_zealot_of(&json!([{ "deck": deck }])))
            .await;

        let [daisy] = page.investigators.as_slice() else {
            panic!("Daisy alone: {:?}", page.investigators);
        };
        assert_eq!(
            daisy.decklist,
            arkham_build::starter_decklist(DAISY_STARTER)
        );
        assert_eq!(daisy.link, link);
    }
}

#[tokio::test]
async fn json_that_does_not_read_is_refused() {
    let developer = Developer::at(server::REGISTRIES).await;

    let reason = developer.refused_typed(r#"{ "campaign": "#).await;
    assert!(reason.contains("EOF while parsing"), "{reason}");

    let mut misspelled = night_of_the_zealot_of(&json!([{ "deck": deck_link(ROLAND_STARTER) }]));
    misspelled["noets"] = json!([]);
    let reason = developer.refused(&misspelled).await;
    assert!(reason.contains("unknown field `noets`"), "{reason}");

    let reason = developer
        .refused(&night_of_the_zealot_of(
            &json!([{ "deck": deck_link(ROLAND_STARTER), "metnal_trauma": 1 }]),
        ))
        .await;
    assert!(reason.contains("unknown field `metnal_trauma`"), "{reason}");
}

#[tokio::test]
async fn what_the_campaign_does_not_have_is_refused() {
    let developer = Developer::at(server::REGISTRIES).await;
    let roland = json!([{ "deck": deck_link(ROLAND_STARTER) }]);
    let with = |field: &str, value: Value| {
        let mut json = night_of_the_zealot_of(&roland);
        json[field] = value;
        json
    };

    for (json, named) in [
        (
            with("campaign", json!("night-of-the-zeal")),
            "night-of-the-zeal",
        ),
        (
            with("notes", json!(["your house has burnt down"])),
            "your house has burnt down",
        ),
        // The finishing campaign's note, which this one doesn't have.
        (
            with("crossed_out", json!([EVERYONE_RESIGNED.as_str()])),
            EVERYONE_RESIGNED.as_str(),
        ),
        (
            with("lists", json!({ "Cultists": [] })),
            "no list \"Cultists\"",
        ),
        (
            with(
                "lists",
                json!({ CULTISTS_WHO_GOT_AWAY.as_str(): [UNKNOWN_CODE] }),
            ),
            UNKNOWN_CODE.as_str(),
        ),
        (
            with("investigators", json!([])),
            "at least one investigator",
        ),
    ] {
        let reason = developer.refused(&json).await;
        assert!(reason.contains(named), "{named}: {reason}");
    }
}

#[tokio::test]
async fn an_investigator_the_campaign_cannot_have_is_refused() {
    let developer = Developer::at(server::REGISTRIES).await;
    let with = |field: &str, value: Value| {
        let mut roland = json!({ "deck": deck_link(ROLAND_STARTER) });
        roland[field] = value;
        roland
    };
    let playing = |starter: &str| json!({ "deck": deck_link(starter) });

    for (investigators, named) in [
        (
            json!([with("earned_cards", json!([UNIMPLEMENTED_FIRE_AXE]))]),
            UNIMPLEMENTED_FIRE_AXE.as_str(),
        ),
        (
            json!([with("basic_weakness", json!(lita_chantler::CODE))]),
            "Lita Chantler (01117) isn't in the weakness pool",
        ),
        // The pool holds one Silver Twilight Acolyte.
        (
            json!([
                { "deck": deck_link(DAISY_STARTER), "basic_weakness": silver_twilight_acolyte::CODE },
                with("basic_weakness", json!(silver_twilight_acolyte::CODE)),
            ]),
            "no copy of Silver Twilight Acolyte (01102) left for investigator 2",
        ),
        (
            json!([playing(ROLAND_STARTER), playing(ROLAND_STARTER)]),
            "Roland Banks (01001) is in the campaign twice",
        ),
        (
            json!(STARTERS.map(playing)),
            "5 living investigators are too many",
        ),
    ] {
        let reason = developer
            .refused(&night_of_the_zealot_of(&investigators))
            .await;
        assert!(reason.contains(named), "{named}: {reason}");
    }
}

#[tokio::test]
async fn a_weakness_pool_that_runs_out_is_refused() {
    let developer = Developer::at(finishing::finishing_registries()).await;

    let reason = developer
        .refused(&two_weaknesses_of(&json!([
            { "deck": deck_link(ROLAND_STARTER), "basic_weakness": amnesia::CODE },
            { "deck": deck_link(DAISY_STARTER) },
            { "deck": deck_link(WENDY_STARTER) },
        ])))
        .await;

    assert!(
        reason.contains("random basic weaknesses needed: 2, but the weakness pool has only 1 left"),
        "{reason}"
    );
}

/// The words are the lobby's import box's, after which investigator's deck it
/// is.
#[tokio::test]
async fn a_deck_the_lobby_would_refuse_is_refused_in_the_same_words() {
    let developer = Developer::at(server::REGISTRIES).await;
    let shotguns = lobby::edited(ROLAND_STARTER, |deck| {
        deck["slots"][UNIMPLEMENTED_SHOTGUN.as_str()] = json!(2);
    });
    let led_by_lita = lobby::edited(ROLAND_STARTER, |deck| {
        deck["investigator_code"] = json!(lita_chantler::CODE);
    });

    for (deck, words) in [
        (
            json!("https://example.com/deck"),
            "\"https://example.com/deck\". That isn't a link to an arkham.build deck.",
        ),
        (
            json!(5),
            "\"5\". That isn't a link to an arkham.build deck.",
        ),
        (json!({ "a": 1 }), "That isn't an arkham.build deck."),
        (
            json!(deck_link("1")),
            "\"https://arkham.build/deck/view/1\". arkham.build has no deck at that link",
        ),
        (
            shotguns,
            "Eldritch can't play every card in this deck yet. Swap these out: 2× Shotgun (4).",
        ),
        (led_by_lita, "Lita Chantler (01117) isn't an investigator."),
    ] {
        let reason = developer
            .refused(&night_of_the_zealot_of(&json!([
                { "deck": deck_link(DAISY_STARTER) },
                { "deck": deck },
            ])))
            .await;
        assert!(
            reason.starts_with(&format!("Investigator 2's deck: {words}")),
            "{reason}"
        );
    }
}

#[tokio::test]
async fn refused_text_is_shown_again_escaped() {
    let developer = Developer::at(server::REGISTRIES).await;
    let typed = "\n\n{ \"campaign\": \"</textarea><script>alert('&amp;')</script>\",\r\n \"investigators\": [] }";

    let page = developer.post(typed).await.text().await.expect("a body");

    assert!(!page.contains("<script>"), "{page}");
    assert_eq!(typed_text(&page), typed);
    let reason = unescaped(between(&page, r#"<p role="alert">"#, "</p>"));
    assert!(
        reason.contains("<script>alert('&amp;')</script>"),
        "{reason}"
    );
}

#[tokio::test]
async fn the_page_links_the_starter_decks_and_its_example_creates_a_campaign_as_it_stands() {
    let developer = Developer::at(server::REGISTRIES).await;
    let page = common::send_with_cookie(
        common::http().get(format!("http://{}{PAGE}", developer.addr)),
        Some(&developer.cookie),
    )
    .await;
    assert_eq!(page.status(), StatusCode::OK);
    let page = page.text().await.expect("a body");
    for starter in STARTERS {
        let link = format!(r#"<a href="{}">"#, deck_link(starter));
        assert!(page.contains(&link), "{link} in {page}");
    }

    let campaign_id = developer.create_typed(&typed_text(&page)).await;

    let (_, view) = developer.open(&campaign_id).await;
    assert_eq!(view.so_far.campaign, night_of_the_zealot::CAMPAIGN.id);
    assert_eq!(lobby::next_scenario(&view), the_gathering::ID);
}

#[tokio::test]
async fn signed_out_the_page_goes_to_the_dev_picker_and_back_and_creates_nothing() {
    let pool = common::memory_pool().await;
    let id = common::test_account(&pool).await;
    let addr = common::serve_dev_auth(pool, true).await;

    let response = common::http()
        .get(format!("http://{addr}{PAGE}"))
        .send()
        .await
        .expect("GET the page");
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let picker = response.headers()[header::LOCATION]
        .to_str()
        .expect("an ASCII Location");
    let picker = common::http()
        .get(format!("http://{addr}{picker}"))
        .send()
        .await
        .expect("GET the picker")
        .text()
        .await
        .expect("a body");
    let return_to = between(&picker, r#"name="return_to" value=""#, "\"");
    let signed_in = common::http()
        .post(format!("http://{addr}/auth/dev"))
        .form(&[
            ("account_id", id.to_string().as_str()),
            ("return_to", return_to),
        ])
        .send()
        .await
        .expect("POST the picker");
    assert_eq!(signed_in.headers()[header::LOCATION], PAGE);

    for body in ["json=%7B%7D", "", "not-the-field=1"] {
        let response = common::http()
            .post(format!("http://{addr}{PAGE}"))
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .expect("POST the page");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{body:?}");
    }
}

/// Signed in with a form the page reads, and signed out with bodies it
/// doesn't.
#[tokio::test]
async fn without_the_flag_or_for_a_public_host_the_page_is_not_found_whatever_the_body() {
    let pool = common::memory_pool().await;
    let (_, cookie) = common::signed_in_app(pool.clone(), common::REGISTRIES).await;
    let json = json!({ "campaign": TEST_CAMPAIGN.id, "investigators": [] }).to_string();
    let form = format!(
        "json={}",
        form_urlencoded::byte_serialize(json.as_bytes()).collect::<String>()
    );

    for (dev_auth, host) in [
        (false, "localhost"),
        (true, "eldritch.gripe"),
        (true, "eldritch.gripe:443"),
    ] {
        let app = common::dev_auth_app(pool.clone(), common::REGISTRIES, dev_auth);
        for method in ["GET", "POST"] {
            for (cookie, content_type, body) in [
                (
                    cookie.as_str(),
                    "application/x-www-form-urlencoded",
                    form.as_str(),
                ),
                ("", "application/x-www-form-urlencoded", ""),
                ("", "text/plain", "json"),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(PAGE)
                    .header(header::HOST, host)
                    .header(header::COOKIE, cookie)
                    .header(header::CONTENT_TYPE, content_type)
                    .body(Body::from(body.to_owned()))
                    .expect("build the request");
                let response = app.clone().oneshot(request).await.expect("a response");
                assert_eq!(
                    response.status(),
                    StatusCode::NOT_FOUND,
                    "{method} for {host}, --dev-auth {dev_auth}: {body:?}"
                );
            }
        }
    }
}

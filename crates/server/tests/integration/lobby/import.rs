//! Import: a member pastes an arkham.build deck link, or the JSON the site
//! exports, into the lobby, and the server fetches the deck from a fake
//! arkham.build, maps its reprints and checks every card can be played.
//!
//! These campaigns are of Night of the Zealot, served the production
//! registries, so Start seats real investigators with the imported cards.
//! Every variant of a deck is a starter deck edited here.

use card_dsl::card_data::CardCode;
use cards::codes::{
    PARALLEL_ROLAND, REVISED_CORE_45_AUTOMATIC, REVISED_CORE_ROLAND, UNIMPLEMENTED_SHOTGUN,
};
use cards::decklist::{ImportRefusal, UnplayableCard};
use cards::impls::{
    automatic_45, blinding_light_2, bulletproof_vest, cryptic_research, daisy_walker,
    elder_sign_amulet, elusive, elusive_t4, hot_streak, leo_de_luca_1, lita_chantler, lucky_2,
    paranoia, roland_banks, skids_otoole, wendy_adams,
};
use game_core::card_registry::CardRegistry;
use game_core::engine::Registries;
use protocol::lobby::{DeckRefusal, LobbyRefusal, LobbyView};
use protocol::ClientMessage;
use serde_json::json;

use super::{
    assert_still_open, begin_seen_by_both, deck_link, edited, import, import_seen_by_both,
    only_pick, pick_seen_by_both, recv_hello, recv_lobby, recv_refusal, serve_deck, store_record,
    stored_record, tal_and_sam_at_the_gathering, TwoMembers,
};
use crate::common::arkham_build::{
    starter, starter_decklist, Answer, Endpoint, DAISY_STARTER, ROLAND_STARTER, SKIDS_STARTER,
    STARTERS, WENDY_STARTER,
};
use crate::common::{self, Client};

/// The production card registry with Paranoia 01097 alone in the weakness
/// pool, so the random basic weakness Begin campaign draws is known.
const PARANOIA_POOL: CardRegistry = cards::REGISTRY.with_weakness_pool(|| {
    const POOL: &[CardCode] = &[paranoia::CODE];
    POOL
});

/// The production registries, with [`PARANOIA_POOL`].
const PARANOIA_ONLY: Registries = Registries {
    cards: &PARANOIA_POOL,
    ..server::REGISTRIES
};

/// A code that is no card: a deck can name one, and the corpus doesn't hold
/// it.
const UNKNOWN_CODE: CardCode = CardCode::from_static("99999");

/// Codes as `CardCode`s, for comparing with a stored deck.
fn codes(codes: &[&'static str]) -> Vec<CardCode> {
    codes
        .iter()
        .map(|code| CardCode::from_static(code))
        .collect()
}

/// Daisy's starter deck as arkham.build lists it, less its `01000`, in
/// ascending code order: her signatures, 30 counted cards.
const DAISY_STARTER_CARDS: &[&str] = &[
    "01008", "01009", "01030", "01031", "01032", "01033", "01034", "01035", "01036", "01037",
    "01038", "01039", "01058", "01059", "01060", "01061", "01062", "01063", "01064", "01065",
    "01066", "01067", "01086", "01086", "01087", "01087", "01088", "01088", "01090", "01090",
    "01092", "01092",
];

/// The arkham.build link to the deck `id`, with the slug the site appends.
fn slugged_link(id: &str) -> String {
    format!("{}/a-deck-name", deck_link(id))
}

/// Every card the starter deck `id` holds once imported, a copy at a time,
/// in ascending code order.
fn starter_cards(id: &str) -> Vec<CardCode> {
    starter_decklist(id).cards().collect()
}

/// The imported cards of `view`'s one pick, a copy at a time.
fn imported_cards(view: &LobbyView) -> Vec<CardCode> {
    only_pick(view).deck.decklist.cards().collect()
}

/// The next frame on `ws`, which must refuse a deck: the box it names and why.
async fn recv_deck_refusal(ws: &mut Client) -> (Option<CardCode>, DeckRefusal) {
    match recv_refusal(ws).await {
        LobbyRefusal::DeckRefused { replaces, reason } => (replaces, reason),
        other => panic!("expected a DeckRefused, got {other:?}"),
    }
}

/// Tal begins the campaign and starts it; returns the roster's decks Start
/// stored, in seating order.
async fn begin_and_start(members: &mut TwoMembers) -> Vec<(CardCode, Vec<CardCode>)> {
    begin_seen_by_both(members).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;
    let _ = recv_hello(&mut members.sam_ws).await;
    let game_id = common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("Start made a current game");
    common::stored_inputs(&members.pool, game_id.as_str())
        .await
        .roster
        .into_iter()
        .map(|entry| (entry.investigator, entry.deck))
        .collect()
}

/// The lobby a new connection of Tal's is sent: what is stored and held now.
async fn lobby_now(members: &TwoMembers) -> LobbyView {
    let mut ws = common::connect(members.addr, &members.campaign_id).await;
    recv_lobby(&mut ws).await.1
}

#[tokio::test]
async fn a_link_picks_its_investigator_with_its_deck_and_start_seats_it() {
    let mut members = tal_and_sam_at_the_gathering(PARANOIA_ONLY).await;

    let view = import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &deck_link(DAISY_STARTER),
    )
    .await;

    let pick = only_pick(&view);
    assert_eq!(pick.investigator, daisy_walker::CODE);
    assert_eq!(pick.account, members.sam);
    let deck = &pick.deck;
    assert_eq!(deck.name, "Daisy Walker Starter Deck");
    assert_eq!(
        deck.link.as_deref(),
        Some("https://arkham.build/deck/view/2624938")
    );
    assert_eq!(
        imported_cards(&view),
        codes(DAISY_STARTER_CARDS),
        "the decklist both see: the signatures kept, the 01000 left out"
    );

    let roster = begin_and_start(&mut members).await;

    let mut seated = codes(DAISY_STARTER_CARDS);
    seated.push(paranoia::CODE);
    assert_eq!(
        roster,
        [(daisy_walker::CODE, seated)],
        "the listed cards in code order, then the weakness Begin campaign drew"
    );
}

#[tokio::test]
async fn each_starter_deck_imports_from_a_link_and_from_pasted_json_and_start_seats_it() {
    for id in STARTERS {
        let json = starter(id).to_string();
        for pasted in [deck_link(id), json] {
            let mut members = tal_and_sam_at_the_gathering(PARANOIA_ONLY).await;
            let view = import_seen_by_both(&mut members.tal_ws, &mut members.sam_ws, &pasted).await;
            let investigator = only_pick(&view).investigator.clone();
            assert_eq!(
                investigator.as_str(),
                starter(id)["investigator_code"].as_str().expect("a code"),
                "{id}"
            );

            let roster = begin_and_start(&mut members).await;

            let mut seated = starter_cards(id);
            seated.push(paranoia::CODE);
            assert_eq!(roster, [(investigator, seated)], "{id} from {pasted:.40}");
        }
    }
}

/// A deck upgraded with cards that cost experience. No investigator could
/// legally hold all seven, but import checks only that each can be played.
#[tokio::test]
async fn a_deck_holding_experience_cards_imports_and_start_seats_it() {
    let upgrades = [
        cryptic_research::CODE,
        leo_de_luca_1::CODE,
        hot_streak::CODE,
        blinding_light_2::CODE,
        lucky_2::CODE,
        bulletproof_vest::CODE,
        elder_sign_amulet::CODE,
    ];
    let mut members = tal_and_sam_at_the_gathering(PARANOIA_ONLY).await;
    let link = serve_deck(
        &members,
        "daisyUpgraded12",
        edited(DAISY_STARTER, |deck| {
            for code in &upgrades {
                deck["slots"][code.as_str()] = json!(1);
            }
        }),
    );
    let mut listed = codes(DAISY_STARTER_CARDS);
    listed.extend(upgrades.clone());
    listed.sort();

    let view = import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &link).await;
    assert_eq!(imported_cards(&view), listed);

    let roster = begin_and_start(&mut members).await;
    listed.push(paranoia::CODE);
    assert_eq!(roster, [(daisy_walker::CODE, listed)]);
}

#[tokio::test]
async fn pasted_json_has_no_link_and_surrounding_whitespace_is_ignored() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let pasted = format!("\n  {}  \n", starter(WENDY_STARTER));

    let view = import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &pasted).await;

    let pick = only_pick(&view);
    assert_eq!(pick.investigator, wendy_adams::CODE);
    let deck = &pick.deck;
    assert_eq!(deck.link, None);
    assert_eq!(deck.name, "Wendy Adams Starter Deck");
}

#[tokio::test]
async fn a_link_with_a_trailing_slug_or_no_scheme_imports() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let link = serve_deck(&members, "daisyAbcDef1234", starter(DAISY_STARTER));

    let view = import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &slugged_link("daisyAbcDef1234"),
    )
    .await;
    assert_eq!(only_pick(&view).investigator, daisy_walker::CODE);
    assert_eq!(
        only_pick(&view).deck.link.as_deref(),
        Some(link.as_str()),
        "stored without its slug"
    );

    let bare = "arkham.build/deck/view/daisyAbcDef1234";
    import(&mut members.sam_ws, bare, Some(&daisy_walker::CODE)).await;
    let _ = recv_lobby(&mut members.sam_ws).await;
    let view = recv_lobby(&mut members.tal_ws).await.1;
    assert_eq!(only_pick(&view).investigator, daisy_walker::CODE);
}

/// An `ArkhamDB` deck, an `ArkhamDB` decklist, and an old arkham.build share
/// each come by a link of their own.
#[tokio::test]
async fn arkhamdb_decks_and_decklists_and_old_shares_import() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    // Only `share/<id>?type=decklist` serves this number.
    members.arkham_build.answer(
        Endpoint::Decklist,
        "31415",
        Answer::Json(starter(ROLAND_STARTER)),
    );
    members
        .arkham_build
        .history("p38oldShareAbcd", vec![starter(WENDY_STARTER)]);

    let view = import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        "https://arkham.build/deck/view/2624938",
    )
    .await;
    assert_eq!(picked(&view), [daisy_walker::CODE]);
    let view = import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        "https://arkham.build/decklist/view/31415/roland-starter",
    )
    .await;
    assert_eq!(picked(&view), [daisy_walker::CODE, roland_banks::CODE]);
    let view = import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        "https://arkham.build/share/p38oldShareAbcd",
    )
    .await;
    assert_eq!(
        picked(&view),
        [daisy_walker::CODE, roland_banks::CODE, wendy_adams::CODE]
    );
    assert_eq!(
        view.picks[1].deck.link.as_deref(),
        Some("https://arkham.build/decklist/view/31415")
    );
}

/// The investigators `view` picks, in order.
fn picked(view: &LobbyView) -> Vec<CardCode> {
    view.picks
        .iter()
        .map(|pick| pick.investigator.clone())
        .collect()
}

/// An upgraded arkham.build deck's old link finds the newest version, which
/// `share_history` lists first.
#[tokio::test]
async fn an_old_link_to_an_upgraded_deck_imports_its_newest_version() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let upgraded = edited(DAISY_STARTER, |deck| {
        deck["name"] = json!("Daisy, upgraded");
    });
    members
        .arkham_build
        .history("daisyOldVersion", vec![upgraded, starter(DAISY_STARTER)]);

    let view = import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &deck_link("daisyOldVersion"),
    )
    .await;

    assert_eq!(only_pick(&view).deck.name, "Daisy, upgraded");
}

#[tokio::test]
async fn a_deck_holding_unplayable_cards_is_refused_naming_each_and_the_deck_held_stays() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &deck_link(ROLAND_STARTER),
    )
    .await;
    // Shotgun 01029 is in the corpus and not implemented; 99999 is no card.
    let link = serve_deck(
        &members,
        "rolandShotgun12",
        edited(ROLAND_STARTER, |deck| {
            deck["slots"][UNIMPLEMENTED_SHOTGUN.as_str()] = json!(2);
            deck["slots"][UNKNOWN_CODE.as_str()] = json!(1);
        }),
    );

    import(&mut members.sam_ws, &link, Some(&roland_banks::CODE)).await;

    assert_eq!(
        recv_deck_refusal(&mut members.sam_ws).await,
        (
            Some(roland_banks::CODE),
            DeckRefusal::Import(ImportRefusal::Unplayable {
                cards: vec![
                    UnplayableCard {
                        code: UNIMPLEMENTED_SHOTGUN,
                        name: Some("Shotgun".to_string()),
                        count: 2,
                    },
                    UnplayableCard {
                        code: UNKNOWN_CODE,
                        name: None,
                        count: 1,
                    },
                ]
            })
        )
    );
    assert_still_open(&mut members.tal_ws).await;
    let view = lobby_now(&members).await;
    assert_eq!(
        only_pick(&view).deck.name,
        "Roalnd Banks Starter Deck",
        "Sam keeps the deck they had"
    );
}

/// arkham.build never lists a taboo version's code, `01050-t4`: a deck names
/// its list instead. One that does holds a card Eldritch doesn't have, though
/// the version is implemented.
#[tokio::test]
async fn a_deck_listing_a_taboo_versions_code_is_refused_as_holding_an_unknown_card() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let link = serve_deck(
        &members,
        "skidsVersion123",
        edited(SKIDS_STARTER, |deck| {
            deck["taboo_id"] = json!(10);
            deck["slots"][elusive_t4::CODE.as_str()] = json!(1);
        }),
    );

    import(&mut members.sam_ws, &link, None).await;

    assert_eq!(
        recv_deck_refusal(&mut members.sam_ws).await,
        (
            None,
            DeckRefusal::Import(ImportRefusal::Unplayable {
                cards: vec![UnplayableCard {
                    code: elusive_t4::CODE,
                    name: None,
                    count: 1,
                }]
            })
        )
    );
}

/// Skids' starter deck on taboo list 10: the lobby and the database keep
/// Elusive's printed code beside the list's number, and Start seats list 10's
/// version of it.
#[tokio::test]
async fn a_deck_on_a_taboo_list_keeps_printed_codes_and_start_seats_its_versions() {
    let mut members = tal_and_sam_at_the_gathering(PARANOIA_ONLY).await;
    let link = serve_deck(
        &members,
        "skidsTaboo12345",
        edited(SKIDS_STARTER, |deck| deck["taboo_id"] = json!(10)),
    );

    let view = import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &link).await;
    let printed = starter_cards(SKIDS_STARTER);
    assert!(printed.contains(&elusive::CODE), "{printed:?}");
    assert_eq!(imported_cards(&view), printed);
    assert_eq!(lobby_now(&members).await.picks, view.picks);

    let roster = begin_and_start(&mut members).await;

    let mut seated: Vec<CardCode> = printed
        .into_iter()
        .map(|code| {
            if code == elusive::CODE {
                elusive_t4::CODE
            } else {
                code
            }
        })
        .collect();
    seated.push(paranoia::CODE);
    assert_eq!(roster, [(skids_otoole::CODE, seated)]);
}

/// A Revised Core Set owner's deck names Roland 01501 and .45 Automatic 01516.
#[tokio::test]
async fn reprint_codes_import_as_the_cards_they_reprint() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let link = serve_deck(
        &members,
        "rolandRevised12",
        edited(ROLAND_STARTER, |deck| {
            deck["investigator_code"] = json!(REVISED_CORE_ROLAND.as_str());
            let slots = deck["slots"].as_object_mut().expect("slots");
            slots.remove(automatic_45::CODE.as_str());
            slots.insert(REVISED_CORE_45_AUTOMATIC.to_string(), json!(1));
        }),
    );

    let view = import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &link).await;

    assert_eq!(only_pick(&view).investigator, roland_banks::CODE);
    let cards = imported_cards(&view);
    assert!(cards.contains(&automatic_45::CODE), "{cards:?}");
    assert!(!cards.contains(&REVISED_CORE_45_AUTOMATIC), "{cards:?}");
    assert_eq!(cards, starter_cards(ROLAND_STARTER));
}

#[tokio::test]
async fn a_parallel_roland_is_refused_as_parallel() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let link = serve_deck(
        &members,
        "rolandParallel1",
        edited(ROLAND_STARTER, |deck| {
            deck["meta"] = json!(json!({ "alternate_front": PARALLEL_ROLAND }).to_string());
        }),
    );

    import(&mut members.sam_ws, &link, None).await;

    assert_eq!(
        recv_deck_refusal(&mut members.sam_ws).await,
        (
            None,
            DeckRefusal::Import(ImportRefusal::Parallel {
                investigator: PARALLEL_ROLAND
            })
        )
    );
}

/// arkham.build's own test deck has Roland with the Revised Core Roland on
/// both sides: the same investigator, not a parallel.
#[tokio::test]
async fn a_roland_whose_sides_name_his_reprint_imports() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let link = serve_deck(
        &members,
        "rolandSides1501",
        edited(ROLAND_STARTER, |deck| {
            let sides = json!({
                "alternate_front": REVISED_CORE_ROLAND,
                "alternate_back": REVISED_CORE_ROLAND,
            });
            deck["meta"] = json!(sides.to_string());
        }),
    );

    let view = import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &link).await;

    assert_eq!(only_pick(&view).investigator, roland_banks::CODE);
}

#[tokio::test]
async fn a_deck_for_an_investigator_another_member_holds_is_refused() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    import_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &deck_link(DAISY_STARTER),
    )
    .await;

    import(&mut members.sam_ws, &deck_link(DAISY_STARTER), None).await;

    assert_eq!(
        recv_refusal(&mut members.sam_ws).await,
        LobbyRefusal::Taken {
            investigator: daisy_walker::CODE,
            by: members.tal,
        }
    );
}

#[tokio::test]
async fn a_deck_for_another_investigator_in_a_replace_box_is_refused_and_the_deck_stays() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &deck_link(DAISY_STARTER),
    )
    .await;

    import(
        &mut members.sam_ws,
        &deck_link(ROLAND_STARTER),
        Some(&daisy_walker::CODE),
    )
    .await;

    assert_eq!(
        recv_deck_refusal(&mut members.sam_ws).await,
        (
            Some(daisy_walker::CODE),
            DeckRefusal::OtherInvestigator {
                investigator: roland_banks::CODE
            }
        )
    );
    let view = lobby_now(&members).await;
    assert_eq!(picked(&view), [daisy_walker::CODE]);
    assert_eq!(only_pick(&view).deck.name, "Daisy Walker Starter Deck");
}

/// A replace box swaps the deck and keeps the pick's place: Sam replaces the
/// starter deck Daisy was picked with by an upgraded one.
#[tokio::test]
async fn a_deck_in_a_replace_box_replaces_the_picks_deck_in_its_place() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    pick_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &daisy_walker::CODE,
    )
    .await;
    import_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &deck_link(ROLAND_STARTER),
    )
    .await;

    let upgraded = edited(DAISY_STARTER, |deck| {
        deck["name"] = json!("Daisy, upgraded");
    });
    let link = serve_deck(&members, "daisyUpgraded12", upgraded);

    import(&mut members.sam_ws, &link, Some(&daisy_walker::CODE)).await;
    let _ = recv_lobby(&mut members.sam_ws).await;
    let view = recv_lobby(&mut members.tal_ws).await.1;

    assert_eq!(picked(&view), [daisy_walker::CODE, roland_banks::CODE]);
    let daisy = &view.picks[0];
    assert_eq!(daisy.account, members.sam);
    assert_eq!(daisy.deck.name, "Daisy, upgraded");
}

/// Each way a fetch fails reaches the member who pasted the link, naming
/// why.
#[tokio::test]
async fn a_missing_deck_an_outage_and_something_not_a_deck_are_each_refused_saying_so() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let fake = &members.arkham_build;
    fake.answer(Endpoint::History, "rateLimited1234", Answer::Status(429));
    fake.answer(Endpoint::History, "outage123456789", Answer::Status(503));
    fake.answer(
        Endpoint::History,
        "htmlInstead1234",
        Answer::Text("<html></html>"),
    );
    fake.answer(
        Endpoint::History,
        "notADeck1234567",
        Answer::Json(json!([{ "name": "?" }])),
    );

    let cases = [
        (deck_link("deviceOnly12345"), DeckRefusal::NotFound),
        (deck_link("9999999"), DeckRefusal::NotFound),
        (
            deck_link("rateLimited1234"),
            DeckRefusal::Unreachable { status: Some(429) },
        ),
        (
            deck_link("outage123456789"),
            DeckRefusal::Unreachable { status: Some(503) },
        ),
        (deck_link("htmlInstead1234"), DeckRefusal::NotADeck),
        (deck_link("notADeck1234567"), DeckRefusal::NotADeck),
        ("{ not json".to_string(), DeckRefusal::NotADeck),
        (r#"{"name": "no slots"}"#.to_string(), DeckRefusal::NotADeck),
        (
            "https://arkhamdb.com/deck/view/2624938".to_string(),
            DeckRefusal::NotALink,
        ),
        ("Daisy please".to_string(), DeckRefusal::NotALink),
    ];
    for (pasted, reason) in cases {
        import(&mut members.sam_ws, &pasted, None).await;
        assert_eq!(
            recv_deck_refusal(&mut members.sam_ws).await,
            (None, reason),
            "{pasted}"
        );
    }
    assert!(lobby_now(&members).await.picks.is_empty());
}

/// A link pasted once the campaign has begun is refused as begun before it is
/// fetched, so it costs nothing of arkham.build's rate limit.
#[tokio::test]
async fn a_link_pasted_after_begin_campaign_is_refused_as_begun_without_a_fetch() {
    let mut members = tal_and_sam_at_the_gathering(PARANOIA_ONLY).await;
    import_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &deck_link(ROLAND_STARTER),
    )
    .await;
    begin_seen_by_both(&mut members).await;
    let fetched = members.arkham_build.requests();

    import(&mut members.sam_ws, &deck_link(DAISY_STARTER), None).await;

    assert_eq!(recv_refusal(&mut members.sam_ws).await, LobbyRefusal::Begun);
    assert_eq!(
        members.arkham_build.requests(),
        fetched,
        "nothing was fetched"
    );
}

#[tokio::test]
async fn a_restart_mid_lobby_keeps_the_imported_deck() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let link = serve_deck(
        &members,
        "rolandTaboo1234",
        edited(ROLAND_STARTER, |deck| deck["taboo_id"] = json!(9)),
    );
    let before = import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &link).await;

    let restarted = common::spawn_server_on(members.pool.clone(), server::REGISTRIES).await;
    let mut ws = common::connect(restarted, &members.campaign_id).await;
    let (_, after, _) = recv_lobby(&mut ws).await;

    assert_eq!(after.picks, before.picks);
    assert_eq!(only_pick(&after).deck.decklist.taboo, Some(9));
}

/// Lita Chantler 01117 is left out of every imported list, and seated from
/// the campaign record once it says she is earned.
#[tokio::test]
async fn an_investigator_who_earned_lita_is_seated_with_her_whatever_the_list_says() {
    let mut members = tal_and_sam_at_the_gathering(PARANOIA_ONLY).await;
    let link = serve_deck(
        &members,
        "rolandWithLita1",
        edited(ROLAND_STARTER, |deck| {
            deck["slots"][lita_chantler::CODE.as_str()] = json!(1);
        }),
    );
    let view = import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &link).await;
    assert!(
        !imported_cards(&view).contains(&lita_chantler::CODE),
        "not yet earned"
    );
    begin_seen_by_both(&mut members).await;
    let record = stored_record(&members.pool, &members.campaign_id).await;
    let mut roland = record.investigators()[&roland_banks::CODE].clone();
    roland.earned_cards.push(lita_chantler::CODE);
    store_record(
        &members.pool,
        &members.campaign_id,
        &record.with_investigator(roland_banks::CODE, roland),
    )
    .await;

    // The room caches the record: a restart reads the one stored.
    let restarted = common::spawn_server_on(members.pool.clone(), PARANOIA_ONLY).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    let _ = super::recv_page(&mut tal_ws).await;
    common::send(&mut tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut tal_ws).await;

    let game_id = common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("Start made a current game");
    let roster = common::stored_inputs(&members.pool, game_id.as_str())
        .await
        .roster;
    let mut seated = starter_cards(ROLAND_STARTER);
    seated.push(paranoia::CODE);
    seated.push(lita_chantler::CODE);
    assert_eq!(
        roster[0].deck, seated,
        "the list, the drawn weakness, then the earned cards"
    );
}

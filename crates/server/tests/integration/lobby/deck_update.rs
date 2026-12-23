//! Updating a deck between scenarios: the investigator's holder checks the
//! link the campaign keeps, or what they paste, is told what it would change,
//! and confirms exactly the deck they were shown.
//!
//! Most tests begin Night of the Zealot with Sam's Daisy, imported by the link
//! to an arkham.build deck of hers, and Tal's Roland. The upgrade is her
//! starter deck with two level 0 cards out and two Cryptic Research 01043 in,
//! served as the newest version of that deck. Those that need a used
//! investigator finish the finishing scenario first.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::codes::{
    PARALLEL_ROLAND, REVISED_CORE_45_AUTOMATIC, REVISED_CORE_ROLAND,
    UNIMPLEMENTED_MAGNIFYING_GLASS_1,
};
use cards::decklist::{ImportRefusal, UnplayableCard};
use cards::impls::{
    automatic_45, cover_up, cryptic_research, daisy_walker, lita_chantler, magnifying_glass,
    paranoia, roland_banks, wendy_adams, working_a_hunch,
};
use game_core::state::InvestigatorFate;
use protocol::campaign_page::{CampaignInvestigator, CampaignPageRefusal, CampaignPageView};
use protocol::deck_update::{
    CheckNumber, CheckedDeck, DeckDifference, TabooListChange, UpdateAnswer,
};
use protocol::lobby::DeckRefusal;
use protocol::{ClientMessage, ServerMessage};
use serde_json::{json, Value};

use super::abandon::abandon_seen_by_both;
use super::adding::sam_adds_wendy;
use super::notes::{half_done_warning, leave_half_done};
use super::offers::{accepted, answered_by, seated_deck, tal_starts};
use super::{
    assert_still_open, begin_seen_by_both, deck_link, edited, import_seen_by_both, page_now,
    page_seen_by_both, pick_seen_by_both, ready_everyone, recv_hello, recv_page, serve_deck,
    sit_out, store_record, stored_record, tal_and_sam_at_the_gathering, TwoMembers,
};
use crate::common::arkham_build::{
    starter, starter_decklist, Answer, Endpoint, DAISY_STARTER, ROLAND_STARTER,
};
use crate::common::finishing::{self, FINISHING_CAMPAIGN};
use crate::common::{self, Client, OTHER_ACCOUNT};
use crate::scenario_result;

/// The id of the arkham.build deck Sam imports for Daisy, whose link the
/// campaign keeps.
const DAISYS_DECK: &str = "daisyFirstVersion";

/// The first check a connection makes.
pub(super) const FIRST: CheckNumber = CheckNumber(1);

/// The check after it.
const SECOND: CheckNumber = CheckNumber(2);

/// `deck`, a starter's JSON, with `count` copies of `card`, or without it at
/// zero.
fn set_count(deck: &mut Value, card: &CardCode, count: u32) {
    let slots = deck["slots"].as_object_mut().expect("slots");
    if count == 0 {
        slots.remove(card.as_str());
    } else {
        slots.insert(card.to_string(), json!(count));
    }
}

/// Daisy's starter deck, upgraded: Magnifying Glass 01030 and Working a Hunch
/// 01037 out, two Cryptic Research 01043 in.
fn upgraded() -> Value {
    edited(DAISY_STARTER, |deck| {
        deck["name"] = json!("Daisy, upgraded");
        set_count(deck, &magnifying_glass::CODE, 0);
        set_count(deck, &working_a_hunch::CODE, 0);
        set_count(deck, &cryptic_research::CODE, 2);
    })
}

/// What [`upgraded`] adds to and removes from her starter deck.
fn upgrades_difference() -> DeckDifference {
    DeckDifference {
        added: BTreeMap::from([(cryptic_research::CODE, 2)]),
        removed: BTreeMap::from([(magnifying_glass::CODE, 1), (working_a_hunch::CODE, 1)]),
        ..DeckDifference::default()
    }
}

/// Serve [`upgraded`] as the newest version of Daisy's deck.
fn serve_upgrade(members: &TwoMembers) {
    members
        .arkham_build
        .history(DAISYS_DECK, vec![upgraded(), starter(DAISY_STARTER)]);
}

/// Night of the Zealot, begun with Sam's Daisy, imported from
/// [`DAISYS_DECK`], and Tal's Roland, both ready.
async fn begun() -> TwoMembers {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let link = serve_deck(&members, DAISYS_DECK, starter(DAISY_STARTER));
    import_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, &link).await;
    pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;
    begin_seen_by_both(&mut members).await;
    members
}

/// Send a `CheckDeckUpdate` numbered `check` of `investigator` on `ws`, of
/// what is `pasted` or of the link the campaign keeps.
async fn send_check(
    ws: &mut Client,
    check: CheckNumber,
    investigator: &CardCode,
    pasted: Option<&str>,
) {
    common::send(
        ws,
        &ClientMessage::CheckDeckUpdate {
            check,
            investigator: investigator.clone(),
            pasted: pasted.map(str::to_string),
        },
    )
    .await;
}

/// The next frame on `ws`, which must answer the check numbered `check`, or
/// its confirm.
async fn recv_answer(ws: &mut Client, check: CheckNumber) -> UpdateAnswer {
    match common::recv_within(ws).await {
        ServerMessage::DeckUpdate {
            check: answered,
            answer,
        } => {
            assert_eq!(answered, check, "the answer names its check");
            answer
        }
        other => panic!("expected a DeckUpdate, got {other:?}"),
    }
}

/// Check `investigator`'s update on `ws` as [`send_check`] does, and read its
/// answer.
async fn check(
    ws: &mut Client,
    number: CheckNumber,
    investigator: &CardCode,
    pasted: Option<&str>,
) -> UpdateAnswer {
    send_check(ws, number, investigator, pasted).await;
    recv_answer(ws, number).await
}

/// The deck `answer` says was checked.
fn checked(answer: UpdateAnswer) -> CheckedDeck {
    match answer {
        UpdateAnswer::Checked(checked) => checked,
        other => panic!("expected a checked deck, got {other:?}"),
    }
}

/// [`check`] Sam's Daisy as [`FIRST`], which must find a deck.
pub(super) async fn sam_checks_daisy(
    members: &mut TwoMembers,
    pasted: Option<&str>,
) -> CheckedDeck {
    checked(check(&mut members.sam_ws, FIRST, &daisy_walker::CODE, pasted).await)
}

/// Send a `ConfirmDeckUpdate` of `investigator` on `ws`, of the check numbered
/// `check`.
async fn send_confirm(ws: &mut Client, check: CheckNumber, investigator: &CardCode) {
    common::send(
        ws,
        &ClientMessage::ConfirmDeckUpdate {
            check,
            investigator: investigator.clone(),
        },
    )
    .await;
}

/// [`sam_confirms`] the check numbered `check` of Daisy.
pub(super) async fn sam_confirms_daisy(
    members: &mut TwoMembers,
    check: CheckNumber,
) -> CampaignPageView {
    sam_confirms(members, check, &daisy_walker::CODE).await
}

/// Sam confirms the check numbered `check` of `investigator`: both sockets
/// read the page it brings, and Sam's then the answer. Returns the view Tal's
/// socket was sent.
async fn sam_confirms(
    members: &mut TwoMembers,
    check: CheckNumber,
    investigator: &CardCode,
) -> CampaignPageView {
    let view = page_seen_by_both(members, false, async |ws| {
        send_confirm(ws, check, investigator).await;
    })
    .await;
    assert_eq!(
        recv_answer(&mut members.sam_ws, check).await,
        UpdateAnswer::Confirmed
    );
    view
}

/// A confirm sent on `ws` of `investigator`'s check numbered `check` is
/// refused, asking for a new check.
async fn assert_check_again(ws: &mut Client, check: CheckNumber, investigator: &CardCode) {
    send_confirm(ws, check, investigator).await;
    assert_eq!(
        recv_answer(ws, check).await,
        UpdateAnswer::Refused(CampaignPageRefusal::CheckAgain)
    );
}

/// `view`'s row for `investigator`.
fn row<'a>(view: &'a CampaignPageView, investigator: &CardCode) -> &'a CampaignInvestigator {
    view.investigator(investigator)
        .expect("the page has the investigator")
}

/// The name stored with the deck of `investigator`, which no page shows.
async fn stored_deck_name(members: &TwoMembers, investigator: &CardCode) -> String {
    let (name,): (String,) = sqlx::query_as(
        "SELECT deck_name FROM campaign_investigators WHERE campaign_id = ? AND investigator = ?",
    )
    .bind(&members.campaign_id)
    .bind(investigator.as_str())
    .fetch_one(&members.pool)
    .await
    .expect("the investigator is stored");
    name
}

/// Sam's Daisy and Tal's Roland have finished the finishing scenario, and
/// Daisy's deck was upgraded since. Both picked by the links to their
/// starter decks.
async fn upgraded_after_a_scenario() -> TwoMembers {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    members
        .arkham_build
        .answer(Endpoint::Deck, DAISY_STARTER, Answer::Json(upgraded()));
    members
}

/// The link first imported finds the newest version. The answer
/// reaches Sam's connection alone, and the page is as it was, ready mark
/// included.
#[tokio::test]
async fn a_check_tells_only_its_sender_what_the_newest_version_changes_and_stores_nothing() {
    let mut members = begun().await;
    let before = page_now(&members).await;
    serve_upgrade(&members);

    let checked = sam_checks_daisy(&mut members, None).await;

    assert_eq!(checked.difference, upgrades_difference());
    assert_eq!(checked.deck.name, "Daisy, upgraded");
    assert_eq!(checked.deck.link, Some(deck_link(DAISYS_DECK)));
    assert_still_open(&mut members.tal_ws).await;
    assert_still_open(&mut members.sam_ws).await;
    let after = page_now(&members).await;
    assert_eq!(after, before);
    assert!(row(&after, &daisy_walker::CODE).ready);
}

/// arkham.build's complaint is the checked deck's warning, and doesn't stop
/// the update. Its taboo list is no warning.
#[tokio::test]
async fn a_checked_deck_with_warnings_says_them_and_can_be_confirmed() {
    let mut members = begun().await;
    let mut flagged = upgraded();
    leave_half_done(&mut flagged);
    flagged["taboo_id"] = json!(9);
    let link = serve_deck(&members, "daisyFlagged12", flagged);

    let checked = sam_checks_daisy(&mut members, Some(&link)).await;
    let warnings = [half_done_warning()];
    assert_eq!(checked.deck.decklist.warnings, warnings);

    let view = sam_confirms_daisy(&mut members, FIRST).await;
    assert_eq!(
        row(&view, &daisy_walker::CODE).decklist.warnings,
        warnings,
        "every member is sent them"
    );
}

/// Sam moves Daisy's deck to a taboo list on arkham.build and touches no card.
/// The confirm keeps the list, which every member is sent.
#[tokio::test]
async fn a_deck_that_changes_only_its_taboo_list_says_so_and_can_be_confirmed() {
    let mut members = begun().await;
    let on_list_10 = edited(DAISY_STARTER, |deck| deck["taboo_id"] = json!(10));
    members
        .arkham_build
        .history(DAISYS_DECK, vec![on_list_10, starter(DAISY_STARTER)]);

    let checked = sam_checks_daisy(&mut members, None).await;
    assert_eq!(
        checked.difference,
        DeckDifference {
            taboo: Some(TabooListChange {
                from: None,
                to: Some(10),
            }),
            ..DeckDifference::default()
        }
    );

    let view = sam_confirms_daisy(&mut members, FIRST).await;
    assert_eq!(row(&view, &daisy_walker::CODE).decklist.taboo, Some(10));
}

/// Roland 01501 and .45 Automatic 01516 are Roland 01001 and .45 Automatic
/// 01016. A basic weakness and Lita in the list are the campaign's to supply.
#[tokio::test]
async fn a_reprint_and_what_the_campaign_supplies_are_no_difference() {
    let mut members = begun().await;
    let link = serve_deck(
        &members,
        "rolandRevised12",
        edited(ROLAND_STARTER, |deck| {
            deck["investigator_code"] = json!(REVISED_CORE_ROLAND.as_str());
            set_count(deck, &automatic_45::CODE, 0);
            set_count(deck, &REVISED_CORE_45_AUTOMATIC, 1);
            set_count(deck, &paranoia::CODE, 1);
            set_count(deck, &lita_chantler::CODE, 1);
        }),
    );

    let answer = check(&mut members.tal_ws, FIRST, &roland_banks::CODE, Some(&link)).await;

    assert_eq!(checked(answer).difference, DeckDifference::default());
}

/// Cover Up 01007 is Roland's own weakness, so it comes from the list. The
/// rules forbid dropping it (`glossary/Campaign_Play.md`: *"Weakness cards and
/// cards that must be included in an investigator's deck may not be removed
/// while that investigator is purchasing new cards."*), and players are
/// trusted with that.
#[tokio::test]
async fn a_signature_card_the_new_list_drops_shows_as_removed_and_isnt_refused() {
    let mut members = begun().await;
    let link = serve_deck(
        &members,
        "rolandNoCover12",
        edited(ROLAND_STARTER, |deck| {
            set_count(deck, &cover_up::CODE, 0);
        }),
    );

    let answer = check(&mut members.tal_ws, FIRST, &roland_banks::CODE, Some(&link)).await;

    assert_eq!(
        checked(answer).difference,
        DeckDifference {
            removed: BTreeMap::from([(cover_up::CODE, 1)]),
            ..DeckDifference::default()
        }
    );
}

/// Between the check and the confirm, arkham.build has a newer version, which
/// isn't fetched. The confirm is on the page every member is sent, with the
/// ready mark taken back.
#[tokio::test]
async fn confirming_applies_the_deck_shown_though_a_newer_one_is_served_and_takes_ready_back() {
    let mut members = begun().await;
    serve_upgrade(&members);
    let shown = sam_checks_daisy(&mut members, None).await;
    members.arkham_build.history(
        DAISYS_DECK,
        vec![
            edited(DAISY_STARTER, |deck| {
                set_count(deck, &cryptic_research::CODE, 1);
            }),
            upgraded(),
        ],
    );
    let fetches = members.arkham_build.requests();

    let view = sam_confirms_daisy(&mut members, FIRST).await;

    let daisy = row(&view, &daisy_walker::CODE);
    assert_eq!(daisy.decklist, shown.deck.decklist);
    assert!(!daisy.ready, "her deck is no longer settled");
    assert!(
        row(&view, &roland_banks::CODE).ready,
        "nobody else's mark is touched"
    );
    assert_eq!(members.arkham_build.requests(), fetches, "nothing fetched");
    assert_eq!(page_now(&members).await, view);
    assert_eq!(
        stored_deck_name(&members, &daisy_walker::CODE).await,
        "Daisy, upgraded"
    );
}

/// An `ArkhamDB` deck or published decklist, by its number, and an old share
/// link always give the version they gave, whatever its id. A deck's own link
/// on arkham.build finds its newest version, and JSON has no link at all.
#[tokio::test]
async fn a_checked_deck_says_whether_its_link_stays_on_one_version() {
    let mut members = begun().await;
    let daisy = || Answer::Json(starter(DAISY_STARTER));
    members
        .arkham_build
        .answer(Endpoint::Decklist, "31415", daisy());
    members
        .arkham_build
        .history("p38oldShareAbcd", vec![starter(DAISY_STARTER)]);

    for (pasted, fixed) in [
        (deck_link(DAISY_STARTER), true),
        (
            "https://arkham.build/decklist/view/31415/daisy-starter".to_string(),
            true,
        ),
        (
            "https://arkham.build/share/p38oldShareAbcd".to_string(),
            true,
        ),
        (format!("https://arkham.build/share/{DAISY_STARTER}"), true),
        (deck_link(DAISYS_DECK), false),
        (starter(DAISY_STARTER).to_string(), false),
    ] {
        let checked = sam_checks_daisy(&mut members, Some(&pasted)).await;
        assert_eq!(checked.fixed_link, fixed, "{pasted}");
        assert_eq!(checked.difference, DeckDifference::default(), "{pasted}");
    }
    let kept = sam_checks_daisy(&mut members, None).await;
    assert!(
        !kept.fixed_link,
        "the link the campaign keeps is her deck's"
    );
}

/// Sam's deck of the same cards is on another link, so the campaign keeps that
/// link from then on.
#[tokio::test]
async fn confirming_the_same_cards_keeps_the_newly_pasted_link() {
    let mut members = begun().await;
    let link = serve_deck(&members, "daisyElsewhere1", starter(DAISY_STARTER));

    let checked = sam_checks_daisy(&mut members, Some(&link)).await;
    assert_eq!(checked.difference, DeckDifference::default());
    let view = sam_confirms_daisy(&mut members, FIRST).await;

    assert_eq!(row(&view, &daisy_walker::CODE).link, Some(link));
    assert_eq!(page_now(&members).await, view);
}

/// Sam pastes another link, and the campaign keeps it: the next check of
/// nothing pasted reads it. Then Sam pastes JSON, which has no link, so there
/// is nothing for the next to read.
#[tokio::test]
async fn a_pasted_link_or_json_is_checked_instead_and_its_link_or_none_is_kept() {
    let mut members = begun().await;
    let link = serve_deck(&members, "daisyElsewhere1", upgraded());

    let checked_deck = sam_checks_daisy(&mut members, Some(&link)).await;
    assert_eq!(checked_deck.difference, upgrades_difference());
    let view = sam_confirms_daisy(&mut members, FIRST).await;
    assert_eq!(row(&view, &daisy_walker::CODE).link, Some(link.clone()));
    let kept = check(&mut members.sam_ws, SECOND, &daisy_walker::CODE, None).await;
    assert_eq!(checked(kept).deck.link, Some(link));

    let json = starter(DAISY_STARTER).to_string();
    let _ = sam_checks_daisy(&mut members, Some(&json)).await;
    let view = sam_confirms_daisy(&mut members, FIRST).await;
    assert_eq!(row(&view, &daisy_walker::CODE).link, None);
    let fetches = members.arkham_build.requests();
    assert_eq!(
        check(&mut members.sam_ws, SECOND, &daisy_walker::CODE, None).await,
        UpdateAnswer::Refused(CampaignPageRefusal::DeckRefused(DeckRefusal::NotALink))
    );
    assert_eq!(members.arkham_build.requests(), fetches);
}

/// An upgrade holding Magnifying Glass (1) 01040, another investigator's deck,
/// a parallel one, a missing one, an outage and something that isn't a deck are
/// each refused with their reason. Daisy's deck, link and ready mark stay, and
/// the deck checked before is no longer there to confirm.
#[tokio::test]
async fn a_refused_check_says_why_leaves_everything_and_nothing_to_confirm() {
    let mut members = begun().await;
    let before = page_now(&members).await;
    let unplayable = serve_deck(
        &members,
        "daisyMagnified1",
        edited(DAISY_STARTER, |deck| {
            set_count(deck, &UNIMPLEMENTED_MAGNIFYING_GLASS_1, 2);
        }),
    );
    let parallel = serve_deck(
        &members,
        "rolandParallel1",
        edited(ROLAND_STARTER, |deck| {
            deck["meta"] = json!(json!({ "alternate_front": PARALLEL_ROLAND }).to_string());
        }),
    );
    members
        .arkham_build
        .answer(Endpoint::History, "outage", Answer::Status(503));
    members
        .arkham_build
        .answer(Endpoint::History, "notJson", Answer::Text("<html>"));

    for (pasted, reason) in [
        (
            unplayable,
            DeckRefusal::Import(ImportRefusal::Unplayable {
                cards: vec![UnplayableCard {
                    code: UNIMPLEMENTED_MAGNIFYING_GLASS_1,
                    name: Some("Magnifying Glass".to_string()),
                    count: 2,
                }],
            }),
        ),
        (
            deck_link(ROLAND_STARTER),
            DeckRefusal::OtherInvestigator {
                investigator: roland_banks::CODE,
            },
        ),
        (
            parallel,
            DeckRefusal::Import(ImportRefusal::Parallel {
                investigator: PARALLEL_ROLAND,
            }),
        ),
        (deck_link("missing"), DeckRefusal::NotFound),
        (
            deck_link("outage"),
            DeckRefusal::Unreachable { status: Some(503) },
        ),
        (deck_link("notJson"), DeckRefusal::NotADeck),
        ("not a link".to_string(), DeckRefusal::NotALink),
    ] {
        let _ = sam_checks_daisy(&mut members, None).await;
        assert_eq!(
            check(
                &mut members.sam_ws,
                SECOND,
                &daisy_walker::CODE,
                Some(&pasted)
            )
            .await,
            UpdateAnswer::Refused(CampaignPageRefusal::DeckRefused(reason)),
            "{pasted}"
        );
        assert_check_again(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;
    }
    assert_still_open(&mut members.tal_ws).await;
    assert_eq!(page_now(&members).await, before);
}

/// A connection confirms the deck it checked last, for the investigator it
/// checked, once.
#[tokio::test]
async fn a_confirm_of_anything_but_the_last_check_is_refused_asking_for_a_new_one() {
    let mut members = begun().await;
    let _ = sam_adds_wendy(&mut members).await;
    serve_upgrade(&members);
    assert_check_again(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;

    let _ = sam_checks_daisy(&mut members, None).await;
    let _ = check(&mut members.sam_ws, SECOND, &daisy_walker::CODE, None).await;
    assert_check_again(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;

    let _ = sam_checks_daisy(&mut members, None).await;
    assert_check_again(&mut members.sam_ws, FIRST, &wendy_adams::CODE).await;

    let _ = sam_checks_daisy(&mut members, None).await;
    let _ = sam_confirms_daisy(&mut members, FIRST).await;
    assert_check_again(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;
}

/// The checked deck stays with the connection that checked it, so one opened
/// after it has none to confirm.
#[tokio::test]
async fn a_confirm_after_a_reconnect_is_refused_asking_for_a_new_check() {
    let mut members = begun().await;
    let before = page_now(&members).await;
    serve_upgrade(&members);
    let _ = sam_checks_daisy(&mut members, None).await;

    members.sam_ws = common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_page(&mut members.sam_ws).await;

    assert_check_again(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;
    assert_eq!(page_now(&members).await, before);
}

/// Sam checks in one tab, then updates Daisy to another deck in a second. The
/// first tab's deck was compared with one she no longer has.
#[tokio::test]
async fn a_confirm_after_a_second_tab_updated_the_investigator_is_refused() {
    let mut members = begun().await;
    serve_upgrade(&members);
    let mut second_tab =
        common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_page(&mut second_tab).await;
    let _ = sam_checks_daisy(&mut members, None).await;

    let other = edited(DAISY_STARTER, |deck| {
        set_count(deck, &working_a_hunch::CODE, 2);
    });
    let _ = checked(
        check(
            &mut second_tab,
            FIRST,
            &daisy_walker::CODE,
            Some(&other.to_string()),
        )
        .await,
    );
    send_confirm(&mut second_tab, FIRST, &daisy_walker::CODE).await;
    let (_, updated, _) = recv_page(&mut second_tab).await;
    let _ = recv_page(&mut members.sam_ws).await;

    assert_check_again(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;
    assert_eq!(page_now(&members).await, updated);
}

/// Tal starts between Sam's check and confirm. The game goes on with the
/// deck Daisy had.
#[tokio::test]
async fn a_confirm_after_start_is_refused_and_the_game_keeps_the_deck_it_seated() {
    let mut members = begun().await;
    serve_upgrade(&members);
    let _ = sam_checks_daisy(&mut members, None).await;
    tal_starts(&mut members).await;
    let seated = seated_deck(&members, &daisy_walker::CODE).await;

    send_confirm(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;
    assert_eq!(
        recv_answer(&mut members.sam_ws, FIRST).await,
        UpdateAnswer::Refused(CampaignPageRefusal::Started)
    );

    assert_still_open(&mut members.tal_ws).await;
    assert_eq!(seated_deck(&members, &daisy_walker::CODE).await, seated);
    let mut reopened = common::connect(members.addr, &members.campaign_id).await;
    let _ = recv_hello(&mut reopened).await;
}

/// Start drops the deck Sam checked, so once the game is abandoned there is
/// none to confirm.
#[tokio::test]
async fn a_deck_checked_before_a_game_cant_be_confirmed_after_it_is_abandoned() {
    let mut members = begun().await;
    serve_upgrade(&members);
    let _ = sam_checks_daisy(&mut members, None).await;
    tal_starts(&mut members).await;
    let _ = abandon_seen_by_both(&mut members).await;

    assert_check_again(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;
}

/// Tal created the campaign and doesn't hold Daisy, so is refused before
/// anything is fetched, whatever is pasted. Once Sam hands her over, Tal may
/// and Sam may not, though Sam checked a deck before.
#[tokio::test]
async fn only_the_holder_may_update_and_nobody_else_makes_a_fetch() {
    let mut members = begun().await;
    serve_upgrade(&members);
    let _ = sam_checks_daisy(&mut members, None).await;
    let not_holder = || {
        UpdateAnswer::Refused(CampaignPageRefusal::NotHolder {
            investigator: daisy_walker::CODE,
        })
    };
    let fetches = members.arkham_build.requests();
    for pasted in [None, Some(deck_link(DAISYS_DECK))] {
        let answer = check(
            &mut members.tal_ws,
            FIRST,
            &daisy_walker::CODE,
            pasted.as_deref(),
        )
        .await;
        assert_eq!(answer, not_holder());
    }
    send_confirm(&mut members.tal_ws, FIRST, &daisy_walker::CODE).await;
    assert_eq!(recv_answer(&mut members.tal_ws, FIRST).await, not_holder());
    assert_eq!(members.arkham_build.requests(), fetches);

    let to = members.tal;
    let _ = page_seen_by_both(&mut members, false, async |ws| {
        common::send(
            ws,
            &ClientMessage::HandOver {
                investigator: daisy_walker::CODE,
                to,
            },
        )
        .await;
    })
    .await;
    send_confirm(&mut members.sam_ws, FIRST, &daisy_walker::CODE).await;
    assert_eq!(recv_answer(&mut members.sam_ws, FIRST).await, not_holder());
    let answer = check(&mut members.tal_ws, FIRST, &daisy_walker::CODE, None).await;
    assert_eq!(checked(answer).difference, upgrades_difference());
}

#[tokio::test]
async fn nobody_may_update_an_investigator_killed_or_insane_and_no_fetch_is_made() {
    for (fate, refusal) in [
        (
            InvestigatorFate::Killed,
            CampaignPageRefusal::Killed {
                investigator: daisy_walker::CODE,
            },
        ),
        (
            InvestigatorFate::Insane,
            CampaignPageRefusal::Insane {
                investigator: daisy_walker::CODE,
            },
        ),
    ] {
        let members = upgraded_after_a_scenario().await;
        let record = scenario_result::with_entry(
            &stored_record(&members.pool, &members.campaign_id).await,
            &daisy_walker::CODE,
            |daisy| daisy.fate = fate,
        );
        store_record(&members.pool, &members.campaign_id, &record).await;
        let addr = common::spawn_server_importing(
            members.pool.clone(),
            finishing::finishing_registries(),
            members.arkham_build.base(),
        )
        .await;
        let mut sam_ws = common::connect_as(addr, &members.campaign_id, OTHER_ACCOUNT).await;
        let _ = recv_page(&mut sam_ws).await;
        let fetches = members.arkham_build.requests();

        assert_eq!(
            check(&mut sam_ws, FIRST, &daisy_walker::CODE, None).await,
            UpdateAnswer::Refused(refusal.clone())
        );
        send_confirm(&mut sam_ws, FIRST, &daisy_walker::CODE).await;
        assert_eq!(
            recv_answer(&mut sam_ws, FIRST).await,
            UpdateAnswer::Refused(refusal)
        );
        assert_eq!(members.arkham_build.requests(), fetches);
    }
}

/// Wendy, added since, isn't used yet, and Daisy sits out: either is updated
/// as one playing is, and Daisy still sits out.
#[tokio::test]
async fn an_investigator_sitting_out_or_not_used_yet_can_be_updated() {
    let mut members = upgraded_after_a_scenario().await;
    let _ = sam_adds_wendy(&mut members).await;
    let answer = check(&mut members.sam_ws, FIRST, &wendy_adams::CODE, None).await;
    assert_eq!(checked(answer).difference, DeckDifference::default());
    let view = sam_confirms(&mut members, FIRST, &wendy_adams::CODE).await;
    let wendy = row(&view, &wendy_adams::CODE);
    assert_eq!(wendy.first_seated_for, None, "not used yet");
    assert!(wendy.deck_updated);

    let _ = page_seen_by_both(&mut members, false, async |ws| {
        sit_out(ws, &daisy_walker::CODE).await;
    })
    .await;
    let _ = sam_checks_daisy(&mut members, None).await;
    let view = sam_confirms_daisy(&mut members, FIRST).await;

    let daisy = row(&view, &daisy_walker::CODE);
    assert!(daisy.sitting_out);
    assert_eq!(daisy.decklist.cards.get(&cryptic_research::CODE), Some(&2));
}

/// Daisy is upgraded after the finishing scenario and given Lita. A server
/// started afresh has the update, and its Start seats the upgraded cards in
/// code order, then the basic weakness Begin campaign drew her, then Lita.
#[tokio::test]
async fn after_a_restart_the_next_start_seats_the_updated_deck_her_weakness_and_lita() {
    let mut members = upgraded_after_a_scenario().await;
    let page = page_now(&members).await;
    let daisy = page.so_far.record_of(&daisy_walker::CODE);
    let drawn = daisy
        .expect("Daisy is in the campaign")
        .basic_weaknesses
        .clone();
    assert_eq!(drawn.len(), 1);
    let _ = answered_by(&mut members, false, accepted(daisy_walker::CODE)).await;
    let _ = sam_checks_daisy(&mut members, None).await;
    let updated = sam_confirms_daisy(&mut members, FIRST).await;

    let addr =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    members.tal_ws = common::connect(addr, &members.campaign_id).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    members.sam_ws = common::connect_as(addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_page(&mut members.sam_ws).await;
    assert_eq!(view, updated, "kept as confirmed, link included");
    ready_everyone(&mut members).await;
    tal_starts(&mut members).await;

    let mut expected: Vec<CardCode> = starter_decklist(DAISY_STARTER)
        .cards()
        .filter(|card| ![magnifying_glass::CODE, working_a_hunch::CODE].contains(card))
        .chain([cryptic_research::CODE, cryptic_research::CODE])
        .collect();
    expected.sort();
    expected.extend(drawn);
    expected.push(lita_chantler::CODE);
    assert_eq!(
        seated_deck(&members, &daisy_walker::CODE).await,
        Some(expected)
    );
}

//! Import: a member pastes an arkham.build deck link, or the JSON the site
//! exports, into the lobby, and the server fetches the deck from a fake
//! arkham.build, maps its reprints and checks every card can be played.
//!
//! These campaigns are of Night of the Zealot, served the production
//! registries, so Start seats real investigators with the imported cards.

use card_dsl::card_data::CardCode;
use cards::impls::{daisy_walker, paranoia};
use game_core::card_registry::CardRegistry;
use game_core::engine::Registries;
use protocol::ClientMessage;

use super::{
    begin_seen_by_both, deck_link, import_seen_by_both, recv_hello,
    tal_and_sam_at_the_gathering,
};
use crate::common::arkham_build::DAISY_STARTER;
use crate::common::{self};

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

/// Codes as `CardCode`s, for comparing with a stored deck.
fn codes(codes: &[&'static str]) -> Vec<CardCode> {
    codes.iter().map(|code| CardCode::from_static(code)).collect()
}

/// Daisy's starter deck as arkham.build lists it, less its `01000`, in
/// ascending code order: her signatures, 30 counted cards.
const DAISY_STARTER_CARDS: &[&str] = &[
    "01008", "01009", "01030", "01031", "01032", "01033", "01034", "01035", "01036", "01037",
    "01038", "01039", "01058", "01059", "01060", "01061", "01062", "01063", "01064", "01065",
    "01066", "01067", "01086", "01086", "01087", "01087", "01088", "01088", "01090", "01090",
    "01092", "01092",
];

#[tokio::test]
async fn a_link_picks_its_investigator_with_its_deck_and_start_seats_it() {
    let mut members = tal_and_sam_at_the_gathering(PARANOIA_ONLY).await;

    let view = import_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &deck_link(DAISY_STARTER),
    )
    .await;

    let [pick] = view.picks.as_slice() else {
        panic!("one pick: {:?}", view.picks);
    };
    assert_eq!(pick.investigator, daisy_walker::CODE);
    assert_eq!(pick.account, members.sam);
    let deck = pick.deck.as_ref().expect("the pick has its imported deck");
    assert_eq!(deck.name, "Daisy Walker Starter Deck");
    assert_eq!(
        deck.link.as_deref(),
        Some("https://arkham.build/deck/view/2624938")
    );
    let listed: Vec<CardCode> = deck.decklist.cards().collect();
    assert_eq!(listed, codes(DAISY_STARTER_CARDS), "the decklist both see");

    begin_seen_by_both(&mut members).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;
    let game_id = common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("Start made a current game");
    let inputs = common::stored_inputs(&members.pool, game_id.as_str()).await;
    let [daisy] = inputs.roster.as_slice() else {
        panic!("one investigator: {:?}", inputs.roster);
    };
    assert_eq!(daisy.investigator, daisy_walker::CODE);
    let mut seated = codes(DAISY_STARTER_CARDS);
    seated.push(paranoia::CODE);
    assert_eq!(
        daisy.deck, seated,
        "the listed cards in code order, then the weakness Begin campaign drew"
    );
}

//! The table the native tests of what a client shows sit at: four
//! investigators, the accounts holding them, and a viewer.
//!
//! Tal holds Roland Banks, the lead, and Agnes Baker. Sam holds Daisy Walker,
//! Jo holds Wendy Adams, and Alex is a viewer. The ids differ from the seating
//! order, so a test can tell the two apart.
//!
//! `tests/integration/tabs.rs` keeps its own copy of the members and the
//! assignment: an integration test can't reach a `cfg(test)` module.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata};
use game_core::card_registry::CardRegistry;
use game_core::engine::{InputRequest, OptionTarget, Registries};
use game_core::state::investigator::InvestigatorId;
use game_core::state::{
    GameState, GameStateBuilder, LocationId, MythosPhaseFrame, MythosResume, Phase,
};
use game_core::test_support::{self, location, seat, MockRegistry, TestSession};
use protocol::lobby::Member;
use protocol::membership::Membership;
use protocol::{AccountId, Assignment};

use crate::store::ClientState;

pub(crate) const ROLAND: InvestigatorId = InvestigatorId(1);
pub(crate) const WENDY: InvestigatorId = InvestigatorId(2);
pub(crate) const DAISY: InvestigatorId = InvestigatorId(3);
pub(crate) const AGNES: InvestigatorId = InvestigatorId(4);

/// The Study 01111, where [`seated_in_the_study`] puts everyone.
pub(crate) const STUDY: LocationId = LocationId(10);

pub(crate) const TAL: AccountId = AccountId(1);
pub(crate) const SAM: AccountId = AccountId(2);
pub(crate) const ALEX: AccountId = AccountId(3);
pub(crate) const JO: AccountId = AccountId(4);

/// The four investigators, seated Roland, Daisy, Agnes, Wendy, still to be
/// built.
pub(crate) fn seated() -> GameStateBuilder {
    SEATS.into_iter().fold(registered(), |game, (id, code)| {
        game.with_seat(seat(id.0).as_card(code))
    })
}

/// [`seated`], everyone standing in the [`STUDY`], still to be built.
pub(crate) fn seated_in_the_study() -> GameStateBuilder {
    let study = registered().with_location(location(STUDY).as_card("01111"));
    SEATS.into_iter().fold(study, |game, (id, code)| {
        game.with_seat(seat(id.0).as_card(code).at(STUDY))
    })
}

/// The four investigators and their cards, in seating order.
const SEATS: [(InvestigatorId, &str); 4] = [
    (ROLAND, "01001"),
    (DAISY, "01002"),
    (AGNES, "01004"),
    (WENDY, "01005"),
];

/// An empty game, with the cards registered.
fn registered() -> GameStateBuilder {
    GameStateBuilder::new().with_registries(cards::TEST_REGISTRIES)
}

/// [`seated`], built.
fn table() -> GameState {
    seated().build()
}

/// Tal, Sam, Alex and Jo, in the order they joined.
fn members() -> Vec<Member> {
    [(TAL, "Tal"), (SAM, "Sam"), (ALEX, "Alex"), (JO, "Jo")]
        .into_iter()
        .map(|(account, name)| Member {
            account,
            display_name: name.to_owned(),
        })
        .collect()
}

/// Who holds whom at the table.
fn assigned() -> Assignment {
    Assignment::from_iter([(ROLAND, TAL), (AGNES, TAL), (DAISY, SAM), (WENDY, JO)])
}

/// The client of `you` at the table, Tal's game, with `request` live and
/// every member online.
pub(crate) fn seen_by(you: AccountId, request: InputRequest) -> ClientState {
    ClientState {
        game: Some(table()),
        outcome: Some(test_support::awaiting_request(request)),
        you: Some(you),
        membership: Some(Membership::new(TAL, members())),
        assigned: assigned(),
        online: BTreeSet::from([TAL, SAM, ALEX, JO]),
        ..ClientState::default()
    }
}

/// The client of `you` at `game`, with `request` live.
pub(crate) fn seen_at(you: AccountId, game: GameState, request: InputRequest) -> ClientState {
    ClientState {
        game: Some(game),
        ..seen_by(you, request)
    }
}

/// The client of `you` at the prompt `session` rests at.
pub(crate) fn watching(you: AccountId, session: &TestSession) -> ClientState {
    seen_at(you, session.state().clone(), session.prompt().clone())
}

/// Daisy has drawn Ancient Evils 01166 in the Mythos phase, and the game waits
/// for Sam to resolve it.
pub(crate) fn daisy_drew_ancient_evils() -> TestSession {
    daisy_draws(&["01166"], &[], cards::TEST_REGISTRIES)
}

/// Daisy has drawn [`FIRST_SURGE`] in the Mythos phase, with [`SECOND_SURGE`]
/// and then Ancient Evils 01166 under it, and the game waits for Sam to resolve
/// it. Resolving each of the two draws the next.
pub(crate) fn daisy_drew_the_first_of_two_surges() -> TestSession {
    daisy_draws(
        &[FIRST_SURGE, SECOND_SURGE, "01166"],
        &[],
        probe_registries(),
    )
}

/// Daisy has drawn [`PERIL`] in the Mythos phase, and the game waits for Sam to
/// resolve it.
pub(crate) fn daisy_drew_a_card_with_peril() -> TestSession {
    daisy_draws(&[PERIL], &[], probe_registries())
}

/// Daisy has drawn Mysterious Chanting 01171 in the Mythos phase with no
/// Cultist in play, and searches both encounter piles: an Acolyte 01169 is
/// second of the 3 cards in the deck, and another is alone in the discard pile.
/// The game waits for Sam to pick one.
pub(crate) fn daisy_searches_both_encounter_piles() -> TestSession {
    daisy_draws(
        &["01171", "01166", "01169", "01160"],
        &["01169"],
        cards::TEST_REGISTRIES,
    )
    .pick(OptionTarget::DrawnEncounterCard)
}

/// Daisy has drawn the top card of `encounter_deck` in the Mythos phase, over
/// the encounter discard pile `encounter_discard`, with Agnes still to draw.
fn daisy_draws(
    encounter_deck: &[&str],
    encounter_discard: &[&str],
    registries: Registries,
) -> TestSession {
    let state = seated()
        .with_registries(registries)
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([DAISY, AGNES])
        .with_agenda_deck(["01105"])
        .with_encounter_deck(encounter_deck.iter().copied())
        .with_encounter_discard(encounter_discard.iter().copied())
        .with_interactive_acknowledge(true)
        .build();
    TestSession::new(state, registries).confirm()
}

/// Probe: a treachery that surges and does nothing else.
pub(crate) const FIRST_SURGE: &str = "_tt_first_surge";

/// Probe: a second one, so a chain of three has three different cards.
pub(crate) const SECOND_SURGE: &str = "_tt_second_surge";

/// Probe: a treachery with peril that does nothing else.
const PERIL: &str = "_tt_peril";

/// The real corpus with the surge and peril probes layered over it.
fn probe_registries() -> Registries {
    static CARDS: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
        MockRegistry::new()
            .with_card(surge_probe(FIRST_SURGE, "First Surge"))
            .with_card(surge_probe(SECOND_SURGE, "Second Surge"))
            .with_card(test_support::test_card_metadata(
                PERIL,
                "Peril Probe",
                CardKind::Treachery {
                    surge: false,
                    peril: true,
                    quantity: 1,
                },
            ))
            .over(&cards::TEST_REGISTRY)
    });
    Registries {
        cards: *CARDS,
        ..cards::TEST_REGISTRIES
    }
}

/// A treachery with surge and no ability.
fn surge_probe(code: &str, name: &str) -> CardMetadata {
    test_support::test_treachery_card(code, name, "Surge. (Probe; not a printed card.)", true)
}

//! Test-only support: fixtures, event-assertion macros, and the
//! [`MockRegistry`] builder a test builds its mock card registry through.
//!
//! The submodules are private and every public item is re-exported here, so
//! `test_support::<item>` is the one spelling. The production
//! [`GameStateBuilder`](crate::state::GameStateBuilder) is reached through
//! `state`.
//!
//! The macros are exported at the crate root via `#[macro_export]`,
//! so callers see [`assert_event!`](crate::assert_event) regardless
//! of where they import the supporting types from.
//!
//! The state builder itself lives in [`crate::state`] (it constructs
//! production `GameState`s, not just test ones); it is re-exported here
//! so the existing test imports keep working.

use std::sync::OnceLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, SkillIcons};
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, InvestigatorTarget};

use crate::card_registry::{CardRecord, CardRegistry, MetadataSource};
use crate::engine::Registries;

pub mod assertions;
mod deal;
mod deck;
mod fixtures;
mod lookup;
mod mock_registry;
mod native;
mod options;
mod playout;
mod scenario;
mod seat;
mod session;
mod stage;
#[cfg(test)]
mod tests;

/// Synthetic investigator-card code for unit tests. Served by
/// [`TEST_REGISTRY`] with 8 health / 8 sanity (mirroring the legacy
/// `test_investigator` capacity).
pub const TEST_INV: &str = "TEST_INV";

/// Printed-code prefix for the numbered synthetic investigators, [`test_inv`].
const TEST_INV_PREFIX: &str = "_TEST_INV_";

/// Synthetic investigator number `n`, e.g. `test_inv(2)` → `_TEST_INV_2`,
/// named "Test Investigator 2".
///
/// Seating refuses a roster that names one investigator twice (Appendix III
/// step 1: *"Each player chooses a different investigator"*), by name. A
/// fixture that seats N investigators through seating seats [`TEST_INV`]
/// first and `test_inv(2)`, `test_inv(3)`, … after it: each has
/// [`TEST_INV`]'s printed stats and a name of its own. Served for every `n` by
/// [`TEST_REGISTRY`], and so by every [`MockRegistry`] built over it.
#[must_use]
pub fn test_inv(n: u8) -> CardCode {
    CardCode::new(format!("{TEST_INV_PREFIX}{n}"))
}

/// The stock investigator printing ([`test_investigator_card`]) under `name`,
/// shared by [`TEST_INV`] and [`test_inv`].
fn test_inv_card(code: &str, name: String) -> CardMetadata {
    CardMetadata {
        name,
        pack_code: "_test".to_owned(),
        ..test_investigator_card(code)
    }
}

/// Synthetic **player-cardtype** card code for unit tests: an asset, with one
/// `[action]` ability. Served by [`TEST_REGISTRY`], and so by every
/// [`MockRegistry`] built over it.
///
/// For a fixture that needs a card's cardtype to be a player one — a
/// player card in a threat area, which co-location must not reach —
/// without borrowing a real corpus code the unit registry does not know.
///
/// **A probe, shared rather than test-local.** ADR 0016 keeps probe cards
/// in the one test that reads them; these two are shared because they model
/// a cardtype, not a printed card, and game-core's unit tests name the one
/// [`TEST_REGISTRY`] rather than a registry of their own. A test that needs a
/// card with behaviour of its own registers its own probe.
pub const TEST_ASSET: &str = "TEST_ASSET";

/// Synthetic **encounter-cardtype** card code for unit tests: a treachery, with
/// one `[action]` ability.
///
/// Served by [`TEST_REGISTRY`]. The encounter counterpart of [`TEST_ASSET`],
/// and shared for the same reason.
pub const TEST_TREACHERY: &str = "TEST_TREACHERY";

/// Metadata for the synthetic cardtype cards, [`TEST_ASSET`] and
/// [`TEST_TREACHERY`].
fn test_cardtype_metadata() -> [CardMetadata; 2] {
    fn card(code: &str, name: &str, kind: CardKind) -> CardMetadata {
        CardMetadata {
            code: code.into(),
            name: name.to_owned(),
            traits: vec![],
            text: None,
            back_name: None,
            back_text: None,
            pack_code: "_test".to_owned(),
            weakness: None,
            is_unique: false,
            kind,
        }
    }
    [
        card(
            TEST_ASSET,
            "Test Asset",
            CardKind::Asset {
                class: Class::Neutral,
                cost: Some(0),
                xp: None,
                slots: vec![],
                health: None,
                sanity: None,
                skill_icons: SkillIcons::default(),
                is_fast: false,
                deck_limit: 2,
                uses: None,
                play_only_during_turn: false,
            },
        ),
        card(
            TEST_TREACHERY,
            "Test Treachery",
            CardKind::Treachery {
                surge: false,
                peril: false,
                quantity: 1,
            },
        ),
    ]
}

/// Abilities for the synthetic cardtype cards: one `[action]` ability each,
/// costing nothing else, so a fixture can see which of them a turn menu
/// offers.
fn test_cardtype_abilities() -> Vec<Ability> {
    dsl::abilities![dsl::activated(
        1,
        vec![],
        dsl::gain_resources(InvestigatorTarget::You, 1),
    )]
}

/// Printed-code prefix for the synthetic **terminal** act/agenda cards.
///
/// A card is terminal because it is last in its deck (ADR 0013), and a terminal
/// card ends the scenario by *running an effect on its reverse* — so a fixture
/// that wants "advancing this act/agenda ends the scenario" needs a card whose
/// abilities the registry can serve. [`terminal_code`] mints one per printed
/// resolution number and [`TEST_REGISTRY`] serves its reverse.
///
/// Synthetic rather than a real corpus code (01107 / 01110): a unit test that is
/// about *terminality* should not break when a snapshot bump moves the content
/// it was never asserting on.
pub const TEST_TERMINAL_PREFIX: &str = "_TEST_TERM_R";

/// The synthetic terminal card that reaches printed resolution point `n`, e.g.
/// `terminal_code(1)` → `_TEST_TERM_R1`.
///
/// Put it last in an act or agenda deck and advancing it ends the scenario at
/// `Resolution(n)`.
///
/// [`TEST_REGISTRY`] holds a record for **`n` in `1..=9`** only: each is a
/// `const` record with its own abilities fn, so the served range is
/// enumerated rather than parsed. A code outside it has no abilities, and
/// advancing it ends nothing.
#[must_use]
pub fn terminal_code(n: u8) -> CardCode {
    CardCode::new(format!("{TEST_TERMINAL_PREFIX}{n}"))
}

/// The reverse of [`terminal_code`]`(N)`.
///
/// Declared on both the act-advanced and the agenda-advanced condition, in the
/// `after` cell — the cell every real on-advance reverse uses (01105, 01106,
/// 01108, 01109), because the flip is step 2 of the Rules Reference's advance
/// procedure rather than a triggered ability. One card serving both decks
/// keeps the fixture surface to a single code family.
fn terminal_abilities<const N: u8>() -> Vec<Ability> {
    dsl::abilities![
        dsl::forced_on_event(
            EventPattern::ActAdvanced,
            EventTiming::After,
            dsl::reach_resolution(N),
        ),
        dsl::forced_on_event(
            EventPattern::AgendaAdvanced,
            EventTiming::After,
            dsl::reach_resolution(N),
        ),
    ]
}

/// The records of game-core's synthetic test cards: the two cardtype cards and
/// the terminal cards for resolutions 1 to 9.
///
/// `concat!` takes only literals, so the terminal codes repeat
/// [`TEST_TERMINAL_PREFIX`]; a test in `tests/test_registry.rs` holds the two
/// together.
macro_rules! test_records {
    ($($n:literal),*) => {
        &[
            CardRecord::new(CardCode::from_static(TEST_ASSET), test_cardtype_abilities),
            CardRecord::new(CardCode::from_static(TEST_TREACHERY), test_cardtype_abilities),
            $(CardRecord::new(
                CardCode::from_static(concat!("_TEST_TERM_R", $n)),
                terminal_abilities::<$n>,
            ),)*
        ]
    };
}

const TEST_RECORDS: &[CardRecord] = test_records!(1, 2, 3, 4, 5, 6, 7, 8, 9);

/// The metadata of game-core's synthetic test cards, sorted by code:
/// [`TEST_INV`], every [`test_inv`]`(n)`, and the cardtype cards.
fn test_metadata() -> &'static [CardMetadata] {
    static ALL: OnceLock<Vec<CardMetadata>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<CardMetadata> = (0..=u8::MAX)
            .map(|n| test_inv_card(test_inv(n).as_str(), format!("Test Investigator {n}")))
            .chain([test_inv_card(TEST_INV, "Test Investigator".to_owned())])
            .chain(test_cardtype_metadata())
            .collect();
        all.sort_by(|a, b| a.code.cmp(&b.code));
        all
    })
}

/// game-core's test registry, a layer of synthetic test cards and nothing else.
///
/// It knows `TEST_INV` and its numbered [`test_inv`] variants, the synthetic
/// cardtype cards ([`TEST_ASSET`], [`TEST_TREACHERY`]) and the synthetic
/// terminal cards ([`terminal_code`]).
///
/// Capacity-reading code (`max_health` / `max_sanity` / soak / defeat) needs
/// `TEST_INV`, and a fixture whose act/agenda deck ends in a terminal card
/// needs its reverse. It is the base every [`MockRegistry::build`] layers
/// over, and `cards::TEST_REGISTRY` is this layer over the corpus.
pub const TEST_REGISTRY: CardRegistry = CardRegistry::EMPTY
    .with_records(TEST_RECORDS)
    .with_metadata(MetadataSource::Lazy(test_metadata));

/// The registries a game-core test runs against: [`TEST_REGISTRY`] and
/// [`TEST_SCENARIOS`]. Name this rather than hand-building the pair.
pub const TEST_REGISTRIES: Registries = Registries {
    cards: &TEST_REGISTRY,
    scenarios: &TEST_SCENARIOS,
};

pub use deal::{assert_deal, assign_by_id, deal_to_one, Share};
pub use deck::{act, agenda, objective_act, StagedAct, StagedAgenda};
pub use fixtures::{
    awaiting_commit_input, awaiting_commit_input_for, awaiting_confirm_input,
    awaiting_confirm_input_for, awaiting_pick_single_input, awaiting_pick_single_with,
    awaiting_request, awaiting_skippable_commit_input, awaiting_skippable_pick_single_input,
    awaiting_skippable_pick_single_with, edit_skill_test, effect_contribution, encounter_deck_card,
    encounter_discard_card, from_frames_unchecked, resolved_test, test_card_metadata,
    test_encounter_card, test_investigator, test_investigator_card, test_skill_test,
    test_treachery_card,
};
pub use lookup::{play_in_progress, BoardLookup};
pub use mock_registry::MockRegistry;
pub use native::{horror_to_each_at_this_enemy, run_native};
pub use playout::{
    index_source, pick_distinct, play, Failure, Invariant, Playout, PlayoutConfig, PlayoutStart,
    Reach,
};
pub use scenario::{
    roster_entry, seat_roster, seat_to_mulligan, seating_refusal, start_keeping_hands,
    stock_inputs, NO_OP_MODULE, STOCK_SCENARIO, TEST_SCENARIOS,
};
pub use seat::{clues, damage, doom, exhausted, horror, seat, uses, CardSetup, Seat, SeatCard};
pub use session::TestSession;
pub use stage::{
    enemy, location, seed_engagement, AnyKind, Place, Printed, StagedEnemy, StagedLocation, Stock,
};

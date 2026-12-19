//! Creating a game from its inputs: what the inputs decide, the trauma
//! investigators start with, and what is refused.

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, EventPattern, EventTiming, HarmKind, HarmPlacedScope, HarmTakenScope,
    InvestigatorTarget,
};
use game_core::action::RosterEntry;
use game_core::creation::{CreationInputs, StartRefusal};
use game_core::engine::{self, OptionTarget, Registries};
use game_core::event::Event;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    CampaignNote, CampaignRecord, ChaosBag, ChaosToken, Difficulty, GameState, GameStateBuilder,
    InvestigatorFate, InvestigatorId, InvestigatorRecord,
};
use game_core::test_support::{
    roster_entry, start_keeping_hands, stock_inputs, test_inv, test_investigator_card,
    MockRegistry, TEST_REGISTRIES, TEST_SCENARIOS,
};
use game_core::{assert_event, assert_event_count, assert_no_event};

const FIRST: InvestigatorId = InvestigatorId(1);
const SECOND: InvestigatorId = InvestigatorId(2);
const THIRD: InvestigatorId = InvestigatorId(3);

/// The printed health of a test investigator, and their printed sanity.
const PRINTED: u8 = 8;

/// A trauma entry: `physical` physical trauma and `mental` mental trauma.
fn trauma(physical: u8, mental: u8) -> InvestigatorRecord {
    InvestigatorRecord {
        physical_trauma: physical,
        mental_trauma: mental,
        ..InvestigatorRecord::default()
    }
}

fn fated(fate: InvestigatorFate) -> InvestigatorRecord {
    InvestigatorRecord {
        fate,
        ..InvestigatorRecord::default()
    }
}

/// A new Standard campaign whose chaos bag holds `tokens`.
fn campaign(tokens: impl IntoIterator<Item = ChaosToken>) -> CampaignRecord {
    CampaignRecord::new(Difficulty::Standard, ChaosBag::new(tokens))
}

/// `count` test investigators, the first numbered 1, with a 10-card deck each.
fn roster(count: u8) -> Vec<RosterEntry> {
    (1..=count)
        .map(|n| {
            let deck = (0..10).map(|i| CardCode::new(format!("_sg_{n}_{i}")));
            roster_entry(test_inv(n), deck.collect())
        })
        .collect()
}

/// `count` investigators, and a campaign in which investigator 2 has `entry`.
fn with_second(count: u8, entry: InvestigatorRecord) -> CreationInputs {
    CreationInputs {
        campaign_record: campaign([]).with_investigator(test_inv(2), entry),
        ..stock_inputs(roster(count))
    }
}

/// The damage and horror on each of `ids`' investigator cards.
fn harm<const N: usize>(state: &GameState, ids: [InvestigatorId; N]) -> [(u8, u8); N] {
    ids.map(|id| {
        let investigator = &state.investigators[&id];
        (investigator.damage(), investigator.horror())
    })
}

/// Why starting a game from `inputs` is refused for its roster.
fn seating_refusal(inputs: &CreationInputs) -> String {
    match engine::start_game(inputs, TEST_REGISTRIES) {
        Err(StartRefusal::Seating(reason)) => reason,
        other => panic!("expected the roster refused, got {other:?}"),
    }
}

/// Appendix III step 2: *"In campaign play, each player places damage equal to
/// his or her physical trauma, and horror equal to his or her mental trauma, on
/// his or her investigator card."*
#[test]
fn each_investigator_starts_with_their_trauma_on_their_card_and_an_event_says_so() {
    let inputs = CreationInputs {
        campaign_record: campaign([])
            .with_investigator(test_inv(1), trauma(0, 1))
            .with_investigator(test_inv(2), trauma(2, 0)),
        ..stock_inputs(roster(3))
    };

    let started = engine::start_game(&inputs, TEST_REGISTRIES).expect("the game starts");

    assert_eq!(
        harm(&started.state, [FIRST, SECOND, THIRD]),
        [(0, 1), (2, 0), (0, 0)]
    );
    assert_event!(
        started.events,
        Event::TraumaPlaced {
            investigator: FIRST,
            damage: 0,
            horror: 1
        }
    );
    assert_event!(
        started.events,
        Event::TraumaPlaced {
            investigator: SECOND,
            damage: 2,
            horror: 0
        }
    );
    assert_event_count!(started.events, 2, Event::TraumaPlaced { .. });
}

/// A probe investigator who gains a resource whenever damage or horror is
/// placed on them or taken by them: a reaction for each, then a Forced ability
/// for each.
const LISTENER: &str = "_sg_listener";

fn listener_abilities() -> Vec<Ability> {
    let gain = || dsl::gain_resources(InvestigatorTarget::You, 1);
    let patterns = [HarmKind::Damage, HarmKind::Horror].map(|kind| {
        [
            EventPattern::HarmPlaced {
                kind,
                scope: HarmPlacedScope::YourInvestigator,
            },
            EventPattern::HarmTaken {
                kind,
                scope: HarmTakenScope::You,
            },
        ]
    });
    let reactions = patterns
        .iter()
        .flatten()
        .map(|pattern| dsl::reaction_on_event(pattern.clone(), EventTiming::After, gain()));
    let forced = patterns
        .iter()
        .flatten()
        .map(|pattern| dsl::forced_on_event(pattern.clone(), EventTiming::After, gain()));
    reactions.chain(forced).collect()
}

fn listener_registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(test_investigator_card(LISTENER))
            .with_abilities(LISTENER, listener_abilities)
            .build(),
        scenarios: &TEST_SCENARIOS,
    });
    *REGISTRIES
}

/// Trauma's damage and horror are placed, not dealt, and nobody takes them, so
/// nothing that answers to either is asked or resolves. The same investigator
/// dealt 1 horror in play does answer, which shows the probe listens.
#[test]
fn no_ability_answers_to_starting_trauma() {
    let inputs = CreationInputs {
        campaign_record: campaign([]).with_investigator(LISTENER, trauma(2, 1)),
        ..stock_inputs(vec![roster_entry(LISTENER, vec![])])
    };

    let session = start_keeping_hands(&inputs, listener_registries());

    session.assert_at_turn_menu(FIRST);
    let seated = &session.state().investigators[&FIRST];
    assert_eq!((seated.damage(), seated.horror()), (2, 1));
    assert_eq!(seated.resources, 5, "nothing triggered");
    let card = OptionTarget::CardInstance(seated.investigator_card.instance_id);

    let dealt = session.take_horror(FIRST, 1);
    assert!(dealt.offered_at(&card) > 0, "the probe answers to a deal");
}

#[test]
fn a_killed_or_insane_investigator_is_refused_by_name() {
    for (fate, said) in [
        (InvestigatorFate::Killed, "killed"),
        (InvestigatorFate::Insane, "insane"),
    ] {
        let reason = seating_refusal(&with_second(2, fated(fate)));
        assert!(reason.contains("Test Investigator 2"), "{reason}");
        assert!(reason.contains(said), "{reason}");
    }
}

/// `glossary/Killed_Insane_Investigators.md`: *"An investigator with physical
/// trauma equal to or higher than his or her printed health is killed."*, and
/// the same for mental trauma and printed sanity.
#[test]
fn trauma_at_or_above_the_printed_value_is_refused_by_name() {
    for (entry, said) in [
        (trauma(PRINTED, 0), "physical trauma"),
        (trauma(PRINTED + 1, 0), "physical trauma"),
        (trauma(0, PRINTED), "mental trauma"),
        (trauma(0, PRINTED + 1), "mental trauma"),
    ] {
        let reason = seating_refusal(&with_second(2, entry));
        assert!(reason.contains("Test Investigator 2"), "{reason}");
        assert!(reason.contains(said), "{reason}");
    }
}

#[test]
fn trauma_one_below_the_printed_values_is_accepted() {
    let inputs = with_second(2, trauma(PRINTED - 1, PRINTED - 1));

    let session = start_keeping_hands(&inputs, TEST_REGISTRIES);

    assert_eq!(
        harm(session.state(), [SECOND]),
        [(PRINTED - 1, PRINTED - 1)]
    );
}

/// The record outlives who is playing: an entry for someone who isn't seated
/// refuses nobody and places nothing.
#[test]
fn the_fate_of_an_investigator_who_is_not_playing_refuses_nobody() {
    let started = engine::start_game(
        &with_second(1, fated(InvestigatorFate::Killed)),
        TEST_REGISTRIES,
    )
    .expect("the game starts");

    assert_no_event!(started.events, Event::TraumaPlaced { .. });
}

#[test]
fn an_unknown_scenario_is_refused() {
    let unknown = ScenarioId::new("_sg_no_such_scenario");
    let inputs = CreationInputs {
        scenario_id: unknown.clone(),
        ..stock_inputs(roster(1))
    };

    let refusal = engine::start_game(&inputs, TEST_REGISTRIES).expect_err("refused");

    assert_eq!(refusal, StartRefusal::UnknownScenario(unknown));
}

/// Every field set to something other than its default.
fn full_inputs() -> CreationInputs {
    CreationInputs {
        seed: u64::MAX,
        lead: 1,
        interactive_acknowledge: true,
        campaign_record: campaign([ChaosToken::Skull, ChaosToken::Numeric(-1)])
            .with_investigator(test_inv(2), trauma(2, 1))
            .with_note(CampaignNote::from_static("the probe was here")),
        remaining_weakness_pool: vec!["_sg_weakness".into(), "_sg_weakness".into()],
        ..stock_inputs(roster(2))
    }
}

#[test]
fn two_starts_from_equal_inputs_are_equal() {
    let [a, b] = [full_inputs(), full_inputs()]
        .map(|inputs| engine::start_game(&inputs, TEST_REGISTRIES).expect("the game starts"));

    assert_eq!(a.state, b.state);
    assert_eq!(a.events, b.events);
    assert_eq!(a.outcome, b.outcome);
}

#[test]
fn the_inputs_survive_a_json_round_trip() {
    let inputs = full_inputs();

    let json = serde_json::to_string(&inputs).expect("serialize");
    let back: CreationInputs = serde_json::from_str(&json).expect("deserialize");

    assert_eq!(back, inputs);
}

/// A scenario whose setup makes every choice the inputs also make.
const OPINIONATED: &str = "_sg_opinionated";

static OPINIONATED_MODULE: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    setup: || {
        GameStateBuilder::new()
            .with_chaos_bag(ChaosBag::new([ChaosToken::AutoFail]))
            .with_rng_seed(7)
            .build()
    },
    apply_resolution: |_, _, _| {},
    layout: &[],
};

#[test]
fn the_game_takes_its_seed_flag_bag_and_record_from_the_inputs() {
    let registries = Registries {
        scenarios: &ScenarioRegistry {
            module_for: |id| (id.as_str() == OPINIONATED).then_some(&OPINIONATED_MODULE),
        },
        ..TEST_REGISTRIES
    };
    let inputs = CreationInputs {
        scenario_id: ScenarioId::new(OPINIONATED),
        ..full_inputs()
    };

    let state = engine::start_game(&inputs, registries)
        .expect("the game starts")
        .state;

    assert_eq!(state.scenario_id.as_ref(), Some(&inputs.scenario_id));
    assert_eq!(state.rng.seed, u64::MAX);
    assert_eq!(state.lead, Some(SECOND));
    assert!(state.interactive_acknowledge);
    assert_eq!(
        state.chaos_bag.tokens,
        [ChaosToken::Skull, ChaosToken::Numeric(-1)]
    );
    // Investigator 1 is new to the campaign; the rest of the record is as given.
    assert_eq!(
        state.campaign_record(),
        &inputs
            .campaign_record
            .with_investigator(test_inv(1), InvestigatorRecord::default()),
    );
}

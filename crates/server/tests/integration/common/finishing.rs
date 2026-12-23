//! A campaign whose scenario a test can finish: the Parlor's Resign is the
//! whole board, so every investigator resigning ends it with no resolution
//! reached, and its resolution leaves something in the campaign record for
//! the next scenario to read.
//!
//! The rules it rests on: `glossary/Resign.md`, *"When an investigator
//! resigns, the investigator is eliminated by resignation"*, and
//! `glossary/Elimination.md` step 6, *"If there are no remaining players, the
//! scenario ends. Refer to "no resolution was reached" entry for that scenario
//! in the campaign guide."* The Parlor 01115 prints *"\[action\] <b>Resign.</b>"*.
//!
//! [`FINISHING_CAMPAIGN`] plays [`FINISHING_SCENARIO_ID`], then
//! [`FOLLOWING_SCENARIO_ID`] on the same board, and is over, and won, after
//! both.
//! [`KILLING_CAMPAIGN`] plays [`KILLING_SCENARIO_ID`] first instead, whose
//! ending has The Gathering's Resolution 3's shape.

use cards::impls::{lita_chantler, parlor};
use game_core::engine::{EngineOutcome, Registries, ResolutionCx, SetupCx};
use game_core::event::TraumaKind;
use game_core::scenario::{
    ResolutionText, ScenarioEnding, ScenarioId, ScenarioModule, ScenarioRegistry,
};
use game_core::state::{CampaignLog, CampaignNote, InvestigatorId};
use game_core::test_support::NO_OP_MODULE;
use scenarios::campaign::{Campaign, CampaignReading, NextScenario, PlayedScenario};
use scenarios::night_of_the_zealot;

use crate::common::TWO_WEAKNESSES;

/// The scenario every investigator resigns from.
pub(crate) const FINISHING_SCENARIO_ID: &str = "finishing-scenario";

/// The scenario [`FINISHING_CAMPAIGN`] plays once [`FINISHING_SCENARIO_ID`]
/// has finished. Its board and its resolution are the finishing scenario's.
pub(crate) const FOLLOWING_SCENARIO_ID: &str = "following-scenario";

/// The scenario whose ending kills everyone, on the finishing scenario's
/// board.
pub(crate) const KILLING_SCENARIO_ID: &str = "killing-scenario";

/// The note [`FINISHING_MODULE`]'s "no resolution" records.
pub(crate) const EVERYONE_RESIGNED: CampaignNote =
    CampaignNote::from_static("everyone resigned from the Parlor");

/// The experience [`FINISHING_MODULE`]'s "no resolution" gives the lead.
pub(crate) const LEADS_BONUS: i8 = 2;

/// The Parlor in play, revealed, with every investigator in it.
fn setup(cx: &mut SetupCx) -> EngineOutcome {
    let parlor = cx.put_location_into_play(&parlor::CODE);
    cx.start_investigators_at(parlor);
    EngineOutcome::Done
}

/// "No resolution", the only ending the board can reach: the lead suffers 1
/// mental trauma and earns [`LEADS_BONUS`] experience, the log records
/// [`EVERYONE_RESIGNED`], and the lead is offered Lita Chantler, so the
/// result holds an experience line and an offer for one investigator.
fn resolution(ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    if ending != ScenarioEnding::NoResolution {
        return EngineOutcome::Rejected {
            reason: format!("the finishing scenario reaches no {ending:?}").into(),
        };
    }
    let lead = cx.lead();
    cx.suffer_trauma(lead, TraumaKind::Mental, 1);
    cx.record_note(EVERYONE_RESIGNED);
    cx.adjust_experience(lead, LEADS_BONUS);
    cx.offer_card(lita_chantler::CODE, Some(lead));
    EngineOutcome::Done
}

/// "No resolution" with the shape of The Gathering's Resolution 3: *"Each
/// investigator who has not resigned is killed."* and *"If the lead
/// investigator was killed, choose an investigator to earn the Lita Chantler
/// card."* Here every investigator is killed, resigned or not, since
/// resigning is the only way the board ends, and Lita is offered to nobody:
/// Resolution 3's outcome, reached by play rather than by its rule.
fn killing_resolution(ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    if ending != ScenarioEnding::NoResolution {
        return EngineOutcome::Rejected {
            reason: format!("the killing scenario reaches no {ending:?}").into(),
        };
    }
    let everyone: Vec<InvestigatorId> = cx.state().investigators.keys().copied().collect();
    for investigator in everyone {
        cx.kill_investigator(investigator);
    }
    cx.offer_card(lita_chantler::CODE, None);
    EngineOutcome::Done
}

/// The scenario at [`KILLING_SCENARIO_ID`]: the finishing scenario's board,
/// ending in [`killing_resolution`], with the text of the one ending it
/// reaches.
static KILLING_MODULE: ScenarioModule = ScenarioModule {
    resolution: killing_resolution,
    resolution_texts: &[ResolutionText {
        ending: ScenarioEnding::NoResolution,
        heading: "If no resolution was reached:",
        story: &[],
        instructions: &["Each investigator is killed."],
    }],
    ..FINISHING_MODULE
};

/// The scenario at [`FINISHING_SCENARIO_ID`] and at [`FOLLOWING_SCENARIO_ID`].
static FINISHING_MODULE: ScenarioModule = ScenarioModule {
    setup,
    resolution,
    ..NO_OP_MODULE
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    if id.as_str() == KILLING_SCENARIO_ID {
        return Some(&KILLING_MODULE);
    }
    [FINISHING_SCENARIO_ID, FOLLOWING_SCENARIO_ID]
        .contains(&id.as_str())
        .then_some(&FINISHING_MODULE)
}

/// The finishing scenario at [`FINISHING_SCENARIO_ID`] only:
/// [`FOLLOWING_SCENARIO_ID`] isn't built yet.
fn first_only(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == FINISHING_SCENARIO_ID).then_some(&FINISHING_MODULE)
}

/// [`finishing_registries`], but built before [`FOLLOWING_SCENARIO_ID`]: a
/// deploy that has no module for it.
pub(crate) fn finishing_registries_first_only() -> Registries {
    Registries {
        cards: TWO_WEAKNESSES.cards,
        scenarios: &ScenarioRegistry {
            module_for: first_only,
        },
    }
}

/// [`FINISHING_CAMPAIGN`] of [`FINISHING_SCENARIO_ID`] alone, whose ending
/// reads as survived.
pub(crate) const SURVIVED_CAMPAIGN: Campaign = Campaign {
    id: "survived-campaign",
    name: "Survived Campaign",
    next_scenario: |played, _| {
        if played.is_empty() {
            NextScenario::Play(ScenarioId::new(FINISHING_SCENARIO_ID))
        } else {
            NextScenario::Over(CampaignReading::Survived)
        }
    },
    ..FINISHING_CAMPAIGN
};

/// The real cards, with a weakness pool of Silver Twilight Acolyte 01102 and
/// Amnesia 01096, and the finishing scenario: the Parlor and the starter decks
/// the lobby imports are real cards.
pub(crate) fn finishing_registries() -> Registries {
    Registries {
        cards: TWO_WEAKNESSES.cards,
        scenarios: &ScenarioRegistry { module_for },
    }
}

/// A campaign of [`FINISHING_SCENARIO_ID`] and then [`FOLLOWING_SCENARIO_ID`].
/// Its bag is Night of the Zealot's.
pub(crate) const FINISHING_CAMPAIGN: Campaign = Campaign {
    id: "finishing-campaign",
    name: "Finishing Campaign",
    standard_chaos_bag: night_of_the_zealot::CAMPAIGN.standard_chaos_bag,
    introduction: None,
    notes: &[EVERYONE_RESIGNED],
    lists: &[],
    next_scenario,
};

/// A campaign of [`FINISHING_SCENARIO_ID`], then [`FOLLOWING_SCENARIO_ID`]
/// again and again, never over: for a test that plays a third scenario, such
/// as one an investigator sat out of and returned after.
pub(crate) const UNENDING_CAMPAIGN: Campaign = Campaign {
    id: "unending-campaign",
    name: "Unending Campaign",
    next_scenario: |played, _| {
        NextScenario::Play(ScenarioId::new(if played.is_empty() {
            FINISHING_SCENARIO_ID
        } else {
            FOLLOWING_SCENARIO_ID
        }))
    },
    ..FINISHING_CAMPAIGN
};

/// A campaign of [`KILLING_SCENARIO_ID`], then [`FOLLOWING_SCENARIO_ID`],
/// and lost after both: after its first scenario every investigator who played is
/// killed, and Lita is offered to nobody. Every investigator's basic weakness
/// returns to the pool when they are killed, so the two of
/// [`finishing_registries`] are there for the investigators added after it.
pub(crate) const KILLING_CAMPAIGN: Campaign = Campaign {
    id: "killing-campaign",
    name: "Killing Campaign",
    next_scenario: |played, _| match played.len() {
        0 => NextScenario::Play(ScenarioId::new(KILLING_SCENARIO_ID)),
        1 => NextScenario::Play(ScenarioId::new(FOLLOWING_SCENARIO_ID)),
        _ => NextScenario::Over(CampaignReading::Lost),
    },
    ..FINISHING_CAMPAIGN
};

/// [`FINISHING_CAMPAIGN`]'s sequence: the finishing scenario, then the
/// following one, and won after both. The log doesn't change it.
fn next_scenario(played: &[PlayedScenario], _log: &CampaignLog) -> NextScenario {
    match played.len() {
        0 => NextScenario::Play(ScenarioId::new(FINISHING_SCENARIO_ID)),
        1 => NextScenario::Play(ScenarioId::new(FOLLOWING_SCENARIO_ID)),
        _ => NextScenario::Over(CampaignReading::Won),
    }
}

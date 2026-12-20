//! The scenario's ending, once everything it found under way has resolved: the
//! "when the game ends" abilities, the victory locations, the scenario's
//! resolution, and the experience.

use card_dsl::card_data::CardCode;

use crate::engine::dispatch::emit::{self, TimingEvent};
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{cursor, experience, scenario_effect};
use crate::engine::outcome::EngineOutcome;
use crate::engine::resolution_cx::ResolutionRun;
use crate::engine::Cx;
use crate::event::Event;
use crate::scenario::ScenarioEnding;
use crate::state::{ScenarioEndFrame, ScenarioEndStep, TailSource};

/// Step the [`ScenarioEnd`](crate::state::Continuation::ScenarioEnd) frame on
/// top.
pub(super) fn drive(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_owned)
}

/// [`drive`] on the frame it was handed (ADR 0025).
///
/// The frame is kept beneath everything each step pushed, so the resolution
/// runs when the "when the game ends" abilities have resolved, and experience
/// is counted when everything the resolution raised has. The frame then leaves
/// the stack. It is pushed once per scenario (`act_agenda::end_scenario`) and
/// each step runs once, so the scenario resolves exactly once.
fn drive_owned(cx: &mut Cx, mut frame: ScenarioEndFrame) -> Step<ScenarioEndFrame> {
    match frame.step {
        ScenarioEndStep::EmitGameEnd => {
            emit::queue_event(cx, &TimingEvent::GameEnd);
            frame.step = ScenarioEndStep::Resolve;
            Step::Keep(frame)
        }
        ScenarioEndStep::Resolve => {
            let ending = cx
                .state
                .ending
                .expect("drive_owned: end_scenario latches the ending as it pushes this frame");
            cx.events.push(Event::ScenarioResolved { ending });
            place_victory_locations(cx);
            match run_resolution(cx, ending) {
                EngineOutcome::Done => {
                    frame.step = ScenarioEndStep::CountExperience;
                    Step::Keep(frame)
                }
                // The board and the events have already changed, so the apply's
                // rollback restores the frame with them.
                refused => Step::Done(refused),
            }
        }
        ScenarioEndStep::CountExperience => {
            experience::count_experience(cx);
            Step::Done(EngineOutcome::Done)
        }
    }
}

/// Place the victory-point locations in the victory display:
/// `glossary/Victory_Display_Victory_Points.md`: *"At the end of a scenario,
/// place each victory point location that is in play, revealed, and with no
/// clues on it in the victory display."*
///
/// They stay on the board too. A location the card registry doesn't know is
/// skipped, not a fault as it is in [`experience::count_experience`]: a setup
/// puts a location into play from its metadata, so only a test's stock location,
/// whose synthetic code is in no registry, gets here without any.
fn place_victory_locations(cx: &mut Cx) {
    let cards = cx.cards;
    let placed: Vec<(CardCode, u8)> = cx
        .state
        .locations
        .values()
        .filter(|location| location.revealed && location.clues == 0)
        .filter_map(|location| {
            let victory = cards.metadata_for(&location.code)?.victory()?;
            (victory > 0).then(|| (location.code.clone(), victory))
        })
        .collect();
    for (code, victory) in placed {
        cx.state.victory_display.push(code.clone());
        cx.events
            .push(Event::EnteredVictoryDisplay { code, victory });
    }
}

/// Run the scenario module's resolution for `ending`, as one effect: see
/// [`scenario_effect::run`] for what is `Rejected`. A scenario with no module
/// has none, and is `Done`.
fn run_resolution(cx: &mut Cx, ending: ScenarioEnding) -> EngineOutcome {
    let Some(module) = cx.scenario else {
        return EngineOutcome::Done;
    };
    let lead = cursor::the_lead_or_last(cx.state)
        .expect("run_resolution: a scenario ends with someone seated");
    scenario_effect::run(cx, TailSource::Resolution, ResolutionRun::new(lead), |cx| {
        (module.resolution)(ending, cx)
    })
}

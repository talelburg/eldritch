//! The scenario's ending, once everything it found under way has resolved: the
//! "when the game ends" abilities, the victory locations, and the scenario's
//! resolution.

use card_dsl::card_data::{CardCode, CardKind};

use crate::engine::dispatch::emit::{self, TimingEvent};
use crate::engine::dispatch::scenario_effect;
use crate::engine::dispatch::step::{step_owned, Step};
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
/// runs when the "when the game ends" abilities have resolved, and the frame
/// leaves the stack when everything the resolution raised has. It is pushed
/// once per scenario (`act_agenda::end_scenario`) and each step runs once, so
/// the scenario resolves exactly once.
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
                    frame.step = ScenarioEndStep::Finish;
                    Step::Keep(frame)
                }
                // The board and the events have already changed, so the apply's
                // rollback restores the frame with them.
                refused => Step::Done(refused),
            }
        }
        ScenarioEndStep::Finish => Step::Done(EngineOutcome::Done),
    }
}

/// Place the victory-point locations in the victory display:
/// `glossary/Victory_Display_Victory_Points.md`: *"At the end of a scenario,
/// place each victory point location that is in play, revealed, and with no
/// clues on it in the victory display."*
///
/// They stay on the board too. A code the card registry doesn't know has no
/// victory value and is not placed.
fn place_victory_locations(cx: &mut Cx) {
    let cards = cx.cards;
    let placed: Vec<(CardCode, u8)> = cx
        .state
        .locations
        .values()
        .filter(|location| location.revealed && location.clues == 0)
        .filter_map(|location| {
            let metadata = cards.metadata_for(&location.code)?;
            match metadata.kind {
                CardKind::Location {
                    victory: Some(victory),
                    ..
                } if victory > 0 => Some((location.code.clone(), victory)),
                _ => None,
            }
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
    scenario_effect::run(cx, TailSource::Resolution, ResolutionRun::new(), |cx| {
        (module.resolution)(ending, cx)
    })
}

//! The choice an investigator defeated by damage and horror at once is offered:
//! which trauma to suffer.
//!
//! `glossary/Campaign_Play.md`: *"If an investigator is defeated by
//! simultaneously taking damage equal to his or her health *and* horror equal to
//! his or her sanity, he or she chooses which type of trauma to suffer."*
//!
//! It rests on the [`EliminationFrame`] of the moment that defeated them, as
//! [`EliminationStep::ChooseTrauma`], before anyone's elimination steps run.

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{cursor, elimination};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::event::TraumaKind;
use crate::state::{EliminationFrame, EliminationStep, GameState, InvestigatorId};

/// The option that suffers 1 physical trauma.
const PHYSICAL: OptionId = OptionId(0);
/// The option that suffers 1 mental trauma.
const MENTAL: OptionId = OptionId(1);

/// What an elimination at [`EliminationStep::ChooseTrauma`] asks
/// `investigator`: the two kinds of trauma, on their own card. Each option
/// shows the total it would bring them to, of the printed health or sanity that
/// total must not reach. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
pub(super) fn request(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> InputRequest {
    let chooser =
        cursor::expect_seated(&state.investigators, investigator, "trauma_choice::request");
    let record = state
        .campaign_record
        .investigators()
        .get(&chooser.investigator_card.code)
        .expect("trauma_choice::request: seating gives every investigator an entry");
    let anchor = OptionTarget::CardInstance(chooser.investigator_card.instance_id);
    let option = |id, kind, recorded: u8, printed| {
        let total = recorded.saturating_add(1);
        ChoiceOption::new(id, format!("1 {kind} trauma ({total} of {printed})")).at(anchor.clone())
    };
    InputRequest::pick_single(
        "Defeated by damage and horror at once. Choose which trauma to suffer.",
        vec![
            option(
                PHYSICAL,
                "physical",
                record.physical_trauma,
                chooser.max_health(cards),
            ),
            option(
                MENTAL,
                "mental",
                record.mental_trauma,
                chooser.max_sanity(cards),
            ),
        ],
    )
    .at(anchor.clone())
    .deciding()
}

/// Resume an elimination resting at [`EliminationStep::ChooseTrauma`]: the first
/// investigator asked suffers the trauma they picked. The next one is asked
/// then, and after the last the elimination steps begin. Any other answer
/// rejects with nothing changed.
pub(super) fn resume(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    step_owned(cx, |cx, frame| resume_owned(cx, frame, response))
}

/// [`resume`] on the frame it was handed (ADR 0025).
fn resume_owned(
    cx: &mut Cx,
    mut frame: EliminationFrame,
    response: &InputResponse,
) -> Step<EliminationFrame> {
    let EliminationStep::ChooseTrauma { to_ask } = &mut frame.step else {
        unreachable!("trauma_choice::resume: an elimination is a prompt only while it asks this");
    };
    let kind = match response {
        InputResponse::PickSingle(id) if *id == PHYSICAL => TraumaKind::Physical,
        InputResponse::PickSingle(id) if *id == MENTAL => TraumaKind::Mental,
        other => {
            let reason = format!(
                "trauma choice: expected PickSingle of physical or mental trauma, got {other:?}"
            );
            return Step::Reject(frame, reason.into());
        }
    };
    let investigator = to_ask.remove(0);
    if to_ask.is_empty() {
        frame.step = EliminationStep::FireWeaknessGameEnd;
    }
    elimination::suffer_trauma(cx, investigator, kind, 1);
    Step::Keep(frame)
}

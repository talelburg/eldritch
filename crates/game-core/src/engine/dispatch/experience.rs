//! The experience each investigator earns from the scenario: adjusting it, and
//! counting it at the end.

use crate::engine::Cx;
use crate::event::Event;
use crate::state::{AdjustmentSource, ExperienceLine, InvestigatorId};

/// Adjust the experience `investigator` will earn by `amount`, naming `source`.
/// It waits in the [scenario result](crate::state::GameState::scenario_result)
/// for [`count_experience`], which announces the total. A scenario's resolution
/// reaches it as
/// [`ResolutionCx::adjust_experience`](crate::engine::ResolutionCx::adjust_experience).
pub(crate) fn adjust_experience(
    cx: &mut Cx,
    investigator: InvestigatorId,
    source: AdjustmentSource,
    amount: i8,
) {
    if !cx.state.investigators.contains_key(&investigator) {
        unreachable!("adjust_experience: {investigator:?} must be seated in this game");
    }
    cx.state
        .scenario_result
        .adjust_experience(investigator, source, amount);
}

/// Count every investigator's experience into the
/// [scenario result](crate::state::GameState::scenario_result) and add it to
/// their entry in the campaign record. `glossary/Campaign_Play.md`: *"Each
/// investigator earns experience equal to the total victory value of all cards
/// in the victory display plus or minus any bonuses or penalties indicated by
/// the campaign guide for that resolution."*
///
/// Everyone seated earns it, resigned and defeated alike. Emits
/// [`Event::ExperienceEarned`] for each investigator who has a line, a total of
/// 0 included. A code the card registry doesn't know has no victory value and
/// gives no line.
pub(super) fn count_experience(cx: &mut Cx) {
    let cards = cx.cards;
    let victory_cards: Vec<ExperienceLine> = cx
        .state
        .victory_display
        .iter()
        .filter_map(|code| {
            Some(ExperienceLine::VictoryCard {
                code: code.clone(),
                victory: cards.metadata_for(code)?.victory()?,
            })
        })
        .collect();
    let everyone: Vec<InvestigatorId> = cx.state.investigators.keys().copied().collect();
    for investigator in everyone {
        let Some(total) = cx
            .state
            .scenario_result
            .count_experience(investigator, &victory_cards)
        else {
            continue;
        };
        let code = &cx.state.investigators[&investigator].investigator_card.code;
        cx.state.campaign_record.add_experience(code, total);
        cx.events.push(Event::ExperienceEarned {
            investigator,
            total,
        });
    }
}

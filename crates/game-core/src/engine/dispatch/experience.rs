//! The experience each investigator earns from the scenario: adjusting it, and
//! counting it at the end.

use crate::engine::dispatch::cursor;
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{AdjustmentSource, ExperienceLine, InvestigatorId};

/// Adjust the experience `investigator` will earn by `amount`, naming `source`.
/// It waits in the [scenario result](crate::state::GameState::scenario_result)
/// for [`count_experience`], which announces the total. A card's native reaches
/// it as [`NativeCx::adjust_experience`](crate::engine::NativeCx::adjust_experience),
/// and a scenario's resolution as
/// [`ResolutionCx::adjust_experience`](crate::engine::ResolutionCx::adjust_experience).
pub(crate) fn adjust_experience(
    cx: &mut Cx,
    investigator: InvestigatorId,
    source: AdjustmentSource,
    amount: i8,
) {
    cursor::expect_seated(&cx.state.investigators, investigator, "adjust_experience");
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
/// 0 included. A card that prints no victory gives no line.
///
/// A card enters the victory display by the victory its metadata prints, so one
/// the card registry doesn't know breaks an invariant, and panics.
pub(super) fn count_experience(cx: &mut Cx) {
    let cards = cx.cards;
    let victory_cards: Vec<ExperienceLine> = cx
        .state
        .victory_display
        .iter()
        .filter_map(|code| {
            let metadata = cards.metadata_for(code).unwrap_or_else(|| {
                unreachable!("count_experience: the card registry must know {code}")
            });
            Some(ExperienceLine::VictoryCard {
                code: code.clone(),
                victory: metadata.victory()?,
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

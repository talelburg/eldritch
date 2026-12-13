//! The **logged answer**: what an action-log entry records about the prompt it
//! answered and the options it picked, and the replay check that finds them
//! again (ADR 0022).
//!
//! Pure and I/O-free. [`record`] turns an accepted response into a
//! [`LoggedAnswer`], and [`replay`] turns one back into the response that
//! answers the prompt a re-run engine now asks, or says why it can't.
//! [`answered_options`] is the one lookup from a response to the options it
//! picked.

use std::fmt;

use game_core::action::{AssignedShare, InputResponse, PlayerAction};
use game_core::engine::{
    ChoiceOption, HarmAmount, InputKind, InputRequest, OptionId, OptionTarget, Responder,
};
use game_core::state::investigator::InvestigatorId;
use serde::{Deserialize, Serialize};

/// One logged answer: the response, with each picked option named by what it
/// is rather than only by its position, and the identity of the prompt it
/// answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedAnswer {
    /// The investigator who answered. Replay names them again, so the engine's
    /// responder check (ADR 0019) runs on replay as it did live.
    pub investigator: InvestigatorId,
    /// What the player answered.
    pub response: LoggedResponse,
    /// The prompt it answered.
    pub prompt: PromptIdentity,
}

/// A response as logged: an [`InputResponse`] whose picks carry the options
/// they named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoggedResponse {
    /// [`InputResponse::Confirm`].
    Confirm,
    /// [`InputResponse::Skip`].
    Skip,
    /// [`InputResponse::PickSingle`], with the option it picked.
    PickSingle {
        /// The picked option.
        option: LoggedOption,
    },
    /// [`InputResponse::PickMultiple`], with the options it selected, in the
    /// order the response named them.
    PickMultiple {
        /// The selected options.
        options: Vec<LoggedOption>,
    },
    /// [`InputResponse::Assign`], with the options it assigned a share, in the
    /// order the response named them.
    Assign {
        /// What each option used was assigned.
        shares: Vec<LoggedShare>,
    },
}

/// One option's share of an assigned deal. Replay finds the option by its key
/// and gives it the same amount, which the engine checks against its limit
/// again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedShare {
    /// The option whose card took the share.
    pub option: LoggedOption,
    /// The damage and horror it took.
    pub amount: HarmAmount,
}

/// A picked option. Replay finds it by its key, `(label, target,
/// investigator)`; `id` is where it sat when it was picked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedOption {
    /// The option's id when it was picked.
    pub id: OptionId,
    /// [`ChoiceOption::label`].
    pub label: String,
    /// [`ChoiceOption::target`].
    pub target: Option<OptionTarget>,
    /// [`ChoiceOption::investigator`]. Part of the key because a window
    /// several answer can offer two investigators the same label on the same
    /// anchor (ADR 0019).
    pub investigator: Option<InvestigatorId>,
}

impl LoggedOption {
    fn of(option: &ChoiceOption) -> Self {
        Self {
            id: option.id,
            label: option.label.clone(),
            target: option.target.clone(),
            investigator: option.investigator,
        }
    }

    fn is(&self, option: &ChoiceOption) -> bool {
        self.label == option.label
            && self.target == option.target
            && self.investigator == option.investigator
    }
}

/// What identifies a prompt across builds: its kind, its anchor and who
/// answers it. Its text is left out, so a copy-edit doesn't strand a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptIdentity {
    /// [`InputRequest::kind`].
    pub kind: InputKind,
    /// [`InputRequest::target`].
    pub target: Option<OptionTarget>,
    /// [`InputRequest::responder`].
    pub responder: Responder,
}

impl PromptIdentity {
    /// The identity of `request`.
    #[must_use]
    pub fn of(request: &InputRequest) -> Self {
        Self {
            kind: request.kind,
            target: request.target.clone(),
            responder: request.responder,
        }
    }
}

/// An action this build can't log as the answer to the prompt the game awaits.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum Unrecordable {
    /// It is a player action that answers no prompt.
    #[error("{0:?} answers no prompt")]
    NotAnAnswer(PlayerAction),
    /// The game awaits no answer.
    #[error("the game awaits no answer")]
    NoPrompt,
    /// It picks an id the prompt doesn't offer.
    #[error("option {} is not offered", .0.0)]
    NotOffered(OptionId),
    /// It is a response variant the log has no form for.
    #[error("the log has no form for {0:?}")]
    UnknownResponse(InputResponse),
}

/// The options `response` picks from `request`, in the order it names them:
/// none for a `Confirm` or `Skip`.
///
/// # Errors
///
/// [`Unrecordable`] if the response names an id `request` doesn't offer, or is
/// a variant the log has no form for.
pub fn answered_options<'a>(
    request: &'a InputRequest,
    response: &InputResponse,
) -> Result<Vec<&'a ChoiceOption>, Unrecordable> {
    let ids = match response {
        InputResponse::Confirm | InputResponse::Skip => Vec::new(),
        InputResponse::PickSingle(id) => vec![*id],
        InputResponse::PickMultiple { selected } => selected.clone(),
        InputResponse::Assign { shares } => shares.iter().map(|share| share.option).collect(),
        other => return Err(Unrecordable::UnknownResponse(other.clone())),
    };
    ids.into_iter()
        .map(|id| {
            request
                .options
                .iter()
                .find(|option| option.id == id)
                .ok_or(Unrecordable::NotOffered(id))
        })
        .collect()
}

/// Log `response` as `investigator`'s answer to `request`.
///
/// # Errors
///
/// As [`answered_options`].
pub fn record(
    request: &InputRequest,
    investigator: InvestigatorId,
    response: &InputResponse,
) -> Result<LoggedAnswer, Unrecordable> {
    let mut picked = answered_options(request, response)?
        .into_iter()
        .map(LoggedOption::of);
    let response = match response {
        InputResponse::Confirm => LoggedResponse::Confirm,
        InputResponse::Skip => LoggedResponse::Skip,
        InputResponse::PickSingle(id) => LoggedResponse::PickSingle {
            option: picked.next().ok_or(Unrecordable::NotOffered(*id))?,
        },
        InputResponse::PickMultiple { .. } => LoggedResponse::PickMultiple {
            options: picked.collect(),
        },
        InputResponse::Assign { shares } => LoggedResponse::Assign {
            shares: picked
                .zip(shares)
                .map(|(option, share)| LoggedShare {
                    option,
                    amount: share.amount,
                })
                .collect(),
        },
        other => return Err(Unrecordable::UnknownResponse(other.clone())),
    };
    Ok(LoggedAnswer {
        investigator,
        response,
        prompt: PromptIdentity::of(request),
    })
}

/// Why a logged answer no longer replays. Each variant is one of the replay
/// checks ADR 0022 lists, in the order they run.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReplayFailure {
    /// The engine now asks a different prompt, or none.
    PromptChanged {
        /// The prompt the answer was logged against.
        recorded: PromptIdentity,
        /// The prompt the engine asks now, if any.
        now: Option<PromptIdentity>,
    },
    /// A logged pick matches none of the prompt's options, or several.
    OptionNotFound {
        /// The logged option.
        option: LoggedOption,
        /// How many of the prompt's options it matches.
        matches: usize,
    },
    /// The engine rejects the answer.
    Rejected(String),
    /// The action drew a different number of times from the RNG.
    Draws {
        /// `RngState::draws` after the action applied, as logged.
        recorded: u64,
        /// `RngState::draws` after it applied on replay.
        now: u64,
    },
}

impl fmt::Display for ReplayFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PromptChanged { recorded, now } => {
                write!(
                    f,
                    "it answered {recorded:?}, and the engine now asks {now:?}"
                )
            }
            Self::OptionNotFound { option, matches } => write!(
                f,
                "its pick of \"{}\" (target {:?}, investigator {:?}) matches {matches} options",
                option.label, option.target, option.investigator,
            ),
            Self::Rejected(reason) => write!(f, "the engine rejects it: {reason}"),
            Self::Draws { recorded, now } => write!(
                f,
                "the RNG stood at {now} draws after it, where {recorded} were logged"
            ),
        }
    }
}

/// The action that gives `answer` to `request`, the prompt the engine asks
/// now.
///
/// It is a [`ResolveInput`](PlayerAction::ResolveInput) naming the logged
/// investigator, so the engine checks them against the prompt's responder as
/// it did when the answer was given.
///
/// Checks the prompt is the one `answer` was logged against, then finds each
/// logged pick among `request`'s options and answers with the id it has now.
///
/// # Errors
///
/// [`ReplayFailure::PromptChanged`] if `request`'s identity differs from the
/// logged one, or [`ReplayFailure::OptionNotFound`] if a logged pick matches
/// no option or several.
pub fn replay(
    request: &InputRequest,
    answer: &LoggedAnswer,
) -> Result<PlayerAction, ReplayFailure> {
    let now = PromptIdentity::of(request);
    if now != answer.prompt {
        return Err(ReplayFailure::PromptChanged {
            recorded: answer.prompt.clone(),
            now: Some(now),
        });
    }
    let response = match &answer.response {
        LoggedResponse::Confirm => InputResponse::Confirm,
        LoggedResponse::Skip => InputResponse::Skip,
        LoggedResponse::PickSingle { option } => {
            InputResponse::PickSingle(find(&request.options, option)?)
        }
        LoggedResponse::PickMultiple { options } => InputResponse::PickMultiple {
            selected: options
                .iter()
                .map(|option| find(&request.options, option))
                .collect::<Result<_, _>>()?,
        },
        LoggedResponse::Assign { shares } => InputResponse::Assign {
            shares: shares
                .iter()
                .map(|share| {
                    Ok(AssignedShare {
                        option: find(&request.options, &share.option)?,
                        amount: share.amount,
                    })
                })
                .collect::<Result<_, _>>()?,
        },
    };
    Ok(PlayerAction::ResolveInput {
        investigator: answer.investigator,
        response,
    })
}

/// The id `logged` has among `options`, found by its key.
fn find(options: &[ChoiceOption], logged: &LoggedOption) -> Result<OptionId, ReplayFailure> {
    let mut matching = options.iter().filter(|option| logged.is(option));
    match (matching.next(), matching.count()) {
        (Some(option), 0) => Ok(option.id),
        (first, rest) => Err(ReplayFailure::OptionNotFound {
            option: logged.clone(),
            matches: usize::from(first.is_some()) + rest,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_core::state::{CardInstanceId, CommittedIndex};

    #[test]
    fn a_pick_finds_the_option_offered_to_its_investigator() {
        let request = InputRequest::pick_single(
            "Trigger a reaction?",
            vec![
                ChoiceOption::new(OptionId(0), "Trigger")
                    .at(OptionTarget::Act)
                    .offered_to(InvestigatorId(1)),
                ChoiceOption::new(OptionId(1), "Trigger")
                    .at(OptionTarget::Act)
                    .offered_to(InvestigatorId(2)),
            ],
        )
        .answered_by(Responder::Several);
        // Logged when investigator 2's option sat first.
        let answer = LoggedAnswer {
            investigator: InvestigatorId(2),
            response: LoggedResponse::PickSingle {
                option: LoggedOption {
                    id: OptionId(0),
                    label: "Trigger".to_owned(),
                    target: Some(OptionTarget::Act),
                    investigator: Some(InvestigatorId(2)),
                },
            },
            prompt: PromptIdentity {
                kind: InputKind::PickSingle,
                target: None,
                responder: Responder::Several,
            },
        };

        assert_eq!(
            replay(&request, &answer),
            Ok(PlayerAction::ResolveInput {
                investigator: InvestigatorId(2),
                response: InputResponse::PickSingle(OptionId(1)),
            }),
        );
    }

    /// The ST.7 result-order prompt with two copies of Fearless 01067
    /// committed offers two options with the same label, told apart by their
    /// positions in the committed list. A pick of either copy replays to that
    /// copy.
    #[test]
    fn a_pick_of_one_of_two_committed_copies_replays_to_that_copy() {
        let request = InputRequest::pick_single(
            "Choose which result of the skill test to apply next.",
            [0, 1]
                .into_iter()
                .map(|index| {
                    ChoiceOption::new(OptionId(index.into()), "Result of Fearless").at(
                        OptionTarget::CommittedCard {
                            index: CommittedIndex(index),
                        },
                    )
                })
                .collect(),
        )
        .answered_by(Responder::Investigator(InvestigatorId(1)));
        for id in [OptionId(0), OptionId(1)] {
            let response = InputResponse::PickSingle(id);
            let answer = record(&request, InvestigatorId(1), &response)
                .expect("the pick names an offered option");
            assert_eq!(
                replay(&request, &answer),
                Ok(PlayerAction::ResolveInput {
                    investigator: InvestigatorId(1),
                    response,
                }),
            );
        }
    }

    const ROLAND: InvestigatorId = InvestigatorId(1);

    fn amount(damage: u8, horror: u8) -> HarmAmount {
        HarmAmount { damage, horror }
    }

    /// Ghoul Priest 01116's attack for 2 damage and 2 horror, asked of Roland
    /// 01001 over `cards`, each a card's name and instance, in that order.
    fn assign_prompt(cards: &[(&str, u32)]) -> InputRequest {
        let options = (0..)
            .zip(cards)
            .map(|(id, (name, instance))| {
                ChoiceOption::new(OptionId(id), *name)
                    .at(OptionTarget::CardInstance(CardInstanceId(*instance)))
                    .limited_to(amount(2, 2))
            })
            .collect();
        InputRequest::assign(
            "Ghoul Priest attacks: assign 2 damage and 2 horror",
            options,
            amount(2, 2),
        )
        .answered_by(Responder::Investigator(ROLAND))
    }

    /// `shares` as an answer: an option's id, its damage and its horror.
    fn assign(shares: &[(u32, u8, u8)]) -> InputResponse {
        InputResponse::Assign {
            shares: shares
                .iter()
                .map(|(id, damage, horror)| AssignedShare {
                    option: OptionId(*id),
                    amount: amount(*damage, *horror),
                })
                .collect(),
        }
    }

    /// Two Beat Cops 01018 share a label, so each one's share must follow its
    /// own card.
    #[test]
    fn an_assigned_deal_replays_by_card_when_the_options_have_moved() {
        let asked = assign_prompt(&[("Beat Cop", 7), ("Beat Cop", 8), ("Roland Banks", 1)]);
        let answer = record(&asked, ROLAND, &assign(&[(1, 2, 0), (0, 0, 1), (2, 0, 1)]))
            .expect("each share names an offered option");
        let stored = serde_json::to_string(&answer).expect("serialize");
        let answer: LoggedAnswer = serde_json::from_str(&stored).expect("deserialize");

        let now = assign_prompt(&[
            ("Guard Dog", 9),
            ("Roland Banks", 1),
            ("Beat Cop", 8),
            ("Beat Cop", 7),
        ]);
        assert_eq!(
            replay(&now, &answer),
            Ok(PlayerAction::ResolveInput {
                investigator: ROLAND,
                response: assign(&[(2, 2, 0), (3, 0, 1), (1, 0, 1)]),
            }),
        );
    }

    #[test]
    fn an_assigned_deal_whose_card_is_no_longer_offered_fails() {
        let asked = assign_prompt(&[("Beat Cop", 7), ("Roland Banks", 1)]);
        let answer = record(&asked, ROLAND, &assign(&[(0, 2, 0), (1, 0, 2)]))
            .expect("each share names an offered option");

        let failure = replay(&assign_prompt(&[("Roland Banks", 1)]), &answer);
        assert!(
            matches!(
                &failure,
                Err(ReplayFailure::OptionNotFound { option, matches: 0 })
                    if option.label == "Beat Cop"
            ),
            "{failure:?}"
        );
    }

    #[test]
    fn a_share_of_an_option_not_offered_is_not_recorded() {
        let asked = assign_prompt(&[("Roland Banks", 1)]);
        assert_eq!(
            record(&asked, ROLAND, &assign(&[(0, 2, 1), (4, 0, 1)])),
            Err(Unrecordable::NotOffered(OptionId(4))),
        );
    }

    /// A game saved when each point of a deal was its own pick meets one
    /// prompt for the whole deal.
    #[test]
    fn a_point_by_point_answer_meeting_an_assign_prompt_is_a_changed_prompt() {
        let mut point = assign_prompt(&[("Roland Banks", 1), ("Beat Cop", 7)]);
        point.kind = InputKind::PickSingle;
        let answer = record(&point, ROLAND, &InputResponse::PickSingle(OptionId(1)))
            .expect("the pick names an offered option");

        let now = assign_prompt(&[("Beat Cop", 7), ("Roland Banks", 1)]);
        assert_eq!(
            replay(&now, &answer),
            Err(ReplayFailure::PromptChanged {
                recorded: PromptIdentity::of(&point),
                now: Some(PromptIdentity::of(&now)),
            }),
        );
    }
}

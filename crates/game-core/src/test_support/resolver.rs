//! The prompt-to-option lookups behind [`TestSession`](super::TestSession)'s
//! named steps.
//!
//! A step names what it chooses the way a player sees it: a card in hand by its
//! code, an option by the board entity it anchors to, a turn action by its
//! [`TurnAction`]. These helpers translate that name to the [`OptionId`] the
//! prompt offers, or panic naming the step and what the prompt does offer, and
//! [`answer`] names the investigator the prompt says answers it.

use crate::action::{Action, InputResponse, PlayerAction};
use crate::card_registry::CardRegistry;
use crate::engine::enumerate::TurnAction;
use crate::engine::{enumerate, ChoiceOption, InputRequest, OptionId, OptionTarget, Responder};
use crate::state::{CardCode, GameState, InvestigatorId};

/// The [`CardCode`]s a by-code hand step names. The steps take `&[&str]`
/// rather than generic `Into<CardCode>` items so `&[]` (choose nothing) needs
/// no type annotation.
pub(super) fn card_codes(codes: &[&str]) -> Vec<CardCode> {
    codes.iter().copied().map(CardCode::new).collect()
}

/// Translate the codes a `commit` step names to a commit prompt's options, for
/// the investigator `request` asks (its [`Responder::Investigator`]; otherwise
/// the in-flight skill test's performer) on `state`, through
/// [`hand_options_of`].
pub(super) fn resolve_commit_codes(
    codes: &[CardCode],
    state: &GameState,
    request: &InputRequest,
    caller: &str,
) -> Vec<OptionId> {
    if codes.is_empty() {
        return Vec::new();
    }
    let in_flight = state.current_skill_test().unwrap_or_else(|| {
        panic!(
            "{caller}: state has no in-flight skill test at \
             resolve time; prompt was: {:?}",
            request.prompt,
        )
    });
    // A commit prompt names who answers it: a helper's is the helper's, so
    // the codes are their hand's. Otherwise the performer commits.
    let committer = match request.responder {
        Responder::Investigator(id) => id,
        _ => in_flight.investigator,
    };
    hand_options_of(codes, state, committer, request, caller)
}

/// Translate card codes to the options of `request` anchored to those cards in
/// `investigator`'s hand — the one by-code translation behind a commit, a
/// mulligan and a hand-size discard.
///
/// Returns an empty vec for an empty code list (the canonical
/// choose-nothing case). Each code is matched against the
/// investigator's hand left-to-right; duplicate codes claim distinct
/// hand cards so `&[CardCode("X"), CardCode("X")]` against a hand with
/// two `X`s names both. Panics with the prompt and remaining state if any
/// code can't be matched, or if the card it matches is not offered — that's a
/// test-author error.
pub(super) fn hand_options_of(
    codes: &[CardCode],
    state: &GameState,
    investigator: InvestigatorId,
    request: &InputRequest,
    caller: &str,
) -> Vec<OptionId> {
    let prompt = &request.prompt;
    let inv = state.investigators.get(&investigator).unwrap_or_else(|| {
        panic!(
            "{caller}: investigator {investigator:?} not in \
             state.investigators; prompt was: {prompt:?}",
        )
    });
    let mut used = vec![false; inv.hand.len()];
    let mut selected = Vec::with_capacity(codes.len());
    for code in codes {
        let idx = inv
            .hand
            .iter()
            .enumerate()
            .find_map(|(i, c)| (!used[i] && c == code).then_some(i))
            .unwrap_or_else(|| {
                panic!(
                    "{caller}: code {code:?} not found in \
                     {investigator:?}'s hand (hand = {:?}, already-used indices = {:?}); \
                     prompt was: {prompt:?}",
                    inv.hand, used,
                )
            });
        used[idx] = true;
        let target = OptionTarget::HandCard {
            investigator,
            hand_index: u8::try_from(idx).expect("a hand fits in u8"),
        };
        let option = options_at(request, &target).next().unwrap_or_else(|| {
            panic!(
                "{caller}: {code:?} at hand index {idx} is not offered; \
                 prompt was: {prompt:?}, options: {:?}",
                request.options,
            )
        });
        selected.push(option.id);
    }
    selected
}

/// Whether `request` is the open-turn action menu: the prompt the
/// engine anchors to the acting investigator's
/// [`TurnControl`](OptionTarget::TurnControl). Read off the outcome alone — the
/// menu is the only prompt anchored there (ADR 0011) — so no driver needs to
/// look at the continuation stack to know where the engine stopped. Drivers
/// treat it as a rest: it is the *next* action's prompt, not a window to
/// resolve, so driving past it would silently consume another turn action.
pub(super) fn is_turn_menu(request: &InputRequest) -> bool {
    matches!(request.target, Some(OptionTarget::TurnControl(_)))
}

/// The options of `request` anchored to `target`, in the order the prompt
/// offers them — the one anchor filter behind every by-anchor step and reader.
pub(super) fn options_at<'a>(
    request: &'a InputRequest,
    target: &'a OptionTarget,
) -> impl Iterator<Item = &'a ChoiceOption> {
    request
        .options
        .iter()
        .filter(move |option| option.target.as_ref() == Some(target))
}

/// The id of the one option of `request` anchored to `target`, or a panic
/// naming `caller` and why there isn't one. The anchor lookup behind the
/// session's `pick` step.
pub(super) fn sole_option_at(
    request: &InputRequest,
    target: &OptionTarget,
    caller: &str,
) -> OptionId {
    let mut matching = options_at(request, target);
    let Some(option) = matching.next() else {
        panic!(
            "{caller}: no option anchored to {target:?}; prompt {:?} offers {:?}",
            request.prompt, request.options,
        );
    };
    assert!(
        matching.next().is_none(),
        "{caller}: several options are anchored to {target:?}, so the anchor does not say which; \
         prompt {:?} offers {:?}",
        request.prompt,
        request.options,
    );
    option.id
}

/// The turn-menu [`OptionId`] of the open-turn action `action` on `state`, or a
/// panic naming `caller` and listing what is offered. Behind the session's
/// `take` step.
pub(super) fn turn_action_option(
    state: &GameState,
    cards: &CardRegistry,
    action: &TurnAction,
    caller: &str,
) -> OptionId {
    let actions = enumerate::legal_actions(state, cards);
    let idx = actions
        .iter()
        .position(|a| a == action)
        .unwrap_or_else(|| panic!("{caller}: {action:?} is not legal; offered: {actions:?}"));
    OptionId(u32::try_from(idx).expect("action index fits u32"))
}

/// The `ResolveInput` answering `request` with `response`, named for the
/// investigator the prompt says answers it
/// ([`InputRequest::answerer`]): the responder's, or the picked option's. So a
/// test that drives a prompt never names who answers it, and the engine's
/// responder check still runs on every answer.
///
/// # Panics
///
/// Panics if the prompt names nobody, which only a hand-built request can:
/// one answered by several with no option offered to an investigator.
pub(crate) fn answer(request: &InputRequest, response: InputResponse) -> Action {
    let investigator = request.answerer(&response).unwrap_or_else(|| {
        panic!(
            "test support: the prompt {:?} names no investigator to answer {response:?}; build \
             it `.answered_by(..)` one",
            request.prompt
        )
    });
    Action::Player(PlayerAction::ResolveInput {
        investigator,
        response,
    })
}

#[cfg(test)]
mod tests {
    use crate::engine::InputKind;
    use crate::event::Event;
    use crate::state::{ChaosBag, ChaosToken, GameStateBuilder, SkillKind};
    use crate::test_support::{self, TestSession, TEST_REGISTRIES};

    use super::*;

    /// Flag on: the acknowledge `Confirm` surfaces after the commit
    /// window, and confirming it resolves the skill test to teardown (the
    /// dispatch-level Confirm routing, end-to-end through `apply`).
    #[test]
    fn flag_on_confirming_the_acknowledge_resolves_the_test() {
        let inv = InvestigatorId(1);
        let mut state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1))
            .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
            .open_turn(inv)
            .build();
        // No builder setter for the acknowledge flag.
        state.interactive_acknowledge = true;

        let session = TestSession::new(state, TEST_REGISTRIES)
            .test_skill(inv, SkillKind::Willpower, 2)
            .commit(&[]);
        assert_eq!(
            session.prompt().kind,
            InputKind::Confirm,
            "the acknowledge pause is up"
        );
        let session = session.confirm();

        session.assert_at_turn_menu(inv);
        crate::assert_event!(session.events(), Event::SkillTestEnded { .. });
    }
}

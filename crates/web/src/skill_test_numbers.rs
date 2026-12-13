//! The skill-test panel's two numbers, the performer's total skill value and
//! the difficulty, and what each is made of.
//!
//! The panel shows them in its header, in its pill and in its result part, and
//! in each place either number hovers to its [`Composition`].
//!
//! The numbers and their compositions answer for the same moment. Until the
//! result is logged both are the engine's read of the verdict as it stands.
//! From then on the numbers are the logged result's, and the compositions those
//! of the verdict stored on the test.

use game_core::card_registry::CardRegistry;
use game_core::engine;
use game_core::event::Event;
use game_core::state::{CardCode, DifficultyBasis};
use leptos::prelude::*;

use crate::composition::{self, Composition};
use crate::names;
use crate::popover::{Hover, Popover};
use crate::store::ClientState;

/// The two numbers ST.6 compares, as the panel shows them: *"6 → 7 vs 3"*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Numbers {
    /// The performer's total skill value.
    pub total: i8,
    /// What the cards selected at a commit prompt would make the total, shown
    /// after an arrow. `None` while none is selected.
    pub previewed: Option<i8>,
    /// The difficulty the total is compared against.
    pub difficulty: i8,
}

impl Numbers {
    /// `total` against `difficulty`, with no card selected.
    #[must_use]
    pub fn new(total: i8, difficulty: i8) -> Self {
        Self {
            total,
            previewed: None,
            difficulty,
        }
    }

    /// The total as the panel shows it: *"6"*, or *"6 → 7"* with a preview.
    fn total_text(self) -> String {
        composition::value_text(self.total.into(), self.previewed.map(i32::from))
    }
}

/// The numbers the test was decided by, from the result the store holds.
/// `None` while it holds none. Pure.
#[must_use]
pub fn logged(state: &ClientState) -> Option<Numbers> {
    match state.last_skill_test_result.as_ref()? {
        Event::SkillTestSucceeded {
            total, difficulty, ..
        }
        | Event::SkillTestFailed {
            total, difficulty, ..
        } => Some(Numbers::new(*total, *difficulty)),
        // The store latches nothing else into this slot.
        _ => None,
    }
}

/// The in-flight test's numbers. `None` while no test is in flight. Pure.
///
/// Until the result is logged they are the engine's own read of the verdict as
/// it stands ([`engine::verdict_as_it_stands`]), which Lucky! 01080's window is
/// still before. From then on they are the result's, so a change to the board
/// during ST.7 can't make the panel contradict it.
///
/// With cards `previewed` they also hold what the selection would make the
/// total. The client adds no icons itself.
#[must_use]
pub fn numbers(
    state: &ClientState,
    cards: &CardRegistry,
    previewed: &[CardCode],
) -> Option<Numbers> {
    let game = state.game.as_ref()?;
    if let Some(logged) = logged(state) {
        return Some(logged);
    }
    let now = engine::verdict_as_it_stands(game, cards, &[])?;
    let previewed = if previewed.is_empty() {
        None
    } else {
        Some(engine::verdict_as_it_stands(game, cards, previewed)?.total)
    };
    Some(Numbers {
        previewed,
        ..Numbers::new(now.total, now.difficulty)
    })
}

/// What the in-flight test's [`Numbers`] are made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    /// The performer's total skill value, named for the skill: *"Intellect 4"*.
    pub total: Composition,
    /// *"Difficulty 1"*.
    pub difficulty: Composition,
}

/// What the in-flight test's [`numbers`] are made of, `previewed` cards listed
/// apart. Pure.
///
/// Once the result is logged that is the verdict stored on the test, whatever
/// the board reads by then. The [logged] result is what says so rather than the
/// stored verdict being there: in Lucky! 01080's window one is stored that the
/// play can still change.
///
/// `None` while no test is in flight, and for a logged result whose verdict the
/// state doesn't hold, which the board could only contradict.
#[must_use]
pub fn explanation(
    state: &ClientState,
    cards: &CardRegistry,
    previewed: &[CardCode],
) -> Option<Explanation> {
    let game = state.game.as_ref()?;
    let test = game.current_skill_test()?;
    let verdict = if logged(state).is_some() {
        test.resolved.as_deref()?.clone()
    } else {
        engine::verdict_as_it_stands(game, cards, previewed)?
    };
    Some(Explanation {
        total: composition::composition(
            names::skill_name(test.skill),
            "Printed",
            &verdict.total_breakdown,
            cards,
        ),
        difficulty: composition::composition(
            "Difficulty",
            printed_difficulty(test.difficulty_basis),
            &verdict.difficulty_breakdown,
            cards,
        ),
    })
}

/// What the difficulty's base row is called, by what the test is against.
fn printed_difficulty(basis: DifficultyBasis) -> &'static str {
    match basis {
        DifficultyBasis::Shroud(_) => "Printed shroud",
        DifficultyBasis::Fight(_) => "Printed fight",
        DifficultyBasis::Evade(_) => "Printed evade",
        // A number printed on the card. `DifficultyBasis` is
        // #[non_exhaustive]; a future basis is a printed number too, until it
        // has a name of its own here.
        _ => "Printed",
    }
}

/// The hover of each number, in one place the panel shows them.
///
/// Created where the numbers are mounted, not where they are redrawn: a number
/// changing under a resting pointer keeps its popover open, since no new
/// `mouseenter` comes. Not above it either: an element removed from under the
/// pointer gets no `mouseleave`, so a hover outliving its number would open the
/// popover again on the next mount, with no pointer there.
#[derive(Debug, Clone, Copy)]
pub struct NumberHovers {
    total: Hover,
    difficulty: Hover,
}

impl NumberHovers {
    /// Neither number hovered.
    #[must_use]
    pub fn new() -> Self {
        Self {
            total: Hover::new(),
            difficulty: Hover::new(),
        }
    }
}

impl Default for NumberHovers {
    fn default() -> Self {
        Self::new()
    }
}

/// The total, `vs`, then the difficulty, each number the host of its hover in
/// `hovers`. [`NumberPopovers`] renders what they open.
pub fn view(
    numbers: Signal<Option<Numbers>>,
    vs: &'static str,
    hovers: NumberHovers,
) -> impl IntoView {
    view! {
        <span class="stp-number stp-number--total" {..hovers.total.handlers()}>
            {move || numbers.get().map(Numbers::total_text)}
        </span>
        {vs}
        <span class="stp-number stp-number--difficulty" {..hovers.difficulty.handlers()}>
            {move || numbers.get().map(|n| n.difficulty)}
        </span>
    }
}

/// The popovers `hovers`' numbers open, with what `explanation` makes of each.
///
/// Placed beside the numbers' line rather than in it, so that an open one is no
/// part of the line's text, nor of the pill button's name.
#[component]
pub fn NumberPopovers(
    hovers: NumberHovers,
    explanation: Memo<Option<Explanation>>,
) -> impl IntoView {
    let popover = move |hover: Hover, part: fn(&Explanation) -> &Composition| {
        view! {
            // The hover first: while it is closed nothing reads the board.
            <Show when=move || hover.is_open() && explanation.with(Option::is_some)>
                <Popover hover=hover>
                    {move || {
                        explanation
                            .with(|e| e.as_ref().map(part).cloned())
                            .map(composition::view)
                    }}
                </Popover>
            </Show>
        }
    };
    view! {
        {popover(hovers.total, |e| &e.total)}
        {popover(hovers.difficulty, |e| &e.difficulty)}
    }
}

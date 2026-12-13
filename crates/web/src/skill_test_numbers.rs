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
        let arrow = self
            .previewed
            .map(|previewed| format!(" → {previewed}"))
            .unwrap_or_default();
        format!("{}{arrow}", self.total)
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::store;
    use cards::TEST_REGISTRIES;
    use game_core::engine::enumerate::TurnAction;
    use game_core::engine::EngineOutcome;
    use game_core::state::{
        AbilityAddress, AbilitySource, ChaosBag, ChaosToken, EnemyId, GameState, GameStateBuilder,
        InvestigatorId, LocationId, SkillKind, UseKind,
    };
    use game_core::test_support::{
        enemy, location, seat, uses, AnyKind, BoardLookup as _, Seat, TestSession,
    };
    use protocol::event_log::{Answered, BatchHeader, LogBatch};
    use protocol::logged_answer::LoggedResponse;
    use protocol::{AccountId, Applied, Assignment, LogPosition, ServerMessage};

    /// Printed intellect 3.
    const ROLAND: &str = "01001";
    /// *"You get +1 \[intellect\] while investigating."*
    const MAGNIFYING_GLASS: &str = "01030";
    /// One intellect icon.
    const DEDUCTION: &str = "01039";
    /// *"Fast. Play when you would fail a skill test."*
    const LUCKY: &str = "01080";
    /// *"\[action\] Spend 1 supply: **Investigate.** Your location gets -2
    /// shroud for this investigation."*
    const FLASHLIGHT: &str = "01087";
    /// Two intellect icons.
    const PERCEPTION: &str = "01090";
    /// Printed fight 2, evade 2.
    const GHOUL_MINION: &str = "01160";

    const INV: InvestigatorId = InvestigatorId(1);
    const HERE: LocationId = LocationId(10);
    const GHOUL: EnemyId = EnemyId(100);

    /// `roland`'s turn at a shroud-3 location, with a lone `token` in the bag
    /// and a pause on each test's result.
    fn board(roland: impl Into<Seat<AnyKind>>, token: ChaosToken) -> TestSession {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(roland)
            .with_location(location(HERE).shroud(3).clues(2))
            .with_chaos_bag(ChaosBag::new([token]))
            .open_turn(INV)
            .session()
            .edit_state(|state| {
                state.interactive_acknowledge = true;
                state.token_modifiers.skull = -2;
            })
    }

    /// Roland with a Flashlight and a Magnifying Glass, investigating with the
    /// Flashlight. He has Perception and Deduction in hand, and is at his
    /// commit.
    fn investigating() -> TestSession {
        let roland = seat(1)
            .as_card(ROLAND)
            .at(HERE)
            .hand([PERCEPTION, DEDUCTION])
            .in_play([(FLASHLIGHT, uses(UseKind::Supplies, 3))])
            .in_play([MAGNIFYING_GLASS]);
        let session = board(roland, ChaosToken::Skull);
        let source = AbilitySource::InPlay(session.state().in_play(INV, FLASHLIGHT));
        session.take(&TurnAction::ActivateAbility {
            investigator: INV,
            source,
            address: AbilityAddress::Printed(0),
        })
    }

    /// Every card `state`'s Roland controls leaves play.
    fn empty_the_play_area(state: &mut GameState) {
        let roland = state.investigators.get_mut(&INV).expect("seated");
        roland.cards_in_play.clear();
    }

    /// A client that saw each of `session`'s events as it happened.
    fn client(session: &TestSession) -> ClientState {
        let mut client = ClientState::default();
        store::reduce(
            &mut client,
            ServerMessage::Applied(Applied {
                answered: LogPosition(0),
                by: INV,
                response: LoggedResponse::Confirm,
                what: Answered::Confirm,
                prompt: LogPosition(1),
                state: Box::new(session.state().clone()),
                events: session.events().to_vec(),
                outcome: EngineOutcome::Done,
            }),
        );
        client
    }

    /// A client that joined `session` just now, with its events as the log.
    fn joining(session: &TestSession) -> ClientState {
        const YOU: AccountId = AccountId(1);
        let mut client = ClientState::default();
        store::reduce(
            &mut client,
            ServerMessage::Hello {
                build: protocol::build_id().to_string(),
                you: YOU,
                creator: YOU,
                members: Vec::new(),
                assigned: Assignment::all_to(YOU, [INV]),
                online: BTreeSet::from([YOU]),
                prompt: LogPosition(1),
                state: Box::new(session.state().clone()),
                outcome: EngineOutcome::Done,
                log: vec![LogBatch {
                    header: BatchHeader::Answer {
                        by: INV,
                        what: Answered::Confirm,
                    },
                    events: session.events().to_vec(),
                }],
            },
        );
        client
    }

    /// What `client` explains with `previewed` selected.
    fn explained(client: &ClientState, previewed: &[&str]) -> Explanation {
        let previewed: Vec<_> = previewed.iter().map(|&code| CardCode::new(code)).collect();
        explanation(client, TEST_REGISTRIES.cards, &previewed).expect("a test is in flight")
    }

    /// What a popover of `composition` reads, a line each: the heading, then
    /// each row.
    fn lines(composition: &Composition) -> Vec<String> {
        let rows = composition
            .rows
            .iter()
            .map(|row| format!("{} {}", row.label, row.amount));
        [composition.heading()].into_iter().chain(rows).collect()
    }

    #[test]
    fn before_the_result_the_numbers_are_explained_as_they_stand() {
        let client = client(&investigating());
        let explanation = explained(&client, &[]);
        assert_eq!(
            lines(&explanation.total),
            ["Intellect 4", "Printed 3", "Magnifying Glass +1"]
        );
        assert_eq!(explanation.total.preview, None);
        assert_eq!(
            lines(&explanation.difficulty),
            ["Difficulty 1", "Printed shroud 3", "Flashlight -2"]
        );
    }

    #[test]
    fn a_selection_has_the_arrow_the_number_has() {
        let client = client(&investigating());
        let selected = [PERCEPTION, DEDUCTION];
        let total = explained(&client, &selected).total;
        assert_eq!(
            lines(&total),
            ["Intellect 4 → 7", "Printed 3", "Magnifying Glass +1"]
        );
        let listed: Vec<_> = total
            .preview
            .expect("two cards are selected")
            .rows
            .iter()
            .map(|row| row.label.to_string())
            .collect();
        assert_eq!(listed, ["Perception", "Deduction"]);
        assert_eq!(
            numbers(&client, TEST_REGISTRIES.cards, &selected.map(CardCode::new)),
            Some(Numbers {
                previewed: Some(7),
                ..Numbers::new(4, 1)
            })
        );
    }

    #[test]
    fn the_difficultys_base_is_named_for_what_the_test_is_against() {
        let roland = || seat(1).as_card(ROLAND).at(HERE);
        let against_a_ghoul = || {
            GameStateBuilder::new()
                .with_registries(TEST_REGISTRIES)
                .with_seat(roland())
                .with_location(location(HERE))
                .with_enemy(enemy(GHOUL).as_card(GHOUL_MINION).engaged_with(INV))
                .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
                .open_turn(INV)
                .session()
        };
        let plain = || board(roland(), ChaosToken::Numeric(0));
        for (test, base) in [
            (
                plain().take(&TurnAction::Investigate { investigator: INV }),
                "Printed shroud 3",
            ),
            (
                against_a_ghoul().take(&TurnAction::Fight {
                    investigator: INV,
                    enemy: GHOUL,
                }),
                "Printed fight 2",
            ),
            (
                against_a_ghoul().take(&TurnAction::Evade {
                    investigator: INV,
                    enemy: GHOUL,
                }),
                "Printed evade 2",
            ),
            (
                plain().test_skill(INV, SkillKind::Willpower, 4),
                "Printed 4",
            ),
        ] {
            let difficulty = explained(&client(&test), &[]).difficulty;
            assert_eq!(
                difficulty.rows[0].label.to_string() + " " + &difficulty.rows[0].amount.to_string(),
                base
            );
        }
    }

    /// The test is decided at 4 vs 1, and then the Magnifying Glass that was
    /// part of the 4 leaves play.
    #[test]
    fn once_the_result_is_logged_the_verdict_it_was_decided_by_is_explained() {
        let decided = investigating()
            .commit(&[PERCEPTION])
            .edit_state(empty_the_play_area);
        for client in [client(&decided), joining(&decided)] {
            assert_eq!(logged(&client), Some(Numbers::new(4, 1)));
            let explanation = explained(&client, &[]);
            assert_eq!(
                lines(&explanation.total),
                [
                    "Intellect 4",
                    "Printed 3",
                    "Magnifying Glass +1",
                    "[skull] -2",
                    "Perception +2"
                ]
            );
            assert_eq!(
                lines(&explanation.difficulty),
                ["Difficulty 1", "Printed shroud 3", "Flashlight -2"]
            );
        }
    }

    /// The test frame holds a verdict already in Lucky!'s window, which Lucky!
    /// can still change: the board as it stands is explained, as the numbers
    /// are read from it.
    #[test]
    fn a_verdict_still_open_to_change_is_not_the_one_explained() {
        let roland = seat(1)
            .as_card(ROLAND)
            .at(HERE)
            .resources(5)
            .hand([LUCKY])
            .in_play([MAGNIFYING_GLASS]);
        let window = board(roland, ChaosToken::Skull)
            .take(&TurnAction::Investigate { investigator: INV })
            .commit(&[])
            .edit_state(empty_the_play_area);
        let test = window.state().current_skill_test().expect("in flight");
        assert!(test.resolved.is_some(), "{:?}", window.prompt());

        let client = client(&window);
        assert_eq!(
            lines(&explained(&client, &[]).total),
            ["Intellect 1", "Printed 3", "[skull] -2"]
        );
    }

    /// A board read after the result could contradict it, so a result whose
    /// verdict the state doesn't hold has no explanation.
    #[test]
    fn a_result_with_no_stored_verdict_is_not_explained_by_the_board() {
        let mut client = client(&investigating().commit(&[]));
        client.game = Some(investigating().state().clone());
        assert!(logged(&client).is_some());
        assert_eq!(explanation(&client, TEST_REGISTRIES.cards, &[]), None);
    }

    #[test]
    fn nothing_to_explain_without_a_test_in_flight() {
        let idle = client(&board(seat(1).as_card(ROLAND).at(HERE), ChaosToken::Skull));
        assert_eq!(explanation(&idle, TEST_REGISTRIES.cards, &[]), None);
        assert_eq!(numbers(&idle, TEST_REGISTRIES.cards, &[]), None);
    }
}

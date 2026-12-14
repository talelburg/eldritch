//! The skill-test panel: the in-flight test, from ST.1 until ST.8 ends it.
//!
//! Its header shows the performer's total skill value against the difficulty
//! as they stand, its token line the chaos token drawn, and its result part the
//! final total vs difficulty and pass/fail by N. Either number, wherever it
//! shows, hovers to what it is made of ([`crate::skill_test_numbers`]).
//!
//! Above the header it pictures the cards the test is about: the one it comes
//! from, and the enemy or location it is made against ([`pictures`]).
//!
//! The pictures, the header and the committed cards read the in-flight test off
//! the game state every client holds.
//! The token and the result render from the two things the store latches:
//! [`last_skill_test_result`](crate::store::ClientState::last_skill_test_result)
//! and [`last_revealed_token`](crate::store::ClientState::last_revealed_token).
//!
//! It reads no live event batch: the two are routinely determined in
//! different applies from each other and from the pause the result renders on.
//! At that pause the panel carries **its own** Confirm, the acknowledge pause's
//! only one.

use std::collections::BTreeSet;

use card_dsl::card_data::SkillKind;
use card_dsl::dsl::Determination;
use game_core::action::InputResponse;
use game_core::card_registry::CardRegistry;
use game_core::engine::{EngineOutcome, InputKind, OptionTarget};
use game_core::state::{
    CardCode, ChaosToken, CommittedIndex, SkillTestId, SkillTestPosition, TokenResolution,
};
use leptos::prelude::*;

use crate::card::{self, CommittedCardView, PicturedCard};
#[cfg(target_arch = "wasm32")]
use crate::controls;
use crate::drag::Drag;
use crate::glyph::{self, Glyph};
use crate::interaction::{self, MultiSelect};
use crate::names;
use crate::registry;
use crate::skill_test_ladder::{self, StepLadder};
use crate::skill_test_numbers::{self, Explanation, NumberHovers, NumberPopovers, Numbers};
use crate::store::{self, ClientState, RevealedToken};

/// The data the panel's result part renders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillTestSummary {
    /// The final total vs the difficulty.
    pub numbers: Numbers,
    /// A player-facing outcome line.
    pub outcome: String,
}

/// What the panel's token line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenLine {
    /// The token the test drew last.
    Drawn(DrawnToken),
    /// The test has its result and drew no token, shown as the em dash.
    NoneDrawn,
}

/// The chaos token a test drew, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawnToken {
    /// A numeric token, shown as its signed value (`+1`, `-2`): it has no
    /// glyph.
    Numeric(i8),
    /// A symbol token, drawn as its glyph, and how it resolved, shown as its
    /// modifier (`-2`), `auto-fail` or `elder sign`.
    Symbol {
        glyph: &'static Glyph,
        resolution: TokenResolution,
    },
    /// A symbol token the glyph table doesn't map (a `ChaosToken` variant added
    /// after this client), shown by its name as text.
    Named {
        name: String,
        resolution: TokenResolution,
    },
}

/// Build a [`SkillTestSummary`] from the store's latched skill-test state, or
/// `None` if no resolution is being held. Pure — no DOM, unit-tested on native.
///
/// The numbers are the outcome event's own, the two ST.6 compared.
///
/// **The result is a latch, not read off the live batch.** A resolution can
/// span several apply batches, and the batch carrying the outcome is not
/// reliably the one the panel renders on: a reaction on `SkillTestResolved` —
/// Dr. Milan Christopher 01033 — fires in the same apply as the outcome, so the
/// acknowledge pause arrives on an *empty* batch.
/// [`crate::store::reduce`] owns holding it across those boundaries and
/// releasing it at `SkillTestEnded`.
#[must_use]
pub fn summarize(state: &ClientState) -> Option<SkillTestSummary> {
    let result = state.last_skill_test_result.as_ref()?;
    Some(SkillTestSummary {
        numbers: skill_test_numbers::logged(state)?,
        outcome: capitalized(&names::outcome_words(result)?),
    })
}

/// What the panel's token line says: the token the test drew, from its reveal
/// until the test ends, or that its result drew none. `None` before any reveal,
/// and while no test is in flight. Pure.
///
/// A token still waiting in Wendy Adams 01005's window (*"When you reveal a
/// chaos token, choose and discard 1 card from your hand: Cancel that chaos
/// token and return it to the bag. Reveal a new chaos token."*) is on the line,
/// and not yet in the [`header`]'s total. A redraw replaces it.
///
/// It reads the store's latch, not the live batch: an ST.4 effect that suspends
/// for input strands the reveal in an earlier batch than the result.
#[must_use]
pub fn token_line(state: &ClientState) -> Option<TokenLine> {
    test_in_flight(state)?;
    match state.last_revealed_token {
        Some(RevealedToken { token, resolution }) => {
            Some(TokenLine::Drawn(drawn_token(token, resolution)))
        }
        None => skill_test_numbers::logged(state).map(|_| TokenLine::NoneDrawn),
    }
}

/// `words` with a capital first letter, to head a line of the panel.
fn capitalized(words: &str) -> String {
    let mut chars = words.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The hand cards this account has `selected` at a live commit prompt, which
/// the [`header`] and the [`pill`] preview. Pure.
///
/// The prompt is the performer's or a helper's. `selected` holds option ids, as
/// [`MultiSelect::selected`] does.
///
/// Empty for an account not answering the prompt, and for a `PickMultiple`
/// that is not a commit, such as the mulligan.
#[must_use]
pub fn previewed_cards(state: &ClientState, selected: &BTreeSet<u32>) -> Vec<CardCode> {
    if !interaction::is_multi_select(state)
        || skill_test_ladder::position(state) != Some(SkillTestPosition::CommitCards)
    {
        return Vec::new();
    }
    interaction::pending_options(state)
        .into_iter()
        .filter(|option| selected.contains(&option.id.0))
        .filter_map(|option| match option.target? {
            OptionTarget::HandCard {
                investigator,
                hand_index,
            } => {
                let investigator = state.game.as_ref()?.investigators.get(&investigator)?;
                investigator.hand.get(usize::from(hand_index)).cloned()
            }
            _ => None,
        })
        .collect()
}

/// The panel's one line about the in-flight test: some text, the skill's icon,
/// the two numbers, then more text. The [`header`] and the [`pill`] are each
/// one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestLine {
    /// The text ahead of the icon, empty where the icon heads the line.
    pub before: String,
    /// The skill the test is of.
    pub skill: SkillKind,
    /// The total against the difficulty.
    pub numbers: Numbers,
    /// The text after the numbers.
    pub after: String,
}

impl TestLine {
    /// `before`, `skill`'s icon, `numbers`, then `after`.
    #[must_use]
    pub fn new(
        before: impl Into<String>,
        skill: SkillKind,
        numbers: Numbers,
        after: impl Into<String>,
    ) -> Self {
        Self {
            before: before.into(),
            skill,
            numbers,
            after: after.into(),
        }
    }
}

/// The cards the in-flight test is about, as the panel pictures them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pictures {
    /// One card: the one whose effect started the test, or the one the test is
    /// made against.
    Alone(CardCode),
    /// The card whose effect started the test, then an arrow to the enemy or
    /// location the test is made against.
    OriginToTarget {
        /// The card the test comes from.
        origin: CardCode,
        /// What it is made against.
        target: CardCode,
    },
    /// The card whose granted ability started the test, then an arrow back to it
    /// from the card that grants the ability, whose picture is where the
    /// ability can be read.
    OriginFromGranter {
        /// The card the test comes from, which gained the ability.
        origin: CardCode,
        /// The card that grants it.
        granting: CardCode,
    },
}

/// The [`Pictures`] of the in-flight test, from the cards it recorded when it
/// started. `None` while no test is in flight, and for a test that names no
/// card. Pure.
///
/// A test that names all three is pictured without its granting card. No
/// printed granted ability's test has a target.
#[must_use]
pub fn pictures(state: &ClientState) -> Option<Pictures> {
    let test = state.game.as_ref()?.current_skill_test()?;
    match (
        test.origin_card.clone(),
        test.granting_card.clone(),
        test.target_card.clone(),
    ) {
        (Some(origin), _, Some(target)) => Some(Pictures::OriginToTarget { origin, target }),
        (Some(origin), Some(granting), None) => {
            Some(Pictures::OriginFromGranter { origin, granting })
        }
        (origin, _, target) => origin.or(target).map(Pictures::Alone),
    }
}

/// The panel's header for the in-flight test, as *"Roland Banks — `[intellect]`
/// 6 vs 3"*.
///
/// It is the performer, the skill's icon, and the total skill value against the
/// difficulty. `None` while no test is in flight. Pure.
///
/// `previewed` is this account's [selection](previewed_cards) at a commit
/// prompt.
#[must_use]
pub fn header(
    state: &ClientState,
    cards: &CardRegistry,
    previewed: &[CardCode],
) -> Option<TestLine> {
    let test = state.game.as_ref()?.current_skill_test()?;
    let performer = state.investigator_name(test.investigator);
    Some(TestLine::new(
        format!("{performer} — "),
        test.skill,
        skill_test_numbers::numbers(state, cards, previewed)?,
        "",
    ))
}

/// The collapsed panel's one line: the [header]'s icon and numbers, the step
/// and the commit count, as *"`[intellect]` 6 vs 3 · ST.2 · 2 committed"*.
/// `None` while no test is in flight. Pure.
///
/// The step is the rung the [`StepLadder`] lights.
#[must_use]
pub fn pill(state: &ClientState, cards: &CardRegistry, previewed: &[CardCode]) -> Option<TestLine> {
    let test = state.game.as_ref()?.current_skill_test()?;
    let step = skill_test_ladder::position(state)?.step();
    Some(TestLine::new(
        "",
        test.skill,
        skill_test_numbers::numbers(state, cards, previewed)?,
        format!(" · ST.{step} · {} committed", test.committed.len()),
    ))
}

/// True iff the panel carries a control **this account** answers.
///
/// That is the acknowledge pause's Confirm, or a live option anchored to a
/// committed card (ST.7's result-order pick). A collapsed panel expands while
/// this holds, so it never hides one (ADR 0011: an option anchored to a
/// surface that isn't drawn is unreachable).
///
/// Account-gated, unlike [`acknowledge_is_live`]: an account with nothing to
/// answer keeps the panel the way it left it. Pure.
#[must_use]
pub fn carries_control(state: &ClientState) -> bool {
    answers_the_pause(state)
        || interaction::pending_options(state)
            .iter()
            .any(|o| matches!(o.target, Some(OptionTarget::CommittedCard { .. })))
}

/// The in-flight test's **provisional** verdict, for a prompt that arrives
/// before the verdict is logged: `"Failing by 2"`, `"Succeeding by 1"`,
/// `"Succeeding by 4 (auto-success)"`.
///
/// `None` once the store holds the logged result, and while no verdict has been
/// worked out yet.
///
/// The `SkillTestSucceeded`/`SkillTestFailed` line is logged at
/// `SkillTestResolved`'s resolve step, *after* its `when` cell, because Lucky!
/// 01080 (*"Play when you would fail a skill test"*) can change the verdict
/// there. A player deciding whether to play it needs to see that, and by how
/// much, they are failing — so this reads the live test frame, which the
/// engine keeps current while that cell is open. Pure.
#[must_use]
pub fn provisional_verdict(state: &ClientState) -> Option<String> {
    if state.last_skill_test_result.is_some() {
        return None;
    }
    let resolved = state
        .game
        .as_ref()?
        .current_skill_test()?
        .resolved
        .as_ref()?;
    Some(match (resolved.determination, resolved.succeeded) {
        (Some(Determination::AutomaticFailure), _) => format!("Failing{}", names::AUTO_FAIL_NOTE),
        (Some(Determination::AutomaticSuccess), _) => {
            format!(
                "Succeeding by {}{}",
                resolved.margin,
                names::AUTO_SUCCESS_NOTE
            )
        }
        (None, true) => format!("Succeeding by {}", resolved.margin),
        (None, false) => format!("Failing by {}", resolved.failed_by().unwrap_or(0)),
    })
}

/// The drawn token and how it resolved, as the panel shows it.
fn drawn_token(token: ChaosToken, resolution: TokenResolution) -> DrawnToken {
    if let ChaosToken::Numeric(n) = token {
        return DrawnToken::Numeric(n);
    }
    match glyph::for_chaos_token(token) {
        Some(glyph) => DrawnToken::Symbol { glyph, resolution },
        None => DrawnToken::Named {
            name: format!("{token:?}"),
            resolution,
        },
    }
}

/// How a symbol token resolved, as the panel words it: its modifier (`-2`),
/// `auto-fail` or `elder sign`.
fn resolution_text(resolution: TokenResolution) -> String {
    match resolution {
        TokenResolution::Modifier(n) => format!("{n:+}"),
        TokenResolution::AutoFail => "auto-fail".to_string(),
        TokenResolution::ElderSign => "elder sign".to_string(),
        // `TokenResolution` is #[non_exhaustive]; a future kind gets a placeholder.
        _ => "?".to_string(),
    }
}

/// The token line's content: a numeric token's signed value, a symbol's glyph
/// then its resolution, or the em dash when no token was drawn.
fn token_view(line: TokenLine) -> AnyView {
    let resolution = |r: TokenResolution| {
        view! { <span class="stp-resolution">{resolution_text(r)}</span> }
    };
    match line {
        TokenLine::NoneDrawn => "—".into_any(),
        TokenLine::Drawn(DrawnToken::Numeric(n)) => format!("{n:+}").into_any(),
        TokenLine::Drawn(DrawnToken::Symbol {
            glyph,
            resolution: r,
        }) => view! { {glyph::view(glyph)} " " {resolution(r)} }.into_any(),
        TokenLine::Drawn(DrawnToken::Named {
            name,
            resolution: r,
        }) => view! { {name} " " {resolution(r)} }.into_any(),
    }
}

/// True iff the panel's acknowledge state is live.
///
/// That is, the store is holding a resolution *and* the live prompt is the
/// un-anchored `Confirm` acknowledge pause. The panel then carries that
/// pause's only Confirm.
///
/// Public because the prompt strip needs it: the strip must not render a
/// second Confirm for the pause. The rule lives here, with the view it
/// governs, rather than being re-derived by the strip. Not account-gated: every
/// account sees the result, and only the Confirm is the answering account's.
/// Pure.
#[must_use]
pub fn acknowledge_is_live(state: &ClientState) -> bool {
    summarize(state).is_some()
        && matches!(
            &state.outcome,
            Some(EngineOutcome::AwaitingInput { request, .. })
                if request.kind == InputKind::Confirm && request.target.is_none()
        )
}

/// True iff the acknowledge pause is live and this account answers it, so the
/// panel carries its Confirm. Pure.
fn answers_the_pause(state: &ClientState) -> bool {
    acknowledge_is_live(state) && state.answer(InputResponse::Confirm).is_some()
}

/// One card committed to the in-flight test, as its tile shows it.
struct CommittedTile {
    code: CardCode,
    /// Its place in the committed list: the index a
    /// [`CommittedCard`](game_core::engine::OptionTarget::CommittedCard)
    /// option anchors to.
    index: CommittedIndex,
    /// The name of the investigator who committed it.
    committer: String,
}

/// The cards committed to the in-flight test, in the order committed. Empty
/// while no test is in flight.
fn committed_cards(state: &ClientState) -> Vec<CommittedTile> {
    let Some(test) = state.game.as_ref().and_then(|g| g.current_skill_test()) else {
        return Vec::new();
    };
    test.committed
        .iter()
        .zip(0u8..)
        .map(|(card, i)| CommittedTile {
            code: card.code.clone(),
            index: CommittedIndex(i),
            committer: state.investigator_name(card.committer),
        })
        .collect()
}

/// The identity of the test in flight, which the panel's drag is keyed on.
fn test_in_flight(state: &ClientState) -> Option<SkillTestId> {
    Some(state.game.as_ref()?.current_skill_test()?.id)
}

/// The skill-test panel: the in-flight test, from ST.1 until ST.8 ends it.
/// Renders nothing while no test is in flight.
///
/// Every account sees it. It shows:
///
/// - the [`header`], naming the performer and the skill, with the total skill
///   value against the difficulty: the running one until the result is logged,
///   then the result's. To the account choosing cards to commit it also shows
///   what the selection would make the total;
/// - the [`StepLadder`], lighting the rules step the test is at and naming an
///   open player window, or whose commit ST.2 is asking for;
/// - the cards committed to the test, from their commit until ST.8 ends it,
///   each a tile labelled with its committer ([`CommittedCardView`]). At
///   ST.7's result-order pick, the option for a card's result opens a context
///   menu on its tile, for the account answering the pick alone;
/// - the [`token_line`], from the token's reveal on;
/// - the [`provisional_verdict`] while one stands, in Lucky! 01080's `when`
///   window, the one surface that shows it;
/// - from the verdict on, the [`summarize`]d result: the total vs the
///   difficulty and the outcome. The store holds the result until
///   `SkillTestEnded`, so it stays on screen through ST.7;
/// - at the acknowledge pause ([`acknowledge_is_live`]), the pause's only
///   Confirm, to the account answering it alone.
///
/// **No scrim.** The panel hangs from the board's top left corner, over the
/// map's left side, and blocks nothing around it: a helper commits from the
/// dock and the performer clicks the board while it is up. The decision modal
/// and the card modal, which can open during a test, stack above it.
///
/// **Collapsible** to a one-line [`pill`], which expands it on a click. A
/// collapsed panel expands on its own while it [`carries_control`], and
/// offers no collapse then, so it never hides a control.
///
/// **Dismissible only by its Confirm**, which submits engine input; nothing
/// else on the panel does.
///
/// **Draggable** ([`crate::drag`]), placed by its inset properties rather than a
/// transform ([`Drag::offset_style`]), so a context menu opened inside it lands
/// at the pointer. The drag is keyed on the test, so the panel returns to its
/// corner when a new test starts and not at every prompt within one. A press
/// on Confirm starts no drag.
#[component]
pub fn SkillTestPanel() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let test = Memo::new(move |_| store.with(test_in_flight));
    let drag = Drag::per_prompt(move || test.get());
    // The cards this account has selected at a commit prompt, which no other
    // account sees. Absent in a mount without the board's contexts.
    let selected = use_context::<MultiSelect>().map(|ms| ms.selected);
    let previewed = move || {
        let selected = selected.map(|s| s.get()).unwrap_or_default();
        store.with(|s| previewed_cards(s, &selected))
    };
    let header = Memo::new(move |_| {
        let previewed = previewed();
        store.with(|s| header(s, cards, &previewed))
    });
    let pill = Memo::new(move |_| {
        let previewed = previewed();
        store.with(|s| pill(s, cards, &previewed))
    });
    // One for every place the numbers show. It is read while one of their
    // popovers is open, and memoized because an open popover redraws on each
    // move of the pointer.
    let explanation = Memo::new(move |_| {
        let previewed = previewed();
        store.with(|s| skill_test_numbers::explanation(s, cards, &previewed))
    });
    let token_line = Memo::new(move |_| store.with(token_line));
    let token = move || {
        token_line
            .get()
            .map(|line| view! { <p class="stp-token">"Chaos token: " {token_view(line)}</p> })
    };
    let verdict = move || {
        store
            .with(provisional_verdict)
            .map(|v| view! { <p class="stp-verdict">{v}</p> })
    };
    let committed = move || {
        let cards = store.with(committed_cards);
        (!cards.is_empty()).then(|| {
            let tiles: Vec<_> = cards
                .into_iter()
                .map(
                    |CommittedTile {
                         code,
                         index,
                         committer,
                     }| {
                        view! { <CommittedCardView code=code index=index committer=committer/> }
                    },
                )
                .collect();
            view! { <div class="stp-committed">{tiles}</div> }
        })
    };
    // Whether the player collapsed the panel: client UI state, like the open
    // tab, and kept from one test to the next. A control this account answers
    // expands it, and the flag is cleared so it stays expanded once the control
    // is answered.
    let collapsed = RwSignal::new(false);
    let control = Memo::new(move |_| store.with(carries_control));
    Effect::new(move |_| {
        if control.get() && collapsed.get_untracked() {
            collapsed.set(false);
        }
    });
    let shows_pill = move || collapsed.get() && !control.get();
    let pill = move || {
        view! { <Pill line=pill explanation=explanation collapsed=collapsed/> }
    };
    // No collapse while the panel carries a control: it would hide it.
    let collapse = move || {
        (!control.get()).then(|| {
            view! {
                <button
                    class="stp-collapse"
                    title="Collapse"
                    aria-label="Collapse"
                    on:click=move |_| collapsed.set(true)
                >
                    "–"
                </button>
            }
        })
    };
    view! {
        <Show when=move || test.get().is_some()>
            <section
                class="skill-test-panel"
                class:collapsed=shows_pill
                style=move || drag.offset_style()
                on:pointerdown=move |ev| drag.down(&ev)
                on:pointermove=move |ev| drag.movement(&ev)
                on:pointerup=move |ev| drag.up(&ev)
            >
                <Show when=move || !shows_pill() fallback=pill>
                    <PicturesView/>
                    <div class="stp-head">
                        <Header line=header explanation=explanation/>
                        {collapse}
                    </div>
                    <StepLadder/>
                    {committed}
                    {token}
                    {verdict}
                    <TestResult explanation=explanation/>
                </Show>
            </section>
        </Show>
    }
}

/// The panel's [`pictures`], in one row. Memoized, so a picture's open popover
/// outlasts an update that leaves the test's cards alone.
#[component]
fn PicturesView() -> impl IntoView {
    let store = store::use_store();
    let pictures = Memo::new(move |_| store.with(pictures));
    move || {
        pictures.get().map(|pictures| {
            let row = match pictures {
                Pictures::Alone(code) => view! { <PicturedCard code=code/> }.into_any(),
                Pictures::OriginToTarget { origin, target } => view! {
                    <PicturedCard code=origin/>
                    <span class="stp-arrow">"→"</span>
                    <PicturedCard code=target/>
                }
                .into_any(),
                Pictures::OriginFromGranter { origin, granting } => view! {
                    <PicturedCard code=origin/>
                    <span class="stp-arrow">"←"</span>
                    <PicturedCard code=granting/>
                }
                .into_any(),
            };
            view! { <div class="stp-pictures">{row}</div> }
        })
    }
}

/// The panel's [`header`], either of its numbers hovering to what it is made of.
#[component]
fn Header(line: Memo<Option<TestLine>>, explanation: Memo<Option<Explanation>>) -> impl IntoView {
    let hovers = NumberHovers::new();
    view! {
        <p class="stp-header">{line_view(line, hovers)}</p>
        <NumberPopovers hovers=hovers explanation=explanation/>
    }
}

/// The collapsed panel's [`pill`], which clears `collapsed` on a click. Its
/// numbers hover as the [`Header`]'s do.
#[component]
fn Pill(
    line: Memo<Option<TestLine>>,
    explanation: Memo<Option<Explanation>>,
    collapsed: RwSignal<bool>,
) -> impl IntoView {
    let hovers = NumberHovers::new();
    view! {
        <button class="stp-pill" on:click=move |_| collapsed.set(false)>
            {line_view(line, hovers)}
        </button>
        <NumberPopovers hovers=hovers explanation=explanation/>
    }
}

/// `line` with its skill as the coloured icon a card tile shows, its numbers
/// the hosts of `hovers`. Each part redraws in place.
fn line_view(line: Memo<Option<TestLine>>, hovers: NumberHovers) -> impl IntoView {
    let numbers = Signal::derive(move || line.with(|l| l.as_ref().map(|l| l.numbers)));
    view! {
        {move || line.with(|l| l.as_ref().map(|l| l.before.clone()))}
        {move || line.with(|l| l.as_ref().map(|l| card::skill_icon(l.skill)))}
        " "
        {skill_test_numbers::view(numbers, " vs ", hovers)}
        {move || line.with(|l| l.as_ref().map(|l| l.after.clone()))}
    }
}

/// The panel's result part, from the verdict on: the total vs the difficulty and
/// the outcome, which every account sees, and at the acknowledge pause its
/// Confirm, for the account answering it alone. Renders nothing until the store
/// holds a result ([`summarize`]).
#[component]
fn TestResult(explanation: Memo<Option<Explanation>>) -> impl IntoView {
    let store = store::use_store();
    let result = Memo::new(move |_| store.with(summarize));
    view! {
        <Show when=move || result.with(Option::is_some)>
            <ResultBox result=result explanation=explanation/>
        </Show>
    }
}

/// [`TestResult`] while there is one. Either number hovers to what it is made
/// of.
#[component]
fn ResultBox(
    result: Memo<Option<SkillTestSummary>>,
    explanation: Memo<Option<Explanation>>,
) -> impl IntoView {
    let store = store::use_store();
    let answers = Memo::new(move |_| store.with(answers_the_pause));
    let hovers = NumberHovers::new();
    let numbers = Signal::derive(move || result.with(|r| r.as_ref().map(|s| s.numbers)));
    let confirm = move || {
        answers.get().then(|| {
            view! {
                <button
                    class="stp-confirm"
                    on:click={
                        #[cfg(target_arch = "wasm32")]
                        {
                            move |_| controls::submit(InputResponse::Confirm)
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        { |_| () }
                    }
                >
                    "Confirm"
                </button>
            }
        })
    };
    view! {
        <div class="stp-result">
            <div>
                <p class="stp-total">
                    "Total " {skill_test_numbers::view(numbers, " vs difficulty ", hovers)}
                </p>
                <p class="stp-outcome">
                    {move || result.with(|r| r.as_ref().map(|s| s.outcome.clone()))}
                </p>
            </div>
            <NumberPopovers hovers=hovers explanation=explanation/>
            {confirm}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use card_dsl::dsl::SkillTestKind;
    use game_core::engine::{ChoiceOption, OptionId};
    use game_core::event::{Event, FailureReason, SuccessReason};
    use game_core::state::{
        CommittedCard, Continuation, GameStateBuilder, InvestigatorId, LocationId,
    };
    use game_core::test_support::{self, location, seat};
    use protocol::{AccountId, Assignment};

    use super::*;

    /// A store with a test in flight, holding what the panel's token line and
    /// result render from: the token drawn (or none) and the resolution. They
    /// arrive in different batches often enough that the panel never sees them
    /// together except here.
    fn holding(token: Option<RevealedToken>, result: Option<Event>) -> ClientState {
        ClientState {
            last_revealed_token: token,
            last_skill_test_result: result,
            ..roland_testing(SkillKind::Willpower, 3)
        }
    }

    /// The store's latch for a numeric token of `modifier`.
    fn latched(modifier: i8) -> RevealedToken {
        RevealedToken {
            token: ChaosToken::Numeric(modifier),
            resolution: TokenResolution::Modifier(modifier),
        }
    }

    fn succeeded(total: i8, difficulty: i8) -> Event {
        Event::SkillTestSucceeded {
            investigator: ROLAND,
            skill: SkillKind::Willpower,
            reason: SuccessReason::Total,
            total,
            difficulty,
            margin: total - difficulty,
        }
    }

    fn failed(total: i8, difficulty: i8) -> Event {
        Event::SkillTestFailed {
            investigator: ROLAND,
            skill: SkillKind::Combat,
            reason: FailureReason::Total,
            total,
            difficulty,
            by: difficulty - total,
        }
    }

    #[test]
    fn summarizes_a_success() {
        let s = summarize(&holding(Some(latched(1)), Some(succeeded(5, 3))))
            .expect("a success summary");
        assert_eq!(s.numbers, Numbers::new(5, 3));
        assert_eq!(s.outcome, "Succeeded by 2");
    }

    /// Wendy Adams tests willpower 4 against 3 and draws the elder sign with
    /// her Amulet in play (01005: *"If Wendy's Amulet is in play, you
    /// automatically succeed instead."*). The result is the 4 vs 0 that was
    /// compared, whatever difficulty the test started at.
    #[test]
    fn summarizes_an_automatic_success_by_the_numbers_compared() {
        let s = summarize(&holding(
            Some(RevealedToken {
                token: ChaosToken::ElderSign,
                resolution: TokenResolution::ElderSign,
            }),
            Some(Event::SkillTestSucceeded {
                investigator: WENDY,
                skill: SkillKind::Willpower,
                reason: SuccessReason::AutoSuccess,
                total: 4,
                difficulty: 0,
                margin: 4,
            }),
        ))
        .expect("a success summary");
        assert_eq!(s.numbers, Numbers::new(4, 0));
        assert_eq!(s.outcome, "Succeeded by 4 (auto-success)");
    }

    #[test]
    fn summarizes_a_failure() {
        let s =
            summarize(&holding(Some(latched(-1)), Some(failed(2, 4)))).expect("a failure summary");
        assert_eq!(s.numbers, Numbers::new(2, 4));
        assert_eq!(s.outcome, "Failed by 2");
    }

    #[test]
    fn summarizes_an_autofail() {
        let s = summarize(&holding(
            Some(RevealedToken {
                token: ChaosToken::AutoFail,
                resolution: TokenResolution::AutoFail,
            }),
            Some(Event::SkillTestFailed {
                investigator: ROLAND,
                skill: SkillKind::Agility,
                reason: FailureReason::AutoFail,
                total: 0,
                difficulty: 3,
                by: 3,
            }),
        ))
        .expect("an autofail summary");
        assert_eq!(s.numbers, Numbers::new(0, 3));
        assert_eq!(s.outcome, "Failed by 3 (auto-fail)");
    }

    #[test]
    fn no_summary_without_a_held_resolution() {
        assert!(summarize(&holding(Some(latched(1)), None)).is_none());
    }

    /// Regression for #853: at this seam, the resolution came in a batch of its own —
    /// the one Lita's reaction window suspended on — and the panel renders it all
    /// the same, because it reads the latch rather than the live batch.
    #[test]
    fn summarizes_a_resolution_determined_in_an_earlier_batch() {
        let state = holding(Some(latched(0)), Some(succeeded(3, 3)));
        let s = summarize(&state).expect("a success summary");
        assert_eq!(s.numbers, Numbers::new(3, 3));
        assert_eq!(s.outcome, "Succeeded by 0");
    }

    #[test]
    fn no_token_line_before_any_reveal() {
        assert_eq!(token_line(&holding(None, None)), None);
    }

    /// Regression for #787: the token stays on its line whatever the test does
    /// next, though a symbol token whose ST.4 effect suspends strands the reveal
    /// in an earlier batch than the result.
    #[test]
    fn the_token_line_shows_from_the_reveal_until_the_test_ends() {
        let drawn = Some(TokenLine::Drawn(DrawnToken::Numeric(1)));
        assert_eq!(token_line(&holding(Some(latched(1)), None)), drawn);

        let mut state = holding(Some(latched(1)), Some(succeeded(5, 3)));
        assert_eq!(token_line(&state), drawn, "and stays with the result");

        // The store keeps the token until the next test starts.
        state.last_skill_test_result = None;
        state.game = Some(GameStateBuilder::new().build());
        assert_eq!(token_line(&state), None, "the test is over");
    }

    #[test]
    fn a_symbol_token_is_its_glyph_and_its_resolution() {
        for (token, resolution, name, codepoint) in [
            (
                ChaosToken::AutoFail,
                TokenResolution::AutoFail,
                "auto_fail",
                'q',
            ),
            (
                ChaosToken::Tablet,
                TokenResolution::Modifier(-2),
                "tablet",
                'o',
            ),
        ] {
            let line = token_line(&holding(Some(RevealedToken { token, resolution }), None));
            let Some(TokenLine::Drawn(DrawnToken::Symbol {
                glyph,
                resolution: shown,
            })) = line
            else {
                panic!("{name} is a symbol: {line:?}");
            };
            assert_eq!((glyph.token, glyph.codepoint), (name, codepoint));
            assert_eq!(shown, resolution);
        }
    }

    /// A result with no token before it drew none, which the panel shows as the
    /// em dash.
    #[test]
    fn a_result_that_drew_no_token_says_so() {
        assert_eq!(
            token_line(&holding(None, Some(succeeded(4, 3)))),
            Some(TokenLine::NoneDrawn)
        );
    }

    /// A store whose game has Roland Banks performing a `skill` test against
    /// `difficulty`.
    fn roland_testing(skill: SkillKind, difficulty: i8) -> ClientState {
        roland_testing_with(skill, difficulty, 0)
    }

    const ROLAND: InvestigatorId = InvestigatorId(1);
    const WENDY: InvestigatorId = InvestigatorId(2);
    const HERE: LocationId = LocationId(10);
    const ROLAND_BANKS: &str = "01001";
    const WENDY_ADAMS: &str = "01005";
    const GUTS: &str = "01089";
    const PERCEPTION: &str = "01090";
    const DEDUCTION: &str = "01039";
    const CARDS: &CardRegistry = cards::TEST_REGISTRIES.cards;

    /// [`roland_testing`] with `n` Guts 01089 committed by Roland, his test
    /// stacked on his own turn.
    fn roland_testing_with(skill: SkillKind, difficulty: i8, n: usize) -> ClientState {
        let roland = seat(1).as_card(ROLAND_BANKS).at(HERE);
        test_on(here().with_seat(roland), skill, difficulty, n)
    }

    /// A board with the one location `HERE`, and nobody seated yet.
    fn here() -> GameStateBuilder {
        GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_location(location(HERE))
    }

    /// [`roland_testing_with`] on `board`, which seats Roland.
    fn test_on(board: GameStateBuilder, skill: SkillKind, difficulty: i8, n: usize) -> ClientState {
        let mut game = board.open_turn(ROLAND).build();
        let mut test = test_support::test_skill_test(
            SkillTestId(0),
            ROLAND,
            skill,
            SkillTestKind::Plain,
            difficulty,
        );
        test.committed = vec![CommittedCard::new(CardCode::new(GUTS), ROLAND); n];
        game.continuations = test_support::from_frames_unchecked(
            game.continuations
                .iter()
                .cloned()
                .chain([Continuation::SkillTest(test)]),
        );
        ClientState {
            game: Some(game),
            ..Default::default()
        }
    }

    /// Roland's printed combat is 4, with nothing modifying it.
    #[test]
    fn the_header_names_the_performer_the_skill_the_total_and_the_difficulty() {
        assert_eq!(
            header(&roland_testing(SkillKind::Combat, 5), CARDS, &[]),
            Some(TestLine::new(
                "Roland Banks — ",
                SkillKind::Combat,
                Numbers::new(4, 5),
                ""
            )),
        );
    }

    /// Roland's willpower 3 and two `[willpower]` icons from each Guts. The
    /// fixture's test rests at Roland's commit, ST.2.
    #[test]
    fn the_pill_names_the_skill_the_total_the_difficulty_the_step_and_the_commit_count() {
        assert_eq!(
            pill(&roland_testing_with(SkillKind::Willpower, 3, 2), CARDS, &[]),
            Some(TestLine::new(
                "",
                SkillKind::Willpower,
                Numbers::new(7, 3),
                " · ST.2 · 2 committed"
            )),
        );
    }

    /// Roland's Intellect test against 3, with `outcome` live for an account
    /// that holds him iff `holds_roland`, and Perception 01090 (two
    /// `[intellect]`), Deduction 01039 (one) and Guts in his hand.
    fn choosing(outcome: EngineOutcome, holds_roland: bool) -> ClientState {
        let roland = seat(1)
            .as_card(ROLAND_BANKS)
            .at(HERE)
            .hand([GUTS, PERCEPTION, DEDUCTION]);
        let mut state = at(outcome, holds_roland);
        state.game = test_on(here().with_seat(roland), SkillKind::Intellect, 3, 0).game;
        state
    }

    /// The commit prompt offering Perception as option 0 and Deduction as
    /// option 1: Guts, first in hand, has no icon to offer.
    fn commit_prompt() -> EngineOutcome {
        test_support::awaiting_commit_input("Commit cards", &[1, 2])
    }

    /// The header's numbers with the options `selected` chosen.
    fn header_selecting<const N: usize>(state: &ClientState, selected: [u32; N]) -> Numbers {
        let previewed = previewed_cards(state, &BTreeSet::from(selected));
        let line = header(state, CARDS, &previewed).expect("a test is in flight");
        line.numbers
    }

    /// Roland's 3 against 3, with a selection that would make it `total`.
    fn arrow_to(total: i8) -> Numbers {
        Numbers {
            previewed: Some(total),
            ..Numbers::new(3, 3)
        }
    }

    #[test]
    fn a_selection_at_the_commit_prompt_shows_as_an_arrow_to_what_it_would_make() {
        let state = choosing(commit_prompt(), true);
        assert_eq!(header_selecting(&state, [1]), arrow_to(4));
        assert_eq!(header_selecting(&state, [0, 1]), arrow_to(6));
        assert_eq!(
            header_selecting(&state, []),
            Numbers::new(3, 3),
            "nothing selected, no arrow"
        );
    }

    #[test]
    fn the_pill_shows_the_preview_too() {
        let state = choosing(commit_prompt(), true);
        let previewed = previewed_cards(&state, &BTreeSet::from([1]));
        assert_eq!(
            pill(&state, CARDS, &previewed),
            Some(TestLine::new(
                "",
                SkillKind::Intellect,
                arrow_to(4),
                " · ST.2 · 0 committed"
            )),
        );
    }

    /// Wendy, beside Roland, is asked to commit to his test: the card she
    /// selects is the one in her hand, not the one at that place in his.
    #[test]
    fn a_helpers_selection_previews_the_card_in_the_helpers_own_hand() {
        let board = here()
            .with_seat(seat(1).as_card(ROLAND_BANKS).at(HERE).hand([DEDUCTION]))
            .with_seat(seat(2).as_card(WENDY_ADAMS).at(HERE).hand([PERCEPTION]))
            .with_seating([ROLAND, WENDY]);
        let mut state = test_on(board, SkillKind::Intellect, 3, 0);
        state.you = Some(AccountId(1));
        state.assigned = Assignment::all_to(AccountId(1), [WENDY]);
        state.outcome = Some(test_support::awaiting_commit_input_for(
            "Commit up to one card",
            WENDY,
            &[0],
        ));
        assert_eq!(header_selecting(&state, [0]), arrow_to(5));
    }

    /// A selection is the answering account's alone.
    #[test]
    fn an_account_not_answering_the_commit_previews_nothing() {
        let state = choosing(commit_prompt(), false);
        assert!(previewed_cards(&state, &BTreeSet::from([0])).is_empty());
    }

    /// A mulligan is a pick from hand too, but with no test to commit to.
    #[test]
    fn a_pick_that_is_not_a_commit_previews_nothing() {
        let mut state = choosing(commit_prompt(), true);
        state.game = Some(
            GameStateBuilder::new()
                .with_registries(cards::TEST_REGISTRIES)
                .with_seat(
                    seat(1)
                        .as_card(ROLAND_BANKS)
                        .hand([GUTS, PERCEPTION, DEDUCTION]),
                )
                .with_mulligan_remaining([ROLAND])
                .build(),
        );
        assert!(previewed_cards(&state, &BTreeSet::from([0])).is_empty());
    }

    /// The result was logged at 5 vs 2, and the board now reads Roland's
    /// willpower 3 vs 3: until the test ends, the result's numbers stand.
    #[test]
    fn once_the_result_is_logged_the_numbers_freeze_on_it() {
        let mut state = roland_testing(SkillKind::Willpower, 3);
        state.last_skill_test_result = Some(succeeded(5, 2));
        assert_eq!(
            header(&state, CARDS, &[]),
            Some(TestLine::new(
                "Roland Banks — ",
                SkillKind::Willpower,
                Numbers::new(5, 2),
                ""
            )),
        );
        assert_eq!(
            pill(&state, CARDS, &[]),
            Some(TestLine::new(
                "",
                SkillKind::Willpower,
                Numbers::new(5, 2),
                " · ST.2 · 0 committed"
            )),
        );
    }

    #[test]
    fn no_pill_without_a_test_in_flight() {
        let idle = ClientState {
            game: Some(GameStateBuilder::new().build()),
            ..Default::default()
        };
        assert_eq!(pill(&idle, CARDS, &[]), None);
    }

    /// [`roland_testing`] with `outcome` live, signed in as an account that
    /// holds Roland iff `holds_roland`.
    fn at(outcome: EngineOutcome, holds_roland: bool) -> ClientState {
        let mut state = roland_testing_with(SkillKind::Willpower, 3, 1);
        state.you = Some(AccountId(1));
        let holder = if holds_roland {
            AccountId(1)
        } else {
            AccountId(2)
        };
        state.assigned = Assignment::all_to(holder, [ROLAND]);
        state.outcome = Some(outcome);
        state
    }

    /// The acknowledge pause, with the result it acknowledges held.
    fn acknowledge_pause(holds_roland: bool) -> ClientState {
        let mut state = at(
            test_support::awaiting_confirm_input("Acknowledge the skill-test result."),
            holds_roland,
        );
        state.last_skill_test_result = Some(succeeded(4, 3));
        state
    }

    /// ST.7's result-order pick with Guts's result anchored to its tile.
    fn result_order_pick(holds_roland: bool) -> ClientState {
        at(
            test_support::awaiting_pick_single_with(
                "Choose which result of the skill test to apply next.",
                vec![
                    ChoiceOption::new(OptionId(0), "Result of Rotting Remains"),
                    ChoiceOption::new(OptionId(1), "Result of Guts").at(
                        OptionTarget::CommittedCard {
                            index: CommittedIndex(0),
                        },
                    ),
                ],
            ),
            holds_roland,
        )
    }

    #[test]
    fn the_acknowledge_pause_is_a_control_for_the_account_answering_it() {
        assert!(carries_control(&acknowledge_pause(true)));
        assert!(!carries_control(&acknowledge_pause(false)));
    }

    #[test]
    fn a_committed_cards_option_is_a_control_for_the_account_answering_it() {
        assert!(carries_control(&result_order_pick(true)));
        assert!(!carries_control(&result_order_pick(false)));
    }

    /// An option the panel doesn't draw — one on the map, or un-anchored —
    /// is no control of the panel's.
    #[test]
    fn an_option_anchored_elsewhere_is_no_control_of_the_panels() {
        let elsewhere = at(
            test_support::awaiting_pick_single_with(
                "Choose which result of the skill test to apply next.",
                vec![ChoiceOption::new(OptionId(0), "Result of Rotting Remains")],
            ),
            true,
        );
        assert!(!carries_control(&elsewhere));
    }

    const SHRIVELLING: &str = "01060";
    const FLASHLIGHT: &str = "01087";
    const CELLAR: &str = "01114";
    const GHOUL_PRIEST: &str = "01116";
    const ROTTING_REMAINS: &str = "01163";
    const FROZEN_IN_FEAR: &str = "01164";
    const LITA: &str = "01117";
    const PARLOR: &str = "01115";

    /// The [`pictures`] of a test that recorded `origin` and `target`, and no
    /// granting card.
    fn pictures_of(origin: Option<&str>, target: Option<&str>) -> Option<Pictures> {
        pictures_of_granted(origin, None, target)
    }

    /// The [`pictures`] of a test that recorded `origin`, `granting` and
    /// `target`.
    fn pictures_of_granted(
        origin: Option<&str>,
        granting: Option<&str>,
        target: Option<&str>,
    ) -> Option<Pictures> {
        let mut state = roland_testing(SkillKind::Willpower, 3);
        let game = state.game.as_mut().expect("a game");
        game.continuations =
            test_support::from_frames_unchecked(game.continuations.iter().cloned().map(|frame| {
                match frame {
                    Continuation::SkillTest(mut test) => {
                        test.origin_card = origin.map(CardCode::new);
                        test.granting_card = granting.map(CardCode::new);
                        test.target_card = target.map(CardCode::new);
                        Continuation::SkillTest(test)
                    }
                    other => other,
                }
            }));
        pictures(&state)
    }

    fn alone(code: &str) -> Pictures {
        Pictures::Alone(CardCode::new(code))
    }

    #[test]
    fn a_treacherys_test_pictures_the_treachery() {
        assert_eq!(
            pictures_of(Some(ROTTING_REMAINS), None),
            Some(alone(ROTTING_REMAINS))
        );
        assert_eq!(
            pictures_of(Some(FROZEN_IN_FEAR), None),
            Some(alone(FROZEN_IN_FEAR))
        );
    }

    /// Shrivelling's attack on the Ghoul Priest, and Flashlight's investigation
    /// of the Cellar.
    #[test]
    fn a_card_used_on_something_is_pictured_first_then_what_it_is_used_on() {
        for (origin, target) in [(SHRIVELLING, GHOUL_PRIEST), (FLASHLIGHT, CELLAR)] {
            assert_eq!(
                pictures_of(Some(origin), Some(target)),
                Some(Pictures::OriginToTarget {
                    origin: CardCode::new(origin),
                    target: CardCode::new(target),
                })
            );
        }
    }

    /// Lita gains the Parley the Parlor prints.
    #[test]
    fn a_granted_abilitys_test_pictures_the_card_that_gained_it_then_its_granter() {
        assert_eq!(
            pictures_of_granted(Some(LITA), Some(PARLOR), None),
            Some(Pictures::OriginFromGranter {
                origin: CardCode::new(LITA),
                granting: CardCode::new(PARLOR),
            })
        );
    }

    /// No printed granted ability's test has a target. One that did would leave
    /// its granting card out.
    #[test]
    fn a_granted_abilitys_test_with_a_target_pictures_the_target_and_not_the_granter() {
        assert_eq!(
            pictures_of_granted(Some(LITA), Some(PARLOR), Some(GHOUL_PRIEST)),
            Some(Pictures::OriginToTarget {
                origin: CardCode::new(LITA),
                target: CardCode::new(GHOUL_PRIEST),
            })
        );
    }

    /// A basic fight or evade, then a basic investigate.
    #[test]
    fn a_basic_actions_test_pictures_what_it_is_made_against() {
        assert_eq!(
            pictures_of(None, Some(GHOUL_PRIEST)),
            Some(alone(GHOUL_PRIEST))
        );
        assert_eq!(pictures_of(None, Some(CELLAR)), Some(alone(CELLAR)));
    }

    #[test]
    fn a_test_that_names_no_card_has_no_pictures() {
        assert_eq!(pictures_of(None, None), None);
    }

    #[test]
    fn no_pictures_without_a_test_in_flight() {
        let idle = ClientState {
            game: Some(GameStateBuilder::new().build()),
            ..Default::default()
        };
        assert_eq!(pictures(&idle), None);
    }

    #[test]
    fn no_header_without_a_test_in_flight() {
        let idle = ClientState {
            game: Some(GameStateBuilder::new().build()),
            ..Default::default()
        };
        assert_eq!(header(&idle, CARDS, &[]), None);
    }
}

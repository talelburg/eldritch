//! The decision modal: a choice among alternatives **printed on one
//! card** presents itself the moment it arises, instead of waiting behind a
//! second click on the card the player has just committed to.
//!
//! The engine names the prompt's *nature* and this module maps that nature to a
//! presentation — ADR 0011's rule (*"the client never decides where a control
//! belongs — it reads the anchor the engine attached"*) one layer in, recorded in
//! ADR 0015. Nothing here infers the nature from the prompt's shape.
//!
//! It is the **sole** surface for a decision: the card it is printed on keeps its
//! glow, the provenance signal, but opens no context menu while the modal is up,
//! and the prompt strip renders neither the prompt text nor the branches. One
//! choice is never offered on two surfaces, as an anchored option is never
//! rendered twice.
//!
//! [`live_decision`] is pure and native-tested; the view's submit is wasm-only.

#[cfg(target_arch = "wasm32")]
use game_core::action::InputResponse;
use game_core::card_registry::CardRegistry;
use game_core::engine::{board, ChoiceOption, InputRequest, OptionTarget, PromptNature};
use game_core::state::{AdvanceDeck, GameState};
use leptos::prelude::*;

use crate::card::{self, Face};
#[cfg(target_arch = "wasm32")]
use crate::controls;
use crate::drag::Drag;
use crate::registry;
use crate::scenario_row;
use crate::store::{self, ClientState};

/// The card a decision came from, as the modal names it.
///
/// The modal shows the printed name and the printed text of the **face the
/// board is showing**: an advancing act or agenda shows the reverse the player
/// has just flipped to, a card instance its front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionSource {
    /// The card's printed name, or its raw code when no metadata resolves.
    pub name: String,
    /// The card's printed text on that face, if it prints any.
    pub text: Option<String>,
}

/// A live decision prompt: the engine's prompt text, the branches it offers, and
/// the card they are printed on.
///
/// `source` is `None` when the prompt is un-anchored — First Aid 01019 spending
/// its *last* supply is discarded during cost payment, so the engine degrades the
/// anchor rather than pointing at a card in the discard pile. The modal still
/// carries the branches; it just cannot name where they came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub prompt: String,
    pub options: Vec<ChoiceOption>,
    pub source: Option<DecisionSource>,
}

/// The live prompt when it is a decision this account answers. Reads the
/// nature the engine attached — never the prompt's shape.
fn live_decision_request(state: &ClientState) -> Option<InputRequest> {
    state
        .answerable_request()
        .filter(|request| request.nature == PromptNature::Decision)
}

/// The live decision prompt, or `None` when the live prompt is a selection (or
/// there is none).
///
/// Reads the nature the engine attached — never the prompt's shape; the printed
/// card's name and text come from `cards`. Pure.
#[must_use]
pub fn live_decision(cards: &CardRegistry, state: &ClientState) -> Option<Decision> {
    let request = live_decision_request(state)?;
    Some(Decision {
        prompt: request.prompt,
        options: request.options,
        source: state
            .game
            .as_ref()
            .zip(request.target.as_ref())
            .and_then(|(game, target)| decision_source(cards, game, target)),
    })
}

/// True iff the decision modal is up.
///
/// Public because the prompt strips and the board's cards consult it — the
/// modal is the sole surface, so the rule lives here, with the view it governs,
/// rather than being re-derived by each of them (the pattern
/// [`crate::skill_test_panel::acknowledge_is_live`] already set). Pure.
#[must_use]
pub fn modal_is_live(state: &ClientState) -> bool {
    live_decision_request(state).is_some()
}

/// Context newtype carrying "a decision modal is up" as a signal, so a board
/// card reads it without prop-drilling — the same idiom as
/// [`PendingOptions`](crate::interaction::PendingOptions).
///
/// A distinct type so it cannot collide with another `Signal<bool>` context.
#[derive(Clone)]
pub struct DecisionLive(pub Signal<bool>);

/// True iff a live decision is taking the board's context menus away.
///
/// The modal is the sole surface for a decision, so the card it came from keeps
/// its glow but opens no menu; every other card is behind the scrim anyway.
///
/// Absent context reads as `false` — a view mounted without [`DecisionLive`]
/// (an isolated component test) keeps its context menus.
///
/// Read **untracked**: the context-menu layer calls this from the body of every
/// card component offering a menu, and each is rebuilt from scratch whenever
/// the flag changes. See
/// [`pending_options_untracked`](crate::interaction::pending_options_untracked)
/// for that contract.
#[must_use]
pub fn menus_are_suppressed() -> bool {
    use_context::<DecisionLive>().is_some_and(|d| d.0.get_untracked())
}

/// Resolve a decision's anchor to the card it names. `None` for an anchor that
/// is not a card the modal can print — no decision site raises one today, and a
/// modal with no source header is a better failure than a fabricated one.
fn decision_source(
    cards: &CardRegistry,
    game: &GameState,
    target: &OptionTarget,
) -> Option<DecisionSource> {
    let (code, face) = match target {
        OptionTarget::Act => (
            game.act_deck.get(game.act_index)?.code.clone(),
            scenario_row::deck_face(game, AdvanceDeck::Act),
        ),
        OptionTarget::Agenda => (
            game.agenda_deck.get(game.agenda_index)?.code.clone(),
            scenario_row::deck_face(game, AdvanceDeck::Agenda),
        ),
        OptionTarget::CardInstance(instance_id) => (
            board::find_instance(game, *instance_id)?.0.code.clone(),
            Face::Front,
        ),
        _ => return None,
    };
    let (name, text) = card::name_and_text_src(cards, &code, face);
    Some(DecisionSource { name, text })
}

/// The decision modal. Renders nothing unless a decision prompt is live.
///
/// A scrim over the board and a centred panel carrying the printed card's name and
/// printed text, the engine's prompt, and one button per branch. **Dismissible
/// only by choosing a branch** — every exit submits engine input, so a backdrop
/// click or an Escape key would choose on the player's behalf; neither is wired,
/// deliberately, the same rule the skill-test panel's Confirm follows.
///
/// **Draggable** ([`crate::drag`]): a player choosing a First Aid mode can
/// park the modal aside — the backdrop fades once it has been moved — and read
/// who is at their location before answering. Moving it is not answering it, and
/// a press that lands on a branch button starts no drag.
#[component]
pub fn DecisionView() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    // The prompt's fingerprint: the log position of the prompt a live modal is
    // up for. It tells one prompt from the next when liveness does not — one
    // decision answered straight into another.
    let drag = Drag::per_prompt(move || store.with(|s| modal_is_live(s).then_some(s.prompt)));
    let decision = Memo::new(move |_| store.with(|s| live_decision(cards, s)));
    view! {
        {move || {
            let Some(decision) = decision.get() else {
                return ().into_any();
            };
            let source = decision.source.map(|s| {
                let text = s
                    .text
                    .map(|t| card::render_segments(card::parse_card_text(&t)));
                view! {
                    <div class="decision-source">{s.name}</div>
                    <div class="decision-printed card-text">{text}</div>
                }
            });
            let branches: Vec<_> = decision
                .options
                .into_iter()
                .map(|opt| {
                    let ChoiceOption { id, label, .. } = opt;
                    view! {
                        <button
                            class="decision-branch"
                            on:click={
                                #[cfg(target_arch = "wasm32")]
                                {
                                    move |_| controls::submit(InputResponse::PickSingle(id))
                                }
                                #[cfg(not(target_arch = "wasm32"))]
                                {
                                    let _ = id;
                                    |_| ()
                                }
                            }
                        >
                            {card::render_markup(&label)}
                        </button>
                    }
                })
                .collect();
            view! {
                // No `on:click` on the backdrop: every exit is engine input.
                <div class="decision-backdrop" style=move || drag.scrim_style()></div>
                <section
                    class="decision-modal"
                    style=move || drag.transform_style()
                    on:pointerdown=move |ev| drag.down(&ev)
                    on:pointermove=move |ev| drag.movement(&ev)
                    on:pointerup=move |ev| drag.up(&ev)
                >
                    {source}
                    <p class="decision-prompt">{decision.prompt}</p>
                    <div class="decision-branches">{branches}</div>
                </section>
            }
            .into_any()
        }}
    }
}

#[cfg(test)]
mod tests {
    use card_dsl::card_data::{CardCode, SkillKind};
    use card_dsl::dsl::SkillTestKind;
    use cards::{REGISTRY, TEST_REGISTRIES};
    use game_core::engine::{EngineOutcome, InputRequest, OptionId, Responder};
    use game_core::state::{
        AdvanceReverseFrame, AdvanceStep, AdvanceTrigger, CardInPlay, CardInstanceId, ChaosToken,
        Continuation, GameStateBuilder, InvestigatorId, Owner as CardOwner, RevealedToken,
        SkillTestId, TestToken, TokenResolution, UseKind, Verdict,
    };
    use game_core::test_support::{self, location};

    use super::*;
    use crate::skill_test_panel;
    use crate::store::ConnStatus;

    const FIRST_AID: &str = "01019";
    const AGENDA_1: &str = "01105";
    const ACT_3: &str = "01110";
    const KIT: CardInstanceId = CardInstanceId(7);

    /// The continuation the engine pushes while `deck`'s advance fires its
    /// reverse — the step a decision printed on that reverse arises from.
    fn advancing(deck: AdvanceDeck, code: CardCode) -> Continuation {
        Continuation::AdvanceReverse(AdvanceReverseFrame {
            deck,
            from: 0,
            leaving_code: code,
            step: AdvanceStep::FireReverse,
            trigger: AdvanceTrigger::Forced,
        })
    }

    fn branches() -> Vec<ChoiceOption> {
        vec![
            ChoiceOption::new(OptionId(0), "Heal 1 damage"),
            ChoiceOption::new(OptionId(1), "Heal 1 horror"),
        ]
    }

    /// A client state whose live prompt is `request`, asked of investigator 1,
    /// over `game`, signed in as the account holding them.
    fn awaiting(game: Option<GameState>, request: InputRequest) -> ClientState {
        ClientState {
            game,
            outcome: Some(test_support::awaiting_request(
                request.answered_by(Responder::Investigator(InvestigatorId(1))),
            )),
            ..Default::default()
        }
        .you_hold_every_investigator()
    }

    /// First Aid in play, so a `CardInstance` anchor resolves.
    fn board_with_first_aid() -> GameState {
        let mut inv = test_support::test_investigator(1);
        let mut kit = CardInPlay::enter_play(
            CardCode::new(FIRST_AID),
            KIT,
            CardOwner::Investigator(InvestigatorId(1)),
        );
        kit.uses.insert(UseKind::Supplies, 3);
        inv.cards_in_play.push(kit);
        GameStateBuilder::new().with_investigator(inv).build()
    }

    #[test]
    fn a_selection_prompt_is_not_a_decision() {
        let state = awaiting(
            None,
            InputRequest::pick_single("Choose an enemy", branches()),
        );
        assert!(live_decision(&REGISTRY, &state).is_none());
        assert!(!modal_is_live(&state));
    }

    #[test]
    fn no_prompt_is_not_a_decision() {
        assert!(!modal_is_live(&ClientState::default()));
        assert!(!modal_is_live(&ClientState {
            outcome: Some(EngineOutcome::Done),
            ..Default::default()
        }));
    }

    #[test]
    fn a_decision_names_the_card_instance_it_is_printed_on() {
        let state = awaiting(
            Some(board_with_first_aid()),
            InputRequest::pick_single("Choose one", branches())
                .at(OptionTarget::CardInstance(KIT))
                .deciding(),
        );
        let d = live_decision(&REGISTRY, &state).expect("a live decision");
        let source = d.source.expect("First Aid is in play, so it is named");
        assert_eq!(source.name, "First Aid");
        assert!(
            source
                .text
                .as_deref()
                .is_some_and(|t| t.contains("Heal 1 damage or horror")),
            "the modal carries the card's printed text: {:?}",
            source.text,
        );
        assert_eq!(d.options.len(), 2, "every branch reaches the modal");
    }

    /// A card nobody controls is still the source of a prompt anchored on it:
    /// Lita Chantler 01117, put into play at the Parlor, and Obscuring Fog
    /// 01168, attached to it.
    #[test]
    fn a_decision_names_a_card_at_a_location_or_attached_to_one() {
        let lita = CardInstanceId(60);
        let fog = CardInstanceId(61);
        let parlor = location(5)
            .name("Parlor")
            .cards_at_location([CardInPlay::enter_play(
                CardCode::new("01117"),
                lita,
                CardOwner::Scenario,
            )])
            .attachments([CardInPlay::enter_play(
                CardCode::new("01168"),
                fog,
                CardOwner::EncounterDeck,
            )]);
        let game = GameStateBuilder::new()
            .with_investigator(test_support::test_investigator(1))
            .with_location(parlor)
            .build();
        for (instance, name) in [(lita, "Lita Chantler"), (fog, "Obscuring Fog")] {
            let state = awaiting(
                Some(game.clone()),
                InputRequest::pick_single("Choose one", branches())
                    .at(OptionTarget::CardInstance(instance))
                    .deciding(),
            );
            let source = live_decision(&REGISTRY, &state)
                .expect("a live decision")
                .source
                .unwrap_or_else(|| panic!("{name} is on the board, so it is named"));
            assert_eq!(source.name, name);
        }
    }

    /// The advancing agenda shows the **reverse** — the face the player has just
    /// flipped to and the one the choice is printed on, not the front's doom
    /// track.
    #[test]
    fn an_advancing_agenda_is_named_by_its_reverse() {
        let mut game = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_investigator(test_support::test_investigator(1))
            .with_agenda_deck([AGENDA_1])
            .build();
        game.continuations = test_support::from_frames_unchecked([advancing(
            AdvanceDeck::Agenda,
            CardCode::new(AGENDA_1),
        )]);
        let state = awaiting(
            Some(game),
            InputRequest::pick_single("Choose one", branches())
                .at(OptionTarget::Agenda)
                .deciding(),
        );
        let source = live_decision(&REGISTRY, &state)
            .expect("a live decision")
            .source
            .expect("the agenda is named");
        assert_eq!(
            source.name.trim(),
            "A Lapse in Time",
            "the reverse's own name, not the front's",
        );
        assert!(
            source
                .text
                .as_deref()
                .is_some_and(|t| t.contains("must decide")),
            "the reverse's printed choice, not the front: {:?}",
            source.text,
        );
    }

    /// Regression for #845: with the anchor degraded to `None` because First Aid
    /// was discarded paying its own cost, the branches still arrive — an
    /// unanswerable prompt is a deadlock, not a cosmetic slip (ADR 0011).
    #[test]
    fn a_decision_with_no_live_source_still_carries_its_branches() {
        let state = awaiting(
            Some(board_with_first_aid()),
            InputRequest::pick_single("Choose one", branches()).deciding(),
        );
        let d = live_decision(&REGISTRY, &state).expect("a live decision");
        assert!(d.source.is_none(), "un-anchored: nothing to name");
        assert_eq!(d.options.len(), 2);
    }

    /// An anchor pointing at a card that is no longer findable names nothing
    /// rather than fabricating a source.
    #[test]
    fn an_unresolvable_anchor_names_nothing() {
        let state = awaiting(
            Some(board_with_first_aid()),
            InputRequest::pick_single("Choose one", branches())
                .at(OptionTarget::CardInstance(CardInstanceId(999)))
                .deciding(),
        );
        assert!(live_decision(&REGISTRY, &state)
            .expect("a live decision")
            .source
            .is_none());
    }

    /// The decision modal and the skill-test panel's acknowledge state cannot
    /// collide: the acknowledge state requires the live prompt to be the
    /// un-anchored acknowledge `Confirm`, and a decision is a `PickSingle`.
    /// Mutually exclusive by construction (ADR 0015).
    #[test]
    fn the_decision_modal_and_the_acknowledge_pause_are_mutually_exclusive() {
        let decision = awaiting(
            None,
            InputRequest::pick_single("Choose one", branches()).deciding(),
        );
        assert!(modal_is_live(&decision));
        assert!(
            !skill_test_panel::acknowledge_is_live(&decision),
            "a decision is a PickSingle, so the panel's acknowledge state stands down",
        );

        let mut test = test_support::test_skill_test(
            SkillTestId(0),
            InvestigatorId(1),
            SkillKind::Willpower,
            SkillTestKind::Plain,
            3,
        );
        test.token = TestToken::Revealed(RevealedToken {
            token: ChaosToken::Numeric(0),
            counts_as: ChaosToken::Numeric(0),
            resolution: TokenResolution::Modifier(0),
        });
        test.verdict = Verdict::Final(Box::new(test_support::resolved_test(3, 3)));
        let mut game = GameStateBuilder::new()
            .with_investigator(test_support::test_investigator(1))
            .build();
        game.continuations = test_support::from_frames_unchecked([Continuation::SkillTest(test)]);
        let mut ack = awaiting(Some(game), InputRequest::confirm("Acknowledge"));
        ack.status = ConnStatus::Connected;
        assert!(skill_test_panel::acknowledge_is_live(&ack));
        assert!(
            !modal_is_live(&ack),
            "the acknowledge pause is a Confirm, so the decision modal stands down",
        );
    }

    /// Act 3, What Have You Done? 01110 — the decision fires from the reverse
    /// the player has just flipped to, so the modal must name *that* face:
    /// `back_name` "Defending the Home" and the two printed bullets, not the
    /// front's Objective. The advance sits at `FireReverse`, which is the only
    /// step an act decision can arise from.
    #[test]
    fn an_advancing_act_is_named_and_quoted_by_its_reverse() {
        let mut game = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_investigator(test_support::test_investigator(1))
            .with_act_deck([ACT_3])
            .build();
        game.continuations = test_support::from_frames_unchecked([advancing(
            AdvanceDeck::Act,
            CardCode::new(ACT_3),
        )]);
        let state = awaiting(
            Some(game),
            InputRequest::pick_single("Choose one", branches())
                .at(OptionTarget::Act)
                .deciding(),
        );
        let source = live_decision(&REGISTRY, &state)
            .expect("a live decision")
            .source
            .expect("the act is named");
        assert_eq!(
            source.name.trim(),
            "Defending the Home",
            "the reverse's own name, not the front's",
        );
        let text = source.text.expect("the reverse prints the choice");
        assert!(
            text.contains("The lead investigator must decide (choose one):")
                && text.contains("Burn it down!"),
            "the modal quotes the reverse's printed choice: {text:?}",
        );
    }

    /// The control for the test above: with no advance in flight the act shows
    /// its front, so the face selection is doing real work rather than always
    /// reaching for the reverse.
    #[test]
    fn an_act_anchor_resolves_to_the_current_act() {
        let game = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_investigator(test_support::test_investigator(1))
            .with_act_deck([ACT_3])
            .build();
        let state = awaiting(
            Some(game),
            InputRequest::pick_single("Choose one", branches())
                .at(OptionTarget::Act)
                .deciding(),
        );
        let source = live_decision(&REGISTRY, &state)
            .expect("a live decision")
            .source
            .expect("the act is named");
        assert_eq!(source.name, "What Have You Done?");
    }
}

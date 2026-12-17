//! Skill-test resolution handlers.
//!
//! Contains the full skill-test lifecycle: starting a test
//! ([`start_skill_test`]), the commit-stage entry ([`finish_skill_test`]),
//! and the resolution driver ([`advance`]). The verdict, the commit window,
//! the token reveal, the ST.7 results and skill substitution live in private
//! submodules, re-exported here at their callers' paths.

mod commit;
mod results;
mod reveal;
mod substitution;
mod verdict;

pub(super) use commit::{acknowledge_request, commit_request, helper_commit_request};
pub(super) use results::{result_order_request, resume_result_order};
pub(super) use reveal::resolve_reveal;
pub(in crate::engine) use reveal::reveal_new_token;
pub(in crate::engine) use substitution::resume_substitution_choice;
pub(super) use substitution::substitution_request;
pub(crate) use substitution::{
    discard_after_this_test, return_committed_card_to_hand, substitute_skill_until_end_of_round,
};
pub(super) use verdict::resolve_verdict;
pub use verdict::verdict_as_it_stands;
pub(crate) use verdict::{outcome_of, verdict};

use card_dsl::dsl::{Effect, IntExpr, RevealClause, SkillTestKind, Stat};

use crate::engine::dispatch::actions::evade::EvadeModification;
use crate::engine::dispatch::actions::fight::{self, FightModification};
use crate::engine::dispatch::actions::investigate::InvestigateModification;
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::skill_test::commit::{
    check_commit_limits, commit_candidates, next_helper, CommitBy,
};
use crate::engine::dispatch::skill_test::results::{apply_results_step, collect_results_step};
use crate::engine::dispatch::skill_test::reveal::{chaos_symbol_effect, counted_token};
use crate::engine::dispatch::skill_test::substitution::{discard_marked_card, substitution_covers};
use crate::engine::dispatch::skill_test::verdict::{
    apply_follow_up_step, apply_result_modifiers_step, current_difficulty, determine_outcome_step,
    resolved,
};
use crate::engine::dispatch::{emit, hand_pick, prompt, reaction_windows};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::modified_value::{self, ModifierTarget, ReadContext};
use crate::engine::outcome::{EngineOutcome, OptionId};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{
    self, CardCode, ChaosToken, CommittedCard, CommittedCardDestination, Continuation,
    DifficultyBasis, DiscardPile, EnemyId, FastWindowKind, GameState, InFlightSkillTest,
    InvestigatorId, Lifetime, LocationId, RecordedModifier, RevealedToken, SkillKind,
    SkillTestFollowUp, SkillTestId, SkillTestStep, Status, SubstitutionPromptFrame, TestToken,
    TokenResolution, Verdict, Zone,
};

/// The one-shot modifier an initiator grants the test it starts: a weapon's
/// *"+N \[combat\] for this attack"* (the
/// [`Fight`](card_dsl::dsl::ActionDesignator::Fight) designator's combat modifier)
/// or Flashlight 01087's *"Your location gets -2 shroud for this
/// investigation"* (the
/// [`Investigate`](card_dsl::dsl::ActionDesignator::Investigate) designator's
/// shroud modifier).
///
/// Derived from the [`SkillTestSpec`] **unstamped**: the test it belongs to
/// has no identity until initiation mints one, and it becomes a
/// [`RecordedModifier`](crate::state::RecordedModifier) with
/// [`Lifetime::SkillTest`](crate::state::Lifetime::SkillTest) there. The
/// delta stays an [`IntExpr`](card_dsl::dsl::IntExpr) — a row is evaluated at
/// read time, not at push time (ADR 0005), which is what makes Esoteric
/// Formula 02254's *"+2 \[willpower\] … for each clue on the attacked
/// enemy"* expressible later.
///
/// One consequence of not evaluating at initiation: an expression the
/// evaluator cannot resolve does not reject the initiating effect: it is
/// skipped at read time under the recorded population's silent-skip policy
/// (loudly in debug — `collect_recorded` `debug_assert`s on it). Nothing
/// can write one today: both DSL modifiers carry literals, and the only
/// other `IntExpr` in reach is a `Count`, which always resolves.
#[derive(Debug, Clone)]
struct InitiatorModifier {
    /// What it modifies — the controller for a combat bonus, the
    /// investigated location for a shroud reduction.
    target: ModifierTarget,
    /// Which quantity of that target.
    stat: Stat,
    /// The signed magnitude, evaluated at every read.
    delta: IntExpr,
}

impl InitiatorModifier {
    /// The modifier of `target`'s `stat` a bold action designator declares, or
    /// `None` when its card prints none.
    ///
    /// A designator always holds a modifier, so a card that prints no such
    /// clause declares a literal 0: Burglary 01045's *"\[action\] Exhaust
    /// Burglary: **Investigate.** If you succeed, instead of discovering clues,
    /// gain 3 resources."* Recording that 0 would list Burglary among what the
    /// difficulty is made of.
    fn printed(declared: Option<IntExpr>, target: ModifierTarget, stat: Stat) -> Option<Self> {
        let delta = declared.filter(|modifier| *modifier != IntExpr::Lit(0))?;
        Some(Self {
            target,
            stat,
            delta,
        })
    }

    /// The row it becomes, scoped to `test`, which `investigator` makes, and
    /// named after the card whose effect, resolving in `initiator`, started it.
    fn recorded(
        self,
        test: SkillTestId,
        investigator: InvestigatorId,
        initiator: Option<&EvalContext>,
    ) -> RecordedModifier {
        RecordedModifier::targeting(
            self.target,
            investigator,
            self.stat,
            self.delta,
            Lifetime::SkillTest(test),
            // A row holds its source as an instance, not as an ability
            // source: the per-instance limit-keying it will feed (Fire Axe
            // 02032's *"Limit three times per attack"*) has nothing to key
            // on for a board source. Narrowing here rather than widening
            // `RecordedModifier` keeps the projection at the row's own
            // boundary.
            initiator.and_then(EvalContext::source_instance),
        )
        .with_origin(initiator.and_then(|ctx| ctx.origin.clone()))
    }
}

/// The skill test to start, named by its kind. Each variant carries only what
/// that kind can vary, and [`start_skill_test`] derives the rest from it: the
/// tested skill, the [`SkillTestKind`], the [`DifficultyBasis`], the
/// [`SkillTestFollowUp`], the initiator's one-shot modifier and the reveal
/// clause. A Fight against a shroud, or an Investigate with a Fight
/// follow-up, cannot be written.
#[derive(Debug, Clone)]
pub(in crate::engine) enum SkillTestSpec {
    /// An attack on `enemy`: a Combat test (or the skill the modification
    /// tests instead) against that enemy's modified fight value, dealing
    /// damage on success.
    Fight {
        /// The attacked enemy, whose fight value is the difficulty.
        enemy: EnemyId,
        /// How the attack differs from a basic Fight.
        modification: FightModification,
    },
    /// An evasion attempt on `enemy`: an Agility test (or the skill the
    /// modification tests instead) against that enemy's modified evade value,
    /// evading it on success.
    Evade {
        /// The enemy being evaded, whose evade value is the difficulty.
        enemy: EnemyId,
        /// How the attempt differs from a basic Evade.
        modification: EvadeModification,
    },
    /// An investigation of `location`: an Intellect test against its
    /// modified shroud, discovering a clue on success unless the modification
    /// replaces the discovery.
    Investigate {
        /// The investigated location, whose shroud is the difficulty.
        location: LocationId,
        /// How the investigation differs from a basic Investigate.
        modification: InvestigateModification,
    },
    /// A test of `skill` against a printed difficulty, with no action
    /// follow-up: a Revelation's printed test ([`Effect::SkillTest`]), and
    /// [`perform_skill_test`]'s.
    Plain {
        /// The tested skill.
        skill: SkillKind,
        /// The printed difficulty; a negative one is rejected.
        difficulty: i8,
        /// Resolved at ST.7 on success.
        on_success: Option<Effect>,
        /// Resolved at ST.7 on failure.
        on_fail: Option<Effect>,
        /// The investigator an enclosing
        /// [`Effect::ChooseInvestigator`]
        /// kept, carried into the test so `on_success` / `on_fail` read it
        /// at ST.7 ([`InFlightSkillTest::kept_investigator`]). `None` outside
        /// one.
        kept_investigator: Option<InvestigatorId>,
    },
}

/// Everything [`start_skill_test`] derives from a [`SkillTestSpec`].
struct DerivedSkillTest {
    skill: SkillKind,
    kind: SkillTestKind,
    difficulty_basis: DifficultyBasis,
    follow_up: SkillTestFollowUp,
    on_success: Option<Effect>,
    on_fail: Option<Effect>,
    kept_investigator: Option<InvestigatorId>,
    initiator_modifier: Option<InitiatorModifier>,
    reveal_clause: Option<RevealClause>,
}

impl SkillTestSpec {
    /// The printed code of the enemy or location the test is made against, or
    /// `None` for a plain test, which has neither.
    fn target_card(&self, state: &GameState) -> Option<CardCode> {
        match self {
            Self::Fight { enemy, .. } | Self::Evade { enemy, .. } => {
                state.enemies.get(enemy).map(|enemy| enemy.code.clone())
            }
            Self::Investigate { location, .. } => state
                .locations
                .get(location)
                .map(|location| location.code.clone()),
            Self::Plain { .. } => None,
        }
    }

    /// Derive the test this spec names, for `investigator` to make.
    fn derive(self, investigator: InvestigatorId) -> DerivedSkillTest {
        match self {
            Self::Fight {
                enemy,
                modification:
                    FightModification {
                        combat_modifier,
                        extra_damage,
                        skill_override,
                        reveal_clause,
                    },
            } => {
                let skill = skill_override.unwrap_or(SkillKind::Combat);
                DerivedSkillTest {
                    skill,
                    kind: SkillTestKind::Fight,
                    difficulty_basis: DifficultyBasis::Fight(enemy),
                    follow_up: SkillTestFollowUp::Fight {
                        enemy,
                        extra_damage,
                    },
                    on_success: None,
                    on_fail: None,
                    kept_investigator: None,
                    // "+N [combat] for this attack" — a row over the
                    // controller's tested skill, scoped to the test about to
                    // start.
                    initiator_modifier: InitiatorModifier::printed(
                        combat_modifier,
                        ModifierTarget::Investigator(investigator),
                        modified_value::stat_for_skill(skill),
                    ),
                    reveal_clause,
                }
            }
            Self::Evade {
                enemy,
                modification:
                    EvadeModification {
                        skill_override,
                        reveal_clause,
                        on_success,
                    },
            } => DerivedSkillTest {
                skill: skill_override.unwrap_or(SkillKind::Agility),
                kind: SkillTestKind::Evade,
                // The difficulty *is* the enemy's modified evade value, read at
                // ST.6 — Cold Spring Glen 02244's "Each enemy in Cold Spring
                // Glen gets -1 evade" reaches this test.
                difficulty_basis: DifficultyBasis::Evade(enemy),
                follow_up: SkillTestFollowUp::Evade { enemy },
                on_success,
                on_fail: None,
                kept_investigator: None,
                initiator_modifier: None, // no Evade designator prints a skill modifier
                reveal_clause,
            },
            Self::Investigate {
                location,
                modification:
                    InvestigateModification {
                        shroud_modifier,
                        instead_of_discovery,
                    },
            } => DerivedSkillTest {
                skill: SkillKind::Intellect,
                kind: SkillTestKind::Investigate,
                difficulty_basis: DifficultyBasis::Shroud(location),
                // The discovery *is* the Investigate follow-up, so a
                // replacement for it leaves no follow-up to run.
                follow_up: if instead_of_discovery.is_some() {
                    SkillTestFollowUp::None
                } else {
                    SkillTestFollowUp::Investigate
                },
                on_success: instead_of_discovery,
                on_fail: None,
                kept_investigator: None,
                // "Your location gets -2 shroud for this investigation" — a row
                // over the *location*, scoped to the test about to start.
                initiator_modifier: InitiatorModifier::printed(
                    shroud_modifier,
                    ModifierTarget::Location(location),
                    Stat::Shroud,
                ),
                reveal_clause: None,
            },
            Self::Plain {
                skill,
                difficulty,
                on_success,
                on_fail,
                kept_investigator,
            } => DerivedSkillTest {
                skill,
                kind: SkillTestKind::Plain,
                difficulty_basis: DifficultyBasis::Fixed(difficulty),
                follow_up: SkillTestFollowUp::None,
                on_success,
                on_fail,
                kept_investigator,
                initiator_modifier: None,
                reveal_clause: None,
            },
        }
    }
}

/// Start the skill test `spec` names, for `investigator` to make, started by the
/// effect resolving in `initiator`. A basic action's test has no initiator.
///
/// The initiator gives the test its ability source, its origin card, its
/// granting card, and the name of the modifier `spec` declares.
pub(in crate::engine) fn start_skill_test(
    cx: &mut Cx,
    investigator: InvestigatorId,
    spec: SkillTestSpec,
    initiator: Option<&EvalContext>,
) -> EngineOutcome {
    let target_card = spec.target_card(cx.state);
    let DerivedSkillTest {
        skill,
        kind,
        difficulty_basis,
        follow_up,
        on_success,
        on_fail,
        kept_investigator,
        initiator_modifier,
        reveal_clause,
    } = spec.derive(investigator);
    // Validate-first: investigator must exist and be Active; chaos
    // bag must be non-empty so we can draw; difficulty must be non-
    // negative (FFG difficulties are always ≥ 0). Defeated
    // investigators can't take skill tests — they're out of play.
    // A second test cannot overlap an in-flight one.
    let Some(inv) = cx.state.investigators.get(&investigator) else {
        return EngineOutcome::Rejected {
            reason: format!("skill test: investigator {investigator:?} not in state").into(),
        };
    };
    if inv.status != Status::Active {
        return EngineOutcome::Rejected {
            reason: format!(
                "skill test: {investigator:?} is not Active (status {:?})",
                inv.status,
            )
            .into(),
        };
    }
    if cx.state.chaos_bag.tokens.is_empty() {
        return EngineOutcome::Rejected {
            reason: "skill test requires a non-empty chaos bag".into(),
        };
    }
    // A printed difficulty is the one difficulty an initiator supplies as a
    // number, so it is the one that can be malformed. A basis over a
    // location or an enemy reads a live quantity, which the query clamps at
    // zero after every modifier — there is nothing to reject here, and
    // rejecting on the *unmodified* value would refuse a test a card is
    // entitled to make easy.
    if let DifficultyBasis::Fixed(n) = difficulty_basis {
        if n < 0 {
            return EngineOutcome::Rejected {
                reason: format!("skill test: difficulty {n} must be >= 0").into(),
            };
        }
    }
    if cx.state.has_skill_test_in_flight() {
        return EngineOutcome::Rejected {
            reason: "skill test: another skill test is already in flight; only one test \
                     may pause at a commit window at a time"
                .into(),
        };
    }

    // Mutate-second: stash the in-flight record and announce the test.
    // Snapshot the investigator's location for
    // `LocationTarget::TestedLocation` resolution during
    // `Trigger::OnSkillTestResolution` firing. `inv`'s immutable
    // borrow from the validation block above is still live; reading
    // `current_location` here doesn't extend it past this line.
    let tested_location = inv.current_location;
    // Mint this test's identity. Every test-scoped modifier bought
    // while it runs is stamped with it, and its teardown expires exactly the
    // rows carrying it — which is what makes "for *this* skill test" mean a
    // particular test rather than "the next one to come along".
    let id = cx.state.skill_test_ids.mint();
    // Push the SkillTest frame up front (carrying the test's data), so the
    // in-flight test has a home from test start. Safe: all validation precedes
    // this point, and what follows only asks (the Mind-over-Matter
    // substitution prompt, pushed for the loop to surface, or the commit
    // window). During the substitution prompt this frame sits beneath the
    // `SubstitutionPrompt` frame, which top-frame dispatch routes first.
    cx.state
        .continuations
        .push(Continuation::SkillTest(InFlightSkillTest {
            id,
            investigator,
            skill,
            kind,
            difficulty_basis,
            committed: Vec::new(),
            tested_location,
            follow_up,
            on_fail,
            on_success,
            source: initiator.and_then(|ctx| ctx.ability_source),
            origin_card: initiator.and_then(|ctx| ctx.origin_card().cloned()),
            granting_card: initiator.and_then(|ctx| ctx.granting_card.clone()),
            target_card,
            kept_investigator,
            continuation: SkillTestStep::PreCommitWindow,
            bonus_attack_damage: 0,
            bonus_clues_discovered: 0,
            verdict: Verdict::Undetermined,
            token: TestToken::NotDrawn,
            reveal_clause,
            discard_after: None,
        }));
    // The initiating effect's one-shot modifier becomes a row scoped to the
    // test just minted — the weapon's "+N for this attack" and Flashlight's
    // "-2 shroud for this investigation" alike. Recorded rather than folded
    // into a snapshot, so ST.5 and ST.6 both re-derive it (ADR 0005), and
    // stamped here because this is the first moment there is an identity to
    // stamp it with.
    if let Some(modifier) = initiator_modifier {
        cx.state
            .recorded_modifiers
            .push(modifier.recorded(id, investigator, initiator));
    }
    // The announced difficulty is the modified difficulty as it stands at
    // ST.1 — a display value for the client, not the number the test
    // resolves against. ST.6 re-reads it (`determine_outcome_step`), so a
    // card that changes it mid-test changes the outcome without changing
    // what was announced.
    //
    // TODO(#1099): the announced skill is the test's skill before the
    // substitution prompt below. When Mind over Matter 01036 substitutes
    // Intellect, `SkillTestStarted` has already announced Combat or Agility.
    cx.events.push(Event::SkillTestStarted {
        investigator,
        skill,
        difficulty: current_difficulty(cx.state, cx.cards),
    });

    // "Use X in place of Y?" (Mind over Matter 01036): if this is a Combat or
    // Agility test and the investigator has a covering round-scoped
    // substitution active, offer the choice BEFORE the commit window — the
    // test type is fixed here (per the card's FAQ). The in-flight record (just
    // created) is the parking; `resume_substitution_choice` rewrites its skill
    // on "yes". Routed via a `SubstitutionPrompt` frame above the `SkillTest`.
    if substitution_covers(cx.state, investigator, skill) {
        // The `drive` loop surfaces the choice from the frame
        // ([`substitution_request`]).
        cx.state
            .continuations
            .push(SubstitutionPromptFrame { investigator });
        return EngineOutcome::Done;
    }
    // No substitution: drive the test. `advance` parks at `AwaitingCommit`,
    // emitting the commit prompt (which propagates up to here).
    advance(cx)
}

/// Commit-stage entry to the skill-test resolution driver. Handles the
/// response to an ST.2 commit prompt: a helper's
/// ([`helper_commit_request`], at [`SkillTestStep::AwaitingHelperCommit`]) or
/// the performer's ([`commit_request`], at [`SkillTestStep::AwaitingCommit`]).
/// Map the selected options back to the hand cards the prompt offered,
/// validate the set, and append it to the in-flight test's committed list.
/// Then pre-advance the cursor: past a helper's answer to
/// [`SkillTestStep::NextHelper`] after them, past the performer's to
/// [`SkillTestStep::PreTokenWindow`]. Returns [`EngineOutcome::Done`] so the
/// `drive` loop's `SkillTest` arm runs the remaining steps.
///
/// On invalid input (no in-flight test, an option not offered or named twice,
/// a helper's pick of more than one card, a set over a card's commit limit, or
/// a cursor not at a commit prompt) returns [`EngineOutcome::Rejected`] with no
/// state change and no events pushed — the engine stays paused so the caller
/// can submit a fixed-up response.
pub(super) fn finish_skill_test(cx: &mut Cx, selected: &[OptionId]) -> EngineOutcome {
    let Some(in_flight) = cx.state.current_skill_test() else {
        return EngineOutcome::Rejected {
            reason: "skill-test commit: no in-flight skill test to resume".into(),
        };
    };
    let performer = in_flight.investigator;
    let (committer, next) = match in_flight.continuation {
        SkillTestStep::AwaitingHelperCommit { helper } => {
            // ST.2: a helper *"may commit one card"*. A request's count is not
            // enforced generically, so the one-card limit is checked here.
            if selected.len() > 1 {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "skill-test commit: a helper may commit one card to another \
                         investigator's test, but {} were picked",
                        selected.len(),
                    )
                    .into(),
                };
            }
            (
                helper,
                SkillTestStep::NextHelper {
                    after: Some(helper),
                },
            )
        }
        SkillTestStep::AwaitingCommit => (performer, SkillTestStep::PreTokenWindow),
        other => {
            return EngineOutcome::Rejected {
                reason: format!(
                    "skill-test commit: commit window already closed (continuation {other:?}); \
                     the engine is mid-resolution, not at the commit step",
                )
                .into(),
            };
        }
    };
    // The skill as the commit window sees it: a substitution (Mind over Matter
    // 01036) has already rewritten it by now, and ST.2's icon check matches
    // against the skill actually being tested.
    let skill = in_flight.skill;

    // Map the selection back to the hand cards the prompt offered, and check
    // the set against the commit limits. On Err, state is untouched and the
    // engine stays paused so the client can retry.
    let by = CommitBy {
        committer,
        performer,
    };
    let candidates = commit_candidates(cx.state, cx.cards, by, skill);
    let indices_u8 = match hand_pick::picked(selected, &candidates, "skill-test commit")
        .and_then(|indices| check_commit_limits(cx.state, cx.cards, committer, indices))
    {
        Ok(v) => v,
        Err(rejected) => return rejected,
    };

    // Mutate-second. Move the named cards out of the hand and into limbo (RR
    // glossary "Limbo": a card committed to a skill test "is no longer
    // considered to be in any investigator's hand").
    //
    // Snapshot in the order the player submitted the indices — that is the
    // order the ST.7 result modifiers apply in, and the order ST.8 discards
    // in, so it is the player's to choose. The additions are not tied to it:
    // RR ST.7, *"If there are multiple results to be applied during this
    // step, the investigator performing the test applies those results in
    // the order of his or her choice"*, so the performer picks them one at a
    // time, each named by its card's position in this list. The drain then
    // walks descending, which keeps the still-pending positions stable.
    // Both steps are index-safe: `hand_pick::picked` proved every index unique
    // and one the window offered from this same, so-far-unmutated hand.
    //
    // From here on nothing re-indexes the hand for a committed card, so the
    // ST.2→ST.3 player window is free to mutate it.
    let inv = cx
        .state
        .investigators
        .get_mut(&committer)
        .expect("the prompt offered cards from the committer's hand");
    let picked: Vec<CommittedCard> = indices_u8
        .iter()
        .map(|&i| CommittedCard::new(inv.hand[usize::from(i)].clone(), committer))
        .collect();
    let mut descending = indices_u8;
    descending.sort_unstable_by(|a, b| b.cmp(a));
    for i in descending {
        inv.hand.remove(usize::from(i));
    }

    // Append the committed cards (helpers' first, in queue order, then the
    // performer's) and pre-advance the cursor, then park: return `Done` so the
    // `drive` loop's `SkillTest` arm (dispatch/mod.rs) drives on from there.
    // The frame stays on top and `resolve_input`'s caller drives it
    // (apply_player_action runs `drive` after this returns).
    let t = cx
        .state
        .current_skill_test_mut()
        .expect("the SkillTest frame was present immediately above");
    t.committed.extend(picked);
    t.continuation = next;
    EngineOutcome::Done
}

/// Resume the cosmetic acknowledgment pause: the player has Confirmed the
/// skill-test result. Validate-first — the in-flight test's cursor must be at
/// [`SkillTestStep::AcknowledgeOutcome`] — then advance it to
/// [`SkillTestStep::ApplyResultModifiers`] and return [`EngineOutcome::Done`] so the
/// caller's `drive` loop runs the ST.7 consequences. Mirrors
/// [`finish_skill_test`]'s park-and-return-`Done` shape; on a bad cursor or no
/// in-flight test it rejects with state and events untouched.
pub(super) fn acknowledge_outcome(cx: &mut Cx) -> EngineOutcome {
    let Some(t) = cx.state.current_skill_test() else {
        return EngineOutcome::Rejected {
            reason: "skill-test acknowledge: no in-flight skill test to resume".into(),
        };
    };
    if !matches!(t.continuation, SkillTestStep::AcknowledgeOutcome) {
        return EngineOutcome::Rejected {
            reason: format!(
                "skill-test acknowledge: not at the acknowledge step (continuation {:?})",
                t.continuation,
            )
            .into(),
        };
    }
    cx.state
        .current_skill_test_mut()
        .expect("the SkillTest frame was present immediately above")
        .continuation = SkillTestStep::ApplyResultModifiers;
    EngineOutcome::Done
}

/// Run the token half of a skill test (RR ST.3–ST.4): reveal the chaos token
/// (ST.3), whose resolve step ([`resolve_reveal`]) pushes the revealed
/// symbol's unconditional [`immediate`](card_dsl::dsl::TokenOutcome::immediate)
/// effect (ST.4).
///
/// **No total, margin, or verdict is computed here.** ST.5 (*"all active card
/// abilities that are modifying the investigator's skill value"* — active *at
/// ST.5*) and ST.6 run one driver step later, at
/// [`DetermineOutcome`](SkillTestStep::DetermineOutcome), because the ST.4
/// effects this step pushes can change the board the ST.5 sum reads: a
/// `[tablet]` in The Gathering deals 1 damage when a Ghoul is present, that
/// damage can be soaked onto a Beat Cop 01018 (*"You get +1 \[combat\]."*,
/// printed health 2), and a Beat Cop discarded at ST.4 must not still be
/// contributing its `+1` at ST.5. What this step *does* write down is
/// the token's own contribution, as a [`RecordedModifier`] scoped to this
/// test — see [`record_token_contribution`](crate::engine::dispatch::skill_test::reveal) — so the ST.5 total is one query
/// rather than a query plus an integer the driver adds afterwards.
///
/// **Both steps are skipped outright when the test's determination is already
/// known.** `glossary/Automatic_Failure_Success.md`:
///
/// > If it is known that an investigator automatically succeeds or fails at a
/// > skill test before Step 3 ("Reveal chaos token") occurs, that step is
/// > skipped, along with Step 4. No chaos token(s) are revealed from the chaos
/// > bag, and the investigator immediately moves to Step 5. All other steps of
/// > the skill test resolve as normal.
/// >
/// > If a chaos token effect causes an investigator to automatically succeed or
/// > fail at a skill test, continue with Steps 3 and 4, as normal.
///
/// The two clauses are one question asked at two moments, not two mechanisms
/// (ADR 0007): this step asks
/// [`test_determination`](crate::engine::modified_value::test_determination)
/// *before* the draw, so a row latched at ST.1/ST.2 (Three Aces 06199 —
/// *"that test automatically succeeds <i>(do not reveal chaos tokens from the
/// chaos bag)</i>"*) skips the draw, while the `[auto_fail]` token's own row —
/// written by [`record_token_contribution`](crate::engine::dispatch::skill_test::reveal) below, after the reveal — has
/// nothing left to skip. Nothing is recorded for the skip: it is a pure function
/// of game state, so it replays identically.
///
/// **This is the draw step; the token's effect on the test is a step of its
/// own.** The token is drawn and announced here, and then the
/// [`ChaosTokenRevealed`](TimingEvent::ChaosTokenRevealed) condition is
/// emitted in tail position. Its resolve step, [`resolve_reveal`], does the
/// rest of ST.3 and pushes ST.4 — after its `when` cell, where a cancel (Wendy
/// Adams 01005) skips it and [`Effect::RevealChaosToken`] sets the cursor back
/// here for a fresh draw. A test whose determination is known skips before the
/// draw, so it opens no `when` cell.
///
/// The token is drawn once per pass; the cursor is pre-advanced to
/// `DetermineOutcome` before the emit, so a soak window suspending inside the
/// ST.4 effects resumes there and re-draws nothing. As it comes out it is
/// substituted, once, by any [`Effect::TreatRevealedToken`] on the performer's
/// cards ([`counted_token`]): The Necronomicon 01009 counts an `[elder_sign]`
/// as an `[auto_fail]`. Every later read — the resolution, the chaos symbol
/// effect at ST.4 and ST.7, and the reveal clause — takes the counted token, so
/// a substituted elder sign never initiates the investigator's elder-sign
/// ability. [`ChaosTokenRevealed`](Event::ChaosTokenRevealed) names the token
/// drawn with the counted token's resolution; the drawn token, the counted one
/// and that resolution ride the timing event to the resolve step, which keeps
/// them on [`token`](InFlightSkillTest::token), pending until it reveals them.
/// The skip above leaves no token, and a cancelled one stays pending until the
/// redraw replaces it, so [`revealed`](InFlightSkillTest::revealed) is `None`
/// for both. The outcome's result-conditional parts
/// (Cultist 01104's `on_fail` horror) are not kept: the ST.7
/// [`ApplyResults`](SkillTestStep::ApplyResults) step looks the outcome up
/// again from the counted token and picks one part by the (by then known)
/// result.
///
/// A scenario symbol's modifier is an [`IntExpr`]. The recorded row keeps it
/// unevaluated, so ST.5 reads it live; the `i8` that
/// [`ChaosTokenRevealed`](Event::ChaosTokenRevealed) announces is the same
/// expression evaluated once, here, at reveal — a display value, as
/// `SkillTestStarted`'s announced difficulty is. The two agree for every
/// `IntExpr::Lit` a scenario returns today. A live expression, as The
/// Gathering's `[skull]` would be once it counts Ghouls at ST.5, could drift
/// between reveal and ST.5, and the ST.5 read is the one the test resolves
/// against.
fn run_resolution(cx: &mut Cx, investigator: InvestigatorId) {
    // Known already? Then ST.3 and ST.4 do not happen at all: no draw, no
    // `ChaosTokenRevealed`, no symbol effects — straight to ST.5. Every other
    // step of the test still runs, so the cursor advances exactly as the
    // drawing path leaves it.
    if modified_value::test_determination(cx.state, ReadContext::from_state(cx.state)).is_some() {
        cx.state
            .current_skill_test_mut()
            .expect("run_resolution: the SkillTest frame must exist")
            .continuation = SkillTestStep::DetermineOutcome;
        return;
    }

    // ST.3 reveal the chaos token, and look up the chaos symbol effect it
    // initiates for the announcement.
    let token_idx = cx.state.rng.next_index(cx.state.chaos_bag.tokens.len());
    let token = cx.state.chaos_bag.tokens[token_idx];
    // From here on the test reads the token it counts as, never the drawn one.
    let counts_as = counted_token(cx, token, investigator);
    let printed = state::resolve_token(counts_as, &cx.state.token_modifiers);
    let (outcome, ctx) = chaos_symbol_effect(cx, token, counts_as, investigator);
    let resolution = match (&outcome, counts_as) {
        // The elder sign keeps its own resolution label.
        (_, ChaosToken::ElderSign) | (None, _) => printed,
        // A scenario symbol's modifier is evaluated once for the
        // announcement only; the row below stays the unevaluated
        // expression. An unexpressible condition contributes nothing to
        // the fold, so it announces `0`.
        (Some(o), _) => TokenResolution::Modifier(
            evaluator::eval_int_expr(cx.state, cx.cards, &ctx, &o.modifier).unwrap_or(0),
        ),
    };
    cx.events
        .push(Event::ChaosTokenRevealed { token, resolution });
    let drawn = RevealedToken {
        token,
        counts_as,
        resolution,
    };

    // Pre-advance to DetermineOutcome BEFORE emitting, so the test resumes
    // there once the reveal's sequence has drained (ADR 0003) and never
    // re-draws the token. A `when`-cell redraw sets it back to `Resolving`.
    // The drawn token is pending until the resolve step reveals it: a client
    // shows it while the `when` cell is open, and no engine read sees it.
    let t = cx
        .state
        .current_skill_test_mut()
        .expect("run_resolution: the SkillTest frame must exist");
    t.continuation = SkillTestStep::DetermineOutcome;
    t.token = TestToken::Pending(drawn);
    // Queued in tail position: the driver's loop sees the coordinator on top
    // and yields to it.
    emit::queue_event(
        cx,
        &TimingEvent::ChaosTokenRevealed {
            investigator,
            token: drawn,
        },
    );
}

/// Open one of the RR p.26 skill-test framework player windows and return
/// `open_fast_window`'s outcome directly. Pre-advances the cursor to `next`
/// **before** opening (the suspend/resume invariant), so a resume — whether the
/// auto-skip inline `run_fast_continuation -> advance` or a wait-then-close —
/// picks up at `next`, not by re-opening this window.
///
/// The caller must **return** this outcome, never fall through: `open_fast_window`
/// returns `Done` both on auto-skip (continuation already ran) and when it parks
/// a pure-Fast window on top (an empty `FastWindow` gate the `advance` loop does
/// not re-dispatch — falling through would emit the next step's prompt *over* the
/// parked window).
fn open_skill_test_player_window(
    cx: &mut Cx,
    next: SkillTestStep,
    before_token: bool,
) -> EngineOutcome {
    cx.state
        .current_skill_test_mut()
        .expect("open_skill_test_player_window: the SkillTest frame must exist")
        .continuation = next;
    reaction_windows::open_fast_window(cx, FastWindowKind::SkillTest { before_token })
}

/// Walk the skill-test resolution sequence from the current
/// [`SkillTestStep`] onward, suspending if a reaction window
/// queues mid-step.
///
/// Each loop iteration starts by checking for a queued reaction
/// window: if one is pending, the driver opens it and returns
/// [`AwaitingInput`](crate::engine::EngineOutcome::AwaitingInput). The window's
/// close path ([`close_reaction_window`]) re-enters this driver on
/// resume.
///
/// Fully frame-driven: every effect a step would run is
/// `push_effect`'d for the global `drive` loop rather than run synchronously.
/// When a step pushes an effect (or a sub-step queues a reaction window), the
/// pushed frame becomes `last()`; the top-of-loop check below sees a
/// non-`SkillTest` top frame and returns `Done`, ceding to `drive`, which
/// resolves the sub-frame and re-dispatches this `SkillTest` at the
/// pre-advanced cursor. Each step pre-advances the cursor **before** pushing, so
/// a suspending effect never re-runs its step.
///
/// Step → next-continuation mapping (RR p.26 ST order):
///
/// - [`Resolving`](SkillTestStep::Resolving) → ST.3 token reveal + ST.4
///   immediate symbol effects; advance to
///   [`DetermineOutcome`](SkillTestStep::DetermineOutcome).
/// - [`DetermineOutcome`](SkillTestStep::DetermineOutcome) → ST.5 modified skill
///   value + ST.6 comparison, then the `SkillTestResolved` timing point (every
///   test/outcome), whose resolve step re-totals and logs the success/failure
///   event, before the ST.7 consequences; advance to
///   [`AcknowledgeOutcome`](SkillTestStep::AcknowledgeOutcome), or back here
///   if the re-total flipped the verdict.
/// - [`ApplyResultModifiers`](SkillTestStep::ApplyResultModifiers) → ST.7 head
///   (committed cards' result modifiers); advance to
///   [`ApplyFollowUp`](SkillTestStep::ApplyFollowUp).
/// - [`ApplyFollowUp`](SkillTestStep::ApplyFollowUp) → ST.7 action follow-up
///   (the clue discovery); advance to
///   [`CollectResults`](SkillTestStep::CollectResults).
/// - [`CollectResults`](SkillTestStep::CollectResults) → settle the pending
///   ST.7 results (card, token, additions); advance to
///   [`ApplyResults`](SkillTestStep::ApplyResults).
/// - [`ApplyResults`](SkillTestStep::ApplyResults) → apply one pending ST.7
///   result per visit; advance to
///   [`PostRetaliate`](SkillTestStep::PostRetaliate) once none is left. With
///   two or more ordered results pending, park at
///   [`AwaitingResultOrder`](SkillTestStep::AwaitingResultOrder) instead.
/// - [`AwaitingResultOrder`](SkillTestStep::AwaitingResultOrder) → suspend on
///   the "which next" pick; `resume_result_order` applies the picked result
///   and sets `ApplyResults` with the rest.
/// - [`PostRetaliate`](SkillTestStep::PostRetaliate) → fire a Retaliate attack
///   (failed Fight vs ready retaliate enemy); advance to
///   [`PostOnResolution`](SkillTestStep::PostOnResolution).
/// - [`PostOnResolution`](SkillTestStep::PostOnResolution) → ST.8: discard
///   committed cards, emit [`SkillTestEnded`](crate::event::Event::SkillTestEnded),
///   drain pending modifiers, tear down the frame, return `Done`.
///
/// [`close_reaction_window`]: super::reaction_windows::close_reaction_window
#[expect(
    clippy::too_many_lines,
    reason = "one arm per `SkillTestStep`, RR ST.3–ST.8, in the fixed step order"
)]
pub(super) fn advance(cx: &mut Cx) -> EngineOutcome {
    loop {
        // A sub-frame queued by the previous step sits *above* this `SkillTest`
        // frame — a reaction window, or a pushed on_success/on_fail effect.
        // Whenever the top frame is not this `SkillTest`, yield to
        // the `drive` loop: it drives the sub-frame, and its completion
        // re-dispatches this `SkillTest` at the pre-advanced cursor. A forced run
        // *below* this frame (reentrancy: two Frozen in Fear copies) is never
        // `last()` while this driver runs, so "not the SkillTest on top" simply
        // means "a sub-frame above me" — no `rposition` self-location.
        if !matches!(
            cx.state.continuations.top(),
            Some(Continuation::SkillTest(_))
        ) {
            return EngineOutcome::Done;
        }

        let (continuation, investigator, committed, difficulty_basis, past_st6) = {
            let in_flight = cx.state.current_skill_test().unwrap_or_else(|| {
                unreachable!(
                    "advance: the SkillTest frame must exist while driver is active; \
                     state-corruption invariant violation"
                )
            });
            (
                in_flight.continuation,
                in_flight.investigator,
                in_flight.committed.clone(),
                in_flight.difficulty_basis,
                in_flight.resolved().is_some(),
            )
        };

        // RR p.10 Elimination step 1 removed every card this investigator owns
        // from the game — including the cards they committed to this test,
        // which it held in limbo. Abandon the test rather than resolve it on
        // behalf of someone who has left the scenario. Mirrors
        // `drive_attack_loop`'s early-break (`combat.rs`), which drops
        // remaining attackers on the same signal.
        //
        // This is the single choke point: both the `drive` loop's `SkillTest`
        // arm and the `finish_skill_test` commit hop reach the driver here.
        if cx
            .state
            .investigators
            .get(&investigator)
            .is_some_and(|inv| inv.status != Status::Active)
        {
            return tear_down_test(cx, investigator, &committed, TestEnd::PerformerEliminated);
        }

        // The test's difficulty *is* a quantity of some entity on the
        // board ([`DifficultyBasis`]), and that entity has left play — a
        // 1-health enemy killed by Beat Cop 01018 at the ST.2 player window
        // while the attack against it is in flight. There is no test left to
        // resolve, so abandon it. See `DifficultyBasis`, which records the
        // decision and says plainly that the vendored sources do not settle it.
        //
        // Bounded by `past_st6`: past ST.6 the verdict is already set, and the
        // entity leaving play is ordinary — the Fight follow-up's own damage is
        // what defeats the enemy. Only a test that has not yet been compared
        // can still be abandoned.
        if !past_st6 && difficulty_target_left_play(cx.state, difficulty_basis) {
            return tear_down_test(cx, investigator, &committed, TestEnd::PerformerRemains);
        }

        match continuation {
            SkillTestStep::PreCommitWindow => {
                // RR p.26 player window after ST.1.
                return open_skill_test_player_window(
                    cx,
                    SkillTestStep::NextHelper { after: None },
                    false,
                );
            }
            SkillTestStep::NextHelper { after } => {
                // RR ST.2's commit queue, worked out after the ST.1→ST.2
                // window has closed: ask the next helper, or the performer
                // once none is left.
                cx.state
                    .current_skill_test_mut()
                    .expect("the SkillTest frame must persist across driver steps")
                    .continuation = match next_helper(cx.state, cx.cards, after) {
                    Some(helper) => SkillTestStep::AwaitingHelperCommit { helper },
                    None => SkillTestStep::AwaitingCommit,
                };
            }
            SkillTestStep::AwaitingHelperCommit { .. }
            | SkillTestStep::AwaitingCommit
            | SkillTestStep::AwaitingResultOrder { .. } => {
                // The frame's `awaiting()`: emit a helper's or the
                // performer's commit prompt, or the outstanding ST.7 "which
                // next" pick. (See
                // `emit_commit_window` for the propagation rationale.)
                return prompt::suspend(cx.state, cx.cards);
            }
            SkillTestStep::PreTokenWindow => {
                // RR p.26 player window after ST.2.
                return open_skill_test_player_window(cx, SkillTestStep::Resolving, true);
            }
            SkillTestStep::Resolving => {
                // RR ST.3 (reveal the chaos token) — skipped outright, with
                // ST.4, when the test's determination is already known.
                // Draws and announces the token, pre-advances to
                // DetermineOutcome and queues the `ChaosTokenRevealed`
                // condition, whose resolve step records the token and pushes
                // the ST.4 symbol effect: the loop yields to it, resuming at
                // DetermineOutcome — or back here, if a `when`-cell ability
                // cancelled the token and revealed a new one.
                run_resolution(cx, investigator);
            }
            SkillTestStep::DetermineOutcome => {
                // RR ST.5 (sum the modified skill value, off the board the ST.4
                // effects left behind) + ST.6 (compare, set the provisional
                // outcome), then the general SkillTestResolved timing point
                // (every test/outcome) — BEFORE the ST.7 consequences. Its resolve
                // step logs the verdict, or sends the test back here when a
                // `when`-cell modifier flipped it. Pre-advances to
                // AcknowledgeOutcome; yields if a 2+ forced run suspends.
                //
                // A token was revealed and resolved, or the result was known
                // before ST.3. Neither means a `when`-cell cancel left the test
                // with no token and nothing set the cursor back to draw again —
                // a malformed card (a cancel with no `RevealChaosToken`).
                debug_assert!(
                    cx.state
                        .current_skill_test()
                        .is_some_and(|t| t.revealed().is_some())
                        || modified_value::test_determination(
                            cx.state,
                            ReadContext::from_state(cx.state)
                        )
                        .is_some(),
                    "a skill test reached ST.5 with its chaos token cancelled and no new token \
                     revealed"
                );
                determine_outcome_step(cx, investigator);
            }
            SkillTestStep::AcknowledgeOutcome => {
                // RR-neutral cosmetic pause. The result events were emitted
                // by SkillTestResolved's resolve step; if interactive acknowledgment is enabled,
                // suspend with a Confirm so the player registers the result before
                // the ST.7 consequence resolves. The cursor stays at
                // AcknowledgeOutcome across the suspension — `acknowledge_outcome`
                // advances it on the Confirm resume (the AwaitingCommit /
                // finish_skill_test handshake). When off, advance straight to
                // ApplyResultModifiers so non-interactive drives are unchanged.
                if cx.state.interactive_acknowledge {
                    return prompt::suspend(cx.state, cx.cards);
                }
                cx.state
                    .current_skill_test_mut()
                    .expect("the SkillTest frame must persist across driver steps")
                    .continuation = SkillTestStep::ApplyResultModifiers;
            }
            SkillTestStep::ApplyResultModifiers => {
                // RR ST.7 head. Pre-advances the cursor to ApplyFollowUp, then
                // pushes the committed cards' matching result modifiers
                // (Vicious Blow's BoostAttackDamage) as one Seq. The loop
                // drives them (non-suspending accumulator writes in scope) and
                // re-dispatches at ApplyFollowUp, which reads the
                // now-populated accumulator.
                apply_result_modifiers_step(cx, investigator, &committed);
            }
            SkillTestStep::ApplyFollowUp => {
                // RR ST.7 part 1. Pre-advances the cursor to CollectResults,
                // then applies the action follow-up (success-only, but for a
                // failed Fight's redirected damage). The Investigate follow-up
                // pushes discover_clue, the Evade one its EnemyEvaded
                // coordinator and a failed Fight its redirected deal → the loop
                // check at the top of the next iteration sees that frame on top
                // and yields; a successful Fight and None mutate synchronously (a Fight that
                // defeats an enemy queues a reaction window — also a non-SkillTest
                // top frame, also yields).
                let outcome = apply_follow_up_step(cx, investigator);
                if !matches!(outcome, EngineOutcome::Done) {
                    return outcome;
                }
            }
            SkillTestStep::CollectResults => {
                collect_results_step(cx, investigator, &committed);
            }
            SkillTestStep::ApplyResults { pending } => {
                // RR ST.7 results, one per visit. With two or more the
                // performer orders still pending, suspends on the "which next"
                // pick instead, which `resume_result_order` answers.
                if let Some(outcome) = apply_results_step(cx, investigator, &committed, pending) {
                    return outcome;
                }
            }
            SkillTestStep::PostRetaliate => {
                // Retaliate fires here — after ST.7, before the ST.8 teardown
                // below. `glossary/Retaliate.md` says only *"after applying
                // all results for that skill test"*; the official FAQ places
                // it inside the test rather than after it, enumerating
                // retaliate among the effects that *"trigger during Steps 6 &
                // 7 of a failed skill test"*
                // (`data/official-faq/Frequently_Asked_Questions.md`, on
                // Neither Rain nor Snow). So the committed-card discard and
                // the token's return to the bag — both at PostOnResolution —
                // must not precede the retaliate attack.
                //
                // Advance the cursor first: a retaliate that suspends on its
                // cancel/soak window resumes here at PostOnResolution (the retaliate
                // already happened; only its window is being resolved).
                let succeeded = resolved(cx).succeeded;
                cx.state
                    .current_skill_test_mut()
                    .expect("the SkillTest frame must persist across driver steps")
                    .continuation = SkillTestStep::PostOnResolution;
                let outcome = fight::fire_retaliate_if_any(cx, investigator, succeeded);
                if matches!(outcome, EngineOutcome::AwaitingInput { .. }) {
                    return outcome; // parked on the retaliate's window; resume via advance
                }
            }
            SkillTestStep::PostOnResolution => {
                // RR ST.8 teardown. The skill-test-outcome timing point
                // (`SkillTestResolved`; "after you successfully investigate" =
                // Obscuring Fog forced + Dr. Milan reaction) already fired at
                // the DetermineOutcome step via `queue_event` —
                // forced-before-reaction.
                //
                // Encounter-treachery disposal is not the skill-test
                // driver's concern: a treachery whose Revelation
                // suspended into this test parks an `EncounterCard` frame
                // beneath it, which the framework disposes of at the
                // `resolve_input` chokepoint once this test completes.
                //
                // Teardown tail. Once the test is torn down, `Done` cedes to the
                // `drive` loop, which re-dispatches whatever it was nested
                // within. A suspending `EndOfTurn` forced stranded `end_turn`
                // before rotation and flagged the `InvestigatorTurn { ending:
                // true }` frame beneath (a single Frozen in Fear, or a 2+ forced
                // run); the loop re-exposes it once this returns, and
                // `drive_open_turn` runs `resume_end_turn` — no reach-down here (the
                // same path a 2+ forced run takes).
                return tear_down_test(cx, investigator, &committed, TestEnd::PerformerRemains);
            }
        }
    }
}

/// Expire every [`RecordedModifier`](crate::state::RecordedModifier) bought for
/// the test being torn down.
///
/// Called from [`tear_down_test`], however the test ended, with the
/// `SkillTest` frame still on the stack, since the id it keys on lives there.
/// A missing frame is a teardown bug that would leak test-scoped rows into the
/// next test — the failure a test's identity exists to prevent — so it trips
/// a `debug_assert` rather than quietly doing nothing.
fn expire_this_tests_modifiers(cx: &mut Cx) {
    let ending = cx.state.current_skill_test().map(|t| t.id);
    debug_assert!(
        ending.is_some(),
        "skill-test teardown: no SkillTest frame to expire test-scoped modifiers against",
    );
    if let Some(id) = ending {
        cx.state.expire_modifiers_for_test(id);
    }
}

/// Whether the entity whose quantity `basis` reads has left play, so the test
/// resting on it has nothing left to be a test *of*.
///
/// [`Fixed`](DifficultyBasis::Fixed) reads a number printed on a card rather
/// than a board entity, so it can never go absent.
fn difficulty_target_left_play(state: &GameState, basis: DifficultyBasis) -> bool {
    match basis {
        DifficultyBasis::Fixed(_) => false,
        DifficultyBasis::Shroud(id) => !state.locations.contains_key(&id),
        DifficultyBasis::Fight(id) | DifficultyBasis::Evade(id) => !state.enemies.contains_key(&id),
    }
}

/// Tear down the in-flight skill test, and pop its frame. Three callers: RR
/// ST.8's normal end, at [`PostOnResolution`](SkillTestStep::PostOnResolution),
/// and the two abandoned cases in [`advance`]'s loop preamble, where the
/// performer was eliminated mid-resolution or the test's difficulty target left
/// play.
///
/// `committed` is the cards still in limbo on the test, each discarded to its
/// owner's pile: *"Discard all cards that were committed to this skill test"*
/// (Appendix II, ST.8). The test's [`TestEnd`] decides whether the card the
/// test was marked to discard ([`InFlightSkillTest::discard_after`]) goes with
/// them.
///
/// [`Event::SkillTestEnded`] still fires either way: the test *is* over, and it
/// is the documented "test is fully over" signal downstream listeners key on.
fn tear_down_test(
    cx: &mut Cx,
    investigator: InvestigatorId,
    committed: &[CommittedCard],
    end: TestEnd,
) -> EngineOutcome {
    discard_committed_cards(cx, committed);
    if end == TestEnd::PerformerRemains {
        // The marked card goes with them: the symbol that marked it was
        // revealed during this test, abandoned or not.
        let discarded = discard_marked_card(cx);
        if discarded != EngineOutcome::Done {
            return discarded;
        }
    }
    cx.events.push(Event::SkillTestEnded { investigator });
    // ModifierScope::ThisSkillTest contributions expire with the test, however
    // it ended — the abandoned case is exactly the one where a leak would be
    // invisible. Keyed on this test's identity, as in the normal
    // teardown.
    expire_this_tests_modifiers(cx);
    let taken = cx.state.take_skill_test();
    debug_assert!(
        taken.is_some(),
        "skill-test teardown: no SkillTest frame on the continuation stack",
    );
    EngineOutcome::Done
}

/// How a skill test came to [tear down](tear_down_test), which decides what
/// its teardown discards beyond the committed cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestEnd {
    /// The performer is still in the scenario: RR ST.8's normal end, or a test
    /// abandoned because its difficulty target left play. The cards are still
    /// their owners', so dropping them silently would delete cards off the
    /// board; they go to the discard pile exactly as an ST.8 teardown would
    /// send them, and so does the card the test was marked to discard.
    PerformerRemains,
    /// The performer was eliminated mid-test. Rules Reference p.10 Elimination
    /// step 1 (*"The cards he or she controls in play and all of the cards in
    /// his or her out-of-play areas (such as hand, deck, discard pile) are
    /// removed from the game"*) has already taken the performer's own
    /// committed cards off the test
    /// ([`Continuation::take_limbo_cards`]), so what is left is other
    /// committers', still theirs and discarded to their piles. The marked card
    /// is in play under the performer, so the same step removed it from the
    /// game and it is not discarded here.
    PerformerEliminated,
}

/// RR ST.8: *"Discard all cards that were committed to this skill test."* Move
/// the committed cards out of limbo and into each card's owner's discard pile
/// (its [committer](CommittedCard::committer)'s), emitting
/// [`Event::CardDiscarded`] for each. Per the [`Event::SkillTestEnded`] docs,
/// these discards precede the `SkillTestEnded` cleanup marker.
///
/// A card whose own success effect overrode its
/// [destination](CommittedCard::destination) goes back to hand instead,
/// emitting [`Event::CommittedCardReturnedToHand`] in place of the discard
/// (Opportunist 01053: *"return Opportunist to your hand after this test
/// instead of discarding it."*). Each card goes in commit order.
///
/// The cards come off the in-flight record, not out of the hand — the commit
/// hop already removed them, so nothing here can index a hand position
/// that a Fast play in the ST.2→ST.3 window has since shifted. The emitted
/// `from` is still [`Zone::Hand`]: limbo is not a zone the event vocabulary
/// models, and the hand is where the cards came from.
fn discard_committed_cards(cx: &mut Cx, committed: &[CommittedCard]) {
    for CommittedCard {
        code,
        committer,
        destination,
    } in committed
    {
        let investigator = *committer;
        // Unreachable: an investigator is never removed from the map, and
        // elimination takes an eliminated committer's cards off the test.
        // Total rather than `expect` so a future path can't panic a
        // production apply (a panic escapes `apply_via`'s rollback) — the card
        // then simply stays in limbo and dies with the frame.
        let Some(inv) = cx.state.investigators.get_mut(&investigator) else {
            debug_assert!(
                false,
                "discard_committed_cards: committer {investigator:?} vanished mid-test; \
                 this is a state-corruption invariant violation",
            );
            continue;
        };
        match destination {
            CommittedCardDestination::Discard => {
                inv.discard.push(code.clone());
                cx.events.push(Event::CardDiscarded {
                    code: code.clone(),
                    from: Zone::Hand,
                    to: DiscardPile::Investigator(investigator),
                });
            }
            CommittedCardDestination::Hand => {
                inv.hand.push(code.clone());
                cx.events.push(Event::CommittedCardReturnedToHand {
                    investigator,
                    code: code.clone(),
                });
            }
        }
    }
}

/// Start a plain skill test directly, the synthetic entry point behind
/// [`TestSession::test_skill`](crate::test_support::TestSession::test_skill).
///
/// Opens the commit window with no action-specific follow-up. The
/// after-resolution trigger window is downstream.
pub(crate) fn perform_skill_test(
    cx: &mut Cx,
    investigator: InvestigatorId,
    skill: SkillKind,
    difficulty: i8,
) -> EngineOutcome {
    start_skill_test(
        cx,
        investigator,
        SkillTestSpec::Plain {
            skill,
            difficulty,
            on_success: None,
            on_fail: None,
            kept_investigator: None,
        },
        None,
    )
}

#[cfg(test)]
mod tests;

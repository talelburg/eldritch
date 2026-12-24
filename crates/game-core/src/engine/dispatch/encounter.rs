//! Encounter-deck draw, spawn, and Mythos draw chain handlers.

use std::mem;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, CardType, Prey, Spawn, SpawnLocation};
use card_dsl::dsl::{Ability, Effect, Trigger};

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::board;
use crate::engine::dispatch::emit::{self, TimingEvent};
use crate::engine::dispatch::hunters::PreyResolution;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{choice, cursor, engagement, hunters, prompt, reaction_windows};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{
    AcknowledgeDrawFrame, EncounterCardFrame, EncounterDisposition, EncounterDrawFrame, Enemy,
    FastWindowKind, GameState, InvestigatorId, Location, LocationId, Owner, PhaseStep,
    PlayerDrawFrame, SpawnCandidates, SpawnChoiceFrame, SpawnSite, Status, TiedEngagement, Zone,
};

/// Hard cap on a single Mythos draw chain. Real scenarios surge ≤2
/// in a chain; the cap exists purely to guarantee termination on
/// malformed encounter decks (e.g. a deck small enough for surge to
/// loop via the Rules Reference p.10 reshuffle). `unreachable!`-class
/// — never reached in legitimate play.
///
const MAX_SURGE_CHAIN: usize = 64;

/// A treachery is **persistent** (stays in play after its Revelation,
/// owning its own disposition) iff it has at least one ability that is not a
/// [`Trigger::Revelation`] one — the ongoing constant restriction /
/// `OnEvent` forced-discard abilities a persistent treachery carries. A
/// constant counts, so it is every ability that is asked, not only the
/// initiated ones. One-shot treacheries have only a `Revelation`, so
/// they auto-discard after it resolves.
///
/// This assumes every persistent treachery carries an ongoing ability
/// and every one-shot carries none (holds for all Core+Dunwich
/// treacheries). Revisit with an explicit persistence marker only if a
/// treachery must persist with no ongoing ability, or auto-discard
/// despite carrying one.
pub(crate) fn treachery_is_persistent(abilities: &[Ability]) -> bool {
    abilities.iter().any(|ability| {
        ability
            .as_initiated()
            .is_none_or(|initiated| initiated.trigger != Trigger::Revelation)
    })
}

/// Shared post-draw resolution helper. Frames the per-card 5-step
/// sub-sequence's steps 3 (Revelation) and 4 (disposition: treachery discard /
/// enemy spawn) for an already-drawn encounter card. Called by the Mythos draw
/// chain (`draw_encounter_card_into_frame`, driven by the
/// [`PlayerDraw`](crate::state::Continuation::PlayerDraw) frame), and by card
/// effects that draw from the encounter deck (agenda 01106's reverse, Drawn to
/// the Flame 01064).
///
/// Body: emits [`Event::CardRevealed`], pushes a
/// [`Continuation::EncounterCard`](crate::state::Continuation::EncounterCard)
/// disposition frame (treachery → `Discard`, enemy → `Spawn`), then announces
/// the draw,
/// [`TimingEvent::EncounterCardDrawn`], in tail position (ADR 0003). The
/// revelation is that condition's resolve step ([`resolve_revelation`]),
/// so a `when` ability can cancel it (Ward of Protection 01065); the disposal
/// frame beneath the condition still runs once the sequence has drained,
/// through `dispose_encounter_card` — discarding a one-shot treachery
/// or spawning the enemy (which may itself suspend on a spawn choice or an
/// engagement tie). Any other card type rejects.
///
/// # The pause
///
/// With [`interactive_acknowledge`](GameState::interactive_acknowledge) on, an
/// [`AcknowledgeDraw`](crate::state::Continuation::AcknowledgeDraw) frame goes
/// *above* the queued draw condition, so the loop shows the drawer the card
/// before it walks any of the condition's cells.
/// `Appendix_II_Timing_and_Gameplay.md` step 1.4 lists *"1. Draw the card from
/// the encounter deck."*, then the peril check, then *"3. Resolve the
/// revelation ability on the drawn card."*: the pause falls between the last
/// two. It is here, rather than in [`begin_encounter_card`], because every
/// encounter-deck draw passes through here and no weakness drawn from a player
/// deck does.
///
/// **Mid-resolution caveat:** [`Event::CardRevealed`] emits before Revelation
/// resolves (Before-timing reactions need that ordering). The apply loop's
/// `events.clear()` on Rejected still wipes the
/// event stream on rejection.
///
/// Card effects that "draw"/"discard until" cards from the encounter deck
/// resolve the drawn card through here, as
/// [`NativeCx::resolve_encounter_card`](crate::engine::NativeCx::resolve_encounter_card)
/// — agenda 01106's reverse draws the dug-up `Ghoul` enemy this way.
///
/// # The owner
///
/// `owner` is the card's [`Owner`]: [`Owner::EncounterDeck`] for every card
/// drawn from the encounter deck, and the bearer for an encounter-cardtype
/// weakness drawn from a player deck — `glossary/Weakness.md`: *"When an
/// investigator draws a weakness with an encounter cardtype (for example, an
/// enemy or a treachery weakness), resolve that card as if it were just drawn
/// from the encounter deck."* It rides the frame to the three readers that
/// need it: the Revelation's binding, the spawned enemy, and a one-shot's
/// discard pile. The `EncounterCardDrawn` timing point doesn't carry it: no
/// trigger reads it, and Ward of Protection 01065's *"non-weakness"* filter
/// reads the card itself.
pub(crate) fn resolve_encounter_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: CardCode,
    metadata: &CardMetadata,
    owner: Owner,
) -> EngineOutcome {
    let outcome = begin_encounter_card(cx, investigator, code, metadata.card_type(), owner);
    if outcome == EngineOutcome::Done && cx.state.interactive_acknowledge {
        cx.state
            .continuations
            .push(AcknowledgeDrawFrame { investigator });
    }
    outcome
}

/// [`resolve_encounter_card`] for a card drawn from the encounter deck or its
/// discard pile, by code: the draw effect's and a native's
/// ([`NativeCx::resolve_encounter_card`](crate::engine::NativeCx::resolve_encounter_card)).
/// `Rejected` for a code the card registry doesn't know.
pub(crate) fn resolve_encounter_deck_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: CardCode,
) -> EngineOutcome {
    let Some(metadata) = cx.cards.metadata_for(&code) else {
        return EngineOutcome::Rejected {
            reason: format!("resolve_encounter_card: unknown card {code:?}").into(),
        };
    };
    resolve_encounter_card(cx, investigator, code, metadata, Owner::EncounterDeck)
}

/// What an [`AcknowledgeDraw`](crate::state::Continuation::AcknowledgeDraw)
/// frame asks: a one-option `PickSingle` naming the drawn card and anchored to
/// it. The text doesn't name the drawer, who answers it under their own name.
/// One of the [prompt table](prompt::request)'s helpers.
pub(super) fn acknowledge_draw_request(state: &GameState, cards: &CardRegistry) -> InputRequest {
    let code = state
        .resolving_encounter_card()
        .expect("acknowledge_draw_request: the pause sits above its EncounterCard frame");
    InputRequest::pick_single(
        format!("Resolve {}.", choice::card_name(cards, code)),
        vec![ChoiceOption::new(OptionId(0), "Resolve").at(OptionTarget::DrawnEncounterCard)],
    )
}

/// Resume an [`AcknowledgeDraw`](crate::state::Continuation::AcknowledgeDraw)
/// frame: validate the single option, pop the frame, and return `Done` so the
/// `drive` loop walks the draw condition beneath.
pub(super) fn resume_acknowledge_draw(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    if !matches!(response, InputResponse::PickSingle(OptionId(0))) {
        return EngineOutcome::Rejected {
            reason: "resume_acknowledge_draw: expected the single Resolve option".into(),
        };
    }
    cx.state.continuations.pop_expect::<AcknowledgeDrawFrame>();
    EngineOutcome::Done
}

/// [`resolve_encounter_card`] without its pause: emit
/// [`Event::CardRevealed`], push the card's disposition frame and announce the
/// draw. What a weakness from a player deck resolves through
/// (`cards::waiting_weaknesses`).
pub(super) fn begin_encounter_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: CardCode,
    card_type: CardType,
    owner: Owner,
) -> EngineOutcome {
    // Treachery and enemy both: push the disposition frame BEFORE the draw
    // condition whose resolve step is the Revelation. The
    // framework disposes of the card via `dispose_encounter_card` once
    // the condition's whole sequence completes — even if the Revelation
    // suspends into a skill test or a choice, and even if a `when`
    // ability cancelled it. A mid-Revelation `Rejected` is rolled back by the
    // apply loop's transactional snapshot, this frame included.
    let disposition = match card_type {
        CardType::Treachery => EncounterDisposition::Discard,
        CardType::Enemy => EncounterDisposition::Spawn { investigator },
        other => {
            return EngineOutcome::Rejected {
                reason: format!(
                    "begin_encounter_card: invalid encounter card type {other:?}; \
                     encounter decks contain only treachery and enemy cards",
                )
                .into(),
            };
        }
    };

    // Emitted BEFORE the Revelation resolves — see the mid-resolution caveat on
    // `resolve_encounter_card`.
    cx.events.push(Event::CardRevealed {
        investigator,
        code: code.clone(),
        card_type,
    });
    cx.state.continuations.push(EncounterCardFrame {
        card: Some(code.clone()),
        owner,
        disposition,
        revelation_resolved: false,
    });
    emit::queue_event(cx, &TimingEvent::EncounterCardDrawn { investigator, code });
    EngineOutcome::Done
}

/// Resolve the drawn card `code`'s Revelation for `investigator`: the resolve
/// step of [`TimingEvent::EncounterCardDrawn`], reached only when no `when`
/// ability cancelled it.
///
/// Marks the drawn card's [`EncounterCardFrame`] — the topmost one, directly
/// beneath the draw condition's coordinator — as revealed, then pushes the
/// card's [`Trigger::Revelation`] effects, combined into one `Seq`, for the
/// global `drive` loop to step. Nothing is pushed when there are none.
///
/// Revelation effects on enemies (rare, but printed on some encounter enemies
/// — e.g. Coven Initiate 05090's "Revelation - Discard the top 2 cards of the
/// encounter deck. …") fire BEFORE the enemy spawns into play, per Rules
/// Reference p.24 ("1.4 Each investigator draws 1 encounter card"): "3.
/// Resolve the revelation ability on the drawn card." then "4. If the card is
/// an enemy, spawn it following any spawn instruction the card bears." The
/// spawn happens at disposal, after the condition's sequence has drained. The
/// drawing investigator controls the
/// Revelation; the card is the frame's `owner`'s — the encounter deck's, or the
/// bearer's for a drawn weakness.
///
/// Nothing resolves for a weakness elimination has already taken off the frame
/// and removed from the game: the game has ended for its bearer.
pub(super) fn resolve_revelation(cx: &mut Cx, investigator: InvestigatorId, code: &CardCode) {
    let frame = cx
        .state
        .continuations
        .topmost_of_mut::<EncounterCardFrame>()
        .expect("resolve_revelation: the draw condition sits above its EncounterCard frame");
    let Some(card) = &frame.card else {
        return;
    };
    debug_assert_eq!(
        card, code,
        "resolve_revelation: the topmost EncounterCard frame is not the drawn card's"
    );
    frame.revelation_resolved = true;
    let owner = frame.owner;
    push_revelation(cx, investigator, code, owner);
}

/// Push `code`'s [`Trigger::Revelation`] effects, combined into one `Seq`,
/// controlled by `investigator` and owned by `owner`, for the global `drive`
/// loop to step. Nothing is pushed when the card prints none.
///
/// The one place a Revelation's effects are collected: an encounter card's
/// ([`resolve_revelation`]) and a player-cardtype weakness's, which resolves
/// on its own (`cards::waiting_weaknesses`).
pub(super) fn push_revelation(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: &CardCode,
    owner: Owner,
) {
    let revelation_effects: Vec<Effect> = cx
        .cards
        .abilities_for(code)
        .unwrap_or_default()
        .iter()
        .filter_map(Ability::as_initiated)
        .filter(|a| a.trigger == Trigger::Revelation)
        .map(|a| a.effect.clone())
        .collect();
    if !revelation_effects.is_empty() {
        let eval_ctx =
            EvalContext::for_revelation(investigator, owner).with_card_origin(code.clone());
        evaluator::push_effect(cx, &Effect::Seq(revelation_effects), eval_ctx);
    }
}

/// Spawn one drawn enemy into play, where its Spawn instruction says.
///
/// Called after `Event::CardRevealed` has fired and any
/// [`Trigger::Revelation`](card_dsl::dsl::Trigger::Revelation)
/// abilities on the enemy have resolved. `investigator` is the drawer, who is
/// *"the investigator spawning that enemy"*.
///
/// # Where it spawns
///
/// An enemy with no Spawn instruction spawns engaged with its drawer, at their
/// location, without consulting its prey (`glossary/Spawn.md`: *"If the enemy
/// does not have a "Spawn –" instruction, the investigator drawing the enemy
/// spawns it engaged with him/her, unless it is aloof."*).
///
/// Any other instruction gives a list of candidates ([`spawn_candidates`]),
/// and every shape resolves by how many there are:
///
/// - **None**: the enemy *"does not spawn, and is discarded instead"*
///   (`glossary/Spawn.md`), to its owner's discard pile.
/// - **One**: it spawns there unasked, in interactive play too, because the
///   rules give a decision only among several.
/// - **Several**: a [`SpawnChoiceFrame`] holds the card in limbo and asks,
///   before the enemy enters play, since *"An enemy's spawn instruction
///   resolves as the enemy enters play"*. [`resume_spawn_choice`] spawns it.
///
/// Who it engages once it has a location is [`SpawnEngagement`]'s.
///
/// # Stats
///
/// The enemy's printed stats come from its `CardKind::Enemy` metadata. A
/// missing health is 1, and a per-investigator health is multiplied by the
/// number of investigators in the game.
///
/// # Rejections
///
/// Both leave `state` and `events` unchanged: an instruction that is
/// [`SpawnLocation::Unrepresented`], and an uninstructed enemy whose drawer has
/// no location (state corruption, not the "no legal location" case).
///
/// The first is a hard stop, not a skip. `apply_via` restores the pristine
/// state on `Rejected`, so the *same* answer re-rejects: the draw, with the
/// offending card still on top of the encounter deck, or with
/// [`interactive_acknowledge`](GameState::interactive_acknowledge) on, the
/// drawn card's "Resolve". Five corpus enemies are consequently undrawable:
/// Thrall 02086, Lupine Thrall 02095, Emergent Monstrosity 02183, Crazed
/// Shoggoth 02295 and Interstellar Traveler 02329, one distinct clause each
/// (TODO(#1794): model them). No shipped scenario seeds any of them. Discarding
/// such an enemy under the "no legal location" rule instead would apply a rule
/// with an observable effect on the encounter deck because *we* cannot read the
/// card.
fn spawn_enemy(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: CardCode,
    metadata: &CardMetadata,
    owner: Owner,
) -> EngineOutcome {
    let CardKind::Enemy { spawn, prey, .. } = &metadata.kind else {
        return EngineOutcome::Rejected {
            reason: format!("spawn_enemy: card {code} is not an enemy").into(),
        };
    };
    let Some(Spawn { location }) = spawn else {
        // The drawer is named outright, so two investigators at their location
        // do not tie. TODO(#653): an aloof enemy spawns unengaged instead.
        let Some(here) = cx
            .state
            .investigators
            .get(&investigator)
            .and_then(|inv| inv.current_location)
        else {
            return EngineOutcome::Rejected {
                reason: format!(
                    "spawn_enemy: drawing investigator has no location \
                     (investigator {investigator:?})",
                )
                .into(),
            };
        };
        return spawn_enemy_engaging(
            cx,
            code,
            metadata,
            here,
            owner,
            SpawnEngagement::Outright(investigator),
        );
    };
    let candidates = match spawn_candidates(cx, investigator, location, *prey, owner) {
        Ok(candidates) => candidates,
        Err(clause) => {
            // TODO(#1794): model the remaining clauses.
            return EngineOutcome::Rejected {
                reason: format!(
                    "card {code} prints spawn instruction {clause:?}, which is not supported yet",
                )
                .into(),
            };
        }
    };
    match candidates.len() {
        // Flesh-Eater 01118's ruling (<https://arkhamdb.com/card/01118>):
        // *"place that enemy card into the encounter discard pile without any
        // further effects."*
        0 => {
            board::discard_drawn_card(cx, code, owner, drawn_from(owner));
            EngineOutcome::Done
        }
        1 => {
            let site = candidates
                .get(0)
                .expect("spawn_enemy: a list of one candidate has a first");
            spawn_enemy_at_site(cx, code, metadata, owner, site)
        }
        _ => {
            cx.state
                .continuations
                .push(SpawnChoiceFrame::new(code, owner, candidates));
            EngineOutcome::Done
        }
    }
}

/// Where the instruction `location` lets an enemy with `prey`, drawn by
/// `spawner` and owned by `owner`, spawn. `Err` with the printed clause for one
/// that isn't modelled.
///
/// The enemy itself is in limbo, so it counts at no location.
fn spawn_candidates<'a>(
    cx: &Cx,
    spawner: InvestigatorId,
    location: &'a SpawnLocation,
    prey: Prey,
    owner: Owner,
) -> Result<SpawnCandidates, &'a str> {
    let state = &*cx.state;
    let locations = |legal: &dyn Fn(&Location) -> bool| SpawnCandidates::Locations {
        spawner,
        locations: state
            .locations
            .values()
            .filter(|loc| legal(loc))
            .map(|loc| loc.id)
            .collect(),
    };
    Ok(match location {
        SpawnLocation::Named(name) => locations(&|loc| loc.name == *name),
        SpawnLocation::AnyEmptyLocation => locations(&|loc| is_empty_location(state, loc.id)),
        SpawnLocation::EngagedWithPrey => {
            // Everyone on the map, however far: `glossary/Prey.md` ranks by
            // distance only an enemy that is moving.
            let on_the_map: Vec<InvestigatorId> = cursor::player_order(state)
                .into_iter()
                .filter(|id| {
                    state.investigators[id].current_location.is_some()
                        && engagement::pursues(prey, owner, *id)
                })
                .collect();
            SpawnCandidates::Investigators(
                match hunters::resolve_prey(state, cx.cards, prey, &on_the_map) {
                    PreyResolution::None => Vec::new(),
                    PreyResolution::One(target) => vec![target],
                    PreyResolution::Tie(tied) => tied,
                },
            )
        }
        SpawnLocation::Unrepresented(clause) => return Err(clause),
    })
}

/// Whether `location` is empty. `glossary/Empty_Location.md`: *"An empty
/// location is a location with no enemies or investigators at it."*
///
/// An engaged enemy counts: `glossary/Enemy_Engagement.md`, *"Each enemy in an
/// investigator's threat area is considered to be at the same location as that
/// investigator"*.
fn is_empty_location(state: &GameState, location: LocationId) -> bool {
    let here = Some(location);
    !state.enemies.values().any(|e| e.current_location == here)
        && !state
            .investigators
            .values()
            .any(|inv| inv.current_location == here)
}

/// What a [`SpawnChoiceFrame`] asks: where the enemy it holds spawns, on the
/// map, or with which investigator, on their cards. It names the enemy, which
/// isn't on the board yet. One of the [prompt table](prompt::request)'s
/// helpers.
pub(super) fn spawn_choice_request(
    state: &GameState,
    cards: &CardRegistry,
    frame: &SpawnChoiceFrame,
) -> InputRequest {
    let enemy = frame.card.as_ref().map_or_else(
        || "the enemy".to_owned(),
        |code| choice::card_name(cards, code),
    );
    match &frame.candidates {
        SpawnCandidates::Locations { locations, .. } => InputRequest::pick_single(
            format!("Choose where {enemy} spawns."),
            choice::candidate_options(state, cards, locations, |id| OptionTarget::Location(*id)),
        ),
        SpawnCandidates::Investigators(tied) => InputRequest::pick_single(
            format!("The lead investigator chooses whom {enemy} spawns engaged with."),
            choice::candidate_options(state, cards, tied, |id| {
                state.investigators[id].card_anchor()
            }),
        ),
    }
}

/// Answer a [`SpawnChoiceFrame`]: spawn the enemy it holds at the location, or
/// engaged with the investigator, picked. An invalid pick rejects and keeps the
/// frame.
pub(super) fn resume_spawn_choice(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    step_owned(cx, |cx, frame| {
        resume_spawn_choice_owned(cx, frame, response)
    })
}

/// [`resume_spawn_choice`] on the frame it was handed (ADR 0025).
fn resume_spawn_choice_owned(
    cx: &mut Cx,
    frame: SpawnChoiceFrame,
    response: &InputResponse,
) -> Step<SpawnChoiceFrame> {
    let InputResponse::PickSingle(OptionId(i)) = response else {
        let reason = format!(
            "ResolveInput: a spawn choice expects InputResponse::PickSingle, got {response:?}"
        );
        return Step::Reject(frame, reason.into());
    };
    let Some(site) = frame.candidates.get(*i as usize) else {
        let reason = format!(
            "ResolveInput: spawn choice option {i} out of range (0..{})",
            frame.candidates.len()
        );
        return Step::Reject(frame, reason.into());
    };
    let SpawnChoiceFrame { card, owner, .. } = frame;
    // Only elimination takes the card off the frame, and nobody is eliminated
    // while this prompt is outstanding: every other input is refused.
    let code = card.expect("resume_spawn_choice: the frame holds the card while it asks");
    let metadata = cx
        .cards
        .metadata_for(&code)
        .expect("resume_spawn_choice: the card's metadata was read when the frame was pushed");
    Step::Done(spawn_enemy_at_site(cx, code, metadata, owner, site))
}

/// Spawn an enemy at the one candidate its instruction left, or its spawner
/// picked: at a location, engaging by prey whoever is there, or at an
/// investigator's location, engaged with them.
fn spawn_enemy_at_site(
    cx: &mut Cx,
    code: CardCode,
    metadata: &CardMetadata,
    owner: Owner,
    site: SpawnSite,
) -> EngineOutcome {
    let (location, engages) = match site {
        SpawnSite::Location(location) => (location, SpawnEngagement::Prey),
        SpawnSite::EngagedWith(investigator) => (
            cx.state.investigators[&investigator]
                .current_location
                .expect("spawn_enemy_at_site: a prey candidate is on the map"),
            SpawnEngagement::Outright(investigator),
        ),
    };
    spawn_enemy_engaging(cx, code, metadata, location, owner, engages)
}

/// How a spawning enemy finds the investigator it engages.
#[derive(Clone, Copy)]
enum SpawnEngagement {
    /// This investigator, whoever else is there: the drawer of an enemy with
    /// no Spawn instruction, or the prey of one that spawns *"Engaged with
    /// Prey"*.
    Outright(InvestigatorId),
    /// The engagement rule among the investigators at its location, narrowed
    /// by its prey: an enemy spawned *at* a location.
    ///
    /// `glossary/Enemy_Engagement.md`: *"If there are multiple investigators at
    /// the same location as a ready unengaged enemy, follow the enemy's prey
    /// instructions to determine which investigator is engaged."* A tie is the
    /// lead's, on an [`EngagementTie`](crate::state::Continuation::EngagementTie)
    /// frame, with the enemy already in play.
    Prey,
}

/// The deck a drawn card of `owner`'s came from, named as the `from` of its
/// [`Event::CardDiscarded`] once it is disposed of: a card resolving in limbo
/// is in no zone of its own (GLOSSARY **Limbo**), so the event names where it
/// was drawn from. The encounter deck for its own cards, and the bearer's deck
/// for a drawn weakness.
fn drawn_from(owner: Owner) -> Zone {
    match owner {
        Owner::Investigator(_) => Zone::Deck,
        Owner::EncounterDeck | Owner::Scenario => Zone::EncounterDeck,
    }
}

/// Mint an enemy from `metadata` at an explicit `location_id`, resolving
/// engagement-on-spawn (prey). The reusable spawn core: [`spawn_enemy`]
/// supplies a location from the card's own spawn rule;
/// [`put_set_aside_card_into_play`](super::set_aside::put_set_aside_card_into_play)
/// supplies a location named by the bringing effect (The Gathering's Act-2
/// reverse spawns the Ghoul Priest in the Hallway). The engagement
/// candidates come from `location_id` itself.
///
/// `owner` is the enemy's [`Owner`], stated by the caller: the encounter deck
/// for an enemy drawn from it, and whichever owner a set-aside enemy has.
pub(super) fn spawn_enemy_at(
    cx: &mut Cx,
    code: CardCode,
    metadata: &CardMetadata,
    location_id: LocationId,
    owner: Owner,
) -> EngineOutcome {
    spawn_enemy_engaging(
        cx,
        code,
        metadata,
        location_id,
        owner,
        SpawnEngagement::Prey,
    )
}

/// Mint an enemy from `metadata` at `location_id` and engage it as
/// `engages` says: with an investigator named outright, or by prey among the
/// investigators there. The body of [`spawn_enemy`] and [`spawn_enemy_at`], and
/// so the one place an enemy entering play is announced
/// ([`TimingEvent::EnemyEnteredPlay`]).
fn spawn_enemy_engaging(
    cx: &mut Cx,
    code: CardCode,
    metadata: &CardMetadata,
    location_id: LocationId,
    owner: Owner,
    engages: SpawnEngagement,
) -> EngineOutcome {
    // Mint and place. The enemy is inserted unengaged; the engagement
    // below goes through `engagement::engage`, so the `EnemyEngaged` event
    // always pairs with the mutation. Only an enemy card reaches here, and a
    // rejection rolls the minted id back with the rest of the state.
    let enemy_id = cx.state.enemy_ids.mint();
    let count = cursor::investigator_count(cx.state);
    let Some(enemy) = Enemy::from_metadata(enemy_id, metadata, Some(location_id), owner, count)
    else {
        return EngineOutcome::Rejected {
            reason: format!("spawn_enemy_at: card {code} is not an enemy").into(),
        };
    };
    let prey = enemy.prey;
    cx.state.enemies.insert(enemy_id, enemy);

    // Resolve engagement-on-spawn. An investigator named outright is engaged.
    // Otherwise the co-located set is narrowed by the enemy's `prey`; with `Prey::Default` a
    // 2+ set ties and suspends for the lead's `PickSingle`.
    let resolution = match engages {
        SpawnEngagement::Outright(target) => PreyResolution::One(target),
        SpawnEngagement::Prey => {
            let candidates = engagement::candidates(cx.state, enemy_id);
            hunters::resolve_prey(cx.state, cx.cards, prey, &candidates)
        }
    };
    // The spawn is logged before the engagement or the engagement tie that
    // follows it.
    let engaged_with = match &resolution {
        PreyResolution::One(target) => Some(*target),
        PreyResolution::None | PreyResolution::Tie(_) => None,
    };
    cx.events.push(Event::EnemySpawned {
        enemy: enemy_id,
        code,
        location: location_id,
        engaged_with,
    });
    if let PreyResolution::One(target) = resolution {
        engagement::engage(cx, enemy_id, target);
    }
    // Queued beneath a tied engagement, so the lead settles whom the enemy
    // engages before its own "after … enters play" abilities resolve.
    emit::queue_event(cx, &TimingEvent::EnemyEnteredPlay { enemy: enemy_id });
    if let PreyResolution::Tie(tied) = resolution {
        // The surge/chain state lives on the drawer's `PlayerDraw` frame
        // beneath; this frame holds only the engagement pick. Its resume
        // engages + pops, and the loop continues the chain through the
        // exposed `PlayerDraw`. Pushed and returned from: the `drive` loop
        // surfaces it, so a native whose exit spawned the enemy just
        // returns and the prompt follows it.
        engagement::push_engagement_ties(cx, vec![TiedEngagement::new(enemy_id, tied)]);
    }
    EngineOutcome::Done
}

/// Fisher-Yates shuffle of the shared encounter deck using the
/// shared deterministic RNG. Every shuffle of it goes through here.
///
/// Emits [`Event::EncounterDeckShuffled`] iff the deck had at least
/// 2 cards (a 0- or 1-card deck has nothing to permute).
pub(crate) fn shuffle_encounter_deck(cx: &mut Cx) {
    if cx
        .state
        .rng
        .shuffle(cx.state.encounter_deck.make_contiguous())
    {
        cx.events.push(Event::EncounterDeckShuffled);
    }
}

/// Drain `state.encounter_discard` into `state.encounter_deck` and
/// shuffle the resulting deck. Called by `draw_encounter_top` when the
/// deck runs empty, and by card effects that "Shuffle the encounter discard
/// pile into the encounter deck." (agenda 01106's reverse).
///
/// Nothing is logged for the shuffle: it replays from the seeded RNG.
pub(crate) fn reshuffle_encounter_discard(cx: &mut Cx) {
    cx.state
        .encounter_deck
        .extend(cx.state.encounter_discard.drain(..));
    shuffle_encounter_deck(cx);
}

/// Draw the top card of the encounter deck, transparently reshuffling
/// the discard back in if the deck is empty.
///
/// Returns `Some(code)` when a card was available (either from the
/// deck directly or after the reshuffle). Returns `None` when both
/// the deck and the discard are empty, a state no rule defines: the
/// Rules Reference covers only the empty deck ("shuffle the encounter
/// discard pile back into the encounter deck"). Callers therefore
/// reject it, treat it as malformed scenario data, or draw nothing; each
/// documents which.
pub(crate) fn draw_encounter_top(cx: &mut Cx) -> Option<CardCode> {
    if cx.state.encounter_deck.is_empty() {
        if cx.state.encounter_discard.is_empty() {
            return None;
        }
        reshuffle_encounter_discard(cx);
    }
    take_encounter_top(cx)
}

/// Take the top card of the encounter deck, or `None` if the deck is empty.
/// A card-local native reaches it as
/// [`NativeCx::take_encounter_top`](crate::engine::NativeCx::take_encounter_top).
///
/// Unlike the encounter draw (`draw_encounter_top`), this never reshuffles the discard into an
/// empty deck: a deck search (Rise of the Ghouls 01106) discards what it takes,
/// and a reshuffle would feed those discards back into the search. The caller
/// owns the card it takes and must put it somewhere, as
/// [`discard_drawn_card`](crate::engine::board::discard_drawn_card)
/// does for a miss.
pub(crate) fn take_encounter_top(cx: &mut Cx) -> Option<CardCode> {
    cx.state.encounter_deck.pop_front()
}

/// What the topmost
/// [`Continuation::EncounterDraw`](crate::state::Continuation::EncounterDraw)
/// frame asks of its current drawer (`remaining[0]`): a binary
/// [`Confirm`](InputResponse::Confirm) (the draw carries no choice). The text
/// doesn't name the drawer, who answers it under their own name. One of the
/// [prompt table](prompt::request)'s helpers.
pub(super) fn encounter_draw_request() -> InputRequest {
    // Anchored to the encounter deck, which is what distinguishes this prompt
    // from the cosmetic skill-test acknowledge on the wire — both are
    // option-less `Confirm`s otherwise (ADR 0011).
    InputRequest::confirm("Draw an encounter card.").at(OptionTarget::EncounterDeck)
}

/// Resume the Mythos step-1.4 encounter-draw loop, driving the topmost
/// [`Continuation::EncounterDraw`](crate::state::Continuation::EncounterDraw) frame.
///
/// The acting drawer is the frame's `remaining[0]` (Rules Reference p.24
/// player order) — the response is a binary [`Confirm`](InputResponse::Confirm)
/// (the draw carries no choice). On `Confirm`, pushes a fresh
/// [`PlayerDraw`](crate::state::Continuation::PlayerDraw) frame *above* the loop frame for that
/// drawer's surge chain and returns [`EngineOutcome::Done`]; the `drive` loop's
/// `PlayerDraw` arm then draws the first card. The chain may suspend on a
/// mid-chain spawn choice or engagement tie (a frame above the `PlayerDraw`),
/// resumed by [`resume_spawn_choice`] or
/// [`resume_engagement_tie`](super::engagement::resume_engagement_tie). When
/// the chain ends, the `PlayerDraw` frame pops and [`advance_encounter_draw`]
/// re-prompts the next drawer, or — when drained — pops the loop frame and opens
/// the post-1.4 `MythosAfterDraws` window. Rejections leave state untouched.
pub(super) fn resume_encounter_draw(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    let drawer = cx
        .state
        .continuations
        .top_expect::<EncounterDrawFrame>()
        .remaining[0];
    if !matches!(response, InputResponse::Confirm) {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: Mythos encounter draw expects InputResponse::Confirm, got {response:?}",
            )
            .into(),
        };
    }
    // Push a fresh per-drawer surge-chain frame above the loop frame and let the
    // `drive` loop's `PlayerDraw` arm draw the first card (chain_count == 0).
    // Surge recursion and the loop advance happen on that frame, not here.
    cx.state.continuations.push(PlayerDrawFrame {
        investigator: drawer,
        chain_count: 0,
        surge_pending: false,
    });
    EngineOutcome::Done
}

/// Drive one step of the topmost
/// [`Continuation::PlayerDraw`](crate::state::Continuation::PlayerDraw) frame
/// (the `drive` loop's `PlayerDraw` arm). The frame owns one drawer's Mythos
/// surge chain:
///
/// - On the first step (`chain_count == 0`) or when the last-drawn card surged
///   (`surge_pending`), draw the next card via [`draw_encounter_card_into_frame`]
///   — which bumps `chain_count`, enforces [`MAX_SURGE_CHAIN`], records
///   `surge_pending` for the next step, and pushes the card's disposition + Revelation frames for the loop to resolve. The
///   [`EncounterCard`](crate::state::Continuation::EncounterCard) disposal re-exposes this
///   `PlayerDraw` frame, so the chain continues here.
/// - Otherwise (resumed, no pending surge) the chain is over: spend this frame
///   and [`advance_encounter_draw`] moves the loop to the next drawer / opens the
///   post-1.4 window.
///
/// Never awaits input itself (mirrors
/// [`Continuation::EncounterCard`](crate::state::Continuation::EncounterCard));
/// a draw may suspend on a spawn choice or an engagement tie, or reject —
/// propagated to the caller.
pub(super) fn drive_player_draw(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_player_draw_owned)
}

/// [`drive_player_draw`] on the frame it was handed (ADR 0025).
fn drive_player_draw_owned(cx: &mut Cx, frame: PlayerDrawFrame) -> Step<PlayerDrawFrame> {
    if frame.chain_count == 0 || frame.surge_pending {
        draw_encounter_card_into_frame(cx, frame)
    } else {
        // Chain over: the drawer's PlayerDraw frame is spent; advance the loop.
        Step::Done(advance_encounter_draw(cx))
    }
}

/// Draw one card into an
/// [`Continuation::EncounterCard`](crate::state::Continuation::EncounterCard)
/// frame for the global `drive` loop to resolve. The shared per-card prelude of
/// the Mythos surge chain: enforce [`MAX_SURGE_CHAIN`] on the drawer's
/// [`Continuation::PlayerDraw`](crate::state::Continuation::PlayerDraw)
/// frame, [`draw_encounter_top`], bump the frame's `chain_count`, record the
/// drawn card's `surge` bit on it (so the next [`drive_player_draw`] step
/// knows whether to draw again), then push the card's disposition +
/// Revelation frames via [`resolve_encounter_card`] and keep the frame beneath
/// them. An empty deck and discard on the chain's first card is a
/// [`Step::Reject`], with the frame put back as it was found; past the first
/// card, it panics as malformed scenario data.
///
/// Called only by [`drive_player_draw`] — the first draw and every surge
/// re-draw of a drawer's chain (including after a mid-chain spawn choice or
/// engagement tie resolves and the `PlayerDraw` frame is re-exposed).
///
/// # Rejects after the draw
///
/// An unknown card code, or a card type no encounter deck holds, rejects only
/// after the card has left the deck, so it is a
/// [`Step::Done`]`(Rejected)` that spends the frame rather than a
/// [`Step::Reject`] (ADR 0025). `apply_via` restores the pre-apply snapshot
/// (deck, discard, RNG, the stack) on `Rejected`, so the drawn card returns to
/// `encounter_deck` and the frame to the stack.
fn draw_encounter_card_into_frame(
    cx: &mut Cx,
    mut frame: PlayerDrawFrame,
) -> Step<PlayerDrawFrame> {
    let reg = cx.cards;
    let investigator = frame.investigator;

    // Cap-check the chain position this draw takes. The bump itself waits
    // until the draw succeeds, so an empty deck rejects with the frame as found.
    let chain_count = frame.chain_count + 1;
    if chain_count > MAX_SURGE_CHAIN {
        unreachable!(
            "Mythos draw chain exceeded MAX_SURGE_CHAIN ({}) for \
             investigator {:?}. Indicates either an infinite reshuffle \
             loop (Rules Reference p.18: treachery discard precedes surge \
             re-draw, so a surging treachery in a too-small deck cycles \
             via the p.10 reshuffle path) or a malformed scenario encounter \
             deck. Real scenarios don't surge >{} cards in one chain.",
            MAX_SURGE_CHAIN, investigator, MAX_SURGE_CHAIN,
        );
    }

    // Step 1: Draw the card from the encounter deck.
    let Some(code) = draw_encounter_top(cx) else {
        if frame.chain_count == 0 {
            return Step::Reject(
                frame,
                "DrawEncounterCard: encounter deck and discard both empty".into(),
            );
        }
        unreachable!(
            "Mythos draw chain hit empty encounter deck AND empty discard for \
             investigator {:?} at chain position {}. Two independent mechanisms \
             can reach this: (a) a small encounter deck of only surging \
             treacheries can loop infinitely via the Rules Reference p.18/p.10 \
             cycle (treachery discard precedes surge re-draw, so the \
             just-discarded card gets reshuffled and re-drawn) — caught earlier \
             by MAX_SURGE_CHAIN; (b) a small encounter deck of only surging \
             enemies exhausts the encounter universe within one chain (enemies \
             spawn to play, not discard, so the p.10 reshuffle has nothing to \
             pull). Both are scenario-data malformation, not legitimate play.",
            investigator, chain_count,
        );
    };

    frame.chain_count = chain_count;

    let Some(metadata) = reg.metadata_for(&code) else {
        return Step::Done(EngineOutcome::Rejected {
            reason: format!("DrawEncounterCard: unknown card code: {code:?}").into(),
        });
    };

    // Record this card's `surge` bit on the PlayerDraw frame: the next
    // `drive_player_draw` step reads it to decide whether to draw again (surge)
    // or end the chain.
    frame.surge_pending = metadata.surge();

    // Step 2 is "Check for the peril keyword on the drawn card."
    // TODO(#139): while a peril card resolves, the other investigators cannot
    // play cards, trigger abilities, or commit to the drawer's skill tests.

    // Step 3 + 4: Push the disposition + Revelation frames; the `drive` loop
    // resolves them, then disposes of the card and re-exposes the frame kept
    // beneath them.
    match resolve_encounter_card(cx, investigator, code, metadata, Owner::EncounterDeck) {
        EngineOutcome::Done => Step::Keep(frame),
        outcome => Step::Done(outcome),
    }
}

/// Advance the encounter-draw loop after a completed chain: drop the just-finished
/// drawer from the topmost
/// [`Continuation::EncounterDraw`](crate::state::Continuation::EncounterDraw)
/// frame, then skip any
/// now-eliminated investigators (an encounter card may have eliminated a later
/// drawer — Rules Reference p.10: eliminated investigators do not draw,
/// mirroring `next_in_player_order`'s skip). When a drawer remains,
/// re-prompt them ([`EngineOutcome::AwaitingInput`]); when the queue drains, pop
/// the frame and open the post-1.4 `MythosAfterDraws` window. Called only after
/// a chain completes, with the just-popped drawer's `PlayerDraw` frame already
/// gone and the `EncounterDraw` frame topmost.
pub(super) fn advance_encounter_draw(cx: &mut Cx) -> EngineOutcome {
    // The finished drawer's `PlayerDraw` frame has just been popped, so the
    // `EncounterDraw` loop frame is on top. Pull the queue out to advance it
    // without aliasing `state.investigators`.
    let mut queue = mem::take(
        &mut cx
            .state
            .continuations
            .top_mut::<EncounterDrawFrame>()
            .remaining,
    );
    queue.remove(0); // drop the finished drawer
    while let Some(&next) = queue.first() {
        if cx
            .state
            .investigators
            .get(&next)
            .is_some_and(|inv| inv.status == Status::Active)
        {
            break;
        }
        queue.remove(0); // skip a now-eliminated investigator (RR p.10)
    }
    if queue.is_empty() {
        cx.state.continuations.pop_expect::<EncounterDrawFrame>(); // the drained frame, on top
        let outcome = reaction_windows::open_fast_window(
            cx,
            FastWindowKind::Phase(PhaseStep::MythosAfterDraws),
        );
        debug_assert_eq!(
            outcome,
            EngineOutcome::Done,
            "open_fast_window(MythosAfterDraws) unexpectedly suspended; this window has no suspending continuation",
        );
        EngineOutcome::Done
    } else {
        // Write the advanced queue back and prompt the next drawer. The surge
        // budget is per-`PlayerDraw` frame (a fresh frame is pushed on the next
        // drawer's Confirm), so there is nothing to reset here.
        cx.state
            .continuations
            .top_mut::<EncounterDrawFrame>()
            .remaining = queue;
        prompt::suspend(cx.state, cx.cards)
    }
}

/// Take the [`Continuation::EncounterCard`](crate::state::Continuation::EncounterCard)
/// frame on top, owned (ADR 0025), and dispose of its card per its
/// [`EncounterDisposition`]; the frame is spent. Returns
/// [`EngineOutcome::Done`] unless an enemy spawn suspends / rejects (propagated
/// immediately).
///
/// Disposal:
///
/// - `Discard` (treachery, Rules Reference p.18 default): a one-shot treachery
///   is discarded to its owner's discard pile — the encounter discard, or a
///   drawn weakness's bearer's — emitting [`Event::CardDiscarded`]
///   `from` the deck it was drawn from; a **persistent** treachery (one
///   carrying a non-`Revelation` ability) placed itself during its Revelation
///   and owns its own disposition, so it is skipped. Persistence is re-derived
///   from the registry by card code — the frame stays payload-minimal.
/// - `Spawn` (enemy, `glossary/Spawn.md`): re-derive the enemy metadata from the
///   registry and [`spawn_enemy`] as its instruction says, owned by the
///   frame's owner. The spawn may push a spawn choice, which takes the card
///   over, or an engagement tie; the `drive` loop surfaces either from the
///   top. It may reject, which is returned immediately. It may also return
///   `Done` *without* minting an enemy, when no location in play is legal and
///   the card is discarded. The frame is spent in every case.
///
/// A frame whose card elimination has taken (a drawn weakness whose bearer was
/// defeated mid-resolution,
/// [`Continuation::take_limbo_cards`](crate::state::Continuation::take_limbo_cards))
/// is dropped with nothing disposed of: the card is already removed from the
/// game.
///
/// After disposal the frame is gone and the loop re-dispatches whatever is
/// beneath: a [`PlayerDraw`](crate::state::Continuation::PlayerDraw) frame (Mythos chain →
/// `drive_player_draw` continues / ends it), or nothing / another frame
/// (a card effect's draw → done). One frame is disposed of per pass of the
/// `drive` loop; a further stacked `EncounterCard` frame is the next pass's.
///
/// Called from the `drive` loop's
/// [`Continuation::EncounterCard`](crate::state::Continuation::EncounterCard)
/// arm once a Revelation's whole sub-resolution completes and the frame is top
/// again.
pub(super) fn dispose_encounter_card(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, dispose_encounter_card_owned)
}

/// [`dispose_encounter_card`] on the frame it was handed (ADR 0025).
fn dispose_encounter_card_owned(
    cx: &mut Cx,
    frame: EncounterCardFrame,
) -> Step<EncounterCardFrame> {
    let EncounterCardFrame {
        card,
        owner,
        disposition,
        revelation_resolved,
    } = frame;
    // Elimination took a bearer's weakness off the frame and removed it
    // from the game (ADR 0002): there is nothing left to dispose of.
    let Some(card) = card else {
        return Step::Done(EngineOutcome::Done);
    };

    match disposition {
        EncounterDisposition::Discard => {
            // A persistent treachery placed itself during its Revelation.
            // One whose Revelation was cancelled (Ward of Protection 01065)
            // placed nothing, so it is discarded like any other —
            // `glossary/Cancel.md`: *"If the effects of a treachery card
            // are canceled, the card is still regarded as having been
            // drawn, and it is still placed in the encounter discard
            // pile."*
            let placed_itself = revelation_resolved
                && cx
                    .cards
                    .abilities_for(&card)
                    .is_some_and(treachery_is_persistent);
            if !placed_itself {
                board::discard_drawn_card(cx, card, owner, drawn_from(owner));
            }
            Step::Done(EngineOutcome::Done)
        }
        EncounterDisposition::Spawn { investigator } => {
            let Some(metadata) = cx.cards.metadata_for(&card) else {
                let reason = format!("encounter enemy disposal: no metadata for card {card:?}");
                let frame = EncounterCardFrame {
                    card: Some(card),
                    owner,
                    disposition,
                    revelation_resolved,
                };
                return Step::Reject(frame, reason.into());
            };
            // A spawn choice or an engagement tie pushes its frame and returns
            // `Done`, and the `drive` loop surfaces it from the top. Mid-Mythos
            // it sits above the drawer's `PlayerDraw`, which continues the
            // chain once the frame pops after the pick.
            // A reject propagates.
            Step::Done(spawn_enemy(cx, investigator, card, metadata, owner))
        }
    }
}

#[cfg(test)]
mod tests;

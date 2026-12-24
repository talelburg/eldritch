//! Drawing and resolving encounter cards, surge included, and the Mythos
//! encounter-draw loop.

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, CardType, Prey, Spawn, SpawnLocation};
use card_dsl::dsl::{Ability, Effect, Trigger};

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::board;
use crate::engine::dispatch::emit::{self, TimingEvent};
use crate::engine::dispatch::hunters::PreyResolution;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{choice, cursor, engagement, hunters, reaction_windows};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{
    AcknowledgeDrawFrame, EncounterCardFrame, EncounterCardStep, EncounterDisposition,
    EncounterDrawFrame, EncounterDrawStep, Enemy, FastWindowKind, GameState, InvestigatorId,
    Location, LocationId, Owner, PhaseStep, SpawnCandidates, SpawnChoiceFrame, SpawnSite, Status,
    TiedEngagement, Zone,
};

/// Hard cap on a chain of surges, however it started. It exists purely to
/// guarantee termination on malformed encounter decks: a deck of nothing but
/// surging treacheries never runs out, since each is discarded before the
/// next draw reshuffles the discard. `unreachable!`-class — never reached in
/// legitimate play.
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

/// Resolve an encounter card already drawn: `code`, drawn by `investigator`, is
/// revealed and goes on an
/// [`EncounterCard`](crate::state::Continuation::EncounterCard) frame. The one
/// way any encounter card resolves: the Mythos draw's, a card effect's (Drawn
/// to the Flame 01064, agenda 01106's reverse, both through [`NativeCx`]), a
/// drawn weakness's (`cards::waiting_weaknesses`) and a surge's.
///
/// Emits [`Event::CardRevealed`], pushes the frame (a treachery's disposition
/// is `Discard`, an enemy's `Spawn`), then announces the draw,
/// [`TimingEvent::EncounterCardDrawn`], in tail position (ADR 0003). The
/// revelation is that condition's resolve step ([`resolve_revelation`]), so a
/// `when` ability can cancel it (Ward of Protection 01065). The frame beneath
/// the condition is reached again once the sequence has drained, and disposes
/// of the card and then reads its surge ([`drive_encounter_card`]). Any other
/// card type rejects.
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
/// two.
///
/// **Mid-resolution caveat:** [`Event::CardRevealed`] emits before Revelation
/// resolves (Before-timing reactions need that ordering). The apply loop's
/// `events.clear()` on Rejected still wipes the
/// event stream on rejection.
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
///
/// [`NativeCx`]: crate::engine::NativeCx
pub(crate) fn resolve_encounter_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: CardCode,
    metadata: &CardMetadata,
    owner: Owner,
) -> EngineOutcome {
    resolve_card_in_chain(cx, investigator, code, metadata, owner, SurgeChain::START)
}

/// Where a drawn card stands in its chain of surges.
struct SurgeChain {
    /// How many cards the chain has drawn, this one included.
    length: usize,
    /// The card whose surge drew this one.
    previous: Option<CardCode>,
}

impl SurgeChain {
    /// A card no surge drew.
    const START: Self = Self {
        length: 1,
        previous: None,
    };
}

/// [`resolve_encounter_card`] for a card at `chain`'s place in its chain.
fn resolve_card_in_chain(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: CardCode,
    metadata: &CardMetadata,
    owner: Owner,
    chain: SurgeChain,
) -> EngineOutcome {
    let card_type = metadata.card_type();
    let disposition = match card_type {
        CardType::Treachery => EncounterDisposition::Discard,
        CardType::Enemy => EncounterDisposition::Spawn,
        other => {
            return EngineOutcome::Rejected {
                reason: format!(
                    "resolve_encounter_card: invalid encounter card type {other:?}; \
                     encounter decks contain only treachery and enemy cards",
                )
                .into(),
            };
        }
    };

    // `Appendix_II_Timing_and_Gameplay.md` step 1.4: *"2. Check for the peril
    // keyword on the drawn card."*
    // TODO(#139): while a peril card resolves, the other investigators cannot
    // play cards, trigger abilities, or commit to the drawer's skill tests.
    // Read from this frame, which names the card and its drawer for as long as
    // the card resolves.

    // Emitted BEFORE the Revelation resolves — see the mid-resolution caveat on
    // `resolve_encounter_card`.
    cx.events.push(Event::CardRevealed {
        investigator,
        code: code.clone(),
        card_type,
    });
    // Pushed BEFORE the draw condition whose resolve step is the Revelation, so
    // the card is disposed of once the condition's whole sequence completes —
    // even if the Revelation suspends into a skill test or a choice, and even
    // if a `when` ability cancelled it. A mid-Revelation `Rejected` is rolled
    // back by the apply loop's transactional snapshot, this frame included.
    cx.state.continuations.push(EncounterCardFrame {
        investigator,
        card: code.clone(),
        owner,
        disposition,
        step: EncounterCardStep::InLimbo,
        revelation_resolved: false,
        surges: metadata.surge(),
        chain_length: chain.length,
        previous: chain.previous,
    });
    emit::queue_event(cx, &TimingEvent::EncounterCardDrawn { investigator, code });
    if cx.state.interactive_acknowledge {
        cx.state
            .continuations
            .push(AcknowledgeDrawFrame { investigator });
    }
    EngineOutcome::Done
}

/// Have `investigator` draw the top card of the encounter deck at `chain`'s
/// place in its chain, and push its resolution: the draw of the Mythos phase
/// and of a surge.
///
/// With the encounter deck and its discard both empty, a state no rule defines,
/// nothing is drawn and nothing is pushed.
///
/// An unknown card code, or a card type no encounter deck holds, rejects only
/// after the card has left the deck. `apply_via` restores the pre-apply
/// snapshot (deck, discard, RNG, the stack) on `Rejected`, so the drawn card
/// returns to `encounter_deck`.
fn draw_encounter_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    chain: SurgeChain,
) -> EngineOutcome {
    match draw_encounter_top(cx) {
        Some(code) => resolve_deck_card_in_chain(cx, investigator, code, chain),
        None => EngineOutcome::Done,
    }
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
    resolve_deck_card_in_chain(cx, investigator, code, SurgeChain::START)
}

/// [`resolve_encounter_deck_card`] for a card at `chain`'s place in its chain.
fn resolve_deck_card_in_chain(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: CardCode,
    chain: SurgeChain,
) -> EngineOutcome {
    let Some(metadata) = cx.cards.metadata_for(&code) else {
        return EngineOutcome::Rejected {
            reason: format!("resolve_encounter_card: unknown card code: {code:?}").into(),
        };
    };
    resolve_card_in_chain(
        cx,
        investigator,
        code,
        metadata,
        Owner::EncounterDeck,
        chain,
    )
}

/// What an [`AcknowledgeDraw`](crate::state::Continuation::AcknowledgeDraw)
/// frame asks: a one-option `PickSingle` naming the drawn card and anchored to
/// it. The text doesn't name the drawer, who answers it under their own name.
/// One of the [prompt table](crate::engine::dispatch::prompt::request)'s
/// helpers.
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
    if frame.in_limbo().is_none() {
        return;
    }
    debug_assert_eq!(
        &frame.card, code,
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
/// isn't on the board yet. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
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
        // Pushed and returned from: the `drive` loop surfaces it, so a native
        // whose exit spawned the enemy just returns and the prompt follows it.
        // A drawn enemy's `EncounterCard` frame waits beneath to read its
        // surge.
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
/// discard pile back into the encounter deck"). Every caller then draws
/// nothing.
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
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
pub(super) fn encounter_draw_request() -> InputRequest {
    // Anchored to the encounter deck, which is what distinguishes this prompt
    // from the cosmetic skill-test acknowledge on the wire — both are
    // option-less `Confirm`s otherwise (ADR 0011).
    InputRequest::confirm("Draw an encounter card.").at(OptionTarget::EncounterDeck)
}

/// Resume the Mythos step-1.4 encounter-draw loop with its head drawer's
/// answer, a binary [`Confirm`](InputResponse::Confirm) (the draw carries no
/// choice): draw for them, and keep the loop's
/// [`EncounterDraw`](crate::state::Continuation::EncounterDraw) frame beneath
/// the drawn card at [`Drawing`](EncounterDrawStep::Drawing).
/// [`drive_encounter_draw`] moves on once the card, and every card its surge
/// draws, has resolved. Any other response rejects and leaves the state
/// untouched.
pub(super) fn resume_encounter_draw(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    step_owned(cx, |cx, frame| {
        resume_encounter_draw_owned(cx, frame, response)
    })
}

/// [`resume_encounter_draw`] on the frame it was handed (ADR 0025).
fn resume_encounter_draw_owned(
    cx: &mut Cx,
    mut frame: EncounterDrawFrame,
    response: &InputResponse,
) -> Step<EncounterDrawFrame> {
    if !matches!(response, InputResponse::Confirm) {
        let reason = format!(
            "ResolveInput: Mythos encounter draw expects InputResponse::Confirm, got {response:?}",
        );
        return Step::Reject(frame, reason.into());
    }
    frame.step = EncounterDrawStep::Drawing;
    match draw_encounter_card(cx, frame.remaining[0], SurgeChain::START) {
        EngineOutcome::Done => Step::Keep(frame),
        outcome => Step::Done(outcome),
    }
}

/// Move the encounter-draw loop on from its head drawer, whose draw has
/// resolved in full or drew nothing: skip any investigator eliminated
/// meanwhile, then ask the next one. With nobody left the frame is spent and
/// the post-1.4 `MythosAfterDraws` window opens.
///
/// `glossary/Elimination.md`: *"The only manner in which eliminated
/// investigators interact with the game is when establishing "per investigator"
/// values"*, so they do not draw.
pub(super) fn drive_encounter_draw(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_encounter_draw_owned)
}

/// [`drive_encounter_draw`] on the frame it was handed (ADR 0025).
fn drive_encounter_draw_owned(
    cx: &mut Cx,
    mut frame: EncounterDrawFrame,
) -> Step<EncounterDrawFrame> {
    frame.remaining.remove(0);
    frame.remaining.retain(|&id| is_active(cx.state, id));
    if !frame.remaining.is_empty() {
        frame.step = EncounterDrawStep::AwaitConfirm;
        return Step::Suspend(frame);
    }
    let outcome =
        reaction_windows::open_fast_window(cx, FastWindowKind::Phase(PhaseStep::MythosAfterDraws));
    debug_assert_eq!(
        outcome,
        EngineOutcome::Done,
        "open_fast_window(MythosAfterDraws) unexpectedly suspended; this window has no suspending continuation",
    );
    Step::Done(EngineOutcome::Done)
}

/// Whether `investigator` is still in the game.
fn is_active(state: &GameState, investigator: InvestigatorId) -> bool {
    state
        .investigators
        .get(&investigator)
        .is_some_and(|inv| inv.status == Status::Active)
}

/// Step the [`EncounterCard`](crate::state::Continuation::EncounterCard) frame
/// on top, owned (ADR 0025): dispose of its card, or, once that has settled,
/// read its surge.
///
/// Each step waits on what the one before pushed: the disposal on the draw
/// condition's whole sequence, and the surge on the spawn choice, engagement
/// tie and enters-play abilities of a spawned enemy. Inside a card's effect,
/// the consequences that wait for the whole effect (ADR 0021) wait past the
/// surge draw too, which is part of it.
pub(super) fn drive_encounter_card(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_encounter_card_owned)
}

/// [`drive_encounter_card`] on the frame it was handed (ADR 0025).
fn drive_encounter_card_owned(cx: &mut Cx, frame: EncounterCardFrame) -> Step<EncounterCardFrame> {
    match frame.step {
        EncounterCardStep::InLimbo => dispose_encounter_card(cx, frame),
        EncounterCardStep::ReadSurge => Step::Done(read_surge(cx, &frame)),
    }
}

/// Draw another card if `frame`'s card surges, in the spent frame's place on
/// the stack.
///
/// `glossary/Surge.md`: *"After drawing and resolving an encounter with the
/// surge keyword, an investigator must draw another card from the encounter
/// deck."* So the encounter deck, whichever deck the surging card came from.
/// Reading it is part of resolving the card, and whatever waits beneath for the
/// draw waits for the next card too.
///
/// An eliminated drawer draws nothing. `glossary/Elimination.md`: *"The only
/// manner in which eliminated investigators interact with the game is when
/// establishing "per investigator" values"*.
///
/// # Panics
///
/// When the chain would pass [`MAX_SURGE_CHAIN`].
fn read_surge(cx: &mut Cx, frame: &EncounterCardFrame) -> EngineOutcome {
    if !frame.surges || !is_active(cx.state, frame.investigator) {
        return EngineOutcome::Done;
    }
    assert!(
        frame.chain_length < MAX_SURGE_CHAIN,
        "read_surge: a chain of surges never exceeds MAX_SURGE_CHAIN ({MAX_SURGE_CHAIN}) for \
         investigator {:?}. A deck of nothing but surging treacheries never runs out, because each \
         is discarded before the next draw reshuffles the discard: a malformed encounter deck, not \
         legitimate play.",
        frame.investigator,
    );
    draw_encounter_card(
        cx,
        frame.investigator,
        SurgeChain {
            length: frame.chain_length + 1,
            previous: Some(frame.card.clone()),
        },
    )
}

/// Dispose of `frame`'s card per its [`EncounterDisposition`], and keep the
/// frame, now only naming the card, beneath whatever that pushed.
///
/// - `Discard` (a treachery): a one-shot treachery is discarded to its owner's
///   discard pile — the encounter discard, or a drawn weakness's bearer's —
///   emitting [`Event::CardDiscarded`] `from` the deck it was drawn from; a
///   **persistent** treachery (one carrying a non-`Revelation` ability) placed
///   itself during its Revelation and owns its own disposition, so it is
///   skipped. Persistence is re-derived from the registry by card code.
/// - `Spawn` (an enemy, `glossary/Spawn.md`): [`spawn_enemy`] as its
///   instruction says, owned by the frame's owner. The spawn may push a spawn
///   choice, which takes the card over, or an engagement tie; the `drive` loop
///   surfaces either from the top. It may reject, which is returned
///   immediately. It may also discard the card *without* minting an enemy, when
///   no location in play is legal.
///
/// Never reached for a drawn weakness whose bearer was eliminated
/// mid-resolution: elimination took the card out of limbo
/// ([`Continuation::take_limbo_cards`](crate::state::Continuation::take_limbo_cards)),
/// which moved the frame's step on.
fn dispose_encounter_card(cx: &mut Cx, mut frame: EncounterCardFrame) -> Step<EncounterCardFrame> {
    let owner = frame.owner;
    match frame.disposition {
        EncounterDisposition::Discard => {
            // A persistent treachery placed itself during its Revelation.
            // One whose Revelation was cancelled (Ward of Protection 01065)
            // placed nothing, so it is discarded like any other —
            // `glossary/Cancel.md`: *"If the effects of a treachery card
            // are canceled, the card is still regarded as having been
            // drawn, and it is still placed in the encounter discard
            // pile."*
            let placed_itself = frame.revelation_resolved
                && cx
                    .cards
                    .abilities_for(&frame.card)
                    .is_some_and(treachery_is_persistent);
            if !placed_itself {
                board::discard_drawn_card(cx, frame.card.clone(), owner, drawn_from(owner));
            }
        }
        EncounterDisposition::Spawn => {
            let Some(metadata) = cx.cards.metadata_for(&frame.card) else {
                let reason = format!(
                    "encounter enemy disposal: no metadata for card {:?}",
                    frame.card
                );
                return Step::Reject(frame, reason.into());
            };
            let spawned = spawn_enemy(cx, frame.investigator, frame.card.clone(), metadata, owner);
            if spawned != EngineOutcome::Done {
                return Step::Done(spawned);
            }
        }
    }
    frame.step = EncounterCardStep::ReadSurge;
    Step::Keep(frame)
}

#[cfg(test)]
mod tests;

//! The legal-action enumerator: the legal open-turn actions for the active
//! investigator.
//!
//! Read-only; routing is via `ResolveInput`. This module shares the handlers'
//! legality predicates so the enumeration matches handler-acceptance by
//! construction.

use std::fmt;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::InitiatedAbility;

use crate::card_registry::CardRegistry;
use crate::engine::abilities_in_effect::AbilityView;
use crate::engine::dispatch::actions::take::{self, ActionDescription, ActionKind};
use crate::engine::dispatch::actions::{engage, evade, fight, investigate, r#move};
use crate::engine::dispatch::{act_agenda, choice, legality};
use crate::engine::outcome::OptionTarget;
use crate::engine::{abilities_in_effect, ability_source, board};
use crate::state::{
    AbilityAddress, AbilitySource, CandidateSource, CardInstanceId, EnemyId, GameState,
    Investigator, InvestigatorId, InvestigatorTurnFrame, LocationId,
};

/// The enumerated open-turn actions for the active investigator.
///
/// Each variant mirrors an identically-named [`crate::action::PlayerAction`]
/// gameplay arm, with the same field names and types. No `serde` — these are
/// internal only and never cross the wire; the wire surface stays
/// `PlayerAction::ResolveInput(PickSingle(OptionId))`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnAction {
    /// Active investigator ends their turn.
    EndTurn,
    /// Move the active investigator to a connected location.
    Move {
        /// Investigator performing the move.
        investigator: InvestigatorId,
        /// Destination location.
        destination: LocationId,
    },
    /// Investigate at the investigator's current location.
    Investigate {
        /// Investigator performing the action.
        investigator: InvestigatorId,
    },
    /// Gain 1 resource (the basic "Resource" action).
    Resource {
        /// Investigator taking the action.
        investigator: InvestigatorId,
    },
    /// Draw a card from the player deck.
    Draw {
        /// Investigator drawing.
        investigator: InvestigatorId,
    },
    /// Engage an enemy with a combat skill test.
    Fight {
        /// Investigator performing the Fight action.
        investigator: InvestigatorId,
        /// The enemy to fight.
        enemy: EnemyId,
    },
    /// Evade an engaged enemy with an agility skill test.
    Evade {
        /// Investigator performing the Evade action.
        investigator: InvestigatorId,
        /// The enemy to evade.
        enemy: EnemyId,
    },
    /// Engage a co-located enemy not already engaged with the investigator.
    Engage {
        /// Investigator performing the action.
        investigator: InvestigatorId,
        /// The enemy to engage.
        enemy: EnemyId,
    },
    /// Play a card from one of the investigator's zones.
    PlayCard {
        /// Investigator playing the card.
        investigator: InvestigatorId,
        /// The zone the card is played from, and where in it.
        source: PlaySource,
    },
    /// Activate a `Trigger::Activated` ability on an ability source the
    /// investigator can reach.
    ActivateAbility {
        /// Investigator activating the ability.
        investigator: InvestigatorId,
        /// The ability source — what carries the ability, addressed
        /// independently of which collection holds it. Reachability is
        /// `engine::ability_source`'s answer, not the descriptor's.
        source: AbilitySource,
        /// Which ability on that source — named by where it is printed,
        /// so the menu entry and the handler agree about the same
        /// ability even when a grant lands or lapses in between.
        address: AbilityAddress,
    },
    /// Spend clues to advance the current act.
    AdvanceAct {
        /// The investigator initiating the spend.
        investigator: InvestigatorId,
    },
}

/// Where a [`TurnAction::PlayCard`] takes its card from: the zone the card
/// leaves when it "commences being played" (RR Appendix I step 3), and its
/// position there.
///
/// This names a **zone**, not an [`AbilitySource`]: a card being played is
/// not a source of triggered abilities (see **Ability source** in
/// `GLOSSARY.md`). Whether the source may be played from at all is
/// `legality::play_source_available`'s answer, which the turn menu, the Fast
/// window and the reaction scan all ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaySource {
    /// Zero-based position in the investigator's hand.
    Hand(u8),
    /// The topmost card of the investigator's discard pile, under the play
    /// permission on the card instance `permission`: Wendy's Amulet 01014,
    /// *"You may play the topmost event in your discard pile as if it were in
    /// your hand."* The option anchors on the investigator's discard pile; the
    /// permission is named so its label can name the card that grants it.
    TopOfDiscardPile {
        /// The in-play card whose permission the play is made under.
        permission: CardInstanceId,
    },
}

impl PlaySource {
    /// The card at this source in `investigator`'s zones, or `None` when the
    /// position is out of bounds or the discard pile is empty. Positional
    /// only: whether the permission still holds is not asked here.
    #[must_use]
    pub fn card(self, investigator: &Investigator) -> Option<&CardCode> {
        match self {
            PlaySource::Hand(index) => investigator.hand.get(usize::from(index)),
            PlaySource::TopOfDiscardPile { .. } => investigator.discard.last(),
        }
    }
}

impl fmt::Display for PlaySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlaySource::Hand(index) => write!(f, "hand index {index}"),
            PlaySource::TopOfDiscardPile { permission } => {
                write!(f, "the top of the discard pile (under {permission:?})")
            }
        }
    }
}

impl TurnAction {
    /// The investigator taking this action, or `None` for
    /// [`EndTurn`](Self::EndTurn), which names none.
    #[must_use]
    pub fn investigator(&self) -> Option<InvestigatorId> {
        match self {
            Self::EndTurn => None,
            Self::Move { investigator, .. }
            | Self::Investigate { investigator }
            | Self::Resource { investigator }
            | Self::Draw { investigator }
            | Self::Fight { investigator, .. }
            | Self::Evade { investigator, .. }
            | Self::Engage { investigator, .. }
            | Self::PlayCard { investigator, .. }
            | Self::ActivateAbility { investigator, .. }
            | Self::AdvanceAct { investigator } => Some(*investigator),
        }
    }

    /// Plain human-readable menu label; [`target`](Self::target) is the
    /// structured anchor.
    ///
    /// A play from the discard pile names the event and the card whose
    /// permission it is played under — *"Play Emergency Cache (Wendy's
    /// Amulet)"* — because it is anchored on the discard pile, which shows the
    /// event but not the permission; `cards` supplies both names.
    #[must_use]
    pub fn label(&self, state: &GameState, cards: &CardRegistry) -> String {
        let loc_name = |id: LocationId| {
            state
                .locations
                .get(&id)
                .map_or_else(|| format!("loc {}", id.0), |l| l.name.clone())
        };
        let enemy_name = |id: EnemyId| {
            state
                .enemies
                .get(&id)
                .map_or_else(|| format!("enemy {}", id.0), |e| e.name.clone())
        };
        match self {
            TurnAction::EndTurn => "End turn".into(),
            TurnAction::Move { destination, .. } => format!("Move to {}", loc_name(*destination)),
            TurnAction::Investigate { .. } => "Investigate".into(),
            TurnAction::Resource { .. } => "Gain resource".into(),
            TurnAction::Draw { .. } => "Draw".into(),
            TurnAction::Fight { enemy, .. } => format!("Fight {}", enemy_name(*enemy)),
            TurnAction::Evade { enemy, .. } => format!("Evade {}", enemy_name(*enemy)),
            TurnAction::Engage { enemy, .. } => format!("Engage {}", enemy_name(*enemy)),
            TurnAction::PlayCard {
                investigator,
                source: source @ PlaySource::TopOfDiscardPile { permission },
            } => {
                let event = state
                    .investigators
                    .get(investigator)
                    .and_then(|inv| source.card(inv));
                play_under_permission_label(state, cards, event, *permission)
            }
            TurnAction::PlayCard {
                investigator,
                source,
            } => {
                let card = state
                    .investigators
                    .get(investigator)
                    .and_then(|inv| source.card(inv));
                format!("Play {}", card_name(cards, card))
            }
            TurnAction::ActivateAbility {
                source, address, ..
            } => activation_label(state, cards, *source, address),
            TurnAction::AdvanceAct { .. } => "Advance act".into(),
        }
    }

    /// The board surface this action anchors to, for host rendering.
    /// Mirrors [`label`](Self::label): it takes `state` because some actions'
    /// anchors are implicit — Investigate acts at the investigator's current
    /// location, which is not a field on the variant.
    #[must_use]
    pub fn target(&self, state: &GameState) -> Option<OptionTarget> {
        Some(match self {
            // The three open-turn "global" actions are not un-anchored — they are
            // anchored to surfaces the board renders per investigator (ADR 0011).
            TurnAction::EndTurn => OptionTarget::TurnControl(active_investigator(state)?),
            TurnAction::Resource { investigator } => OptionTarget::ResourcePool(*investigator),
            TurnAction::Draw { investigator } => OptionTarget::PlayerDeck(*investigator),
            TurnAction::Move { destination, .. } => OptionTarget::Location(*destination),
            TurnAction::Investigate { investigator } => state
                .investigators
                .get(investigator)
                .and_then(|inv| inv.current_location)
                .map(OptionTarget::Location)?,
            TurnAction::Fight { enemy, .. }
            | TurnAction::Evade { enemy, .. }
            | TurnAction::Engage { enemy, .. } => OptionTarget::Enemy(*enemy),
            TurnAction::PlayCard {
                investigator,
                source: PlaySource::Hand(hand_index),
            } => OptionTarget::HandCard {
                investigator: *investigator,
                hand_index: *hand_index,
            },
            // On the pile the card is played from; the label names the
            // permission's card (ADR 0011).
            TurnAction::PlayCard {
                investigator,
                source: PlaySource::TopOfDiscardPile { .. },
            } => OptionTarget::DiscardPile(*investigator),
            // One map from a source to an anchor, shared with the forced /
            // reaction candidates' `candidate_anchor`. Its exhaustive `match`
            // lives in the `From` impl, so a new `AbilitySource` kind stops the
            // build rather than quietly anchoring itself somewhere wrong.
            TurnAction::ActivateAbility { source, .. } => (*source).into(),
            TurnAction::AdvanceAct { .. } => OptionTarget::Act,
        })
    }
}

/// The label of a play made under the permission on the in-play card
/// `permission`, naming the card played and the permission's card — *"Play
/// Emergency Cache (Wendy's Amulet)"*. Shared by the turn menu and the
/// reaction window, the two places such a play is offered. A code the registry
/// does not know is printed as the code.
pub(crate) fn play_under_permission_label(
    state: &GameState,
    cards: &CardRegistry,
    card: Option<&CardCode>,
    permission: CardInstanceId,
) -> String {
    let granter = board::find_instance(state, permission).map(|(granter, _)| &granter.code);
    format!(
        "Play {} ({})",
        card_name(cards, card),
        card_name(cards, granter)
    )
}

/// The label of the ability at `address` on `source`: the source card's name
/// and the ability's designator word — *"Flashlight: Investigate"* — or
/// *"Activate X"* where the ability prints none — then its distinguisher, if it
/// has one ([`with_distinguisher`]).
///
/// The name is the **source's**, the card the player clicks: for a granted
/// ability that is the recipient (Lita Chantler 01117), not the granting card
/// (the Parlor 01115). The designator and distinguisher are the ability's own,
/// granted or printed.
fn activation_label(
    state: &GameState,
    cards: &CardRegistry,
    source: AbilitySource,
    address: &AbilityAddress,
) -> String {
    let code = ability_source::source_card(state, source).map(|card| card.code().clone());
    let name = card_name(cards, code.as_ref());
    let ability = code.as_ref().and_then(|code| {
        abilities_in_effect::resolve(
            state,
            cards,
            CandidateSource::Ability(source),
            code,
            address,
        )
    });
    let label = match ability.as_ref().and_then(|a| a.designator.as_ref()) {
        Some(designator) => format!("{name}: {}", designator.word()),
        None => format!("Activate {name}"),
    };
    with_distinguisher(label, ability.as_ref())
}

/// `label` with `ability`'s distinguisher appended after an em dash — *"Knife:
/// Fight — Discard Knife"* — or `label` unchanged when it has none. Shared by
/// the activation label and the reaction window's in-place ability label, so
/// two abilities on one card that could share a prompt never share a label: a
/// saved game finds each logged pick by its label (ADR 0022).
pub(crate) fn with_distinguisher(label: String, ability: Option<&InitiatedAbility>) -> String {
    match ability.and_then(|a| a.distinguisher.as_deref()) {
        Some(distinguisher) => format!("{label} — {distinguisher}"),
        None => label,
    }
}

/// The name a menu label shows for `card`: [`choice::card_name`], and
/// `"A card"` where the label's source no longer holds one, in the readable
/// form `choice::investigator_name` falls back to.
fn card_name(cards: &CardRegistry, card: Option<&CardCode>) -> String {
    card.map_or_else(
        || "A card".to_owned(),
        |code| choice::card_name(cards, code),
    )
}

/// The investigator whose turn is open, or `None` when no
/// [`InvestigatorTurn`](crate::state::Continuation::InvestigatorTurn) frame is on top —
/// [`TurnAction::EndTurn`] carries no investigator field, so its `TurnControl`
/// anchor has to come from the frame.
fn active_investigator(state: &GameState) -> Option<InvestigatorId> {
    state
        .continuations
        .top_of::<InvestigatorTurnFrame>()
        .map(|turn| turn.investigator)
}

/// The legal [`TurnAction`]s the active investigator may take at the open turn,
/// in stable order (position = the `OptionId` accepted by
/// `ResolveInput(PickSingle(OptionId))`).
///
/// Empty unless an
/// [`InvestigatorTurn`](crate::state::Continuation::InvestigatorTurn) frame is
/// on top — the only point gameplay actions are taken.
///
/// Covers the full open-turn surface: `EndTurn`, `Resource`, `Draw`,
/// `Investigate`, `Move` (basic); `Fight`, `Evade`, `Engage` (combat/engage);
/// `PlayCard`, `ActivateAbility` (cards, registry-gated); `AdvanceAct`.
/// Read-only and side-effect-free; each action is included iff the same legality
/// predicate the handler uses accepts it, so the enumeration matches
/// handler-acceptance by construction (routing via `OptionId` is 2b).
#[must_use]
pub fn legal_actions(state: &GameState, cards: &CardRegistry) -> Vec<TurnAction> {
    let Some(investigator) = active_investigator(state) else {
        return Vec::new();
    };
    let mut actions = Vec::new();
    push_basic_actions(state, cards, investigator, &mut actions);
    push_combat_engage_actions(state, cards, investigator, &mut actions);
    push_card_actions(state, cards, investigator, &mut actions);
    push_act_actions(state, cards, investigator, &mut actions);
    actions
}

/// Append the `AdvanceAct` action if legal — delegated to
/// `check_advance_act`, registry-free (act decks are scenario state, not card
/// data).
fn push_act_actions(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    out: &mut Vec<TurnAction>,
) {
    if act_agenda::check_advance_act(state, cards).is_ok() {
        out.push(TurnAction::AdvanceAct { investigator });
    }
}

/// Append the card actions legal for `investigator` — `PlayCard` and
/// `ActivateAbility`.
/// Fidelity is by delegation: the enumerator calls the same `check_play_card` /
/// `check_activate_ability` the handlers call.
fn push_card_actions(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    out: &mut Vec<TurnAction>,
) {
    // PlayCard: one option per play source the handler would accept — each
    // hand card, and the top of the discard pile under a permission (Wendy's
    // Amulet 01014). `check_play_card` is the whole predicate, constant
    // play-bans (Dissonant Voices 01165) and uniqueness included.
    for source in legality::play_sources(state, cards, investigator) {
        if legality::check_play_card(state, cards, investigator, source).is_ok() {
            out.push(TurnAction::PlayCard {
                investigator,
                source,
            });
        }
    }

    // ActivateAbility: one option per activatable ability on each ability source
    // the investigator can reach — the same predicate the validator
    // consults, so the menu and handler-acceptance cannot disagree about which
    // sources exist. The list is the card's abilities *in effect*: printed plus
    // granted, each carrying the address that names it;
    // `check_activate_ability` filters to the activated, payable,
    // window-eligible ones (so a non-`Activated` ability is simply not offered).
    // One view for every source the listing asks about. The per-ability
    // legality check below builds its own, as the handler does.
    let view = AbilityView::new(state, cards);
    for (source, code) in ability_source::reachable_source_codes(state, cards, investigator) {
        let abilities = view.for_source(source, &code).unwrap_or_default();
        for (address, _) in abilities {
            if legality::check_activate_ability(state, cards, investigator, source, &address)
                .is_ok()
            {
                out.push(TurnAction::ActivateAbility {
                    investigator,
                    source,
                    address,
                });
            }
        }
    }
}

/// Append the combat / engage actions legal for `investigator`: one per enemy
/// in each action's own `candidates` — the same lists the
/// `fight`/`evade`/`engage` handlers validate against — less an enemy whose
/// fight or evade value is malformed.
fn push_combat_engage_actions(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    out: &mut Vec<TurnAction>,
) {
    // Whether each action may be taken at all — phase, turn, Status, and its
    // cost, surcharge included — is the step's question, asked per kind since
    // Frozen in Fear prices Fight and Evade but not Engage. An action that
    // can't be taken has no targets.
    let targets = |kind: ActionKind, candidates: fn(&GameState, InvestigatorId) -> Vec<EnemyId>| {
        if may_take(state, cards, investigator, kind) {
            candidates(state, investigator)
        } else {
            Vec::new()
        }
    };
    let fight_targets = targets(ActionKind::Fight, fight::candidates);
    let evade_targets = targets(ActionKind::Evade, evade::candidates);
    let engage_targets = targets(ActionKind::Engage, engage::candidates);

    // One pass over the enemies, so the menu keeps the per-enemy interleave
    // (Fight, Evade, Engage for each enemy in id order) the web client renders.
    // The three sets can overlap: a co-located engaged enemy is both a Fight
    // and an Evade target; a co-located unengaged enemy is both a Fight and an
    // Engage target.
    for (&enemy_id, enemy) in &state.enemies {
        if fight_targets.contains(&enemy_id) && !fight::has_malformed_value(enemy) {
            out.push(TurnAction::Fight {
                investigator,
                enemy: enemy_id,
            });
        }
        if evade_targets.contains(&enemy_id) && !evade::has_malformed_value(enemy) {
            out.push(TurnAction::Evade {
                investigator,
                enemy: enemy_id,
            });
        }
        if engage_targets.contains(&enemy_id) {
            out.push(TurnAction::Engage {
                investigator,
                enemy: enemy_id,
            });
        }
    }
}

/// Append the basic actions legal for `investigator`. `EndTurn` is always legal
/// at the open turn (the handler only needs an active investigator, guaranteed
/// here). Resource, Draw, Investigate and Move follow, each offered only if the
/// investigator may take it.
fn push_basic_actions(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    out: &mut Vec<TurnAction>,
) {
    // EndTurn: always legal at the open turn (no action point required).
    out.push(TurnAction::EndTurn);

    // Whether each may be taken at all — phase, turn, Status, and its cost,
    // surcharge included — is the step's question. Frozen in Fear prices Move
    // but none of the other three.
    if may_take(state, cards, investigator, ActionKind::Resource) {
        out.push(TurnAction::Resource { investigator });
    }
    if may_take(state, cards, investigator, ActionKind::Draw) {
        out.push(TurnAction::Draw { investigator });
    }
    if may_take(state, cards, investigator, ActionKind::Investigate)
        && investigate::candidates(state, investigator).is_some()
    {
        out.push(TurnAction::Investigate { investigator });
    }

    // Move: one option per destination, in connection order.
    if may_take(state, cards, investigator, ActionKind::Move) {
        for destination in r#move::candidates(state, cards, investigator) {
            out.push(TurnAction::Move {
                investigator,
                destination,
            });
        }
    }
}

/// Whether `investigator` may take the basic action `kind` now, cost included —
/// the step's own [`take::check`], so the menu offers exactly
/// what taking the action accepts.
fn may_take(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    kind: ActionKind,
) -> bool {
    take::check(state, cards, investigator, &ActionDescription::basic(kind)).is_ok()
}

#[cfg(test)]
mod tests;

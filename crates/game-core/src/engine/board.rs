//! The board as a set of zones a card sits in: the one walk over them, and the
//! one way to find an instance in them.
//!
//! # The walk
//!
//! `walk` visits every card on the board, each with its [`Placement`], in this
//! order, which is written here and nowhere else:
//!
//! 1. each investigator — the active one first, then the rest of `seating`,
//!    then anyone else by id — their investigator card, the cards in their play
//!    area, then their threat area;
//! 2. each location by [`LocationId`] — the location, its attachments, then the
//!    cards put into play at it;
//! 3. each enemy by its id, then its attachments;
//! 4. the current act, then the current agenda.
//!
//! The trigger scan, the constant sweep, the grant sweep, reachability, the
//! instance lookup and the uniqueness check all read it, and none keeps a zone
//! list of its own, so a new kind of source (Dunwich's) is added here once and
//! every one of them sees it
//! (`docs/adr/0018-one-trigger-scan-walks-the-whole-board.md`).
//!
//! **The walk is unfiltered; each caller filters it.** An eliminated
//! investigator's cards are on it. The constant sweep and the grant sweep read
//! `walk_active`, which skips them; the trigger scan skips them with
//! [`Placement::in_eliminated_area`] itself, keeping one investigator's at
//! elimination step 0; and the instance lookup and the uniqueness check do not
//! skip them. Fast events in hand are not on it at all — they are not on the
//! board — and the trigger scan adds them itself.
//!
//! **Every card, not just the board's.** `every_card` walks every card the
//! state holds — in play, in every deck, hand and pile, in the whole act and
//! agenda decks, and in limbo — with its `Whereabouts`. `every_card` reads
//! `walk` for the cards in play, and it is what the playout net's card
//! conservation counts.
//!
//! # Finding an instance
//!
//! [`find_instance`] and [`find_instance_mut`] answer *"where is the card with
//! this instance id"* for the engine, for natives in `cards`, and for the web
//! client. Every caller searches the same zones through them, so a card is
//! found wherever it sits: a prompt anchored on Lita Chantler 01117 at a
//! location keeps its source, and Cover Up 01007's natives find it in a
//! co-located investigator's threat area.
//!
//! The answer comes with a [`Placement`] — which zone, and whose or which
//! location's — so a caller derives the investigator whose area holds the card,
//! or the location it is at, from where the card actually is rather than from a
//! parameter that can disagree with it.
//!
//! **The lookup is unfiltered.** It finds instances in an eliminated
//! investigator's areas too: Cover Up's game-end trauma resolves at elimination
//! step 0, after its holder has left `Active`, and must still find its card.
//!
//! # Leaving play
//!
//! `discard_from_play` and `remove_from_game` are the exits a card takes out of
//! play, wherever it sits. Both file the card by its **owner** through one
//! router and apply the Leaves Play consequences in the same step; the private
//! `leave_play` module's docs give the owner table and the rules behind it.
//! An exit answers [`NotLeft`] when the card stays: it was not in play, or it
//! cannot leave play right now (The Necronomicon 01009 while it has horror).
//! Elimination alone overrides that refusal, with its own two verbs.
//!
//! `place_in_victory_display` is the victory display's exit, which a defeated
//! Victory enemy takes. `discard_drawn_card` files a card that never entered
//! play through the same router, to its owner's pile: an encounter card that
//! could not enter play, or a resolved one-shot, a weakness included.
//!
//! The exits are crate-private. A card-local native takes them as methods on
//! [`NativeCx`](crate::engine::NativeCx), such as
//! [`discard_from_play`](crate::engine::NativeCx::discard_from_play).

mod leave_play;
mod whereabouts;

use card_dsl::card_data::CardCode;
pub(crate) use whereabouts::every_card;

pub(crate) use leave_play::{
    discard_drawn_card, discard_from_play, discard_from_play_on_elimination,
    place_in_victory_display, redirect_event_to_bottom_of_deck, remove_from_game,
    remove_from_game_on_elimination, remove_location_from_game,
};
pub use leave_play::{LeavingCard, NotLeft};

use std::collections::BTreeMap;

use crate::engine::Cx;
use crate::event::Event;
use crate::state::{
    AbilitySource, Act, Agenda, CardInPlay, CardInstanceId, Enemy, EnemyId, GameState, InPlayState,
    InvestigatorId, Location, LocationId, Status, UseKind,
};

/// Where a card sits on the board: which zone, and whose or which location's.
///
/// [`find_instance`] only ever answers with the six placements a card
/// *instance* can have. `walk` also yields the four board cards that are not
/// instances — a location, an enemy, the act and the agenda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// The investigator's own investigator card.
    InvestigatorCard(InvestigatorId),
    /// In the investigator's play area (`Investigator::cards_in_play`).
    PlayArea(InvestigatorId),
    /// In the investigator's threat area.
    ThreatArea(InvestigatorId),
    /// A location's own card.
    Location(LocationId),
    /// Attached to a location (Obscuring Fog 01168).
    LocationAttachment(LocationId),
    /// Put into play **at** a location and controlled by nobody (Lita Chantler
    /// 01117 in the Parlor). Its location is that location, but it is not an
    /// attachment.
    AtLocation(LocationId),
    /// An enemy's own card.
    Enemy(EnemyId),
    /// Attached to an enemy.
    EnemyAttachment(EnemyId),
    /// The current act. It is at no location.
    Act,
    /// The current agenda. It is at no location.
    Agenda,
}

impl Placement {
    /// The investigator whose area holds the card — their investigator card,
    /// play area or threat area — or `None` for any other placement.
    ///
    /// This is the investigator the engine treats as the card's controller, and
    /// the "you" of a card in a threat area: `glossary/You_Your.md`, *"the
    /// investigator who has the card in his/her threat area"*.
    #[must_use]
    pub fn investigator(self) -> Option<InvestigatorId> {
        match self {
            Self::InvestigatorCard(id) | Self::PlayArea(id) | Self::ThreatArea(id) => Some(id),
            Self::Location(_)
            | Self::LocationAttachment(_)
            | Self::AtLocation(_)
            | Self::Enemy(_)
            | Self::EnemyAttachment(_)
            | Self::Act
            | Self::Agenda => None,
        }
    }

    /// The location the card is at: the location itself, the location it is
    /// attached to or put into play at, the location of the investigator whose
    /// area holds it, or the location of the enemy it is or is attached to.
    /// `None` when that investigator or enemy is at no location, and for the act
    /// and the agenda, which are nowhere.
    #[must_use]
    pub fn location(self, state: &GameState) -> Option<LocationId> {
        match self {
            Self::InvestigatorCard(id) | Self::PlayArea(id) | Self::ThreatArea(id) => {
                state.investigators.get(&id)?.current_location
            }
            Self::Location(id) | Self::LocationAttachment(id) | Self::AtLocation(id) => Some(id),
            Self::Enemy(id) | Self::EnemyAttachment(id) => state.enemies.get(&id)?.current_location,
            Self::Act | Self::Agenda => None,
        }
    }

    /// Whether the card sits in the area of an investigator who has been
    /// eliminated — any status but `Active`. Rules Reference p.10 removes an
    /// eliminated investigator's cards from play, all but the investigator card,
    /// and this is the filter that keeps that card, and anything still on the
    /// board in the step-0 window, from acting.
    #[must_use]
    pub fn in_eliminated_area(self, state: &GameState) -> bool {
        self.investigator()
            .and_then(|id| state.investigators.get(&id))
            .is_some_and(|inv| inv.status != Status::Active)
    }
}

/// The record behind a card on the board, whichever kind of thing it is.
///
/// Callers need five things from one — its card code, what it has only while it
/// is in play, whether it is exhausted, its remaining uses, and its card
/// instance (if it has one) — and only the first two are available uniformly. A
/// location is a [`Location`] keyed by `LocationId`, an enemy is an [`Enemy`]
/// keyed by `EnemyId`, and neither has the identity, exhaustion for a cost or
/// uses a [`CardInPlay`] does. Answering all five here is what keeps every
/// caller from re-deriving "does this kind of card have an instance behind it".
#[derive(Debug, Clone, Copy)]
pub(crate) enum SourceCard<'a> {
    /// A card instance in play — an investigator card, a card in play, a
    /// threat-area card, a card attached to or put into play at a location, or
    /// an attachment on an enemy.
    Instance(&'a CardInPlay),
    /// A location card itself.
    Location(&'a Location),
    /// An enemy in play.
    Enemy(&'a Enemy),
    /// The current act card.
    Act(&'a Act),
    /// The current agenda card.
    Agenda(&'a Agenda),
}

impl<'a> SourceCard<'a> {
    /// The printed code the card's abilities are looked up by in the card
    /// registry.
    pub(crate) fn code(&self) -> &'a CardCode {
        match *self {
            SourceCard::Instance(card) => &card.code,
            SourceCard::Location(location) => &location.code,
            SourceCard::Enemy(enemy) => &enemy.code,
            SourceCard::Act(act) => &act.code,
            SourceCard::Agenda(agenda) => &agenda.code,
        }
    }

    /// The card instance behind this card, if it has one. `None` for a
    /// location (locations do not exhaust and carry no uses); for an enemy — an
    /// enemy readies and exhausts through its own `exhausted` field, which is
    /// not the card-instance state an `Exhaust` cost pays against; and for the
    /// act and the agenda, which are `Act` / `Agenda` records in the scenario
    /// decks and never exhaust or hold uses.
    pub(crate) fn instance(&self) -> Option<&'a CardInPlay> {
        match *self {
            SourceCard::Instance(card) => Some(card),
            SourceCard::Location(_)
            | SourceCard::Enemy(_)
            | SourceCard::Act(_)
            | SourceCard::Agenda(_) => None,
        }
    }

    /// What the card has only while it is in play. Every kind of card has one.
    pub(crate) fn in_play(&self) -> &'a InPlayState {
        match *self {
            SourceCard::Instance(card) => &card.in_play,
            SourceCard::Location(location) => &location.in_play,
            SourceCard::Enemy(enemy) => &enemy.in_play,
            SourceCard::Act(act) => &act.in_play,
            SourceCard::Agenda(agenda) => &agenda.in_play,
        }
    }

    /// Whether an `Exhaust` cost is already spent on this card. Only a card
    /// instance can carry one; see [`instance`](Self::instance).
    pub(crate) fn exhausted(&self) -> bool {
        self.instance().is_some_and(|card| card.exhausted)
    }

    /// Remaining uses by kind — empty for a card with no card instance.
    pub(crate) fn uses(&self) -> BTreeMap<UseKind, u8> {
        self.instance()
            .map(|card| card.uses.clone())
            .unwrap_or_default()
    }
}

/// One card the [`walk`] visits: the record behind it, and where it sits.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BoardCard<'a> {
    /// The record behind the card.
    pub(crate) card: SourceCard<'a>,
    /// Where the card sits.
    pub(crate) placement: Placement,
    /// The [`AbilitySource`] that names the card's abilities.
    pub(crate) source: AbilitySource,
}

impl<'a> BoardCard<'a> {
    /// The card's code.
    pub(crate) fn code(&self) -> &'a CardCode {
        self.card.code()
    }
}

/// Every card on the board, each with its [`Placement`], in the order the
/// [module docs](self) give. Unfiltered: an eliminated investigator's cards
/// are on it, and each caller decides whether to skip them.
pub(crate) fn walk(state: &GameState) -> Vec<BoardCard<'_>> {
    fn instances(
        cards: &[CardInPlay],
        placement: Placement,
    ) -> impl Iterator<Item = BoardCard<'_>> {
        cards.iter().map(move |card| BoardCard {
            card: SourceCard::Instance(card),
            placement,
            source: AbilitySource::InPlay(card.instance_id),
        })
    }
    let mut walked = Vec::new();
    for id in investigator_order(state) {
        let Some(inv) = state.investigators.get(&id) else {
            continue;
        };
        walked.push(BoardCard {
            card: SourceCard::Instance(&inv.investigator_card),
            placement: Placement::InvestigatorCard(id),
            source: AbilitySource::InPlay(inv.investigator_card.instance_id),
        });
        walked.extend(instances(&inv.cards_in_play, Placement::PlayArea(id)));
        walked.extend(instances(&inv.threat_area, Placement::ThreatArea(id)));
    }
    for (&id, location) in &state.locations {
        walked.push(BoardCard {
            card: SourceCard::Location(location),
            placement: Placement::Location(id),
            source: AbilitySource::Location(id),
        });
        walked.extend(instances(
            &location.attachments,
            Placement::LocationAttachment(id),
        ));
        walked.extend(instances(
            &location.cards_at_location,
            Placement::AtLocation(id),
        ));
    }
    for (&id, enemy) in &state.enemies {
        walked.push(BoardCard {
            card: SourceCard::Enemy(enemy),
            placement: Placement::Enemy(id),
            source: AbilitySource::Enemy(id),
        });
        walked.extend(instances(
            &enemy.attachments,
            Placement::EnemyAttachment(id),
        ));
    }
    if let Some(act) = state.act_deck.get(state.act_index) {
        walked.push(BoardCard {
            card: SourceCard::Act(act),
            placement: Placement::Act,
            source: AbilitySource::Act,
        });
    }
    if let Some(agenda) = state.agenda_deck.get(state.agenda_index) {
        walked.push(BoardCard {
            card: SourceCard::Agenda(agenda),
            placement: Placement::Agenda,
            source: AbilitySource::Agenda,
        });
    }
    walked
}

/// The [`walk`] less the cards in an eliminated investigator's area
/// ([`Placement::in_eliminated_area`]): the cards still acting on the game. The
/// constant sweep and the grant sweep read it. The trigger scan does not,
/// because it keeps the cards of the investigator whose game-end weaknesses
/// resolve at elimination step 0.
pub(crate) fn walk_active(state: &GameState) -> Vec<BoardCard<'_>> {
    let mut walked = walk(state);
    walked.retain(|card| !card.placement.in_eliminated_area(state));
    walked
}

/// The order the [`walk`] visits investigators in: the active investigator,
/// then the rest of `seating`, then every other investigator by id — so an
/// investigator a fixture never put in `seating` is still walked, last.
pub(crate) fn investigator_order(state: &GameState) -> Vec<InvestigatorId> {
    let mut order: Vec<InvestigatorId> = state.active_investigator.into_iter().collect();
    for id in state.seating.iter().chain(state.investigators.keys()) {
        if !order.contains(id) {
            order.push(*id);
        }
    }
    order
}

/// The card instance `instance_id` names, wherever it sits on the board, with
/// its [`Placement`]. `None` once it has left play.
///
/// The first instance on the board walk with that id, unfiltered: every
/// investigator's investigator card, play area and threat area (eliminated
/// investigators included), every location's attachments and the cards put
/// into play at it, and every enemy's attachments.
#[must_use]
pub fn find_instance(
    state: &GameState,
    instance_id: CardInstanceId,
) -> Option<(&CardInPlay, Placement)> {
    walk(state).into_iter().find_map(|walked| {
        walked
            .card
            .instance()
            .filter(|card| card.instance_id == instance_id)
            .map(|card| (card, walked.placement))
    })
}

/// The mutable twin of [`find_instance`]: the same instance, found by the same
/// walk, then borrowed mutably out of the zone its placement names.
///
/// Addressing by identity rather than by position is the contract: a cost
/// that removes a card mid-payment invalidates any position cached earlier, and
/// this returns `None` in exactly that case.
#[must_use]
pub fn find_instance_mut(
    state: &mut GameState,
    instance_id: CardInstanceId,
) -> Option<(&mut CardInPlay, Placement)> {
    let (_, placement) = find_instance(state, instance_id)?;
    if let Placement::InvestigatorCard(id) = placement {
        let card = &mut state.investigators.get_mut(&id)?.investigator_card;
        return Some((card, placement));
    }
    instance_zone_mut(state, placement)?
        .iter_mut()
        .find(|card| card.instance_id == instance_id)
        .map(|card| (card, placement))
}

/// Remove up to `count` clues from the card instance `instance_id`, wherever
/// it sits on the board (the [`find_instance`] walk). Saturates at zero, and is
/// a no-op for an instance not on the board. No event: none names clues
/// leaving a card.
///
/// The exit a card-local native takes to discard clues from a card (Cover Up
/// 01007's *"Discard that many clues from Cover Up instead."*).
pub(crate) fn remove_clues(cx: &mut Cx, instance_id: CardInstanceId, count: u8) {
    if let Some((card, _)) = find_instance_mut(cx.state, instance_id) {
        card.clues = card.clues.saturating_sub(count);
    }
}

/// Place `count` doom on the card instance `instance_id`, wherever it sits on
/// the board (the [`find_instance`] walk). A no-op for an instance not on the
/// board. No threshold check: `glossary/Doom.md` — *"Unless a card otherwise
/// specifies that it can advance the agenda, this is the only time at which
/// the agenda can advance"* — puts the check at Mythos step 1.3. No event
/// announces doom yet. TODO(#593): announce it.
///
/// The exit a card-local native takes to place doom on a card (Arcane
/// Initiate 01063's *"Place 1 doom on it."*).
pub(crate) fn place_doom(cx: &mut Cx, instance_id: CardInstanceId, count: u8) {
    if let Some((card, _)) = find_instance_mut(cx.state, instance_id) {
        card.doom = card.doom.saturating_add(count);
    }
}

/// Why [`NativeCx::move_resources_to_card`](crate::engine::NativeCx::move_resources_to_card)
/// moved nothing. In both cases nothing changed and no event was emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveResourcesError {
    /// The receiving instance is not on the board.
    NotInPlay,
    /// The paying investigator is not in the game.
    NoSuchInvestigator,
}

/// Move up to `amount` resources out of `investigator`'s resource pool onto the
/// card instance `instance_id`, wherever it sits on the board (the
/// [`find_instance`] walk), and emit [`Event::ResourcesMovedToCard`] with the
/// number moved. An empty pool moves none, which changes nothing and announces
/// nothing.
///
/// The exit a card-local native takes to put resources on a card (Hospital
/// Debts 01011's *"Move 1 resource from your resource pool to Hospital
/// Debts."*). A move, so neither [`Event::ResourcesPaid`] nor
/// [`Event::ResourcesGained`].
pub(crate) fn move_resources_to_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    instance_id: CardInstanceId,
    amount: u8,
) -> Result<(), MoveResourcesError> {
    let pool = cx
        .state
        .investigators
        .get(&investigator)
        .ok_or(MoveResourcesError::NoSuchInvestigator)?
        .resources;
    let (card, _) =
        find_instance_mut(cx.state, instance_id).ok_or(MoveResourcesError::NotInPlay)?;
    let moved = amount.min(pool);
    if moved == 0 {
        return Ok(());
    }
    card.resources = card.resources.saturating_add(moved);
    cx.state
        .investigators
        .get_mut(&investigator)
        .expect("payer checked at entry")
        .resources -= moved;
    cx.events.push(Event::ResourcesMovedToCard {
        investigator,
        instance_id,
        amount: moved,
    });
    Ok(())
}

/// **The doom in play**: the doom on the current agenda plus the doom on every
/// card instance on the board.
///
/// `glossary/Doom.md`: *"Doom on cards other than the agenda (such as enemies,
/// allies, locations, etc.) counts towards the amount of doom in play."* The
/// agenda's threshold check compares this.
///
/// Reads the unfiltered board walk, so a card in an eliminated investigator's
/// area still counts: it is still in play until it leaves. Doom leaves play
/// with its card, since it lives on the [`CardInPlay`] the leave-play exits
/// take off the board. Enemy doom (Acolyte 01169) is not modeled yet.
#[must_use]
pub fn doom_in_play(state: &GameState) -> u32 {
    let on_cards: u32 = walk(state)
        .iter()
        .filter_map(|walked| walked.card.instance())
        .map(|card| u32::from(card.doom))
        .sum();
    u32::from(state.agenda_doom) + on_cards
}

/// Remove all doom from each card instance on the board — step 1 of advancing
/// the agenda deck (`glossary/Act_Deck_and_Agenda_Deck.md`: *"If the agenda
/// deck is advancing, remove all doom from each card in play."*).
pub(crate) fn clear_doom_on_cards(state: &mut GameState) {
    let dooms: Vec<CardInstanceId> = walk(state)
        .iter()
        .filter_map(|walked| walked.card.instance())
        .filter(|card| card.doom > 0)
        .map(|card| card.instance_id)
        .collect();
    for instance_id in dooms {
        if let Some((card, _)) = find_instance_mut(state, instance_id) {
            card.doom = 0;
        }
    }
}

/// Take the card instance `instance_id` off the board, with the [`Placement`]
/// it left. `None` when it is not on the board, and for an investigator card,
/// which is not in a zone a card can be taken out of.
///
/// The removal half of the leave-play exits in [`leave_play`]; a card taken
/// out here and not filed somewhere is a card lost, so nothing else calls it.
fn take_instance(
    state: &mut GameState,
    instance_id: CardInstanceId,
) -> Option<(CardInPlay, Placement)> {
    let (_, placement) = find_instance(state, instance_id)?;
    let zone = instance_zone_mut(state, placement)?;
    let index = zone
        .iter()
        .position(|card| card.instance_id == instance_id)?;
    Some((zone.remove(index), placement))
}

/// The zone of card instances a [`Placement`] names, or `None` for a placement
/// that is not one: an investigator card, a location, an enemy, the act and the
/// agenda.
fn instance_zone_mut(state: &mut GameState, placement: Placement) -> Option<&mut Vec<CardInPlay>> {
    match placement {
        Placement::PlayArea(id) => Some(&mut state.investigators.get_mut(&id)?.cards_in_play),
        Placement::ThreatArea(id) => Some(&mut state.investigators.get_mut(&id)?.threat_area),
        Placement::LocationAttachment(id) => Some(&mut state.locations.get_mut(&id)?.attachments),
        Placement::AtLocation(id) => Some(&mut state.locations.get_mut(&id)?.cards_at_location),
        Placement::EnemyAttachment(id) => Some(&mut state.enemies.get_mut(&id)?.attachments),
        Placement::InvestigatorCard(_)
        | Placement::Location(_)
        | Placement::Enemy(_)
        | Placement::Act
        | Placement::Agenda => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{GameStateBuilder, Owner};
    use crate::test_support::{
        self, act, agenda, enemy, location, seat, BoardLookup as _, TEST_REGISTRIES,
    };

    const STUDY: LocationId = LocationId(1);
    const HALLWAY: LocationId = LocationId(2);
    const ROLAND: InvestigatorId = InvestigatorId(1);
    const GHOUL: EnemyId = EnemyId(1);

    /// The card in investigator 1's play area.
    const IN_PLAY: &str = "01020";
    /// The card in investigator 1's threat area.
    const THREAT: &str = "01007";

    // A seat cannot place location or enemy attachments, nor a card at a
    // location, so those are staged by hand under named ids; seated cards are
    // minted past them.
    const STUDY_ATTACHMENT: CardInstanceId = CardInstanceId(40);
    const GHOUL_ATTACHMENT: CardInstanceId = CardInstanceId(50);
    const AT_STUDY: CardInstanceId = CardInstanceId(60);

    fn card(code: &str, instance: CardInstanceId, owner: Owner) -> CardInPlay {
        CardInPlay::enter_play(CardCode::new(code), instance, owner)
    }

    /// One card in every zone: investigator 1's investigator card, play
    /// area and threat area; the Study's attachment and the card put into
    /// play there; and an attachment on a ghoul in the Hallway. Built with
    /// [`board_builder`].
    fn board() -> GameState {
        board_builder().build()
    }

    /// The builder behind [`board`], for a test that seats more on it.
    fn board_builder() -> GameStateBuilder {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(
                location(STUDY)
                    .attachments([card("01168", STUDY_ATTACHMENT, Owner::EncounterDeck)])
                    .cards_at_location([card("01117", AT_STUDY, Owner::Scenario)]),
            )
            .with_location(location(HALLWAY))
            .with_enemy(enemy(GHOUL).at(HALLWAY).attachments([card(
                "02256",
                GHOUL_ATTACHMENT,
                Owner::EncounterDeck,
            )]))
            .with_seat(
                seat(ROLAND.0)
                    .at(STUDY)
                    .in_play([IN_PLAY])
                    .threat_area([THREAT]),
            )
    }

    /// The instance id of `investigator`'s investigator card.
    fn investigator_card(state: &GameState, investigator: InvestigatorId) -> CardInstanceId {
        state.investigators[&investigator]
            .investigator_card
            .instance_id
    }

    /// Every zone's instance on [`board`], with the code it carries and the
    /// placement it must report.
    fn every_zone(state: &GameState) -> [(CardInstanceId, &'static str, Placement); 6] {
        [
            (
                investigator_card(state, ROLAND),
                test_support::TEST_INV,
                Placement::InvestigatorCard(ROLAND),
            ),
            (
                state.in_play(ROLAND, IN_PLAY),
                IN_PLAY,
                Placement::PlayArea(ROLAND),
            ),
            (
                state.in_play(ROLAND, THREAT),
                THREAT,
                Placement::ThreatArea(ROLAND),
            ),
            (
                STUDY_ATTACHMENT,
                "01168",
                Placement::LocationAttachment(STUDY),
            ),
            (AT_STUDY, "01117", Placement::AtLocation(STUDY)),
            (GHOUL_ATTACHMENT, "02256", Placement::EnemyAttachment(GHOUL)),
        ]
    }

    #[test]
    fn find_instance_finds_a_card_in_every_zone_and_reports_its_placement() {
        let state = board();
        for (instance, code, placement) in every_zone(&state) {
            let (found, at) = find_instance(&state, instance)
                .unwrap_or_else(|| panic!("instance {instance:?} is on the board"));
            assert_eq!(found.code.as_str(), code, "instance {instance:?}");
            assert_eq!(at, placement, "instance {instance:?}");
        }
    }

    #[test]
    fn find_instance_mut_reaches_a_card_in_every_zone_and_reports_its_placement() {
        let mut state = board();
        let zones = every_zone(&state);
        for (instance, _, placement) in zones {
            let (found, at) = find_instance_mut(&mut state, instance)
                .unwrap_or_else(|| panic!("instance {instance:?} is on the board"));
            found.clues = 1;
            assert_eq!(at, placement, "instance {instance:?}");
        }
        for (instance, _, _) in zones {
            assert_eq!(
                find_instance(&state, instance).map(|(card, _)| card.clues),
                Some(1),
                "the write landed on instance {instance:?}",
            );
        }
    }

    /// `walk` visits the board in the order the module doc's "The walk"
    /// section lists.
    #[test]
    fn the_walk_visits_every_card_in_adr_0018_order() {
        const SECOND: InvestigatorId = InvestigatorId(2);
        let state = board_builder()
            .with_seat(seat(SECOND.0))
            .with_active_investigator(SECOND)
            .with_act_deck([act("_act", 2)])
            .with_agenda_deck([agenda("_agenda", 3)])
            .build();

        let walked: Vec<_> = walk(&state)
            .iter()
            .map(|card| (card.placement, card.source))
            .collect();
        let instance = AbilitySource::InPlay;
        assert_eq!(
            walked,
            vec![
                (
                    Placement::InvestigatorCard(SECOND),
                    instance(investigator_card(&state, SECOND))
                ),
                (
                    Placement::InvestigatorCard(ROLAND),
                    instance(investigator_card(&state, ROLAND))
                ),
                (
                    Placement::PlayArea(ROLAND),
                    instance(state.in_play(ROLAND, IN_PLAY))
                ),
                (
                    Placement::ThreatArea(ROLAND),
                    instance(state.in_play(ROLAND, THREAT))
                ),
                (Placement::Location(STUDY), AbilitySource::Location(STUDY)),
                (
                    Placement::LocationAttachment(STUDY),
                    instance(STUDY_ATTACHMENT)
                ),
                (Placement::AtLocation(STUDY), instance(AT_STUDY)),
                (
                    Placement::Location(HALLWAY),
                    AbilitySource::Location(HALLWAY)
                ),
                (Placement::Enemy(GHOUL), AbilitySource::Enemy(GHOUL)),
                (
                    Placement::EnemyAttachment(GHOUL),
                    instance(GHOUL_ATTACHMENT)
                ),
                (Placement::Act, AbilitySource::Act),
                (Placement::Agenda, AbilitySource::Agenda),
            ],
        );
    }

    /// Eliminated investigators are on the walk; each caller filters them.
    #[test]
    fn a_card_in_an_eliminated_investigators_area_is_flagged_and_no_other_is() {
        let mut state = board();
        let flagged = |state: &GameState| -> Vec<bool> {
            walk(state)
                .iter()
                .map(|card| card.placement.in_eliminated_area(state))
                .collect()
        };
        assert!(flagged(&state).iter().all(|f| !f));
        state
            .investigators
            .get_mut(&ROLAND)
            .expect("Roland is on the board")
            .status = Status::Resigned;
        assert_eq!(
            flagged(&state),
            vec![true, true, true, false, false, false, false, false, false],
            "Roland's investigator card, play area and threat area; nothing else",
        );
    }

    #[test]
    fn find_instance_is_none_for_a_card_not_on_the_board() {
        let mut state = board();
        assert!(find_instance(&state, CardInstanceId(99)).is_none());
        assert!(find_instance_mut(&mut state, CardInstanceId(99)).is_none());
    }

    /// Unfiltered by status: Cover Up's trauma resolves at elimination step 0,
    /// after its holder has left `Active`.
    #[test]
    fn find_instance_finds_a_card_in_an_eliminated_investigators_threat_area() {
        let mut state = board();
        state
            .investigators
            .get_mut(&ROLAND)
            .expect("Roland is on the board")
            .status = Status::Defeated;
        let (_, at) =
            find_instance(&state, state.in_play(ROLAND, THREAT)).expect("still on the board");
        assert_eq!(at, Placement::ThreatArea(ROLAND));
    }

    #[test]
    fn a_placement_names_the_investigator_whose_area_holds_the_card() {
        let state = board();
        let investigators: Vec<_> = every_zone(&state)
            .iter()
            .map(|(instance, _, _)| {
                find_instance(&state, *instance).and_then(|(_, at)| at.investigator())
            })
            .collect();
        assert_eq!(
            investigators,
            vec![Some(ROLAND), Some(ROLAND), Some(ROLAND), None, None, None],
        );
    }

    #[test]
    fn a_placement_names_the_location_the_card_is_at() {
        let state = board();
        let locations: Vec<_> = every_zone(&state)
            .iter()
            .map(|(instance, _, _)| {
                find_instance(&state, *instance).and_then(|(_, at)| at.location(&state))
            })
            .collect();
        assert_eq!(
            locations,
            vec![
                Some(STUDY),
                Some(STUDY),
                Some(STUDY),
                Some(STUDY),
                Some(STUDY),
                Some(HALLWAY),
            ],
        );
    }
}

//! The **setup fingerprint**: what Start and the scenario's setup decided,
//! recorded with a stored game and compared when it is loaded (ADR 0022).
//!
//! It has two [parts](FingerprintPart), each recorded once: Start's when the
//! game is created, and setup's with the answer that finishes setup.
//!
//! Pure and I/O-free. It is built from card codes, token names and counts,
//! never from a serialized engine type, so a change to an engine type's shape
//! can't trip it. Only a change to what was *decided* (another hand, another
//! deck order, a clue more) does. Connections, revealed flags and printed
//! stats are left out, so correcting a card's data doesn't either.

use std::fmt;

use card_dsl::card_data::CardCode;
use game_core::state::chaos_bag::ChaosToken;
use game_core::state::game_state::GameState;
use game_core::state::{CardInPlay, EnemyId, Investigator, InvestigatorId, LocationId};
use serde::{Deserialize, Serialize};

/// One of the two parts of a game's setup fingerprint: a list of [`Zone`]s,
/// each with its entries in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FingerprintPart(Vec<ZoneRecord>);

/// What a [`FingerprintPart`] holds of one zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ZoneRecord {
    zone: Zone,
    entries: Vec<String>,
}

/// A zone of the fingerprint, named so a mismatch says what differs.
///
/// Its entries are card codes, unless the variant says otherwise. A count of
/// tokens has one entry per card in play: each investigator by id with their
/// play area and threat area, each location with the cards at it, each enemy
/// with its attachments, then the current agenda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zone {
    /// The seated investigators' cards, by investigator id.
    Investigators,
    /// An investigator's hand.
    Hand(InvestigatorId),
    /// An investigator's deck, top first.
    Deck(InvestigatorId),
    /// The weaknesses set aside from an investigator's opening hand.
    OpeningHandSetAside(InvestigatorId),
    /// An investigator's discard pile.
    Discard(InvestigatorId),
    /// The cards an investigator owns that are removed from the game.
    RemovedFromGame(InvestigatorId),
    /// The cards in an investigator's play area.
    PlayArea(InvestigatorId),
    /// The cards in an investigator's threat area, less the enemies engaged
    /// with them, which [`EnemyPlaces`](Self::EnemyPlaces) records.
    ThreatArea(InvestigatorId),
    /// The locations in play, in the order they entered.
    Locations,
    /// The cards attached to a location.
    LocationAttachments(LocationId),
    /// The cards put into play at a location that nobody controls.
    CardsAtLocation(LocationId),
    /// The enemies in play, in the order they entered.
    Enemies,
    /// The cards attached to an enemy.
    EnemyAttachments(EnemyId),
    /// The encounter deck, top first.
    EncounterDeck,
    /// The encounter discard pile.
    EncounterDiscard,
    /// The cards the scenario set aside.
    SetAside,
    /// The act deck, every act in it.
    ActDeck,
    /// The agenda deck, every agenda in it.
    AgendaDeck,
    /// The victory display.
    VictoryDisplay,
    /// The cards no investigator owns that are removed from the game.
    ScenarioRemovedFromGame,
    /// Where each investigator stands: the code of their location.
    InvestigatorPlaces,
    /// Where each enemy stands: the code of its location, and the
    /// investigator it is engaged with.
    EnemyPlaces,
    /// The chaos bag, a numeric token as its signed modifier (`"-2"`), any
    /// other by its variant name (`"Skull"`).
    ChaosBag,
    /// The clues on each card in play.
    Clues,
    /// The doom on each card in play.
    Doom,
    /// The damage on each card in play.
    Damage,
    /// The horror on each card in play.
    Horror,
}

impl fmt::Display for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Investigators => f.write_str("the list of seated investigators"),
            Self::Hand(id) => write!(f, "investigator {}'s hand", id.0),
            Self::Deck(id) => write!(f, "investigator {}'s deck", id.0),
            Self::OpeningHandSetAside(id) => write!(
                f,
                "the pile set aside from investigator {}'s opening hand",
                id.0
            ),
            Self::Discard(id) => write!(f, "investigator {}'s discard pile", id.0),
            Self::RemovedFromGame(id) => {
                write!(f, "investigator {}'s removed-from-game pile", id.0)
            }
            Self::PlayArea(id) => write!(f, "investigator {}'s play area", id.0),
            Self::ThreatArea(id) => write!(f, "investigator {}'s threat area", id.0),
            Self::Locations => f.write_str("the list of locations"),
            Self::LocationAttachments(id) => {
                write!(f, "the list of cards attached to location {}", id.0)
            }
            Self::CardsAtLocation(id) => {
                write!(f, "the list of uncontrolled cards at location {}", id.0)
            }
            Self::Enemies => f.write_str("the list of enemies"),
            Self::EnemyAttachments(id) => {
                write!(f, "the list of cards attached to enemy {}", id.0)
            }
            Self::EncounterDeck => f.write_str("the encounter deck"),
            Self::EncounterDiscard => f.write_str("the encounter discard pile"),
            Self::SetAside => f.write_str("the scenario's set-aside pile"),
            Self::ActDeck => f.write_str("the act deck"),
            Self::AgendaDeck => f.write_str("the agenda deck"),
            Self::VictoryDisplay => f.write_str("the victory display"),
            Self::ScenarioRemovedFromGame => f.write_str("the scenario's removed-from-game pile"),
            Self::InvestigatorPlaces => f.write_str("where the investigators stand"),
            Self::EnemyPlaces => f.write_str("where the enemies stand"),
            Self::ChaosBag => f.write_str("the chaos bag"),
            Self::Clues => f.write_str("the count of clues on cards in play"),
            Self::Doom => f.write_str("the count of doom on cards in play"),
            Self::Damage => f.write_str("the count of damage on cards in play"),
            Self::Horror => f.write_str("the count of horror on cards in play"),
        }
    }
}

/// The first place what was decided now differs from what is recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FingerprintMismatch {
    /// The zone that differs.
    pub zone: Zone,
    /// The zero-based position of its first differing entry. Where one side
    /// is a prefix of the other, the length of the shorter.
    pub position: usize,
}

impl fmt::Display for FingerprintMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} differs at position {}", self.zone, self.position)
    }
}

impl FingerprintPart {
    /// Start's part: what `state`, a game at its first mulligan, was dealt.
    /// Each investigator's hand, deck and weaknesses set aside from the hand,
    /// and the chaos bag.
    #[must_use]
    pub fn start(state: &GameState) -> Self {
        let mut part = Self(Vec::new());
        part.record_investigators(state);
        for investigator in state.investigators.values() {
            part.record_dealt(investigator);
        }
        part.record_chaos_bag(state);
        part
    }

    /// Setup's part: everything on the table in `state`. `None` until the
    /// scenario's setup [has finished](setup_has_finished).
    ///
    /// Take it from the state left by the answer that finishes setup. One
    /// answer runs the end of setup and the start of round 1, so it may
    /// include the latter.
    #[must_use]
    pub fn setup(state: &GameState) -> Option<Self> {
        if !setup_has_finished(state) {
            return None;
        }
        let mut part = Self(Vec::new());
        part.record_investigators(state);
        for investigator in state.investigators.values() {
            let id = investigator.id;
            part.record_dealt(investigator);
            part.record(Zone::Discard(id), &investigator.discard);
            part.record(Zone::RemovedFromGame(id), &investigator.removed_from_game);
            part.record(Zone::PlayArea(id), codes(&investigator.cards_in_play));
            part.record(Zone::ThreatArea(id), codes(&investigator.threat_area));
        }
        part.record(Zone::Locations, state.locations.values().map(|l| &l.code));
        for (&id, location) in &state.locations {
            part.record(Zone::LocationAttachments(id), codes(&location.attachments));
            part.record(
                Zone::CardsAtLocation(id),
                codes(&location.cards_at_location),
            );
        }
        part.record(Zone::Enemies, state.enemies.values().map(|e| &e.code));
        for (&id, enemy) in &state.enemies {
            part.record(Zone::EnemyAttachments(id), codes(&enemy.attachments));
        }
        part.record(Zone::EncounterDeck, &state.encounter_deck);
        part.record(Zone::EncounterDiscard, &state.encounter_discard);
        part.record(Zone::SetAside, &state.set_aside_cards);
        part.record(Zone::ActDeck, state.act_deck.iter().map(|act| &act.code));
        part.record(
            Zone::AgendaDeck,
            state.agenda_deck.iter().map(|agenda| &agenda.code),
        );
        part.record(Zone::VictoryDisplay, &state.victory_display);
        part.record(Zone::ScenarioRemovedFromGame, &state.removed_from_game);
        part.record(
            Zone::InvestigatorPlaces,
            state
                .investigators
                .values()
                .map(|investigator| place(state, investigator.current_location)),
        );
        part.record(
            Zone::EnemyPlaces,
            state.enemies.values().map(|enemy| {
                let place = place(state, enemy.current_location);
                match state.engaged_investigator(enemy.id) {
                    Some(id) => format!("{place}, engaged with investigator {}", id.0),
                    None => place,
                }
            }),
        );
        part.record_chaos_bag(state);
        let in_play = cards_in_play(state);
        for (zone, count) in [
            (Zone::Clues, (|tokens| tokens.clues) as fn(&Tokens) -> u8),
            (Zone::Doom, |tokens| tokens.doom),
            (Zone::Damage, |tokens| tokens.damage),
            (Zone::Horror, |tokens| tokens.horror),
        ] {
            part.record(
                zone,
                in_play
                    .iter()
                    .map(|(code, tokens)| format!("{code}: {}", count(tokens))),
            );
        }
        Some(part)
    }

    /// The first zone in which `current` differs from `self`, or `None` if the
    /// same things were decided.
    #[must_use]
    pub fn first_difference(&self, current: &Self) -> Option<FingerprintMismatch> {
        for (stored, now) in self.0.iter().zip(&current.0) {
            // A zone of a card only one side has, such as a location's
            // attachments: the list of those cards comes first, so this is
            // reached only if the ids differ and the codes don't.
            if stored.zone != now.zone {
                return Some(FingerprintMismatch {
                    zone: stored.zone,
                    position: 0,
                });
            }
            if let Some(position) = first_differing(stored.entries.iter(), now.entries.iter()) {
                return Some(FingerprintMismatch {
                    zone: stored.zone,
                    position,
                });
            }
        }
        let shorter = self.0.len().min(current.0.len());
        let unmatched = self.0.get(shorter).or_else(|| current.0.get(shorter));
        unmatched.map(|record| FingerprintMismatch {
            zone: record.zone,
            position: 0,
        })
    }

    fn record(&mut self, zone: Zone, entries: impl IntoIterator<Item = impl ToString>) {
        self.0.push(ZoneRecord {
            zone,
            entries: entries.into_iter().map(|entry| entry.to_string()).collect(),
        });
    }

    fn record_investigators(&mut self, state: &GameState) {
        self.record(
            Zone::Investigators,
            state
                .investigators
                .values()
                .map(|investigator| &investigator.investigator_card.code),
        );
    }

    /// The zones `investigator`'s deck is dealt into.
    fn record_dealt(&mut self, investigator: &Investigator) {
        let id = investigator.id;
        self.record(Zone::Hand(id), &investigator.hand);
        self.record(Zone::Deck(id), &investigator.deck);
        self.record(Zone::OpeningHandSetAside(id), &investigator.setaside);
    }

    fn record_chaos_bag(&mut self, state: &GameState) {
        let tokens = state.chaos_bag.tokens.iter().copied();
        self.record(Zone::ChaosBag, tokens.map(token_name));
    }
}

/// Whether the scenario's setup in `state`, and everything it raised, has
/// resolved, which is when the game gets its first round position.
#[must_use]
pub fn setup_has_finished(state: &GameState) -> bool {
    state.round_position.is_some()
}

/// The codes of `cards`, in order.
fn codes(cards: &[CardInPlay]) -> impl Iterator<Item = &CardCode> {
    cards.iter().map(|card| &card.code)
}

/// The code of the location at `id`, or `"nowhere"` for none.
fn place(state: &GameState, id: Option<LocationId>) -> String {
    id.and_then(|id| state.locations.get(&id)).map_or_else(
        || "nowhere".to_owned(),
        |location| location.code.to_string(),
    )
}

/// The tokens on one card in play.
#[derive(Default)]
struct Tokens {
    clues: u8,
    doom: u8,
    damage: u8,
    horror: u8,
}

impl Tokens {
    fn on(card: &CardInPlay) -> Self {
        Self {
            clues: card.clues,
            doom: card.doom,
            damage: card.accumulated_damage,
            horror: card.accumulated_horror,
        }
    }
}

/// Every card in play that can hold a token, with the tokens on it: each
/// investigator by id, with their play and threat areas, each location with the
/// cards at it, each enemy with its attachments, then the current agenda. An
/// investigator's clues are counted on their card.
fn cards_in_play(state: &GameState) -> Vec<(&CardCode, Tokens)> {
    fn instance(card: &CardInPlay) -> (&CardCode, Tokens) {
        (&card.code, Tokens::on(card))
    }
    let mut cards = Vec::new();
    for investigator in state.investigators.values() {
        let (code, mut tokens) = instance(&investigator.investigator_card);
        tokens.clues = tokens.clues.saturating_add(investigator.clues);
        cards.push((code, tokens));
        cards.extend(investigator.play_and_threat_area().map(instance));
    }
    for location in state.locations.values() {
        let clues = location.clues;
        let tokens = Tokens {
            clues,
            ..Tokens::default()
        };
        cards.push((&location.code, tokens));
        cards.extend(location.attachments.iter().map(instance));
        cards.extend(location.cards_at_location.iter().map(instance));
    }
    for enemy in state.enemies.values() {
        // TODO(#792): an enemy's doom.
        let damage = enemy.damage;
        let tokens = Tokens {
            damage,
            ..Tokens::default()
        };
        cards.push((&enemy.code, tokens));
        cards.extend(enemy.attachments.iter().map(instance));
    }
    if let Some(agenda) = state.agenda_deck.get(state.agenda_index) {
        let doom = state.agenda_doom;
        let tokens = Tokens {
            doom,
            ..Tokens::default()
        };
        cards.push((&agenda.code, tokens));
    }
    cards
}

/// A chaos token's name in the fingerprint: a numeric token as its signed
/// modifier (`"0"`, `"-2"`, `"+1"`), any other token by its variant name
/// (`"Skull"`, `"AutoFail"`).
fn token_name(token: ChaosToken) -> String {
    match token {
        ChaosToken::Numeric(0) => "0".to_owned(),
        ChaosToken::Numeric(n) => format!("{n:+}"),
        // Every symbol token is named by its variant.
        other => format!("{other:?}"),
    }
}

/// The position of the first differing entry of two sequences, or `None` if
/// they are equal.
fn first_differing<T: PartialEq>(
    mut stored: impl Iterator<Item = T>,
    mut current: impl Iterator<Item = T>,
) -> Option<usize> {
    let mut position = 0;
    loop {
        match (stored.next(), current.next()) {
            (None, None) => return None,
            (Some(a), Some(b)) if a == b => position += 1,
            _ => return Some(position),
        }
    }
}

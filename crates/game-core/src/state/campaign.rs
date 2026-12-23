//! The campaign record: what a campaign carries from one scenario to the next.
//!
//! [`GameState`](crate::state::GameState) holds one and changes it in place.
//! Everyone reads it, through
//! [`campaign_record`](crate::state::GameState::campaign_record), and only the
//! engine's exits write it, so the mutators here are crate-private. A record no
//! game holds is built by value, with [`CampaignRecord::with_investigator`],
//! [`CampaignRecord::with_note`], [`CampaignRecord::with_crossed_out_note`] and
//! [`CampaignRecord::with_listed_card`], and starts the next game.

use std::borrow::Cow;
use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use serde::{Deserialize, Serialize};

use crate::event::TraumaKind;
use crate::state::ChaosBag;

/// The difficulty a campaign is played at, chosen once for all of it.
///
/// Campaign guide, Campaign Setup: *"There are four levels of difficulty in Arkham
/// Horror: The Card Game: Easy, Standard, Hard, and Expert. The players decide
/// which difficulty best suits their group, and they keep this difficulty for
/// the duration of the campaign."*
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Difficulty {
    /// *"I want to experience the story"*.
    Easy,
    /// *"I want a challenge"*.
    Standard,
    /// *"I want a true nightmare"*.
    Hard,
    /// *"I want Arkham Horror"*.
    Expert,
}

/// Whether an investigator can still be played in this campaign.
///
/// Stored rather than derived from trauma, because a resolution can also kill
/// an investigator outright. It is set the moment trauma reaches the printed
/// health or sanity, and once killed or insane an investigator stays so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum InvestigatorFate {
    /// Neither killed nor driven insane.
    #[default]
    Alive,
    /// Killed. `glossary/Campaign_Play.md`: *"If an investigator has physical
    /// trauma equal to his or her printed health, the investigator is
    /// killed."*
    Killed,
    /// Driven insane, the same for mental trauma and printed sanity.
    Insane,
}

/// What a campaign carries for one investigator. A blank one, its `Default`,
/// is an investigator new to the campaign.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InvestigatorRecord {
    /// Physical trauma: the damage they begin each later scenario with.
    pub physical_trauma: u8,
    /// Mental trauma: the horror they begin each later scenario with.
    pub mental_trauma: u8,
    /// All the experience they have earned, spent or not.
    pub experience_earned: u32,
    /// The story assets and weaknesses they have earned, in the order earned.
    /// A card offered at a scenario's end is written here by the Start after
    /// its offer is accepted.
    pub earned_cards: Vec<CardCode>,
    /// The basic weaknesses drawn for them at Begin campaign, which every
    /// Start seats in their deck. A record stored before they
    /// were dealt reads with none.
    #[serde(default)]
    pub basic_weaknesses: Vec<CardCode>,
    /// Alive, killed or insane.
    pub fate: InvestigatorFate,
}

/// A campaign note as the campaign guide prints it, after its *"record
/// that"*: "your house is still standing".
///
/// The whole phrase is the note's identity, so each is written once, as a
/// constant of the campaign it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CampaignNote(Cow<'static, str>);

impl CampaignNote {
    /// The note `phrase`, for a `const`.
    #[must_use]
    pub const fn from_static(phrase: &'static str) -> Self {
        Self(Cow::Borrowed(phrase))
    }

    /// The printed phrase.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of a list of cards in the campaign log, as its sheet prints it:
/// "Cultists Who Got Away".
///
/// A type of its own, so a list's name can't be asked after as a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CampaignListName(Cow<'static, str>);

impl CampaignListName {
    /// The list named `name`, for a `const`.
    #[must_use]
    pub const fn from_static(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    /// The printed name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One line of the campaign log's notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedNote {
    /// What was recorded.
    pub note: CampaignNote,
    /// Whether it has been crossed out since: kept to be read, and otherwise
    /// ignored.
    pub crossed_out: bool,
}

/// One named list of the campaign log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedList {
    /// The list's name.
    pub name: CampaignListName,
    /// The cards recorded under it, in the order they were recorded.
    pub cards: Vec<CardCode>,
}

/// The campaign log: the notes a campaign has recorded, and its named lists of
/// cards, each in the order they were recorded.
///
/// It knows no campaign's phrases. Each campaign's are constants beside its
/// cards.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CampaignLog {
    notes: Vec<LoggedNote>,
    /// TODO(#1684): the engine's exit that adds a card to a list. No game
    /// writes one until then.
    lists: Vec<LoggedList>,
}

impl CampaignLog {
    /// Whether `note` is recorded. A crossed-out note is not. Campaign guide,
    /// The Campaign Log: *"If the players are instructed to cross out one of
    /// these notes, the crossed-off note is ignored for the remainder of the
    /// campaign."*
    #[must_use]
    pub fn is_recorded(&self, note: &CampaignNote) -> bool {
        self.notes
            .iter()
            .any(|logged| logged.note == *note && !logged.crossed_out)
    }

    /// Every note, crossed-out ones included, to show to a reader. Ask whether
    /// one is recorded with [`is_recorded`](Self::is_recorded).
    #[must_use]
    pub fn notes(&self) -> &[LoggedNote] {
        &self.notes
    }

    /// Every named list.
    #[must_use]
    pub fn lists(&self) -> &[LoggedList] {
        &self.lists
    }

    /// Record `note`, as a new line. Returns whether it changed the log: a
    /// note already recorded is not recorded twice.
    pub(crate) fn record(&mut self, note: CampaignNote) -> bool {
        if self.is_recorded(&note) {
            return false;
        }
        self.notes.push(LoggedNote {
            note,
            crossed_out: false,
        });
        true
    }

    /// Cross out `note`. Returns whether it changed the log: a note that isn't
    /// recorded can't be crossed out.
    pub(crate) fn cross_out(&mut self, note: &CampaignNote) -> bool {
        let recorded = self
            .notes
            .iter_mut()
            .find(|logged| logged.note == *note && !logged.crossed_out);
        let Some(logged) = recorded else {
            return false;
        };
        logged.crossed_out = true;
        true
    }

    /// Add `card` at the end of the list `name`, which it starts if the log
    /// has none.
    fn add_to_list(&mut self, name: CampaignListName, card: CardCode) {
        match self.lists.iter_mut().find(|list| list.name == name) {
            Some(list) => list.cards.push(card),
            None => self.lists.push(LoggedList {
                name,
                cards: vec![card],
            }),
        }
    }
}

/// Everything a campaign carries from one scenario to the next.
///
/// The bag is the campaign's, beside the one the game draws from
/// ([`GameState::chaos_bag`](crate::state::GameState::chaos_bag)): both start
/// from the same tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignRecord {
    difficulty: Difficulty,
    chaos_bag: ChaosBag,
    investigators: BTreeMap<CardCode, InvestigatorRecord>,
    log: CampaignLog,
}

impl CampaignRecord {
    /// The record of a campaign nobody has played yet: no investigator, and an
    /// empty log.
    #[must_use]
    pub fn new(difficulty: Difficulty, chaos_bag: ChaosBag) -> Self {
        Self {
            difficulty,
            chaos_bag,
            investigators: BTreeMap::new(),
            log: CampaignLog::default(),
        }
    }

    /// This record with `entry` as the investigator `code`'s, in place of any
    /// they had.
    #[must_use]
    pub fn with_investigator(
        mut self,
        code: impl Into<CardCode>,
        entry: InvestigatorRecord,
    ) -> Self {
        self.investigators.insert(code.into(), entry);
        self
    }

    /// This record with `note` in its log. A note already recorded is not
    /// recorded twice.
    #[must_use]
    pub fn with_note(mut self, note: CampaignNote) -> Self {
        self.log.record(note);
        self
    }

    /// This record with `note` crossed out in its log, recorded there first
    /// if it wasn't.
    #[must_use]
    pub fn with_crossed_out_note(mut self, note: &CampaignNote) -> Self {
        self.log.record(note.clone());
        self.log.cross_out(note);
        self
    }

    /// This record with `card` at the end of its log's list `name`.
    #[must_use]
    pub fn with_listed_card(mut self, name: CampaignListName, card: impl Into<CardCode>) -> Self {
        self.log.add_to_list(name, card.into());
        self
    }

    /// This record with only the entries of the investigators whose codes
    /// `keep` holds, and its log, bag and difficulty. A game is created with
    /// the records of the investigators playing its scenario, and its host
    /// keeps everyone else's.
    #[must_use]
    pub fn only_investigators(mut self, keep: &[CardCode]) -> Self {
        self.investigators.retain(|code, _| keep.contains(code));
        self
    }

    /// This record, left by a game created with
    /// [`only_investigators`](Self::only_investigators) of `stored`, merged
    /// back into `stored`: this record's investigators, log, bag and
    /// difficulty, and every investigator it doesn't hold as `stored` holds
    /// them.
    #[must_use]
    pub fn merge_back(mut self, stored: &Self) -> Self {
        for (code, entry) in &stored.investigators {
            self.investigators
                .entry(code.clone())
                .or_insert_with(|| entry.clone());
        }
        self
    }

    /// The difficulty the campaign is played at.
    #[must_use]
    pub fn difficulty(&self) -> Difficulty {
        self.difficulty
    }

    /// The campaign's chaos bag: the tokens each scenario starts with.
    #[must_use]
    pub fn chaos_bag(&self) -> &ChaosBag {
        &self.chaos_bag
    }

    /// Each investigator's entry, by the code of their investigator card.
    #[must_use]
    pub fn investigators(&self) -> &BTreeMap<CardCode, InvestigatorRecord> {
        &self.investigators
    }

    /// The investigator `code`'s entry, or a new one's if the record has
    /// none for them yet.
    #[must_use]
    pub fn investigator_entry(&self, code: &CardCode) -> InvestigatorRecord {
        self.investigators.get(code).cloned().unwrap_or_default()
    }

    /// The campaign log.
    #[must_use]
    pub fn log(&self) -> &CampaignLog {
        &self.log
    }

    /// The campaign log, to write to.
    pub(crate) fn log_mut(&mut self) -> &mut CampaignLog {
        &mut self.log
    }

    /// Give the investigator `code` a blank entry unless they have one.
    pub(crate) fn add_investigator(&mut self, code: &CardCode) {
        self.investigators.entry(code.clone()).or_default();
    }

    /// Add `amount` trauma of `kind` to the investigator `code`'s entry, and
    /// return their new total of that kind.
    pub(crate) fn add_trauma(&mut self, code: &CardCode, kind: TraumaKind, amount: u8) -> u8 {
        let entry = self
            .investigators
            .get_mut(code)
            .expect("add_trauma: seating gives every investigator an entry");
        let trauma = match kind {
            TraumaKind::Physical => &mut entry.physical_trauma,
            TraumaKind::Mental => &mut entry.mental_trauma,
        };
        *trauma = trauma.saturating_add(amount);
        *trauma
    }

    /// Add `amount` experience to the investigator `code`'s entry.
    pub(crate) fn add_experience(&mut self, code: &CardCode, amount: u32) {
        let entry = self
            .investigators
            .get_mut(code)
            .expect("add_experience: seating gives every investigator an entry");
        entry.experience_earned = entry.experience_earned.saturating_add(amount);
    }

    /// Set the investigator `code`'s fate, unless they are already killed or
    /// insane. Returns whether it changed the entry.
    pub(crate) fn set_fate(&mut self, code: &CardCode, fate: InvestigatorFate) -> bool {
        let entry = self
            .investigators
            .get_mut(code)
            .expect("set_fate: seating gives every investigator an entry");
        if entry.fate != InvestigatorFate::Alive {
            return false;
        }
        entry.fate = fate;
        true
    }
}

//! A **dev campaign**: an ordinary stored campaign, created past its lobby from
//! JSON a developer wrote instead of by playing up to there.
//!
//! [`create`] reads the JSON, checks it and stores the rows Begin campaign
//! would have left, with what the JSON adds to the campaign record. Everything
//! it leaves out is what Begin campaign gives. Its page is
//! `/auth/dev/campaign`, served only with `--dev-auth`.

use std::collections::{BTreeMap, BTreeSet};

use card_dsl::card_data::{CardCode, CardKind};
use cards::weakness_pool::{self, PoolShortfall};
use game_core::card_registry::CardRegistry;
use game_core::state::{
    CampaignListName, CampaignNote, CampaignRecord, InvestigatorFate, InvestigatorRecord,
};
use protocol::lobby::{self, DeckRefusal, ImportedDeck, Pick, MAX_PICKS};
use protocol::{card_names, AccountId, CampaignId};
use scenarios::campaign::Campaign;
use serde::Deserialize;
use serde_json::Value;
use sqlx::SqlitePool;
use thiserror::Error;

use crate::session::SessionError;
use crate::{campaign, db, id, AppState};

/// The JSON of a dev campaign: a shape of its own, not the stored record's.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DevCampaign {
    /// A [`Campaign::id`].
    campaign: String,
    /// The notes its log has recorded.
    #[serde(default)]
    notes: Vec<String>,
    /// The notes recorded and then crossed out.
    #[serde(default)]
    crossed_out: Vec<String>,
    /// The cards of its log's lists, by the list's name.
    #[serde(default)]
    lists: BTreeMap<String, Vec<CardCode>>,
    /// Its investigators, in seating order.
    investigators: Vec<DevInvestigator>,
}

/// One investigator of a [`DevCampaign`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DevInvestigator {
    /// What the lobby's import box takes: an arkham.build link, or the
    /// exported JSON, as a string or as an object.
    deck: Value,
    #[serde(default)]
    physical_trauma: u8,
    #[serde(default)]
    mental_trauma: u8,
    #[serde(default)]
    experience: u32,
    #[serde(default)]
    earned_cards: Vec<CardCode>,
    /// The basic weakness they have, or `None` to be dealt one.
    basic_weakness: Option<CardCode>,
}

/// Why JSON created no campaign. Nothing was stored.
#[derive(Debug, Error)]
pub(crate) enum CreateError {
    /// The JSON is at fault.
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The campaign couldn't be stored.
    #[error(transparent)]
    Failed(#[from] SessionError),
}

/// What is wrong with the JSON, in the words the page shows.
#[derive(Debug, Error)]
pub(crate) enum Refusal {
    /// It doesn't parse, or has a field a dev campaign doesn't.
    #[error("The JSON doesn't read: {0}.")]
    Json(#[from] serde_json::Error),
    /// The server doesn't know the campaign.
    #[error("There is no campaign \"{id}\". The campaigns are: {known}.")]
    UnknownCampaign { id: String, known: String },
    /// The campaign's scenarios record no such note.
    #[error("{campaign} has no note \"{note}\". Its notes are: {known}.")]
    UnknownNote {
        campaign: &'static str,
        note: String,
        known: String,
    },
    /// The campaign's log has no such list.
    #[error("{campaign} has no list \"{list}\". Its lists are: {known}.")]
    UnknownList {
        campaign: &'static str,
        list: String,
        known: String,
    },
    /// The corpus doesn't hold a card in a list.
    #[error("There is no card {code}, in the list \"{list}\".")]
    UnknownCard { list: String, code: CardCode },
    /// Nobody would play.
    #[error("The campaign needs at least one investigator.")]
    NoInvestigator,
    /// An earned card can't be played.
    #[error("Investigator {position} can't have earned {card}: Eldritch can't play it.")]
    UnplayableEarnedCard { position: usize, card: String },
    /// A basic weakness named isn't one Begin campaign could deal.
    #[error("Investigator {position}'s basic weakness {card} isn't in the weakness pool.")]
    NotInWeaknessPool { position: usize, card: String },
    /// One basic weakness is named more often than the pool holds it.
    #[error("The weakness pool has no copy of {card} left for investigator {position}.")]
    NoCopyLeft { position: usize, card: String },
    /// The pool runs out before everyone has a basic weakness.
    #[error("The weakness pool runs out: {0}.")]
    PoolShortfall(#[from] PoolShortfall),
    /// The lobby would refuse the deck too.
    #[error("Investigator {position}'s deck: {reason}")]
    Deck { position: usize, reason: String },
    /// The deck's investigator is a card of another type.
    #[error("Investigator {position}'s deck: {card} isn't an investigator.")]
    NotAnInvestigator { position: usize, card: String },
    /// One investigator is in the campaign twice.
    #[error("{investigator} is in the campaign twice.")]
    Twice { investigator: String },
    /// More are alive than a scenario seats.
    #[error("{alive} living investigators are too many: a scenario seats {MAX_PICKS}.")]
    TooManyAlive { alive: usize },
}

/// Create the campaign `json` describes for `account`, which is its creator and
/// its only member and holds every investigator; return its id. It is before
/// its first scenario, with every living investigator ready.
///
/// # Errors
///
/// [`CreateError::Refused`] says what is wrong with the JSON, and
/// [`CreateError::Failed`] that the campaign couldn't be stored. Either way
/// nothing is stored.
pub(crate) async fn create(
    state: &AppState,
    account: AccountId,
    json: &str,
) -> Result<CampaignId, CreateError> {
    let cards = state.registries.cards;
    let DevCampaign {
        campaign,
        notes,
        crossed_out,
        lists,
        investigators,
    } = serde_json::from_str(json).map_err(Refusal::from)?;
    let campaign = state
        .campaigns
        .find(&campaign)
        .ok_or_else(|| Refusal::UnknownCampaign {
            id: campaign,
            known: listed(state.campaigns.0.iter().map(|known| known.id)),
        })?;
    let record = with_log(
        campaign.new_standard_record(),
        &campaign,
        cards,
        &notes,
        &crossed_out,
        lists,
    )?;
    if investigators.is_empty() {
        return Err(Refusal::NoInvestigator.into());
    }
    check_earned_cards(&investigators, cards)?;
    let weaknesses = basic_weaknesses(&investigators, cards)?;
    let mut seats = Vec::new();
    for ((position, investigator), weakness) in (1..).zip(investigators).zip(weaknesses) {
        seats.push(seat(state, position, investigator, weakness).await?);
    }
    check_seating(&seats, cards)?;
    Ok(store(&state.db, &campaign, account, record, seats).await?)
}

/// `record` with its log as the JSON has it: `notes` recorded, `crossed_out`
/// recorded and crossed out, and `lists` filled.
fn with_log(
    mut record: CampaignRecord,
    campaign: &Campaign,
    cards: &CardRegistry,
    notes: &[String],
    crossed_out: &[String],
    lists: BTreeMap<String, Vec<CardCode>>,
) -> Result<CampaignRecord, Refusal> {
    let note_named = |phrase: &String| {
        campaign
            .notes
            .iter()
            .find(|note| note.as_str() == phrase)
            .ok_or_else(|| Refusal::UnknownNote {
                campaign: campaign.name,
                note: phrase.clone(),
                known: listed(campaign.notes.iter().map(CampaignNote::as_str)),
            })
    };
    for phrase in notes {
        record = record.with_note(note_named(phrase)?.clone());
    }
    for phrase in crossed_out {
        record = record.with_crossed_out_note(note_named(phrase)?);
    }
    for (name, codes) in lists {
        let Some(list) = campaign.lists.iter().find(|list| list.as_str() == name) else {
            return Err(Refusal::UnknownList {
                campaign: campaign.name,
                list: name,
                known: listed(campaign.lists.iter().map(CampaignListName::as_str)),
            });
        };
        for code in codes {
            if cards.metadata_for(&code).is_none() {
                return Err(Refusal::UnknownCard { list: name, code });
            }
            record = record.with_listed_card(list.clone(), code);
        }
    }
    Ok(record)
}

/// Refuse a card earned that `cards` can't play: Start would refuse the deck
/// it is seated in.
fn check_earned_cards(
    investigators: &[DevInvestigator],
    cards: &CardRegistry,
) -> Result<(), Refusal> {
    for (position, investigator) in (1..).zip(investigators) {
        for code in &investigator.earned_cards {
            if !cards.is_playable(code) {
                return Err(Refusal::UnplayableEarnedCard {
                    position,
                    card: name_and_code(cards, code),
                });
            }
        }
    }
    Ok(())
}

/// Each investigator's basic weakness, in seating order: the one they name, and
/// for the rest one dealt from what all of those leave in the pool.
fn basic_weaknesses(
    investigators: &[DevInvestigator],
    cards: &CardRegistry,
) -> Result<Vec<CardCode>, Refusal> {
    let pool = cards.weakness_pool();
    let mut left = pool.to_vec();
    for (position, investigator) in (1..).zip(investigators) {
        let Some(named) = &investigator.basic_weakness else {
            continue;
        };
        let Some(copy) = left.iter().position(|code| code == named) else {
            let card = name_and_code(cards, named);
            return Err(if pool.contains(named) {
                Refusal::NoCopyLeft { position, card }
            } else {
                Refusal::NotInWeaknessPool { position, card }
            });
        };
        left.remove(copy);
    }
    let unnamed = investigators
        .iter()
        .filter(|investigator| investigator.basic_weakness.is_none())
        .count();
    let mut dealt =
        weakness_pool::deal_basic_weaknesses(&left, unnamed, id::random_index)?.into_iter();
    Ok(investigators
        .iter()
        .map(|investigator| {
            investigator.basic_weakness.clone().unwrap_or_else(|| {
                dealt
                    .next()
                    .expect("basic_weaknesses: one is dealt for each investigator naming none")
            })
        })
        .collect())
}

/// An investigator of the new campaign: their deck, and their entry in its
/// record.
struct Seat {
    deck: ImportedDeck,
    entry: InvestigatorRecord,
}

impl Seat {
    /// Their card code.
    fn code(&self) -> &CardCode {
        &self.deck.decklist.investigator
    }

    /// Whether they can still be played.
    fn is_alive(&self) -> bool {
        self.entry.fate == InvestigatorFate::Alive
    }
}

/// The [`Seat`] of `investigator`, at `position` (from 1), with `weakness` as
/// their basic weakness: their deck read as the lobby's import reads one, and
/// their fate worked out from their trauma.
async fn seat(
    state: &AppState,
    position: usize,
    investigator: DevInvestigator,
    weakness: CardCode,
) -> Result<Seat, Refusal> {
    let cards = state.registries.cards;
    let pasted = match investigator.deck {
        Value::String(pasted) => pasted,
        exported => exported.to_string(),
    };
    let deck = state
        .arkham_build
        .import(&pasted, cards)
        .await
        .map_err(|reason| Refusal::Deck {
            position,
            reason: deck_reason(cards, &pasted, &reason),
        })?;
    let code = &deck.decklist.investigator;
    let Some(CardKind::Investigator { health, sanity, .. }) =
        cards.metadata_for(code).map(|card| &card.kind)
    else {
        return Err(Refusal::NotAnInvestigator {
            position,
            card: name_and_code(cards, code),
        });
    };
    let entry = InvestigatorRecord {
        physical_trauma: investigator.physical_trauma,
        mental_trauma: investigator.mental_trauma,
        experience_earned: investigator.experience,
        earned_cards: investigator.earned_cards,
        basic_weaknesses: vec![weakness],
        fate: fate(
            (investigator.physical_trauma, *health),
            (investigator.mental_trauma, *sanity),
        ),
    };
    Ok(Seat { deck, entry })
}

/// The fate of an investigator whose trauma of each kind is given with the
/// **printed** health or sanity it is compared with.
/// `glossary/Killed_Insane_Investigators.md`: *"An investigator with physical
/// trauma equal to or higher than his or her printed health is killed."* and
/// *"An investigator with mental trauma equal to or higher than his or her
/// printed sanity is driven insane."* With both, they are killed.
fn fate((physical, health): (u8, u8), (mental, sanity): (u8, u8)) -> InvestigatorFate {
    if physical >= health {
        InvestigatorFate::Killed
    } else if mental >= sanity {
        InvestigatorFate::Insane
    } else {
        InvestigatorFate::Alive
    }
}

/// Refuse the same investigator twice, or more living ones than a scenario
/// seats.
fn check_seating(seats: &[Seat], cards: &CardRegistry) -> Result<(), Refusal> {
    let mut seen = BTreeSet::new();
    if let Some(twice) = seats.iter().find(|seat| !seen.insert(seat.code())) {
        return Err(Refusal::Twice {
            investigator: name_and_code(cards, twice.code()),
        });
    }
    let alive = seats.iter().filter(|seat| seat.is_alive()).count();
    if alive > MAX_PICKS {
        return Err(Refusal::TooManyAlive { alive });
    }
    Ok(())
}

/// Store the campaign, with `record` and an entry in it for each of `seats`,
/// in one transaction: the rows of a campaign past Begin campaign, all of whose
/// living investigators are ready and the first of them leading. Returns the
/// campaign's id.
async fn store(
    db: &SqlitePool,
    campaign: &Campaign,
    account: AccountId,
    mut record: CampaignRecord,
    seats: Vec<Seat>,
) -> Result<CampaignId, SessionError> {
    let campaign_id = id::random_campaign_id();
    let mut tx = db.begin().await?;
    campaign::insert(&mut tx, &campaign_id, campaign, account, db::unix_millis()).await?;
    let mut lead = None;
    for (position, seat) in (0..).zip(seats) {
        let investigator = seat.code().clone();
        let ready = seat.is_alive();
        if ready && lead.is_none() {
            lead = Some(investigator.clone());
        }
        let pick = Pick {
            investigator: investigator.clone(),
            account,
            deck: seat.deck,
            ready,
        };
        campaign::insert_investigator(&mut tx, &campaign_id, position, &pick).await?;
        record = record.with_investigator(investigator, seat.entry);
    }
    campaign::save_record(&mut tx, &campaign_id, &record).await?;
    campaign::set_lead(&mut tx, &campaign_id, lead.as_ref()).await?;
    tx.commit().await?;
    Ok(campaign_id)
}

/// Why the deck `pasted` was refused, in the lobby's words and on one line. A
/// link is named first; an export is too long to be.
fn deck_reason(cards: &CardRegistry, pasted: &str, reason: &DeckRefusal) -> String {
    let (sentence, unplayable) = lobby::deck_refusal_text(cards, reason);
    let sentence = if pasted.trim_start().starts_with('{') {
        sentence
    } else {
        format!("\"{pasted}\". {sentence}")
    };
    if unplayable.is_empty() {
        sentence
    } else {
        format!("{sentence} {}.", unplayable.join(", "))
    }
}

/// The card `code` as a refusal names it: its name, with its level, and its
/// code, or the code alone for one the corpus doesn't hold.
fn name_and_code(cards: &CardRegistry, code: &CardCode) -> String {
    if cards.metadata_for(code).is_some() {
        format!("{} ({code})", card_names::card_name_with_level(cards, code))
    } else {
        code.to_string()
    }
}

/// `values`, each in quotation marks, on one line.
fn listed<'a>(values: impl Iterator<Item = &'a str>) -> String {
    values
        .map(|value| format!("\"{value}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

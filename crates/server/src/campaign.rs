//! A campaign's rows: the campaign, its members and its investigators, as
//! stored (ADR 0026).
//!
//! A campaign is a `campaigns` row, with its lead, its campaign record and
//! its current game, its investigators' `campaign_investigators` rows and its
//! members' `campaign_members` rows, all of which outlive Start: every account
//! that opens the campaign's link becomes a member. Its stage follows from the
//! row: in its lobby until Begin campaign writes the record, then on its
//! campaign page until Start names a current game. An investigator's row is
//! the only place its holder is stored: a live game's assignment is built from
//! the rows, and a reassignment during the game writes them. The rules are
//! [`protocol::lobby::Lobby`]'s and [`protocol::campaign_page::CampaignPage`]'s;
//! this module only moves their rows in and out.

use std::fmt::Display;

use card_dsl::card_data::CardCode;
use cards::decklist::Decklist;
use game_core::engine::Registries;
use game_core::scenario::{ScenarioId, ScenarioRegistry};
use game_core::state::{CampaignLog, CampaignRecord, InvestigatorFate};
use protocol::campaign_page::{CampaignInvestigator, CampaignPage, CampaignPageView};
use protocol::campaign_so_far::CampaignSoFar;
use protocol::lobby::{ImportedDeck, Lobby, LobbyView, Member, Pick};
use protocol::membership::Membership;
use protocol::offer::OfferAnswers;
use protocol::scenario_result::FinishedScenario;
use protocol::{AccountId, CampaignId, GameId};
use scenarios::campaign::{Campaign, PlayedScenario};
use sqlx::{Sqlite, SqliteConnection, SqlitePool};

use crate::session::{SessionError, UnresumableReason};
use crate::{scenario_result, Campaigns};

/// The version of a stored campaign record's shape.
///
/// Bumped whenever [`CampaignRecord`]'s serialized shape changes; a record
/// stored under any other version leaves its campaign unresumable
/// ([`UnresumableReason::RecordVersion`]).
pub const RECORD_FORMAT_VERSION: i64 = 1;

/// A `campaigns` row, as [`read`] reads it back.
pub(crate) struct CampaignRow {
    /// Which campaign is played: a [`Campaign::id`].
    pub(crate) campaign: String,
    /// The account that created it.
    pub(crate) creator: AccountId,
    /// The campaign record Begin campaign wrote, or `None` in the lobby.
    pub(crate) record: Option<StoredRecord>,
    /// The game being played, or `None` in the lobby and on the campaign
    /// page.
    pub(crate) current_game: Option<GameId>,
    /// When its players ended it, in unix millis, or `None` while they
    /// haven't.
    pub(crate) ended_at: Option<i64>,
}

/// A campaign record as its row stores it, not yet read.
pub(crate) struct StoredRecord {
    /// The [`RECORD_FORMAT_VERSION`] it was written in.
    format: i64,
    /// Its JSON.
    json: String,
}

impl StoredRecord {
    /// The campaign record this is.
    ///
    /// # Errors
    ///
    /// [`UnresumableReason::RecordVersion`] if it was written in a format
    /// this build doesn't read, and [`UnresumableReason::Record`] if its JSON
    /// doesn't parse: the campaign is unresumable, and stays listed and
    /// deletable.
    pub(crate) fn read(&self) -> Result<CampaignRecord, UnresumableReason> {
        if self.format != RECORD_FORMAT_VERSION {
            return Err(UnresumableReason::RecordVersion { found: self.format });
        }
        serde_json::from_str(&self.json)
            .map_err(|error| UnresumableReason::Record(error.to_string()))
    }
}

/// Which stage a campaign's row says it is at.
pub(crate) enum RowStage<'a> {
    /// Its lobby: Begin campaign hasn't written a record.
    Lobby,
    /// Its campaign page: Begin campaign wrote a record, and no game is being
    /// played.
    CampaignPage,
    /// This game is being played.
    Game(&'a GameId),
}

impl CampaignRow {
    /// Which stage the row is at: the one place that reads it from the row.
    pub(crate) fn stage(&self) -> RowStage<'_> {
        match (&self.current_game, &self.record) {
            (Some(game_id), _) => RowStage::Game(game_id),
            (None, Some(_)) => RowStage::CampaignPage,
            (None, None) => RowStage::Lobby,
        }
    }

    /// The campaign it plays, of `campaigns`.
    ///
    /// # Errors
    ///
    /// [`UnresumableReason::UnknownCampaign`] if this build doesn't know it:
    /// the campaign is unresumable, and stays listed and deletable.
    pub(crate) fn find_campaign(
        &self,
        campaigns: Campaigns,
    ) -> Result<Campaign, UnresumableReason> {
        campaigns
            .find(&self.campaign)
            .ok_or_else(|| UnresumableReason::UnknownCampaign(self.campaign.clone()))
    }
}

/// The scenario `campaign` plays next, as its sequence names it after
/// `played`, the scenarios it has played in the order they finished, with
/// `log`, its stored record's campaign log.
///
/// # Errors
///
/// [`UnresumableReason::NoNextScenario`] if the sequence names none: the
/// campaign is over, which has no page yet, so it is listed as unresumable
/// and stays deletable. TODO(#1671): a finished campaign's page.
pub(crate) fn next_scenario(
    campaign: &Campaign,
    played: &[PlayedScenario],
    log: &CampaignLog,
) -> Result<ScenarioId, UnresumableReason> {
    (campaign.next_scenario)(played, log).ok_or(UnresumableReason::NoNextScenario {
        played: played.len(),
    })
}

/// The scenario a campaign plays first: what its sequence names with no
/// scenario played and an empty log, as in its lobby.
///
/// # Errors
///
/// As [`next_scenario`], which no campaign the server plays meets: Night of
/// the Zealot's
/// `the_three_scenarios_follow_each_other_and_then_the_campaign_is_over`
/// proves it begins with a scenario.
pub(crate) fn first_scenario(campaign: &Campaign) -> Result<ScenarioId, UnresumableReason> {
    next_scenario(campaign, &[], &CampaignLog::default())
}

/// The campaign page of the campaign `campaign_id`, of `campaign` and created
/// by `creator`, whose row stores `stored` as its record: read from the
/// database, with the record read, and the scenario [`page_scenario`] names,
/// built if `registries` has its module. It has ended if its players ended
/// it, or if nobody at all can play it among the investigators `registries`
/// can play ([`CampaignPage::with_ended`]).
///
/// # Errors
///
/// The outer error if the database failed, as [`campaign_page`]. The inner
/// one if the record or a stored result doesn't read, or the sequence names
/// no scenario: the campaign is unresumable, and stays listed and deletable.
pub(crate) async fn read_page(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    campaign: &Campaign,
    registries: Registries,
    creator: AccountId,
    stored: &StoredRecord,
) -> Result<Result<CampaignPage, UnresumableReason>, sqlx::Error> {
    let record = match stored.read() {
        Ok(record) => record,
        Err(reason) => return Ok(Err(reason)),
    };
    let (scenario_id, finished) = match page_scenario(db, campaign_id, campaign, &record).await? {
        Ok(page_scenario) => page_scenario,
        Err(reason) => return Ok(Err(reason)),
    };
    let answers = match offer_answers(db, campaign_id).await? {
        Ok(answers) => answers,
        Err(reason) => return Ok(Err(reason)),
    };
    campaign_page(db, campaign_id, scenario_id, registries, creator, record)
        .await
        .map(|page| Ok(page.with_finished(finished, answers)))
}

/// [`read_page`] of the page `row`, the campaign `campaign_id`'s, is on, or
/// goes back to once its current game is over.
///
/// # Errors
///
/// As [`read_page`], and the inner error too if the row stores no record.
pub(crate) async fn read_row_page(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    campaign: &Campaign,
    registries: Registries,
    row: &CampaignRow,
) -> Result<Result<CampaignPage, UnresumableReason>, sqlx::Error> {
    let Some(record) = &row.record else {
        return Ok(Err(UnresumableReason::Record("none is stored".into())));
    };
    read_page(db, campaign_id, campaign, registries, row.creator, record).await
}

/// The answers the campaign `campaign_id` stores to its last scenario's
/// offers, or `None` while none is answered.
///
/// # Errors
///
/// The outer error if the database failed. The inner one if they don't
/// parse: the campaign is unresumable, and stays listed and deletable.
async fn offer_answers(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Result<Option<OfferAnswers>, UnresumableReason>, sqlx::Error> {
    let (json,): (Option<String>,) =
        sqlx::query_as("SELECT offer_answers FROM campaigns WHERE campaign_id = ?")
            .bind(campaign_id.as_str())
            .fetch_one(db)
            .await?;
    Ok(json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| UnresumableReason::OfferAnswers(error.to_string())))
}

/// Store `answers` as the campaign `campaign_id`'s answers to its last
/// scenario's offers, on `tx`.
///
/// # Errors
///
/// The database failed, or the answers failed to serialize.
pub(crate) async fn save_offer_answers(
    tx: &mut SqliteConnection,
    campaign_id: &CampaignId,
    answers: &OfferAnswers,
) -> Result<(), SessionError> {
    sqlx::query("UPDATE campaigns SET offer_answers = ? WHERE campaign_id = ?")
        .bind(serde_json::to_string(answers)?)
        .bind(campaign_id.as_str())
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// The scenario the campaign `campaign_id`, of `campaign`, plays next on its
/// campaign page, whose stored record is `record`: what its sequence names
/// after its stored results, with the record's log. Beside it, the scenarios it
/// has finished, in the order they finished.
///
/// # Errors
///
/// The outer error if the database failed. The inner one if a stored result
/// doesn't read, or the sequence names no scenario: the campaign is
/// unresumable, and stays listed and deletable.
async fn page_scenario(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    campaign: &Campaign,
    record: &CampaignRecord,
) -> Result<Result<(ScenarioId, Vec<FinishedScenario>), UnresumableReason>, sqlx::Error> {
    let results = scenario_result::stored_results(db, campaign_id).await?;
    Ok(results.read().and_then(|finished| {
        let next = next_scenario(campaign, &scenario_result::played(&finished), record.log())?;
        Ok((next, finished))
    }))
}

/// Store a new campaign of `campaign` under `campaign_id`, created by
/// `creator` at `created_at` (unix millis), with the creator as its first
/// member.
///
/// # Errors
///
/// The database failed, or `campaign_id` is taken.
pub(crate) async fn create(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    campaign: &Campaign,
    creator: AccountId,
    created_at: i64,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO campaigns (campaign_id, campaign, creator, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(campaign_id.as_str())
    .bind(campaign.id)
    .bind(creator.0)
    .bind(created_at)
    .execute(&mut *tx)
    .await?;
    add_member(&mut *tx, campaign_id, creator).await?;
    tx.commit().await
}

/// The `campaigns` row stored under `campaign_id`, or `None` if none is.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn read(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Option<CampaignRow>, sqlx::Error> {
    let row: Option<RowColumns> = sqlx::query_as(
        "SELECT campaign, creator, record_format, record, current_game, ended_at \
         FROM campaigns WHERE campaign_id = ?",
    )
    .bind(campaign_id.as_str())
    .fetch_optional(db)
    .await?;
    Ok(row.map(campaign_row))
}

/// The columns of a `campaigns` row that a [`CampaignRow`] holds.
#[derive(sqlx::FromRow)]
struct RowColumns {
    campaign: String,
    creator: i64,
    record_format: Option<i64>,
    record: Option<String>,
    current_game: Option<String>,
    ended_at: Option<i64>,
}

/// The row `columns` hold.
fn campaign_row(columns: RowColumns) -> CampaignRow {
    CampaignRow {
        campaign: columns.campaign,
        creator: AccountId(columns.creator),
        record: columns
            .record_format
            .zip(columns.record)
            .map(|(format, json)| StoredRecord { format, json }),
        current_game: columns.current_game.map(GameId::new),
        ended_at: columns.ended_at,
    }
}

/// The lobby of the campaign `campaign_id`, which plays the one whose
/// [`Campaign::id`] is `campaign`, begins with `scenario_id` and was created by
/// `creator`: its members with their display names, and its investigators as
/// picks.
///
/// # Errors
///
/// As [`picks`].
pub(crate) async fn lobby(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    campaign: String,
    scenario_id: ScenarioId,
    creator: AccountId,
) -> Result<Lobby, sqlx::Error> {
    let membership = Membership::new(creator, named_members(db, campaign_id).await?);
    let picks = picks(db, campaign_id).await?;
    Ok(Lobby::new(campaign, scenario_id, membership).with_picks(picks))
}

/// Whether `scenarios` has the module of `scenario_id`, so Start can play it:
/// worked out whenever a page is read, so a deploy that builds the scenario
/// lets the campaign go on.
pub(crate) fn is_built(scenarios: ScenarioRegistry, scenario_id: &ScenarioId) -> bool {
    (scenarios.module_for)(scenario_id).is_some()
}

/// The campaign page of the campaign `campaign_id`, whose next scenario is
/// built if `scenarios` has its module, created by `creator`: which campaign it
/// plays, its members with their display names, its investigators in seating
/// order with their ready marks and whether they sit out, its lead, if any, and
/// whether its players ended it. It reads neither the record nor the stored
/// results, so each investigator's fate is the default and it holds no
/// campaign log, no investigator's record, no What happened and no offers, and
/// it doesn't work out whether nobody can play: [`read_page`]'s page, through
/// [`CampaignPage::new`], renders those.
///
/// # Errors
///
/// The database failed, or an investigator's stored deck doesn't read.
async fn page_view(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    scenario_id: ScenarioId,
    scenarios: &ScenarioRegistry,
    creator: AccountId,
) -> Result<CampaignPageView, sqlx::Error> {
    let (campaign, lead, ended_at): (String, Option<String>, Option<i64>) =
        sqlx::query_as("SELECT campaign, lead, ended_at FROM campaigns WHERE campaign_id = ?")
            .bind(campaign_id.as_str())
            .fetch_one(db)
            .await?;
    Ok(CampaignPageView {
        so_far: CampaignSoFar {
            campaign,
            finished: Vec::new(),
            investigators: Vec::new(),
        },
        log: CampaignLog::default(),
        scenario_built: is_built(*scenarios, &scenario_id),
        scenario_id,
        membership: Membership::new(creator, named_members(db, campaign_id).await?),
        investigators: investigators(db, campaign_id).await?,
        lead: lead.map(CardCode::new),
        offers: Vec::new(),
        ended: ended_at.is_some(),
        unresumable: None,
    })
}

/// The campaign page of the campaign `campaign_id`, as [`page_view`] reads
/// it against `registries`' scenarios, with `record`, ended if its players
/// ended it or nobody at all can play it among `registries`' investigators.
///
/// # Errors
///
/// As [`page_view`].
async fn campaign_page(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    scenario_id: ScenarioId,
    registries: Registries,
    creator: AccountId,
    record: CampaignRecord,
) -> Result<CampaignPage, sqlx::Error> {
    let view = page_view(db, campaign_id, scenario_id, registries.scenarios, creator).await?;
    Ok(CampaignPage::new(
        view.so_far.campaign,
        view.scenario_id,
        view.scenario_built,
        view.membership,
        view.investigators,
        view.lead,
        record,
    )
    .with_ended(view.ended, || registries.cards.investigators()))
}

/// The campaign `campaign_id`'s investigators, in seating order.
///
/// # Errors
///
/// As [`picks`].
pub(crate) async fn investigators(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Vec<CampaignInvestigator>, sqlx::Error> {
    Ok(investigator_rows(db, campaign_id)
        .await?
        .into_iter()
        .map(|row| CampaignInvestigator {
            investigator: row.pick.investigator,
            holder: row.pick.account,
            decklist: row.pick.deck.decklist,
            link: row.pick.deck.link,
            ready: row.pick.ready,
            sitting_out: row.sitting_out,
            first_seated_for: row.first_seated_for.map(ScenarioId::new),
            deck_updated: row.deck_updated,
            fate: InvestigatorFate::default(),
        })
        .collect())
}

/// One of a campaign's investigators, as a row of "Your campaigns" shows them.
#[derive(sqlx::FromRow)]
pub(crate) struct ListedInvestigator {
    /// Their card code.
    pub(crate) investigator: String,
    /// The account holding them.
    pub(crate) holder: i64,
    /// Whether they sit out.
    pub(crate) sitting_out: bool,
}

/// The campaign `campaign_id`'s investigators, in seating order, without their
/// decks: a deck that doesn't read keeps nobody out of the listing.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn listed_investigators(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Vec<ListedInvestigator>, sqlx::Error> {
    sqlx::query_as(
        "SELECT investigator, holder, sitting_out FROM campaign_investigators \
         WHERE campaign_id = ? ORDER BY position",
    )
    .bind(campaign_id.as_str())
    .fetch_all(db)
    .await
}

/// A `campaign_investigators` row's columns as [`investigator_rows`] selects
/// them.
type PickColumns = (
    String,
    i64,
    String,
    Option<i64>,
    Option<String>,
    String,
    String,
    String,
    bool,
    bool,
    Option<String>,
    bool,
);

/// A `campaign_investigators` row: the pick it stores, and what only the
/// campaign page reads.
struct InvestigatorRow {
    pick: Pick,
    sitting_out: bool,
    first_seated_for: Option<String>,
    deck_updated: bool,
}

/// The columns that store an investigator's imported deck.
struct DeckColumns {
    decklist: String,
    taboo: Option<i64>,
    link: Option<String>,
    deck_name: String,
    notes: String,
    warnings: String,
}

impl DeckColumns {
    /// The columns that store `deck`.
    ///
    /// # Errors
    ///
    /// Its cards, notes or warnings don't serialize.
    fn of(deck: &ImportedDeck) -> Result<Self, sqlx::Error> {
        let encode = |error: serde_json::Error| sqlx::Error::Encode(error.into());
        let decklist = &deck.decklist;
        Ok(Self {
            decklist: serde_json::to_string(&decklist.cards).map_err(encode)?,
            taboo: decklist.taboo.map(i64::from),
            link: deck.link.clone(),
            deck_name: deck.name.clone(),
            notes: serde_json::to_string(&decklist.notes).map_err(encode)?,
            warnings: serde_json::to_string(&decklist.warnings).map_err(encode)?,
        })
    }
}

/// The campaign `campaign_id`'s investigators as picks, in seating order: each
/// held by its holder, with its imported deck and its ready mark.
///
/// # Errors
///
/// The database failed, or an investigator's stored decklist, taboo, notes
/// or warnings don't read.
pub(crate) async fn picks(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Vec<Pick>, sqlx::Error> {
    Ok(investigator_rows(db, campaign_id)
        .await?
        .into_iter()
        .map(|row| row.pick)
        .collect())
}

/// The campaign `campaign_id`'s investigators' rows, in seating order.
///
/// # Errors
///
/// As [`picks`].
async fn investigator_rows(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Vec<InvestigatorRow>, sqlx::Error> {
    let rows: Vec<PickColumns> = sqlx::query_as(
        "SELECT investigator, holder, decklist, taboo, link, deck_name, notes, warnings, ready, \
         sitting_out, first_seated_for, deck_updated \
         FROM campaign_investigators WHERE campaign_id = ? ORDER BY position",
    )
    .bind(campaign_id.as_str())
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(
            |(
                investigator,
                holder,
                decklist,
                taboo,
                link,
                deck_name,
                notes,
                warnings,
                ready,
                sitting_out,
                first_seated_for,
                deck_updated,
            )| {
                let investigator = CardCode::new(investigator);
                let deck = DeckColumns {
                    decklist,
                    taboo,
                    link,
                    deck_name,
                    notes,
                    warnings,
                };
                Ok(InvestigatorRow {
                    pick: Pick {
                        deck: imported_deck(investigator.clone(), deck)?,
                        investigator,
                        account: AccountId(holder),
                        ready,
                    },
                    sitting_out,
                    first_seated_for,
                    deck_updated,
                })
            },
        )
        .collect()
}

/// The imported deck of `investigator` its `columns` store.
///
/// # Errors
///
/// `decklist` isn't JSON of card codes and counts, `taboo` isn't a taboo
/// list's number, or `notes` or `warnings` isn't JSON of them.
fn imported_deck(
    investigator: CardCode,
    columns: DeckColumns,
) -> Result<ImportedDeck, sqlx::Error> {
    let decode = |what: &str, error: &dyn Display| {
        sqlx::Error::Decode(format!("campaign_investigators.{what}: {error}").into())
    };
    let cards =
        serde_json::from_str(&columns.decklist).map_err(|error| decode("decklist", &error))?;
    let taboo = columns
        .taboo
        .map(u32::try_from)
        .transpose()
        .map_err(|error| decode("taboo", &error))?;
    let notes = serde_json::from_str(&columns.notes).map_err(|error| decode("notes", &error))?;
    let warnings =
        serde_json::from_str(&columns.warnings).map_err(|error| decode("warnings", &error))?;
    Ok(ImportedDeck {
        name: columns.deck_name,
        link: columns.link,
        decklist: Decklist {
            investigator,
            cards,
            taboo,
            notes,
            warnings,
        },
    })
}

/// The members of the campaign `campaign_id`, with their display names, in
/// the order they joined.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn named_members(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Vec<Member>, sqlx::Error> {
    let members: Vec<(i64, String)> = sqlx::query_as(
        "SELECT m.account_id, a.display_name FROM campaign_members m \
         JOIN accounts a ON a.account_id = m.account_id \
         WHERE m.campaign_id = ? ORDER BY m.rowid",
    )
    .bind(campaign_id.as_str())
    .fetch_all(db)
    .await?;
    Ok(members
        .into_iter()
        .map(|(account, display_name)| Member {
            account: AccountId(account),
            display_name,
        })
        .collect())
}

/// A campaign an account is a member of, as "Your campaigns" reads it from the
/// rows before opening its page or its game.
pub(crate) struct MemberCampaign {
    /// The campaign's id.
    pub(crate) campaign_id: CampaignId,
    /// Its row.
    pub(crate) row: CampaignRow,
    /// The lead its row stores, or `None` in the lobby.
    pub(crate) lead: Option<CardCode>,
    /// The scenario it finished last, if any. Read from the result's own
    /// column, so it reads whatever format the rest of the result is in.
    pub(crate) last_finished: Option<ScenarioId>,
    /// When it was last played, in unix millis: the latest of its creation,
    /// its last result's finish, its current game's start and last answer, and
    /// End campaign.
    pub(crate) last_activity: i64,
}

/// The columns [`all_of`] selects: a [`CampaignRow`]'s, then what only a
/// [`MemberCampaign`] holds.
#[derive(sqlx::FromRow)]
struct MemberColumns {
    campaign_id: String,
    #[sqlx(flatten)]
    row: RowColumns,
    lead: Option<String>,
    last_finished: Option<String>,
    last_activity: i64,
}

/// Every campaign `account` is a member of, at whatever stage.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn all_of(
    db: &SqlitePool,
    account: AccountId,
) -> Result<Vec<MemberCampaign>, sqlx::Error> {
    // MAX of several arguments is the largest, or NULL if any is NULL.
    let campaigns: Vec<MemberColumns> = sqlx::query_as(
        "SELECT c.campaign_id, c.campaign, c.creator, c.record_format, c.record, \
         c.current_game, c.ended_at, c.lead, \
         (SELECT r.scenario FROM scenario_results r WHERE r.campaign_id = c.campaign_id \
          ORDER BY r.result_id DESC LIMIT 1) AS last_finished, \
         MAX(c.created_at, \
          COALESCE(c.ended_at, c.created_at), \
          COALESCE((SELECT MAX(r.finished_at) FROM scenario_results r \
           WHERE r.campaign_id = c.campaign_id), c.created_at), \
          COALESCE(g.created_at, c.created_at), \
          COALESCE((SELECT MAX(a.at) FROM actions a WHERE a.game_id = c.current_game), \
           c.created_at)) AS last_activity \
         FROM campaign_members m JOIN campaigns c ON c.campaign_id = m.campaign_id \
         LEFT JOIN games g ON g.game_id = c.current_game WHERE m.account_id = ?",
    )
    .bind(account.0)
    .fetch_all(db)
    .await?;
    Ok(campaigns
        .into_iter()
        .map(|columns| MemberCampaign {
            campaign_id: CampaignId::new(columns.campaign_id),
            row: campaign_row(columns.row),
            lead: columns.lead.map(CardCode::new),
            last_finished: columns.last_finished.map(ScenarioId::new),
            last_activity: columns.last_activity,
        })
        .collect())
}

/// Store what Begin campaign decided for the campaign `campaign_id`, on `db`:
/// `view`'s seating and lead, and `record` with its format version. The
/// investigators' rows are the lobby's, which already hold their holders and
/// decks.
///
/// # Errors
///
/// The database failed, the record doesn't serialize, or no campaign
/// `campaign_id` is stored.
pub(crate) async fn begin(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    view: &CampaignPageView,
    record: &CampaignRecord,
) -> Result<(), SessionError> {
    save_record(db, campaign_id, record).await?;
    save_page(db, campaign_id, view).await?;
    Ok(())
}

/// Store `record` as the campaign `campaign_id`'s, with its format version,
/// on `db`: what Begin campaign writes, and a campaign page command that
/// changes the record, such as the ready mark that draws a late joiner's
/// weakness.
///
/// # Errors
///
/// The database failed, the record doesn't serialize, or no campaign
/// `campaign_id` is stored.
pub(crate) async fn save_record(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    record: &CampaignRecord,
) -> Result<(), SessionError> {
    let json = serde_json::to_string(record)?;
    let updated =
        sqlx::query("UPDATE campaigns SET record = ?, record_format = ? WHERE campaign_id = ?")
            .bind(json)
            .bind(RECORD_FORMAT_VERSION)
            .bind(campaign_id.as_str())
            .execute(&mut *db)
            .await?;
    if updated.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound.into())
    }
}

/// Store `view`'s investigators, seating, holders, ready marks, who sits out,
/// the lead and the creator as the campaign `campaign_id`'s, on `db`. An
/// investigator the view no longer has is deleted, and each one it has keeps
/// its deck, whether that was updated and the scenario it was first seated
/// for. One it adds is stored first, with [`add_investigator`], and a deck it
/// updates is stored by [`update_deck`].
///
/// # Errors
///
/// The database failed.
pub(crate) async fn save_page(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    view: &CampaignPageView,
) -> Result<(), sqlx::Error> {
    let kept: Vec<&str> = view
        .investigators
        .iter()
        .map(|seated| seated.investigator.as_str())
        .collect();
    let kept = serde_json::to_string(&kept).map_err(|error| sqlx::Error::Encode(error.into()))?;
    sqlx::query(
        "DELETE FROM campaign_investigators WHERE campaign_id = ? \
         AND investigator NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(campaign_id.as_str())
    .bind(kept)
    .execute(&mut *db)
    .await?;
    for (position, seated) in (0_i64..).zip(&view.investigators) {
        sqlx::query(
            "UPDATE campaign_investigators SET position = ?, holder = ?, ready = ?, \
             sitting_out = ? WHERE campaign_id = ? AND investigator = ?",
        )
        .bind(position)
        .bind(seated.holder.0)
        .bind(seated.ready)
        .bind(seated.sitting_out)
        .bind(campaign_id.as_str())
        .bind(seated.investigator.as_str())
        .execute(&mut *db)
        .await?;
    }
    sqlx::query("UPDATE campaigns SET lead = ?, creator = ? WHERE campaign_id = ?")
        .bind(view.lead.as_ref().map(CardCode::as_str))
        .bind(view.membership.creator.0)
        .bind(campaign_id.as_str())
        .execute(&mut *db)
        .await?;
    Ok(())
}

/// Store `view`'s picks, in the order they were taken, as the campaign
/// `campaign_id`'s investigators, in place of those stored, on `db`: a
/// transaction the caller commits, so a change of membership can be stored
/// with them.
///
/// # Errors
///
/// The database failed, the view picks one investigator twice, or a pick's
/// decklist doesn't serialize.
pub(crate) async fn save_picks(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    view: &LobbyView,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM campaign_investigators WHERE campaign_id = ?")
        .bind(campaign_id.as_str())
        .execute(&mut *db)
        .await?;
    for (position, pick) in (0_i64..).zip(&view.picks) {
        insert_investigator(db, campaign_id, position, pick).await?;
    }
    Ok(())
}

/// Store the investigator `added` on the campaign `campaign_id`'s page, held by
/// `holder`, with the deck the add box imported, unready and playing, at
/// `position` in the seating, on `db`. [`save_page`] then stores the rest of
/// the page.
///
/// # Errors
///
/// The database failed, the campaign has the investigator already, or the
/// decklist doesn't serialize.
pub(crate) async fn add_investigator(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    position: usize,
    holder: AccountId,
    added: &ImportedDeck,
) -> Result<(), sqlx::Error> {
    let pick = Pick {
        investigator: added.decklist.investigator.clone(),
        account: holder,
        deck: added.clone(),
        ready: false,
    };
    let position = i64::try_from(position).map_err(|error| sqlx::Error::Encode(error.into()))?;
    insert_investigator(db, campaign_id, position, &pick).await
}

/// Insert `pick` as the campaign `campaign_id`'s investigator at `position`,
/// on `db`: playing, and not yet used.
///
/// # Errors
///
/// As [`add_investigator`].
async fn insert_investigator(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    position: i64,
    pick: &Pick,
) -> Result<(), sqlx::Error> {
    let deck = DeckColumns::of(&pick.deck)?;
    sqlx::query(
        "INSERT INTO campaign_investigators \
         (campaign_id, investigator, holder, position, \
          decklist, taboo, link, deck_name, notes, warnings, ready) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(campaign_id.as_str())
    .bind(pick.investigator.as_str())
    .bind(pick.account.0)
    .bind(position)
    .bind(deck.decklist)
    .bind(deck.taboo)
    .bind(deck.link)
    .bind(deck.deck_name)
    .bind(deck.notes)
    .bind(deck.warnings)
    .bind(pick.ready)
    .execute(&mut *db)
    .await?;
    Ok(())
}

/// Store `deck` as the one the campaign `campaign_id`'s investigator it plays
/// has, in place of the deck stored for them, and that it was updated, on
/// `db`. [`save_page`] then stores the ready mark the update took back.
///
/// # Errors
///
/// The database failed, the campaign has no such investigator, or the
/// decklist doesn't serialize.
pub(crate) async fn update_deck(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    deck: &ImportedDeck,
) -> Result<(), sqlx::Error> {
    let columns = DeckColumns::of(deck)?;
    let updated = sqlx::query(
        "UPDATE campaign_investigators SET decklist = ?, taboo = ?, link = ?, deck_name = ?, \
         notes = ?, warnings = ?, deck_updated = 1 \
         WHERE campaign_id = ? AND investigator = ?",
    )
    .bind(columns.decklist)
    .bind(columns.taboo)
    .bind(columns.link)
    .bind(columns.deck_name)
    .bind(columns.notes)
    .bind(columns.warnings)
    .bind(campaign_id.as_str())
    .bind(deck.decklist.investigator.as_str())
    .execute(&mut *db)
    .await?;
    if updated.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound)
    }
}

/// The holder of the investigator `code` among a campaign's
/// `investigators`, matched by card code, since the campaign's seating
/// needn't be a game's; `None` if the campaign has no such investigator.
pub(crate) fn holder_of(
    investigators: &[CampaignInvestigator],
    code: &CardCode,
) -> Option<AccountId> {
    investigators
        .iter()
        .find(|seated| seated.investigator == *code)
        .map(|seated| seated.holder)
}

/// Store `holder` as the holder of the campaign `campaign_id`'s investigator
/// `investigator`: what a reassignment during a game writes.
///
/// # Errors
///
/// The database failed, or the campaign has no such investigator.
pub(crate) async fn set_holder(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    investigator: &CardCode,
    holder: AccountId,
) -> Result<(), sqlx::Error> {
    let updated = sqlx::query(
        "UPDATE campaign_investigators SET holder = ? WHERE campaign_id = ? AND investigator = ?",
    )
    .bind(holder.0)
    .bind(campaign_id.as_str())
    .bind(investigator.as_str())
    .execute(db)
    .await?;
    if updated.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound)
    }
}

/// Record `scenario_id` as the scenario each of the campaign `campaign_id`'s
/// investigators `seated` was first seated for, unless one is recorded
/// already, on `db`: what Start does in the transaction that stores the game.
/// They are used from then on, whether or not the game finishes.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn mark_used(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    seated: &[CardCode],
    scenario_id: &ScenarioId,
) -> Result<(), sqlx::Error> {
    for investigator in seated {
        sqlx::query(
            "UPDATE campaign_investigators SET first_seated_for = ? \
             WHERE campaign_id = ? AND investigator = ? AND first_seated_for IS NULL",
        )
        .bind(scenario_id.as_str())
        .bind(campaign_id.as_str())
        .bind(investigator.as_str())
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

/// Store that the campaign `campaign_id`'s players ended it at `ended_at`
/// (unix millis): what End campaign stores. Nothing else is kept of how it
/// ended.
///
/// # Errors
///
/// The database failed, or no campaign `campaign_id` is stored.
pub(crate) async fn end(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    ended_at: i64,
) -> Result<(), sqlx::Error> {
    let updated = sqlx::query("UPDATE campaigns SET ended_at = ? WHERE campaign_id = ?")
        .bind(ended_at)
        .bind(campaign_id.as_str())
        .execute(db)
        .await?;
    if updated.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound)
    }
}

/// Make `game_id` the campaign `campaign_id`'s current game, on `db`: what
/// Start does in the transaction that stores the game.
///
/// # Errors
///
/// The database failed, or no campaign `campaign_id` is stored.
pub(crate) async fn set_current_game(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    game_id: &GameId,
) -> Result<(), sqlx::Error> {
    let updated = sqlx::query("UPDATE campaigns SET current_game = ? WHERE campaign_id = ?")
        .bind(game_id.as_str())
        .bind(campaign_id.as_str())
        .execute(db)
        .await?;
    if updated.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound)
    }
}

/// The campaign record of the campaign `campaign_id`, read on `db`: inside the
/// transaction that merges a finished game's record back into it, since the
/// room keeps no copy of it while a game is played.
///
/// # Errors
///
/// The database failed, no record is stored, or the stored record doesn't
/// read in this build ([`StoredRecord::read`]), reported as a column that
/// doesn't decode.
pub(crate) async fn record_in(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
) -> Result<CampaignRecord, sqlx::Error> {
    stored_record(db, campaign_id)
        .await?
        .read()
        .map_err(|reason| sqlx::Error::Decode(format!("campaigns.record: {reason}").into()))
}

/// The campaign record of the campaign `campaign_id` as its row stores it,
/// not yet read, read on `db`.
///
/// # Errors
///
/// The database failed, or no record is stored: the campaign is in its lobby.
pub(crate) async fn stored_record(
    db: impl sqlx::Executor<'_, Database = Sqlite>,
    campaign_id: &CampaignId,
) -> Result<StoredRecord, sqlx::Error> {
    let (format, json): (Option<i64>, Option<String>) =
        sqlx::query_as("SELECT record_format, record FROM campaigns WHERE campaign_id = ?")
            .bind(campaign_id.as_str())
            .fetch_one(db)
            .await?;
    format
        .zip(json)
        .map(|(format, json)| StoredRecord { format, json })
        .ok_or_else(|| sqlx::Error::Decode("campaigns.record is NULL during a game".into()))
}

/// Store `record` as the campaign `campaign_id`'s, with its format version,
/// let go of its current game, and take back every investigator's ready mark
/// and that their deck was updated, on `db`: what the transaction of the
/// answer that finished the game writes. The campaign is back on its campaign
/// page (ADR 0026), where each holder updates their investigator's deck and
/// marks them ready for the next scenario.
///
/// # Errors
///
/// The database failed, the record doesn't serialize, or no campaign
/// `campaign_id` is stored.
pub(crate) async fn finish(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    record: &CampaignRecord,
) -> Result<(), SessionError> {
    let updated = sqlx::query(
        "UPDATE campaigns SET record = ?, record_format = ?, current_game = NULL \
         WHERE campaign_id = ?",
    )
    .bind(serde_json::to_string(record)?)
    .bind(RECORD_FORMAT_VERSION)
    .bind(campaign_id.as_str())
    .execute(&mut *db)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    sqlx::query(
        "UPDATE campaign_investigators SET ready = 0, deck_updated = 0 WHERE campaign_id = ?",
    )
    .bind(campaign_id.as_str())
    .execute(&mut *db)
    .await?;
    Ok(())
}

/// Make `account` no longer a member of the campaign `campaign_id`, on `db`.
/// Opening the campaign's link again makes it one again, through
/// [`add_member`].
///
/// # Errors
///
/// The database failed.
pub(crate) async fn remove_member(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    account: AccountId,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM campaign_members WHERE campaign_id = ? AND account_id = ?")
        .bind(campaign_id.as_str())
        .bind(account.0)
        .execute(&mut *db)
        .await?;
    Ok(())
}

/// The creator of the campaign `campaign_id`; `None` if no campaign has this
/// id.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn creator_of(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Option<AccountId>, sqlx::Error> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT creator FROM campaigns WHERE campaign_id = ?")
        .bind(campaign_id.as_str())
        .fetch_optional(db)
        .await?;
    Ok(row.map(|(creator,)| AccountId(creator)))
}

/// Abandon the campaign `campaign_id`'s current game, `game_id`, in one
/// transaction: the campaign lets go of it, and its actions and its row are
/// deleted. Everything else stays, so the campaign is back on its page with
/// the record as it was before the game started.
///
/// # Errors
///
/// The database failed, or `game_id` isn't the campaign's current game, and
/// nothing changed.
pub(crate) async fn abandon(
    db: &SqlitePool,
    campaign_id: &CampaignId,
    game_id: &GameId,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    let let_go = sqlx::query(
        "UPDATE campaigns SET current_game = NULL WHERE campaign_id = ? AND current_game = ?",
    )
    .bind(campaign_id.as_str())
    .bind(game_id.as_str())
    .execute(&mut *tx)
    .await?;
    if let_go.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    for delete in [
        "DELETE FROM actions WHERE game_id = ?",
        "DELETE FROM games WHERE game_id = ?",
    ] {
        sqlx::query(delete)
            .bind(game_id.as_str())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// Delete every row stored under the campaign `campaign_id`, in one
/// transaction: its scenario results, its games with their actions, its
/// investigators, its members and the campaign's own row. Each table's rows go
/// before the rows they reference, since the foreign keys are enforced, and the
/// campaign lets go of its current game first.
///
/// # Errors
///
/// The database failed, and nothing was deleted.
pub(crate) async fn delete(db: &SqlitePool, campaign_id: &CampaignId) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    for delete in [
        "UPDATE campaigns SET current_game = NULL WHERE campaign_id = ?",
        "DELETE FROM scenario_results WHERE campaign_id = ?",
        "DELETE FROM actions WHERE game_id IN (SELECT game_id FROM games WHERE campaign_id = ?)",
        "DELETE FROM games WHERE campaign_id = ?",
        "DELETE FROM campaign_investigators WHERE campaign_id = ?",
        "DELETE FROM campaign_members WHERE campaign_id = ?",
        "DELETE FROM campaigns WHERE campaign_id = ?",
    ] {
        sqlx::query(delete)
            .bind(campaign_id.as_str())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// Make `account` a member of the campaign `campaign_id`, if it isn't one.
/// Returns whether this made it one.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn add_member(
    db: impl sqlx::Executor<'_, Database = Sqlite>,
    campaign_id: &CampaignId,
    account: AccountId,
) -> Result<bool, sqlx::Error> {
    let inserted = sqlx::query(
        "INSERT OR IGNORE INTO campaign_members (campaign_id, account_id) VALUES (?, ?)",
    )
    .bind(campaign_id.as_str())
    .bind(account.0)
    .execute(db)
    .await?;
    Ok(inserted.rows_affected() == 1)
}

/// The members of the campaign `campaign_id`, in the order they joined.
///
/// # Errors
///
/// The database failed.
pub async fn members_of(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<Vec<AccountId>, sqlx::Error> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT account_id FROM campaign_members WHERE campaign_id = ? ORDER BY rowid",
    )
    .bind(campaign_id.as_str())
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(account,)| AccountId(account))
        .collect())
}

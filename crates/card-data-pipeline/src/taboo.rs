//! The taboo versions: the cards the taboo lists give a new text, each as a
//! card of its own.
//!
//! `taboos.json` holds every list, each whole: a card a list leaves out is
//! printed as it is on that list, whatever an earlier one said of it. A
//! version is one text of one card, and may stand on several lists.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use card_dsl::card_data::{CardCode, CardMetadata, CardType};

use crate::raw::{RawTabooEntry, RawTabooList};

/// The text of an entry that bans a card from decks, which changes nothing
/// about how it plays.
const FORBIDDEN: &str = "Forbidden.";

/// A corpus card with the text a taboo list gives it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TabooVersion {
    /// The printed card's code and the first list with this text:
    /// `01050-t4`.
    code: String,
    /// The printed card's code.
    printed: String,
    /// The number of every list with this text, ascending.
    lists: Vec<u32>,
    /// The text, as the newest of those lists spells it.
    words: String,
}

/// Every taboo list by its number.
#[derive(Debug)]
pub(crate) struct TabooLists(BTreeMap<u32, Vec<RawTabooEntry>>);

impl TabooLists {
    /// Number the lists of `taboos.json`.
    ///
    /// # Errors
    ///
    /// A list whose code isn't a number, two lists with one number, or no
    /// list at all.
    pub(crate) fn new(raw: Vec<RawTabooList>) -> Result<Self, String> {
        let mut lists = BTreeMap::new();
        for list in raw {
            let number: u32 = list
                .code
                .parse()
                .map_err(|e| format!("taboo list code {:?} is not a number: {e}", list.code))?;
            if lists.insert(number, list.cards).is_some() {
                return Err(format!("taboo list {number} is listed twice"));
            }
        }
        if lists.is_empty() {
            return Err("the snapshot has no taboo list".to_owned());
        }
        Ok(Self(lists))
    }

    /// The number of the newest list.
    fn newest(&self) -> u32 {
        *self
            .0
            .last_key_value()
            .expect("newest: `new` refuses a snapshot with no taboo list")
            .0
    }
}

/// Every taboo version of a card in `cards`, sorted by code.
///
/// Two lists have the same version of a card when their texts differ only in
/// quotation marks and apostrophes. An entry with no text, or that only
/// forbids the card, makes no version, and neither does an investigator's.
///
/// # Errors
///
/// A corpus card a list names twice, or whose entry has a field the pipeline
/// doesn't know. The error names the list and the card.
pub(crate) fn versions(
    cards: &[CardMetadata],
    lists: &TabooLists,
) -> Result<Vec<TabooVersion>, String> {
    let corpus: BTreeMap<&str, &CardMetadata> = cards
        .iter()
        .map(|card| (card.code.as_str(), card))
        .collect();
    // Keyed by the printed card and its text less the marks, in list order.
    let mut versions: BTreeMap<(&str, String), TabooVersion> = BTreeMap::new();
    for (&number, entries) in &lists.0 {
        let mut named: BTreeSet<&str> = BTreeSet::new();
        for entry in entries {
            let printed = entry.code.as_str();
            let Some(card) = corpus.get(printed) else {
                continue;
            };
            if !named.insert(printed) {
                return Err(format!("taboo list {number} names {printed} twice"));
            }
            if let Some(field) = entry.unknown_field() {
                return Err(format!(
                    "unknown field {field:?} on {printed} in taboo list {number}: read it, or list \
                     it among the ignored fields in `raw.rs`"
                ));
            }
            // The campaign record is keyed by the investigator's code, so an
            // investigator's version, such as Rex Murphy 02002's, can't be a
            // card of its own.
            if card.card_type() == CardType::Investigator {
                continue;
            }
            let words = match entry.text.as_deref() {
                None | Some("" | FORBIDDEN) => continue,
                Some(words) => words,
            };
            let version = versions
                .entry((printed, without_quotes(words)))
                .or_insert_with(|| TabooVersion {
                    code: format!("{printed}-t{number}"),
                    printed: printed.to_owned(),
                    lists: Vec::new(),
                    words: String::new(),
                });
            version.lists.push(number);
            words.clone_into(&mut version.words);
        }
    }
    let mut versions: Vec<TabooVersion> = versions.into_values().collect();
    versions.sort_by(|a, b| a.code.cmp(&b.code));
    Ok(versions)
}

/// `words` without quotation marks and apostrophes, straight or curly.
fn without_quotes(words: &str) -> String {
    words.replace(['"', '\'', '“', '”', '‘', '’'], "")
}

/// `cards` with a card for each of `versions`, sorted by code. A version's
/// metadata is its printed card's, under its own code.
pub(crate) fn with_versions(
    mut cards: Vec<CardMetadata>,
    versions: &[TabooVersion],
) -> Vec<CardMetadata> {
    let own: Vec<CardMetadata> = cards
        .iter()
        .flat_map(|card| {
            versions
                .iter()
                .filter(|version| version.printed == card.code.as_str())
                .map(|version| CardMetadata {
                    code: CardCode::new(version.code.clone()),
                    ..card.clone()
                })
        })
        .collect();
    cards.extend(own);
    cards.sort_by(|a, b| a.code.cmp(&b.code));
    cards
}

/// Render the module holding `versions`, in the order given, and the newest
/// list's number.
pub(crate) fn render(versions: &[TabooVersion], lists: &TabooLists) -> String {
    let mut out = String::from(HEADER);
    let _ = writeln!(
        out,
        "/// The number of the newest taboo list in the snapshot.\n\
         pub(crate) const NEWEST_TABOO_LIST: u32 = {};\n",
        lists.newest()
    );
    out.push_str(
        "/// Every taboo version of a corpus card, sorted by code.\n\
         pub(crate) const TABOO_VERSIONS: &[TabooVersion] = &[\n",
    );
    for version in versions {
        let TabooVersion {
            code,
            printed,
            lists,
            words,
        } = version;
        let _ = writeln!(
            out,
            "    TabooVersion {{\n        \
             code: {code:?},\n        \
             printed: {printed:?},\n        \
             lists: &{lists:?},\n        \
             words: {words:?},\n    \
             }},"
        );
    }
    out.push_str("];\n");
    out
}

const HEADER: &str = "\
//! GENERATED FILE — do not edit by hand.
//!
//! Produced by `cargo run -p card-data-pipeline` from `taboos.json` in the
//! pinned snapshot at `data/arkhamdb-snapshot/`. Read it through
//! `cards::taboo`.

use crate::taboo::TabooVersion;

";

#[cfg(test)]
mod tests {
    use card_dsl::card_data::{CardKind, Class, SkillIcons, Skills};
    use serde_json::{json, Value};

    use super::*;

    const EVENT: &str = "01050";
    const INVESTIGATOR: &str = "02002";
    const SECOND_EVENT: &str = "02229";

    fn card(code: &str, kind: CardKind) -> CardMetadata {
        CardMetadata {
            code: CardCode::new(code),
            name: format!("Card {code}"),
            traits: Vec::new(),
            text: Some("The printed text.".to_owned()),
            back_name: None,
            back_text: None,
            pack_code: "core".to_owned(),
            weakness: None,
            is_unique: false,
            kind,
        }
    }

    fn event(code: &str) -> CardMetadata {
        card(
            code,
            CardKind::Event {
                class: Class::Rogue,
                cost: Some(2),
                xp: Some(0),
                skill_icons: SkillIcons::default(),
                is_fast: true,
                deck_limit: 2,
                play_only_during_turn: true,
            },
        )
    }

    /// Two events and an investigator.
    fn corpus() -> Vec<CardMetadata> {
        let skills = Skills {
            willpower: 3,
            intellect: 3,
            combat: 3,
            agility: 3,
        };
        vec![
            event(EVENT),
            card(
                INVESTIGATOR,
                CardKind::Investigator {
                    class: Class::Seeker,
                    skills,
                    health: 6,
                    sanity: 9,
                },
            ),
            event(SECOND_EVENT),
        ]
    }

    /// `taboos.json` holding a list per `(code, entries)`.
    fn try_lists(lists: &[(&str, Value)]) -> Result<TabooLists, String> {
        let raw = lists
            .iter()
            .map(|(code, cards)| json!({ "code": code, "name": "Taboo List", "cards": cards }))
            .collect();
        TabooLists::new(serde_json::from_value(raw).expect("lists that parse"))
    }

    fn lists(lists: &[(&str, Value)]) -> TabooLists {
        try_lists(lists).expect("lists that number")
    }

    /// The versions the lists `(code, entries)` give [`corpus`].
    fn versions_on(on: &[(&str, Value)]) -> Vec<TabooVersion> {
        versions(&corpus(), &lists(on)).expect("entries the pipeline can read")
    }

    fn version(code: &str, printed: &str, lists: &[u32], words: &str) -> TabooVersion {
        TabooVersion {
            code: code.to_owned(),
            printed: printed.to_owned(),
            lists: lists.to_vec(),
            words: words.to_owned(),
        }
    }

    #[test]
    fn a_text_is_a_version_named_by_the_first_list_that_has_it() {
        assert_eq!(
            versions_on(&[
                ("003", json!([])),
                ("004", json!([{ "code": EVENT, "text": "Move." }])),
                ("010", json!([{ "code": EVENT, "text": "Move." }])),
            ]),
            [version("01050-t4", EVENT, &[4, 10], "Move.")]
        );
    }

    #[test]
    fn a_new_text_is_a_second_version_of_the_card() {
        assert_eq!(
            versions_on(&[
                (
                    "001",
                    json!([{ "code": SECOND_EVENT, "text": "Max 1 committed." }])
                ),
                (
                    "003",
                    json!([{ "code": SECOND_EVENT, "text": "Max once per round." }])
                ),
            ]),
            [
                version("02229-t1", SECOND_EVENT, &[1], "Max 1 committed."),
                version("02229-t3", SECOND_EVENT, &[3], "Max once per round."),
            ]
        );
    }

    /// Lists 007 and 008 differ exactly so. The words are the newest list's.
    #[test]
    fn quotation_marks_and_apostrophes_alone_make_no_new_version() {
        assert_eq!(
            versions_on(&[
                (
                    "007",
                    json!([{ "code": EVENT, "text": "This card’s text: “Move.”" }])
                ),
                (
                    "008",
                    json!([{ "code": EVENT, "text": "This card's text: \"Move.\"" }])
                ),
            ]),
            [version(
                "01050-t7",
                EVENT,
                &[7, 8],
                "This card's text: \"Move.\""
            )]
        );
    }

    /// Each list is read whole: nothing carries over from an earlier one.
    #[test]
    fn a_list_that_leaves_a_card_out_doesnt_have_its_version() {
        assert_eq!(
            versions_on(&[
                ("001", json!([{ "code": EVENT, "text": "Move." }])),
                ("002", json!([])),
                ("003", json!([{ "code": EVENT, "text": "Move." }])),
            ]),
            [version("01050-t1", EVENT, &[1, 3], "Move.")]
        );
    }

    #[test]
    fn an_entry_without_text_makes_no_version() {
        assert_eq!(
            versions_on(&[(
                "001",
                json!([{ "code": EVENT, "xp": 2 }, { "code": SECOND_EVENT, "text": "" }])
            )]),
            []
        );
    }

    #[test]
    fn a_forbidden_card_has_no_version() {
        assert_eq!(
            versions_on(&[(
                "003",
                json!([{ "code": EVENT, "deck_limit": 0, "text": "Forbidden." }])
            )]),
            []
        );
    }

    #[test]
    fn an_investigator_has_no_version() {
        assert_eq!(
            versions_on(&[(
                "001",
                json!([{ "code": INVESTIGATOR, "text": "(Limit once per round.)" }])
            )]),
            []
        );
    }

    /// List 009 names 60233, which the corpus doesn't hold, twice.
    #[test]
    fn a_card_outside_the_corpus_is_ignored_even_named_twice() {
        assert_eq!(
            versions_on(&[(
                "009",
                json!([
                    { "code": "60233", "text": "One." },
                    { "code": "60233", "text": "Two.", "customization_text": "Three." },
                ])
            )]),
            []
        );
    }

    #[test]
    fn a_corpus_card_named_twice_by_one_list_is_refused() {
        let twice = lists(&[(
            "009",
            json!([{ "code": EVENT, "text": "One." }, { "code": EVENT, "xp": 1 }]),
        )]);
        assert_eq!(
            versions(&corpus(), &twice),
            Err("taboo list 9 names 01050 twice".to_owned())
        );
    }

    /// `replacement_text` is a card's new text, so losing it silently would
    /// play the wrong card.
    #[test]
    fn a_field_the_pipeline_doesnt_know_is_refused_naming_the_card() {
        let unknown = lists(&[(
            "009",
            json!([{ "code": EVENT, "replacement_text": "New." }]),
        )]);
        let error = versions(&corpus(), &unknown).expect_err("an unknown field");
        assert!(
            error.contains("\"replacement_text\"") && error.contains("01050"),
            "{error}"
        );
    }

    #[test]
    fn lists_that_cant_be_numbered_are_refused() {
        for (bad, says) in [
            (vec![("ten", json!([]))], "\"ten\""),
            (vec![("004", json!([])), ("4", json!([]))], "listed twice"),
            (Vec::new(), "no taboo list"),
        ] {
            let error = try_lists(&bad).expect_err(says);
            assert!(error.contains(says), "{error}");
        }
    }

    #[test]
    fn a_versions_card_is_the_printed_one_under_its_own_code_and_sorted_beside_it() {
        let versions = [version("01050-t4", EVENT, &[4], "Move.")];
        let cards = with_versions(corpus(), &versions);
        assert_eq!(
            cards.iter().map(|c| c.code.as_str()).collect::<Vec<_>>(),
            [EVENT, "01050-t4", INVESTIGATOR, SECOND_EVENT]
        );
        assert_eq!(
            CardMetadata {
                code: cards[0].code.clone(),
                ..cards[1].clone()
            },
            cards[0]
        );
    }

    #[test]
    fn the_module_holds_each_version_and_the_newest_list() {
        let on = lists(&[("004", json!([])), ("010", json!([]))]);
        let rendered = render(&[version("01050-t4", EVENT, &[4, 10], "\"Move.\"")], &on);
        assert!(
            rendered.ends_with(
                "pub(crate) const TABOO_VERSIONS: &[TabooVersion] = &[\n    \
                 TabooVersion {\n        \
                 code: \"01050-t4\",\n        \
                 printed: \"01050\",\n        \
                 lists: &[4, 10],\n        \
                 words: \"\\\"Move.\\\"\",\n    \
                 },\n\
                 ];\n"
            ),
            "{rendered}"
        );
        assert!(
            rendered.contains("pub(crate) const NEWEST_TABOO_LIST: u32 = 10;\n"),
            "{rendered}"
        );
    }

    /// Counted by hand from the pinned snapshot's ten lists.
    #[test]
    fn the_real_snapshot_has_eleven_versions_of_ten_corpus_cards() {
        let snapshot = crate::repo_root()
            .expect("repo root")
            .join(crate::SNAPSHOT_DIR);
        let cards = crate::read_corpus(&snapshot)
            .expect("the pinned corpus")
            .cards;
        let lists = crate::read_taboo_lists(&snapshot).expect("the pinned taboo lists");
        let versions = versions(&cards, &lists).expect("entries the pipeline can read");
        assert_eq!(
            versions.iter().map(|v| v.code.as_str()).collect::<Vec<_>>(),
            [
                "01033-t1", "01050-t4", "02029-t5", "02111-t1", "02153-t6", "02226-t4", "02229-t1",
                "02229-t3", "02263-t5", "02266-t1", "02269-t5",
            ]
        );
        assert_eq!(lists.newest(), 10);
    }
}

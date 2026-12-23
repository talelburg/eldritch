//! Which card a deck on a taboo list plays in place of a printed one.
//!
//! A **taboo version** (`GLOSSARY.md`) is a card of its own, with its own code
//! and the printed card's metadata: `01050-t4` is Elusive 01050 as list 4 and
//! every later one have it. These lookups read a table the card-data pipeline
//! generates from the snapshot's `taboos.json`, so nothing here lists a card by
//! hand, and nothing in the engine knows that a code is a version.

use card_dsl::card_data::CardCode;

use crate::generated::{NEWEST_TABOO_LIST, TABOO_VERSIONS};

/// One taboo version of one card, as the pipeline generates it.
#[derive(Debug)]
pub(crate) struct TabooVersion {
    /// Its own code: the printed card's and the first list with its text.
    pub(crate) code: &'static str,
    /// The printed card's code.
    pub(crate) printed: &'static str,
    /// The number of every list with its text.
    pub(crate) lists: &'static [u32],
    /// What those lists say of the card, as the newest of them spells it.
    pub(crate) words: &'static str,
}

/// The number of the newest taboo list Eldritch has.
#[must_use]
pub fn newest_list() -> u32 {
    NEWEST_TABOO_LIST
}

/// The taboo version of the printed card `code` on the taboo list numbered
/// `list`, or `None` if that list leaves its text as printed.
///
/// A list newer than [`newest_list`] is read as the newest.
#[must_use]
pub fn version_on(code: &CardCode, list: u32) -> Option<CardCode> {
    let list = list.min(newest_list());
    TABOO_VERSIONS
        .iter()
        .find(|version| version.printed == code.as_str() && version.lists.contains(&list))
        .map(|version| CardCode::from_static(version.code))
}

/// The printed card the taboo version `code` is a version of, or `None` if
/// `code` is not a taboo version.
#[must_use]
pub fn printed_card_of(code: &CardCode) -> Option<CardCode> {
    find(code).map(|version| CardCode::from_static(version.printed))
}

/// What the taboo lists say of the taboo version `code`, as the newest list
/// with that text spells it, or `None` if `code` is not a taboo version.
///
/// It is the list's sentence about the card, not the card's whole text. It is
/// marked up as a card's text is, with an icon in brackets.
#[must_use]
pub fn words_of(code: &CardCode) -> Option<&'static str> {
    find(code).map(|version| version.words)
}

/// Binary-search the generated table, which is sorted by code.
fn find(code: &CardCode) -> Option<&'static TabooVersion> {
    TABOO_VERSIONS
        .binary_search_by(|version| version.code.cmp(code.as_str()))
        .ok()
        .map(|i| &TABOO_VERSIONS[i])
}

//! Which card a printing outside the corpus stands for, and whether it is a
//! basic weakness.
//!
//! A deck built on arkham.build or `ArkhamDB` can name a card by a later
//! printing's code: the Revised Core's Roland Banks 01501 rather than the
//! Core Set's 01001, or a parallel investigator such as 90024, Roland's
//! parallel. It can also hold a basic weakness of any cycle, which the
//! campaign supplies instead. These lookups read tables the card-data
//! pipeline generates from the snapshot's `duplicate_of`, `alternate_of` and
//! `subtype_code` fields, so the importer needs no hand-written list.

use card_dsl::card_data::CardCode;

use crate::generated::{BASIC_WEAKNESSES, PARALLEL_INVESTIGATORS, REPRINTS};

/// The first printing of the card `code` reprints, or `None` if `code` is not
/// a reprint.
///
/// A reprint of a reprint maps straight to the first printing: 60169 reprints
/// 12025, which reprints Vicious Blow 01025, so `60169` maps to `01025`.
#[must_use]
pub fn original_of(code: &CardCode) -> Option<CardCode> {
    lookup(REPRINTS, code)
}

/// The investigator the parallel investigator `code` is a parallel of, or
/// `None` if `code` is not one.
///
/// Only `pack/parallel` is read. The Revised Core's investigators are
/// reprints, found by [`original_of`].
#[must_use]
pub fn parallel_of(code: &CardCode) -> Option<CardCode> {
    lookup(PARALLEL_INVESTIGATORS, code)
}

/// The name of the basic weakness `code`, or `None` if `code` is not one.
///
/// Every cycle's basic weaknesses are listed, not only the corpus's: The
/// Path to Carcosa's Overzealous 03040 is one. A reprint's code is not:
/// map it with [`original_of`] first.
#[must_use]
pub fn basic_weakness_name(code: &CardCode) -> Option<&'static str> {
    find(BASIC_WEAKNESSES, code)
}

/// Binary-search a generated table of codes, which is sorted by its first
/// column.
fn lookup(table: &'static [(&'static str, &'static str)], code: &CardCode) -> Option<CardCode> {
    find(table, code).map(CardCode::from_static)
}

/// Binary-search a generated table, which is sorted by its first column.
fn find(table: &'static [(&'static str, &'static str)], code: &CardCode) -> Option<&'static str> {
    table
        .binary_search_by(|(key, _)| (*key).cmp(code.as_str()))
        .ok()
        .map(|i| table[i].1)
}

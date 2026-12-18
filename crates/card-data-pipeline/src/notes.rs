//! Ingestion notes: the printed facts the corpus doesn't carry.

use std::fmt;

use card_dsl::card_data::CardCode;

use crate::clauses::{Entry, PrintedLines, Reading};

/// One printed fact a card's value doesn't carry, and what the value says
/// instead.
///
/// It displays as its line of the notes file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct IngestionNote {
    pub(crate) code: CardCode,
    pub(crate) name: String,
    /// The printed fact, and why it is lost.
    pub(crate) lost: String,
    pub(crate) emitted: String,
}

impl fmt::Display for IngestionNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            code,
            name,
            lost,
            emitted,
        } = self;
        write!(f, "{code} {name}: {lost}, emitted {emitted}")
    }
}

/// The notes of the card being built.
pub(crate) struct CardNotes<'a> {
    pub(crate) code: &'a str,
    pub(crate) name: &'a str,
    pub(crate) notes: &'a mut Vec<IngestionNote>,
}

impl CardNotes<'_> {
    /// Note that `lost` isn't carried. `emitted` is what the card's value says
    /// instead, or `None` if its type has no field for the fact.
    pub(crate) fn lost(&mut self, lost: String, emitted: Option<&str>) {
        self.notes.push(IngestionNote {
            code: CardCode::new(self.code),
            name: self.name.to_owned(),
            lost,
            emitted: emitted.unwrap_or("nothing").to_owned(),
        });
    }

    /// Read `entry` off the card's printed lines, with a note if it is printed
    /// and can't be carried. `emitted` is what the card's value says then, or
    /// `None` if its type has no field for the entry.
    pub(crate) fn read<T>(
        &mut self,
        lines: &PrintedLines,
        entry: &Entry<T>,
        emitted: Option<&str>,
    ) -> Option<T> {
        match lines.read(entry, emitted.is_some()) {
            Reading::Absent => None,
            Reading::Parsed(value) => Some(value),
            Reading::Unrepresented(clause) => {
                self.lost(
                    format!("{} \"{clause}\" not modelled", entry.label),
                    emitted,
                );
                None
            }
        }
    }
}

//! What a modified value is made of, as a popover lists it: a heading with the
//! value, its base, then one row per contributing card.

use std::fmt;

use game_core::card_registry::CardRegistry;
use game_core::engine::modified_value::ModifierBreakdown;
use game_core::state::CardCode;
use leptos::prelude::*;

use crate::{modified_stats, names};

/// A modified value and the rows that explain it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composition {
    /// What the value is called: *"Combat"*.
    pub name: String,
    /// The modified value.
    pub value: i32,
    /// The base, then each contributing card.
    pub rows: Vec<Row>,
}

impl Composition {
    /// The line over the rows: *"Combat 5"*.
    #[must_use]
    pub fn heading(&self) -> String {
        format!("{} {}", self.name, self.value)
    }
}

/// One row of a [`Composition`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// What gives the row's amount: *"Printed"*, *"Beat Cop"*.
    pub label: String,
    /// How much it gives.
    pub amount: Amount,
}

/// A [`Row`]'s number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// The base value, shown plain: *"4"*.
    Base(i32),
    /// A modifier, shown with its sign: *"+1"*.
    Modifier(i32),
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Base(value) => write!(f, "{value}"),
            Self::Modifier(delta) => write!(f, "{delta:+}"),
        }
    }
}

/// How `value`, called `name`, composes, with its base in a row labelled
/// `base_label`.
///
/// Cards of one code share a row, their modifiers added up, where the first of
/// them stands.
#[must_use]
pub fn composition(
    name: &str,
    base_label: &str,
    value: &ModifierBreakdown,
    cards: &CardRegistry,
) -> Composition {
    let base = Row {
        label: base_label.to_owned(),
        amount: Amount::Base(value.base),
    };
    let mut given: Vec<(&CardCode, i32)> = Vec::new();
    for contribution in &value.contributions {
        let card = modified_stats::contributing_card(contribution);
        let delta = i32::from(contribution.delta);
        match given.iter_mut().find(|(code, _)| *code == card) {
            Some((_, sum)) => *sum += delta,
            None => given.push((card, delta)),
        }
    }
    let modifiers = given.into_iter().map(|(card, delta)| Row {
        label: names::card_name(cards, card),
        amount: Amount::Modifier(delta),
    });
    Composition {
        name: name.to_owned(),
        value: value.total(),
        rows: [base].into_iter().chain(modifiers).collect(),
    }
}

/// A whole composition, for a [`Popover`](crate::popover::Popover) of its own:
/// the heading over the rows.
pub fn view(composition: Composition) -> impl IntoView {
    view! {
        <div class="popover-title">{composition.heading()}</div>
        {rows_view(composition.rows)}
    }
}

/// A composition's `rows` alone, for a popover whose own text already gives the
/// value.
pub fn rows_view(rows: Vec<Row>) -> impl IntoView {
    let rows: Vec<_> = rows
        .into_iter()
        .map(|Row { label, amount }| {
            view! {
                <div class="composition-row">
                    <span class="composition-label">{label}</span>
                    <span class="composition-amount">{amount.to_string()}</span>
                </div>
            }
        })
        .collect();
    view! { <div class="composition">{rows}</div> }
}

#[cfg(test)]
mod tests {
    use game_core::engine::modified_value::{Contribution, ContributionSource};

    use super::*;

    /// *"You get +1 \[combat\]."*
    const BEAT_COP: &str = "01018";
    /// *"You get -1 to each of your skills."*
    const HAUNTED: &str = "01098";
    /// *"Each investigator at your location gets +1 \[combat\]."*
    const LITA: &str = "01117";

    /// The composition of a value called Combat, printed as `base`, under
    /// `modifiers`, each a card's code and what it gives.
    fn combat(base: i32, modifiers: &[(&str, i8)]) -> Composition {
        let value = ModifierBreakdown {
            base,
            substitution: None,
            contributions: modifiers
                .iter()
                .map(|&(code, delta)| Contribution {
                    source: ContributionSource::Card {
                        code: CardCode::new(code),
                        instance: None,
                    },
                    delta,
                })
                .collect(),
        };
        composition("Combat", "Printed", &value, &cards::TEST_REGISTRY)
    }

    /// The composition a popover headed `heading` lists, as label and number.
    fn read(composition: &Composition) -> (String, Vec<(&str, String)>) {
        let rows = composition
            .rows
            .iter()
            .map(|row| (row.label.as_str(), row.amount.to_string()))
            .collect();
        (composition.heading(), rows)
    }

    #[test]
    fn a_card_is_listed_under_the_printed_value() {
        assert_eq!(
            read(&combat(4, &[(BEAT_COP, 1)])),
            (
                "Combat 5".to_owned(),
                vec![("Printed", "4".to_owned()), ("Beat Cop", "+1".to_owned())]
            )
        );
    }

    #[test]
    fn every_contributing_card_has_a_row() {
        assert_eq!(
            read(&combat(4, &[(BEAT_COP, 1), (LITA, 1)])),
            (
                "Combat 6".to_owned(),
                vec![
                    ("Printed", "4".to_owned()),
                    ("Beat Cop", "+1".to_owned()),
                    ("Lita Chantler", "+1".to_owned())
                ]
            )
        );
    }

    #[test]
    fn an_unmodified_value_is_just_the_printed_one() {
        assert_eq!(
            read(&combat(4, &[])),
            ("Combat 4".to_owned(), vec![("Printed", "4".to_owned())])
        );
    }

    /// `glossary/Modifiers.md`: *"any resultant value below zero is treated as
    /// zero"*.
    #[test]
    fn a_value_pushed_below_zero_is_headed_zero() {
        assert_eq!(
            read(&combat(2, &[(HAUNTED, -1), (HAUNTED, -1), (HAUNTED, -1)])),
            (
                "Combat 0".to_owned(),
                vec![("Printed", "2".to_owned()), ("Haunted", "-3".to_owned())]
            )
        );
    }

    #[test]
    fn copies_of_a_card_add_up_where_the_first_one_stands() {
        assert_eq!(
            read(&combat(4, &[(HAUNTED, -1), (BEAT_COP, 1), (HAUNTED, -1)])),
            (
                "Combat 3".to_owned(),
                vec![
                    ("Printed", "4".to_owned()),
                    ("Haunted", "-2".to_owned()),
                    ("Beat Cop", "+1".to_owned())
                ]
            )
        );
    }
}

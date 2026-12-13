//! What a modified value is made of, as a popover lists it: a heading with the
//! value, its base, then one row per card or chaos token that changed it.

use std::fmt;

use card_dsl::dsl::Determination;
use game_core::card_registry::CardRegistry;
use game_core::engine::modified_value::{Contribution, ContributionSource, ModifierBreakdown};
use game_core::state::{CardCode, ChaosToken, ModifierOrigin};
use leptos::prelude::*;

use crate::glyph::{self, Glyph};
use crate::names;

/// A modified value and the rows that explain it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composition {
    /// What the value is called: *"Combat"*.
    pub name: String,
    /// The modified value, cards only selected to commit left out.
    pub value: i32,
    /// An automatic result that replaced the value, the base, then each card
    /// and chaos token that changed it.
    pub rows: Vec<Row>,
    /// What the cards selected at a commit prompt would make of the value,
    /// `None` while none is.
    pub preview: Option<Preview>,
}

/// What committing the selected cards would do to a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// What the value would become.
    pub value: i32,
    /// Each selected card.
    pub rows: Vec<Row>,
}

impl Composition {
    /// The line over the rows: *"Combat 5"*, or *"Combat 5 → 7"* with a
    /// [`preview`](Self::preview).
    #[must_use]
    pub fn heading(&self) -> String {
        let arrow = self
            .preview
            .as_ref()
            .map(|preview| format!(" → {}", preview.value))
            .unwrap_or_default();
        format!("{} {}{arrow}", self.name, self.value)
    }
}

/// One row of a [`Composition`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// What gives the row's amount: *"Printed"*, *"Beat Cop"*, `[skull]`.
    pub label: Label,
    /// What it gives.
    pub amount: Amount,
    /// An automatic result replaced the value, so the amount doesn't count.
    pub overridden: bool,
}

/// What a [`Row`] is named by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    /// Words: a card's name, *"Printed"*.
    Text(String),
    /// A symbol chaos token's glyph.
    Symbol(&'static Glyph),
}

impl fmt::Display for Label {
    /// As card text writes it, a symbol in brackets: `[skull]`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write!(f, "{text}"),
            Self::Symbol(glyph) => write!(f, "[{}]", glyph.token),
        }
    }
}

/// What a [`Row`] gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// The base value, shown plain: *"4"*.
    Base(i32),
    /// A modifier, shown with its sign: *"+1"*.
    Modifier(i32),
    /// An automatic result, which replaces the whole value: *"Automatic
    /// failure"*.
    Automatic(Determination),
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Base(value) => write!(f, "{value}"),
            Self::Modifier(delta) => write!(f, "{delta:+}"),
            Self::Automatic(Determination::AutomaticFailure) => write!(f, "Automatic failure"),
            Self::Automatic(Determination::AutomaticSuccess) => write!(f, "Automatic success"),
        }
    }
}

/// What gave something to a value, which is what a row stands for: everything
/// one origin gave is one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin<'a> {
    /// The cards of one code, however they count: in play, committed, or
    /// through an effect.
    Card(&'a CardCode),
    Token(ChaosToken),
    /// An effect that recorded no origin.
    Unknown,
}

impl<'a> Origin<'a> {
    fn of_source(source: &'a ContributionSource) -> Self {
        match source {
            ContributionSource::Card { code, .. }
            | ContributionSource::Committed { code }
            | ContributionSource::Previewed { code } => Self::Card(code),
            ContributionSource::Recorded { origin } => Self::of_recorded(origin.as_ref()),
        }
    }

    fn of_recorded(origin: Option<&'a ModifierOrigin>) -> Self {
        match origin {
            Some(ModifierOrigin::Card { code, .. }) => Self::Card(code),
            Some(ModifierOrigin::ChaosToken(token)) => Self::Token(*token),
            None => Self::Unknown,
        }
    }

    fn label(self, cards: &CardRegistry) -> Label {
        match self {
            Self::Card(code) => Label::Text(names::card_name(cards, code)),
            Self::Token(ChaosToken::Numeric(_)) => Label::Text("Chaos token".to_owned()),
            // A symbol the glyph table doesn't map yet is named in words.
            Self::Token(symbol) => glyph::for_chaos_token(symbol)
                .map_or_else(|| Label::Text(format!("{symbol:?}")), Label::Symbol),
            Self::Unknown => Label::Text("Another effect".to_owned()),
        }
    }
}

/// How `value`, called `name`, composes, with its base in a row labelled
/// `base_label`.
///
/// Everything one origin gave shares a row, added up, where the first of it
/// stands: every card of one code, and a chaos token. The cards `value` only
/// [previews](ContributionSource::Previewed) have rows of their own, in the
/// composition's [`preview`](Composition::preview).
///
/// Where an automatic result replaced the value, it has the first row, and the
/// others are [`overridden`](Row::overridden).
#[must_use]
pub fn composition(
    name: &str,
    base_label: &str,
    value: &ModifierBreakdown,
    cards: &CardRegistry,
) -> Composition {
    let overridden = value.substitution.is_some();
    let (selected, counted): (Vec<_>, Vec<_>) = value
        .contributions
        .iter()
        .cloned()
        .partition(|c| matches!(c.source, ContributionSource::Previewed { .. }));
    let now = ModifierBreakdown {
        contributions: counted,
        ..value.clone()
    };
    let automatic = value.substitution.as_ref().map(|substitution| Row {
        label: Origin::of_recorded(substitution.origin.as_ref()).label(cards),
        amount: Amount::Automatic(substitution.determination),
        overridden: false,
    });
    let base = Row {
        label: Label::Text(base_label.to_owned()),
        amount: Amount::Base(value.base),
        overridden,
    };
    Composition {
        name: name.to_owned(),
        value: now.total(),
        rows: automatic
            .into_iter()
            .chain([base])
            .chain(modifier_rows(&now.contributions, overridden, cards))
            .collect(),
        preview: (!selected.is_empty()).then(|| Preview {
            value: value.total(),
            rows: modifier_rows(&selected, overridden, cards),
        }),
    }
}

/// One row per origin among `contributions`, where its first one stands.
fn modifier_rows(
    contributions: &[Contribution],
    overridden: bool,
    cards: &CardRegistry,
) -> Vec<Row> {
    let mut given: Vec<(Origin<'_>, i32)> = Vec::new();
    for contribution in contributions {
        let origin = Origin::of_source(&contribution.source);
        let delta = i32::from(contribution.delta);
        match given.iter_mut().find(|(other, _)| *other == origin) {
            Some((_, sum)) => *sum += delta,
            None => given.push((origin, delta)),
        }
    }
    given
        .into_iter()
        .map(|(origin, delta)| Row {
            label: origin.label(cards),
            amount: Amount::Modifier(delta),
            overridden,
        })
        .collect()
}

/// A whole composition, for a [`Popover`](crate::popover::Popover) of its own:
/// the heading over the rows, then the cards a selection would add.
pub fn view(composition: Composition) -> impl IntoView {
    let heading = composition.heading();
    let preview = composition.preview.map(|preview| {
        view! {
            <div class="composition-preview">"If you commit:"</div>
            {rows_view(preview.rows)}
        }
    });
    view! {
        <div class="popover-title">{heading}</div>
        {rows_view(composition.rows)}
        {preview}
    }
}

/// A composition's `rows` alone, for a popover whose own text already gives the
/// value.
pub fn rows_view(rows: Vec<Row>) -> impl IntoView {
    let rows: Vec<_> = rows
        .into_iter()
        .map(|row| {
            let automatic = matches!(row.amount, Amount::Automatic(_));
            let label = match row.label {
                Label::Text(text) => text.into_any(),
                Label::Symbol(glyph) => glyph::view(glyph).into_any(),
            };
            view! {
                <div
                    class="composition-row"
                    class:composition-row--automatic=automatic
                    class:composition-row--overridden=row.overridden
                >
                    <span class="composition-label">{label}</span>
                    <span class="composition-amount">{row.amount.to_string()}</span>
                </div>
            }
        })
        .collect();
    view! { <div class="composition">{rows}</div> }
}

#[cfg(test)]
mod tests {
    use game_core::engine::modified_value::Substitution;

    use super::*;

    /// *"You get +1 \[combat\]."*
    const BEAT_COP: &str = "01018";
    /// *"You get -1 to each of your skills."*
    const HAUNTED: &str = "01098";
    /// *"Each investigator at your location gets +1 \[combat\]."*
    const LITA: &str = "01117";
    /// *"You get +1 \[intellect\] while investigating."*
    const MAGNIFYING_GLASS: &str = "01030";
    /// *"\[fast\] Spend 1 resource: You get +1 \[intellect\] for this skill
    /// test."*
    const HYPERAWARENESS: &str = "01034";
    /// One intellect icon.
    const DEDUCTION: &str = "01039";
    /// Two intellect icons.
    const PERCEPTION: &str = "01090";

    /// The composition of a value called Combat, printed as `base`, under
    /// `modifiers`, each a card's code and what it gives.
    fn combat(base: i32, modifiers: &[(&str, i8)]) -> Composition {
        let value = ModifierBreakdown {
            base,
            substitution: None,
            contributions: modifiers
                .iter()
                .map(|&(code, delta)| in_play(code, delta))
                .collect(),
        };
        composition("Combat", "Printed", &value, &cards::TEST_REGISTRY)
    }

    /// The composition of a value called Intellect, printed as 3, under
    /// `contributions`.
    fn intellect(contributions: Vec<Contribution>) -> Composition {
        let value = ModifierBreakdown {
            base: 3,
            contributions,
            substitution: None,
        };
        composition("Intellect", "Printed", &value, &cards::TEST_REGISTRY)
    }

    /// A card in play giving `delta`.
    fn in_play(code: &str, delta: i8) -> Contribution {
        Contribution {
            source: ContributionSource::Card {
                code: CardCode::new(code),
                instance: None,
            },
            delta,
        }
    }

    /// A card committed to the test giving `delta`.
    fn committed(code: &str, delta: i8) -> Contribution {
        Contribution {
            source: ContributionSource::Committed {
                code: CardCode::new(code),
            },
            delta,
        }
    }

    /// A card only selected at the commit prompt, which would give `delta`.
    fn selected(code: &str, delta: i8) -> Contribution {
        Contribution {
            source: ContributionSource::Previewed {
                code: CardCode::new(code),
            },
            delta,
        }
    }

    /// An effect or a token that gave `delta`, with the origin it recorded.
    fn recorded(origin: Option<ModifierOrigin>, delta: i8) -> Contribution {
        Contribution {
            source: ContributionSource::Recorded { origin },
            delta,
        }
    }

    /// The origin of an effect of the card `code`.
    fn effect_of(code: &str) -> Option<ModifierOrigin> {
        Some(ModifierOrigin::Card {
            code: CardCode::new(code),
            instance: None,
        })
    }

    /// `composition` as a popover lists it: its heading, then each row's label
    /// and number.
    fn read(composition: &Composition) -> (String, Vec<(String, String)>) {
        (composition.heading(), listed(&composition.rows))
    }

    /// The label and number of each of `rows`.
    fn listed(rows: &[Row]) -> Vec<(String, String)> {
        rows.iter()
            .map(|row| (row.label.to_string(), row.amount.to_string()))
            .collect()
    }

    /// What [`listed`] reads off rows that say `rows`.
    fn says(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|&(label, amount)| (label.to_owned(), amount.to_owned()))
            .collect()
    }

    #[test]
    fn a_card_is_listed_under_the_printed_value() {
        assert_eq!(
            read(&combat(4, &[(BEAT_COP, 1)])),
            (
                "Combat 5".to_owned(),
                says(&[("Printed", "4"), ("Beat Cop", "+1")])
            )
        );
    }

    #[test]
    fn every_contributing_card_has_a_row() {
        assert_eq!(
            read(&combat(4, &[(BEAT_COP, 1), (LITA, 1)])),
            (
                "Combat 6".to_owned(),
                says(&[
                    ("Printed", "4"),
                    ("Beat Cop", "+1"),
                    ("Lita Chantler", "+1")
                ])
            )
        );
    }

    #[test]
    fn an_unmodified_value_is_just_the_printed_one() {
        assert_eq!(
            read(&combat(4, &[])),
            ("Combat 4".to_owned(), says(&[("Printed", "4")]))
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
                says(&[("Printed", "2"), ("Haunted", "-3")])
            )
        );
    }

    #[test]
    fn copies_of_a_card_add_up_where_the_first_one_stands() {
        assert_eq!(
            read(&combat(4, &[(HAUNTED, -1), (BEAT_COP, 1), (HAUNTED, -1)])),
            (
                "Combat 3".to_owned(),
                says(&[("Printed", "4"), ("Haunted", "-2"), ("Beat Cop", "+1")])
            )
        );
    }

    #[test]
    fn a_numeric_token_is_the_chaos_token_listed_even_at_zero() {
        let drawn = |n| recorded(Some(ModifierOrigin::ChaosToken(ChaosToken::Numeric(n))), n);
        assert_eq!(
            read(&intellect(vec![drawn(-1)])),
            (
                "Intellect 2".to_owned(),
                says(&[("Printed", "3"), ("Chaos token", "-1")])
            )
        );
        assert_eq!(
            read(&intellect(vec![drawn(0)])),
            (
                "Intellect 3".to_owned(),
                says(&[("Printed", "3"), ("Chaos token", "+0")])
            )
        );
    }

    /// Magnifying Glass in play, a `[skull]` worth -2, then Perception.
    #[test]
    fn a_symbol_token_is_named_by_its_glyph() {
        let skull = recorded(Some(ModifierOrigin::ChaosToken(ChaosToken::Skull)), -2);
        assert_eq!(
            read(&intellect(vec![
                in_play(MAGNIFYING_GLASS, 1),
                skull,
                committed(PERCEPTION, 2)
            ])),
            (
                "Intellect 4".to_owned(),
                says(&[
                    ("Printed", "3"),
                    ("Magnifying Glass", "+1"),
                    ("[skull]", "-2"),
                    ("Perception", "+2")
                ])
            )
        );
    }

    /// Hyperawareness is paid for three times, with another copy of it
    /// committed for its one intellect icon and a token in between.
    #[test]
    fn a_card_has_one_row_however_it_counts() {
        let payment = recorded(effect_of(HYPERAWARENESS), 1);
        let token = recorded(Some(ModifierOrigin::ChaosToken(ChaosToken::Numeric(1))), 1);
        assert_eq!(
            read(&intellect(vec![
                payment.clone(),
                payment.clone(),
                token,
                payment,
                committed(HYPERAWARENESS, 1)
            ])),
            (
                "Intellect 8".to_owned(),
                says(&[
                    ("Printed", "3"),
                    ("Hyperawareness", "+4"),
                    ("Chaos token", "+1")
                ])
            )
        );
    }

    #[test]
    fn a_contribution_with_no_origin_is_another_effect() {
        assert_eq!(
            read(&intellect(vec![recorded(None, 2)])),
            (
                "Intellect 5".to_owned(),
                says(&[("Printed", "3"), ("Another effect", "+2")])
            )
        );
    }

    /// Perception is committed, and a second Perception and a Deduction are
    /// only selected.
    #[test]
    fn selected_cards_are_listed_apart_from_what_already_counts() {
        let composition = intellect(vec![
            in_play(MAGNIFYING_GLASS, 1),
            committed(PERCEPTION, 2),
            selected(PERCEPTION, 2),
            selected(DEDUCTION, 1),
        ]);
        assert_eq!(
            read(&composition),
            (
                "Intellect 6 → 9".to_owned(),
                says(&[
                    ("Printed", "3"),
                    ("Magnifying Glass", "+1"),
                    ("Perception", "+2")
                ])
            )
        );
        let preview = composition.preview.expect("two cards are selected");
        assert_eq!(
            listed(&preview.rows),
            says(&[("Perception", "+2"), ("Deduction", "+1")])
        );
    }

    /// The composition of a value called `name`, printed as `base`, under
    /// `contributions`, all replaced by the 0 of `determination`, which the
    /// drawn `token` caused.
    fn determined(
        name: &str,
        base: i32,
        determination: Determination,
        token: ChaosToken,
        contributions: Vec<Contribution>,
    ) -> Composition {
        let value = ModifierBreakdown {
            base,
            contributions,
            substitution: Some(Substitution {
                value: 0,
                determination,
                origin: Some(ModifierOrigin::ChaosToken(token)),
            }),
        };
        composition(name, "Printed", &value, &cards::TEST_REGISTRY)
    }

    /// Whether each of `rows` is one an automatic result overrode.
    fn overridden(composition: &Composition) -> Vec<bool> {
        composition.rows.iter().map(|row| row.overridden).collect()
    }

    /// `glossary/Automatic_Failure_Success.md`: *"If a skill test automatically
    /// fails, the investigator's total skill value for that test is considered
    /// 0."*
    #[test]
    fn an_automatic_failure_comes_first_over_the_rows_it_overrode() {
        let total = determined(
            "Intellect",
            3,
            Determination::AutomaticFailure,
            ChaosToken::AutoFail,
            vec![committed(PERCEPTION, 2)],
        );
        assert_eq!(
            read(&total),
            (
                "Intellect 0".to_owned(),
                says(&[
                    ("[auto_fail]", "Automatic failure"),
                    ("Printed", "3"),
                    ("Perception", "+2")
                ])
            )
        );
        assert_eq!(overridden(&total), [false, true, true]);
    }

    /// `glossary/Automatic_Failure_Success.md`: *"If a skill test automatically
    /// succeeds, the total difficulty of that test is considered 0."*
    #[test]
    fn an_automatic_success_comes_first_over_the_difficulty_it_overrode() {
        let difficulty = determined(
            "Difficulty",
            3,
            Determination::AutomaticSuccess,
            ChaosToken::ElderSign,
            vec![],
        );
        assert_eq!(
            read(&difficulty),
            (
                "Difficulty 0".to_owned(),
                says(&[("[elder_sign]", "Automatic success"), ("Printed", "3")])
            )
        );
        assert_eq!(overridden(&difficulty), [false, true]);
    }

    #[test]
    fn nothing_is_overridden_without_an_automatic_result() {
        assert_eq!(
            overridden(&intellect(vec![committed(PERCEPTION, 2)])),
            [false, false]
        );
    }
}

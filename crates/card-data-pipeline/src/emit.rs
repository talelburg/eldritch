//! Emitting the corpus as Rust source, and the ingestion notes beside it.
//!
//! Every struct and [`CardKind`] variant is destructured in full, with no `..`
//! and no wildcard arm, so a field or variant added to the DSL's card data
//! doesn't compile here until it is emitted.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use card_dsl::card_data::{
    CardCode, CardKind, CardMetadata, ClueValue, HealthValue, Prey, PreyMeasure, SkillIcons,
    Skills, Slot, Spawn, SpawnLocation, Uses,
};

use crate::notes::IngestionNote;

/// Render the corpus module: one literal per card, in the order given.
pub(crate) fn emit(cards: &[CardMetadata]) -> String {
    let mut out = String::new();
    out.push_str(GENERATED_HEADER);
    out.push_str(
        "use card_dsl::card_data::{\n    \
         CardCode, CardKind, CardMetadata, Class, ClueValue, HealthValue, Prey, PreyDirection,\n    \
         PreyMeasure, SkillIcons, SkillKind, Skills, Slot, Spawn, SpawnLocation, UseKind, Uses,\n    \
         WeaknessKind,\n};\n\n\
         /// Every corpus card and every taboo version of one, sorted by code.\n\
         #[must_use]\n\
         pub fn all_cards() -> Vec<CardMetadata> {\n    vec![\n",
    );
    for card in cards {
        emit_card(&mut out, card);
    }
    out.push_str("    ]\n}\n");
    out
}

/// Render the trait-constants module: one `pub const` per distinct
/// trait across `cards`, named by [`trait_constant_name`] and holding the
/// exact parsed trait string, sorted by name.
///
/// The constants come out of the same pass as the card data, so a
/// change to how traits are parsed changes both together.
///
/// # Errors
///
/// A trait the naming rule refuses, or two traits that map to one
/// constant name.
pub(crate) fn render_traits(cards: &[CardMetadata]) -> Result<String, String> {
    let traits: BTreeSet<&str> = cards
        .iter()
        .flat_map(|c| c.traits.iter().map(String::as_str))
        .collect();
    let mut by_name: BTreeMap<String, &str> = BTreeMap::new();
    for t in traits {
        let name = trait_constant_name(t)?;
        if let Some(prev) = by_name.insert(name.clone(), t) {
            return Err(format!(
                "traits {prev:?} and {t:?} both map to the constant {name}"
            ));
        }
    }

    let mut out = String::new();
    out.push_str(TRAITS_HEADER);
    for (name, t) in &by_name {
        let _ = writeln!(out, "pub const {name}: &str = {};", str_lit(t));
    }
    Ok(out)
}

/// Render the notes file: one line per note, in the order given.
pub(crate) fn render_notes(notes: &[IngestionNote]) -> String {
    let mut out = String::new();
    for note in notes {
        let _ = writeln!(out, "{note}");
    }
    out
}

/// The constant name for a trait: uppercased, spaces become `_`
/// (`Ancient One` → `ANCIENT_ONE`).
///
/// Only ASCII letters and spaces are accepted, and the name must start
/// with a letter. Anything else (`R'lyeh`, `Mi-Go`, `Montréal`, `???`)
/// is refused, naming the trait, so that the snapshot bump that first
/// brings one into the corpus decides how to spell it rather than
/// inheriting a guess.
///
/// # Errors
///
/// An empty trait, one that does not start with a letter, or one with
/// a character outside `[A-Za-z ]`.
fn trait_constant_name(t: &str) -> Result<String, String> {
    if !t.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err(format!(
            "trait {t:?} has no constant name: it must start with an ASCII letter"
        ));
    }
    if let Some(bad) = t.chars().find(|c| !(c.is_ascii_alphabetic() || *c == ' ')) {
        return Err(format!(
            "trait {t:?} has no constant name: {bad:?} is outside [A-Za-z ]; \
             extend `trait_constant_name` deliberately"
        ));
    }
    Ok(t.to_ascii_uppercase().replace(' ', "_"))
}

/// Write a single [`CardMetadata`] literal into `out`.
fn emit_card(out: &mut String, card: &CardMetadata) {
    let CardMetadata {
        code,
        name,
        traits,
        text,
        back_name,
        back_text,
        pack_code,
        weakness,
        is_unique,
        kind,
    } = card;
    let weakness = opt_lit(weakness.as_ref(), |w| format!("WeaknessKind::{w:?}"));
    let fields = [
        ("code", code_lit(code)),
        ("name", owned_str_lit(name)),
        ("traits", vec_lit(traits, |t| owned_str_lit(t))),
        ("text", opt_lit(text.as_deref(), owned_str_lit)),
        ("back_name", opt_lit(back_name.as_deref(), owned_str_lit)),
        ("back_text", opt_lit(back_text.as_deref(), owned_str_lit)),
        ("pack_code", owned_str_lit(pack_code)),
        ("weakness", weakness),
        ("is_unique", format!("{is_unique:?}")),
        ("kind", kind_lit(kind)),
    ];
    out.push_str("        CardMetadata {\n");
    for (field, value) in fields {
        let _ = writeln!(out, "            {field}: {value},");
    }
    out.push_str("        },\n");
}

// The `Debug` form of a number, a `bool`, an `Option` of a number or a fieldless
// enum variant is its Rust literal, less the enum's name, so those are written
// with `{:?}`.

#[expect(
    clippy::too_many_lines,
    reason = "one arm per card kind, each naming every field"
)]
fn kind_lit(kind: &CardKind) -> String {
    match kind {
        CardKind::Investigator {
            class,
            skills,
            health,
            sanity,
        } => format!(
            "CardKind::Investigator {{ class: Class::{class:?}, skills: {}, \
             health: {health}, sanity: {sanity} }}",
            skills_lit(*skills),
        ),
        CardKind::Asset {
            class,
            cost,
            xp,
            slots,
            health,
            sanity,
            skill_icons,
            is_fast,
            deck_limit,
            uses,
            play_only_during_turn,
        } => format!(
            "CardKind::Asset {{ class: Class::{class:?}, cost: {cost:?}, xp: {xp:?}, slots: {}, \
             health: {health:?}, sanity: {sanity:?}, skill_icons: {}, is_fast: {is_fast}, \
             deck_limit: {deck_limit}, uses: {}, \
             play_only_during_turn: {play_only_during_turn} }}",
            vec_lit(slots, |s: &Slot| format!("Slot::{s:?}")),
            skill_icons_lit(*skill_icons),
            opt_lit(*uses, uses_lit),
        ),
        CardKind::Event {
            class,
            cost,
            xp,
            skill_icons,
            is_fast,
            deck_limit,
            play_only_during_turn,
        } => format!(
            "CardKind::Event {{ class: Class::{class:?}, cost: {cost:?}, xp: {xp:?}, \
             skill_icons: {}, is_fast: {is_fast}, deck_limit: {deck_limit}, \
             play_only_during_turn: {play_only_during_turn} }}",
            skill_icons_lit(*skill_icons),
        ),
        CardKind::Skill {
            class,
            xp,
            skill_icons,
            deck_limit,
            commit_limit,
            commit_only_to_own_test,
        } => format!(
            "CardKind::Skill {{ class: Class::{class:?}, xp: {xp:?}, skill_icons: {}, \
             deck_limit: {deck_limit}, commit_limit: {commit_limit:?}, \
             commit_only_to_own_test: {commit_only_to_own_test} }}",
            skill_icons_lit(*skill_icons),
        ),
        CardKind::Enemy {
            fight,
            evade,
            damage,
            horror,
            health,
            victory,
            spawn,
            surge,
            peril,
            hunter,
            retaliate,
            prey,
            quantity,
        } => format!(
            "CardKind::Enemy {{ fight: {fight}, evade: {evade}, damage: {damage}, \
             horror: {horror}, health: {}, victory: {victory:?}, spawn: {}, surge: {surge}, \
             peril: {peril}, hunter: {hunter}, retaliate: {retaliate}, prey: {}, \
             quantity: {quantity} }}",
            opt_lit(*health, health_value_lit),
            opt_lit(spawn.as_ref(), spawn_lit),
            prey_lit(*prey),
        ),
        CardKind::Treachery {
            surge,
            peril,
            quantity,
        } => format!(
            "CardKind::Treachery {{ surge: {surge}, peril: {peril}, quantity: {quantity} }}"
        ),
        CardKind::Location {
            shroud,
            printed_clues,
            victory,
        } => format!(
            "CardKind::Location {{ shroud: {shroud}, printed_clues: {}, victory: {victory:?} }}",
            clue_value_lit(*printed_clues),
        ),
        CardKind::Act {
            printed_clues,
            victory,
        } => format!(
            "CardKind::Act {{ printed_clues: {}, victory: {victory:?} }}",
            opt_lit(*printed_clues, clue_value_lit),
        ),
        CardKind::Agenda { doom_threshold } => {
            format!("CardKind::Agenda {{ doom_threshold: {doom_threshold} }}")
        }
    }
}

fn skills_lit(skills: Skills) -> String {
    let Skills {
        willpower,
        intellect,
        combat,
        agility,
    } = skills;
    format!(
        "Skills {{ willpower: {willpower}, intellect: {intellect}, combat: {combat}, \
         agility: {agility} }}"
    )
}

fn skill_icons_lit(icons: SkillIcons) -> String {
    let SkillIcons {
        willpower,
        intellect,
        combat,
        agility,
        wild,
    } = icons;
    format!(
        "SkillIcons {{ willpower: {willpower}, intellect: {intellect}, combat: {combat}, \
         agility: {agility}, wild: {wild} }}"
    )
}

fn uses_lit(uses: Uses) -> String {
    let Uses {
        kind,
        count,
        discard_when_empty,
    } = uses;
    format!(
        "Uses {{ kind: UseKind::{kind:?}, count: {count}, \
         discard_when_empty: {discard_when_empty} }}"
    )
}

fn clue_value_lit(clues: ClueValue) -> String {
    match clues {
        ClueValue::PerInvestigator(n) => format!("ClueValue::PerInvestigator({n})"),
        ClueValue::Fixed(n) => format!("ClueValue::Fixed({n})"),
    }
}

fn health_value_lit(health: HealthValue) -> String {
    match health {
        HealthValue::PerInvestigator(n) => format!("HealthValue::PerInvestigator({n})"),
        HealthValue::Fixed(n) => format!("HealthValue::Fixed({n})"),
    }
}

fn spawn_lit(spawn: &Spawn) -> String {
    let Spawn { location } = spawn;
    let location = match location {
        SpawnLocation::Named(name) => format!("Named({})", owned_str_lit(name)),
        SpawnLocation::AnyEmptyLocation => "AnyEmptyLocation".to_owned(),
        SpawnLocation::EngagedWithPrey => "EngagedWithPrey".to_owned(),
        SpawnLocation::Unrepresented(clause) => {
            format!("Unrepresented({})", owned_str_lit(clause))
        }
    };
    format!("Spawn {{ location: SpawnLocation::{location} }}")
}

fn prey_lit(prey: Prey) -> String {
    match prey {
        Prey::Default => "Prey::Default".to_owned(),
        Prey::Ranked { direction, measure } => {
            let measure = match measure {
                PreyMeasure::Skill(skill) => format!("Skill(SkillKind::{skill:?})"),
                PreyMeasure::RemainingHealth => "RemainingHealth".to_owned(),
                PreyMeasure::Clues => "Clues".to_owned(),
            };
            format!(
                "Prey::Ranked {{ direction: PreyDirection::{direction:?}, \
                 measure: PreyMeasure::{measure} }}"
            )
        }
        Prey::BearerOnly => "Prey::BearerOnly".to_owned(),
    }
}

fn code_lit(code: &CardCode) -> String {
    format!("CardCode::from_static({})", str_lit(code.as_str()))
}

fn owned_str_lit(s: &str) -> String {
    format!("{}.to_owned()", str_lit(s))
}

fn str_lit(s: &str) -> String {
    // Use Rust's debug formatting which produces a properly escaped
    // double-quoted string literal for arbitrary unicode.
    format!("{s:?}")
}

/// An `Option` literal, its value written by `lit`.
fn opt_lit<T>(value: Option<T>, lit: impl Fn(T) -> String) -> String {
    value.map_or_else(|| "None".to_owned(), |v| format!("Some({})", lit(v)))
}

/// A `Vec` literal, each item written by `lit`.
fn vec_lit<T>(items: &[T], lit: impl Fn(&T) -> String) -> String {
    if items.is_empty() {
        return "Vec::new()".to_owned();
    }
    let items: Vec<String> = items.iter().map(lit).collect();
    format!("vec![{}]", items.join(", "))
}

const GENERATED_HEADER: &str = "\
//! GENERATED FILE — do not edit by hand.
//!
//! Produced by `cargo run -p card-data-pipeline` from the pinned
//! snapshot at `data/arkhamdb-snapshot/`. To refresh, re-run the
//! pipeline; review the diff in your PR.

#![expect(
    clippy::too_many_lines,
    reason = \"`all_cards` is one generated literal per corpus card\"
)]

";

const TRAITS_HEADER: &str = "\
//! GENERATED FILE — do not edit by hand.
//!
//! Produced by `cargo run -p card-data-pipeline` from the pinned
//! snapshot at `data/arkhamdb-snapshot/`: one constant per distinct
//! trait in the corpus, holding the exact trait string the card data
//! carries. Unused constants are expected.

";

#[cfg(test)]
mod tests;

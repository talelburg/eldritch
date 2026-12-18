//! Emitting the corpus as Rust source.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::clauses::PreyParse;
use crate::corpus::{NormalizedCard, WeaknessKind};

pub(crate) fn render(all: &BTreeMap<String, NormalizedCard>) -> String {
    let mut out = String::new();
    out.push_str(GENERATED_HEADER);
    out.push_str(
        "use card_dsl::card_data::{\n    \
         CardCode, CardKind, CardMetadata, Class, ClueValue, HealthValue, Prey, PreyDirection,\n    \
         PreyMeasure, SkillIcons, SkillKind, Skills, Slot, Spawn, SpawnLocation, UseKind, Uses,\n    \
         WeaknessKind,\n};\n\n\
         /// Every card from the pinned snapshot, sorted by code.\n\
         #[must_use]\n\
         pub fn all_cards() -> Vec<CardMetadata> {\n    vec![\n",
    );
    for card in all.values() {
        render_card(&mut out, card);
    }
    out.push_str("    ]\n}\n");
    out
}

/// Render the trait-constants module: one `pub const` per distinct
/// trait across `all`, named by [`trait_constant_name`] and holding the
/// exact parsed trait string, sorted by name.
///
/// The constants come out of the same pass as the card data, so a
/// change to how traits are parsed changes both together.
///
/// # Errors
///
/// A trait the naming rule refuses, or two traits that map to one
/// constant name.
pub(crate) fn render_traits(all: &BTreeMap<String, NormalizedCard>) -> Result<String, String> {
    let traits: BTreeSet<&str> = all
        .values()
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
pub(crate) fn trait_constant_name(t: &str) -> Result<String, String> {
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
///
/// Split out from [`render_card`] so the snapshot test can call it
/// against a synthetic [`NormalizedCard`] without running the full
/// pipeline.
#[cfg(test)]
pub(crate) fn emit_card(out: &mut String, c: &NormalizedCard) {
    render_card(out, c);
}

pub(crate) fn render_card(out: &mut String, c: &NormalizedCard) {
    let _ = writeln!(out, "        CardMetadata {{");
    let _ = writeln!(
        out,
        "            code: CardCode::from_static({}),",
        str_lit(&c.code)
    );
    let _ = writeln!(out, "            name: {}.to_owned(),", str_lit(&c.name));
    let _ = writeln!(out, "            traits: {},", string_vec(&c.traits));
    let _ = writeln!(
        out,
        "            text: {},",
        opt_owned_str(c.text.as_deref())
    );
    let _ = writeln!(
        out,
        "            back_name: {},",
        opt_owned_str(c.back_name.as_deref())
    );
    let _ = writeln!(
        out,
        "            back_text: {},",
        opt_owned_str(c.back_text.as_deref())
    );
    let _ = writeln!(
        out,
        "            pack_code: {}.to_owned(),",
        str_lit(&c.pack_code)
    );
    let _ = writeln!(
        out,
        "            weakness: {},",
        render_weakness(c.weakness)
    );
    let _ = writeln!(out, "            kind: {},", render_kind(c));
    let _ = writeln!(out, "        }},");
}

/// Render the `CardKind` literal for `c`, dispatched on its card type.
///
/// Enemy `hunter`/`retaliate`/`prey`/`spawn`/`health` are parsed from card
/// text; `surge`/`peril` emit a `false` default (TODO(#138): parse the surge
/// and peril keywords).
pub(crate) fn render_kind(c: &NormalizedCard) -> String {
    let icons = format!(
        "SkillIcons {{ willpower: {}, intellect: {}, combat: {}, agility: {}, wild: {} }}",
        c.skill_willpower, c.skill_intellect, c.skill_combat, c.skill_agility, c.skill_wild,
    );
    match c.card_type {
        "Investigator" => format!(
            "CardKind::Investigator {{ class: Class::{}, \
             skills: Skills {{ willpower: {}, intellect: {}, combat: {}, agility: {} }}, \
             health: {}, sanity: {} }}",
            c.class,
            i8::try_from(c.skill_willpower).unwrap_or(0),
            i8::try_from(c.skill_intellect).unwrap_or(0),
            i8::try_from(c.skill_combat).unwrap_or(0),
            i8::try_from(c.skill_agility).unwrap_or(0),
            c.health.unwrap_or(0),
            c.sanity.unwrap_or(0),
        ),
        "Asset" => format!(
            "CardKind::Asset {{ class: Class::{}, cost: {}, xp: {}, slots: {}, \
             health: {}, sanity: {}, skill_icons: {}, is_fast: {}, deck_limit: {}, uses: {}, \
             play_only_during_turn: {} }}",
            c.class,
            opt_i8(c.cost),
            opt_u8(c.xp),
            slot_vec(&c.slots),
            opt_u8(c.health),
            opt_u8(c.sanity),
            icons,
            c.is_fast,
            c.deck_limit,
            uses_lit(c.uses),
            c.play_only_during_turn,
        ),
        "Event" => format!(
            "CardKind::Event {{ class: Class::{}, cost: {}, xp: {}, \
             skill_icons: {}, is_fast: {}, deck_limit: {}, play_only_during_turn: {} }}",
            c.class,
            opt_i8(c.cost),
            opt_u8(c.xp),
            icons,
            c.is_fast,
            c.deck_limit,
            c.play_only_during_turn,
        ),
        "Skill" => format!(
            "CardKind::Skill {{ class: Class::{}, xp: {}, skill_icons: {}, deck_limit: {}, \
             commit_limit: {}, commit_only_to_own_test: {} }}",
            c.class,
            opt_u8(c.xp),
            icons,
            c.deck_limit,
            opt_u8(c.commit_limit),
            c.commit_only_to_own_test,
        ),
        "Enemy" => format!(
            "CardKind::Enemy {{ fight: {}, evade: {}, damage: {}, horror: {}, \
             health: {}, victory: {}, spawn: {}, surge: false, peril: false, \
             hunter: {}, retaliate: {}, prey: {}, quantity: {} }}",
            c.enemy_fight.unwrap_or(0),
            c.enemy_evade.unwrap_or(0),
            c.enemy_damage.unwrap_or(0),
            c.enemy_horror.unwrap_or(0),
            health_value_opt_lit(c.health, c.health_per_investigator),
            opt_u8(c.victory),
            spawn_lit(c.spawn_name.as_deref(), c.spawn_code.as_deref()),
            c.hunter,
            c.retaliate,
            prey_lit(&c.prey),
            c.quantity,
        ),
        "Treachery" => format!(
            "CardKind::Treachery {{ surge: false, peril: false, quantity: {} }}",
            c.quantity,
        ),
        "Location" => format!(
            "CardKind::Location {{ shroud: {}, printed_clues: {}, victory: {} }}",
            c.shroud.unwrap_or(0),
            clue_value_lit(c.clues.unwrap_or(0), c.clues_fixed),
            opt_u8(c.victory),
        ),
        "Act" => format!(
            "CardKind::Act {{ printed_clues: {}, victory: {} }}",
            opt_clue_value_lit(c.clues, c.clues_fixed),
            opt_u8(c.victory),
        ),
        "Agenda" => format!(
            "CardKind::Agenda {{ doom_threshold: {} }}",
            c.doom.unwrap_or(0),
        ),
        other => panic!(
            "card {}: card_type {other:?} has no CardKind variant \
             (`scenario`/`story` are skipped in process_raw)",
            c.code
        ),
    }
}

/// Render a weakness kind as the `CardMetadata.weakness` field literal.
pub(crate) fn render_weakness(weakness: Option<WeaknessKind>) -> &'static str {
    match weakness {
        None => "None",
        Some(WeaknessKind::Basic) => "Some(WeaknessKind::Basic)",
        Some(WeaknessKind::Other) => "Some(WeaknessKind::Other)",
    }
}

pub(crate) fn str_lit(s: &str) -> String {
    // Use Rust's debug formatting which produces a properly escaped
    // double-quoted string literal for arbitrary unicode.
    format!("{s:?}")
}

pub(crate) fn opt_owned_str(s: Option<&str>) -> String {
    match s {
        Some(text) => format!("Some({}.to_owned())", str_lit(text)),
        None => "None".into(),
    }
}

pub(crate) fn opt_i8(v: Option<i8>) -> String {
    match v {
        Some(n) => format!("Some({n})"),
        None => "None".into(),
    }
}

pub(crate) fn opt_u8(v: Option<u8>) -> String {
    match v {
        Some(n) => format!("Some({n})"),
        None => "None".into(),
    }
}

/// Emit the `Option<Uses>` literal for an asset's parsed `uses`.
pub(crate) fn uses_lit(uses: Option<(u8, &'static str, bool)>) -> String {
    match uses {
        Some((count, variant, discard_when_empty)) => format!(
            "Some(Uses {{ kind: UseKind::{variant}, count: {count}, \
             discard_when_empty: {discard_when_empty} }})"
        ),
        None => "None".into(),
    }
}

/// Emit the `ClueValue` literal for a location's or an act's clues.
pub(crate) fn clue_value_lit(clues: u8, fixed: bool) -> String {
    if fixed {
        format!("ClueValue::Fixed({clues})")
    } else {
        format!("ClueValue::PerInvestigator({clues})")
    }
}

/// Emit the `Option<ClueValue>` literal for an act's clues: `None` when the
/// act prints no clue value (it advances on a non-clue objective).
pub(crate) fn opt_clue_value_lit(clues: Option<u8>, fixed: bool) -> String {
    match clues {
        Some(n) => format!("Some({})", clue_value_lit(n, fixed)),
        None => "None".into(),
    }
}

/// Emit the `Prey` literal for a parsed prey line.
pub(crate) fn prey_lit(p: &PreyParse) -> String {
    match p {
        // TODO(#1131): an unrecognised clause should not ingest as `Default`.
        PreyParse::None | PreyParse::Unrecognized(_) => "Prey::Default".to_owned(),
        PreyParse::HighestSkill(skill) => format!(
            "Prey::Ranked {{ direction: PreyDirection::Highest, \
             measure: PreyMeasure::Skill(SkillKind::{skill}) }}"
        ),
        PreyParse::LowestRemainingHealth => "Prey::Ranked { direction: PreyDirection::Lowest, \
             measure: PreyMeasure::RemainingHealth }"
            .to_owned(),
        PreyParse::BearerOnly => "Prey::BearerOnly".to_owned(),
    }
}

/// Emit the `Option<Spawn>` literal for an enemy's spawn instruction.
///
/// Three cases, and the middle one is the point: `spawn: None` is the
/// *positive* rule "this card prints no Spawn line", so it is emitted only
/// when `spawn_name` is absent. A printed clause we could not resolve to a
/// location code becomes `SpawnLocation::Unrepresented`, which the engine
/// refuses on, rather than collapsing into the no-instruction rule and
/// spawning the enemy engaged with the drawer.
pub(crate) fn spawn_lit(spawn_name: Option<&str>, spawn_code: Option<&str>) -> String {
    match (spawn_name, spawn_code) {
        (None, _) => "None".to_owned(),
        (Some(_), Some(code)) => format!(
            "Some(Spawn {{ location: SpawnLocation::Specific(CardCode::from_static({})) }})",
            str_lit(code)
        ),
        (Some(name), None) => format!(
            "Some(Spawn {{ location: SpawnLocation::Unrepresented({}.to_owned()) }})",
            str_lit(name)
        ),
    }
}

/// Emit the `Option<HealthValue>` literal for an enemy's health, mirroring
/// `clue_value_lit`. Polarity is the opposite of clues: per-investigator
/// only when `ArkhamDB`'s `health_per_investigator` is set.
pub(crate) fn health_value_opt_lit(health: Option<u8>, per_investigator: bool) -> String {
    match health {
        None => "None".to_owned(),
        Some(n) if per_investigator => format!("Some(HealthValue::PerInvestigator({n}))"),
        Some(n) => format!("Some(HealthValue::Fixed({n}))"),
    }
}

pub(crate) fn string_vec(xs: &[String]) -> String {
    if xs.is_empty() {
        return "Vec::new()".into();
    }
    let inner = xs
        .iter()
        .map(|s| format!("{}.to_owned()", str_lit(s)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("vec![{inner}]")
}

pub(crate) fn slot_vec(xs: &[&str]) -> String {
    if xs.is_empty() {
        return "Vec::new()".into();
    }
    let inner = xs
        .iter()
        .map(|s| format!("Slot::{s}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("vec![{inner}]")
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

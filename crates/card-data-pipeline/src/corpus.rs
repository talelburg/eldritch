//! Building the corpus: raw snapshot entries in, [`CardMetadata`] values out.

use std::collections::BTreeMap;

use card_dsl::card_data::{
    CardCode, CardKind, CardMetadata, Class, ClueValue, HealthValue, SkillIcons, Skills, Slot,
    Spawn, SpawnLocation, WeaknessKind,
};

use crate::clauses::{
    has_keyword, is_commit_only_to_own_test, is_fast_text, parse_commit_limit, parse_prey,
    parse_spawn_name, parse_uses,
};
use crate::raw::RawCard;

/// What [`build_corpus`] makes of the snapshot's entries.
#[derive(Debug)]
pub(crate) struct Corpus {
    /// Sorted by code.
    pub(crate) cards: Vec<CardMetadata>,
    /// One line for each printed clause a card's value doesn't carry.
    pub(crate) warnings: Vec<String>,
}

/// Build the corpus from the entries of every corpus pack.
///
/// The packs go in together because an enemy's Spawn line names its location,
/// and the location may be in another pack.
///
/// # Errors
///
/// An entry that can't be a card, or two entries with one code. The error
/// names the card.
pub(crate) fn build_corpus(raw_cards: impl IntoIterator<Item = RawCard>) -> Result<Corpus, String> {
    let mut entries: BTreeMap<String, (String, RawCard)> = BTreeMap::new();
    for mut raw in raw_cards {
        // Skip skeleton entries (codes reserved upstream but no populated
        // card data — name is the cheap presence check).
        let Some(name) = raw.name.take() else {
            continue;
        };
        // Encounter `scenario` / `story` cards have no `CardKind` variant
        // (e.g. the Gathering reference card 01104 — its symbol effects live
        // in an abilities() impl, not metadata). Skip them like skeletons.
        if matches!(raw.type_code.as_deref(), Some("scenario" | "story")) {
            continue;
        }
        if let Some((_, prev)) = entries.insert(raw.code.clone(), (name, raw)) {
            return Err(format!("duplicate card code: {}", prev.code));
        }
    }

    let locations: BTreeMap<String, CardCode> = entries
        .values()
        .filter(|(_, raw)| raw.type_code.as_deref() == Some("location"))
        .map(|(name, raw)| (name.clone(), CardCode::new(raw.code.clone())))
        .collect();

    let mut warnings = Warnings::default();
    let cards = entries
        .into_values()
        .map(|(name, raw)| build_card(name, raw, &locations, &mut warnings))
        .collect::<Result<_, _>>()?;
    Ok(Corpus {
        cards,
        warnings: warnings.into_lines(),
    })
}

/// The warnings, kept apart by kind so that each kind is reported together.
#[derive(Default)]
struct Warnings {
    uses: Vec<String>,
    spawn: Vec<String>,
    prey: Vec<String>,
    fast_timing: Vec<String>,
}

impl Warnings {
    fn into_lines(self) -> Vec<String> {
        [self.uses, self.spawn, self.prey, self.fast_timing].concat()
    }
}

fn build_card(
    name: String,
    raw: RawCard,
    locations: &BTreeMap<String, CardCode>,
    warnings: &mut Warnings,
) -> Result<CardMetadata, String> {
    let kind = build_kind(&name, &raw, locations, warnings)?;
    Ok(CardMetadata {
        code: CardCode::new(raw.code),
        name,
        traits: parse_traits(raw.traits.as_deref()),
        text: raw.text,
        back_name: raw.back_name,
        back_text: raw.back_text,
        pack_code: raw.pack_code,
        weakness: map_weakness(raw.subtype_code.as_deref()),
        kind,
    })
}

/// Build the part of a card that depends on its type.
///
/// Every clause is read whatever the type is, so a clause on a type whose
/// [`CardKind`] has no field for it still warns.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per card type, each a literal of that type's fields"
)]
fn build_kind(
    name: &str,
    raw: &RawCard,
    locations: &BTreeMap<String, CardCode>,
    warnings: &mut Warnings,
) -> Result<CardKind, String> {
    let code = raw.code.as_str();
    let text = raw.text.as_deref().unwrap_or("");

    let class = map_class(raw.faction_code.as_deref(), code)?;
    let cost = raw
        .cost
        .map(|n| i8::try_from(n).map_err(|_| format!("cost {n} on card {code} doesn't fit in i8")))
        .transpose()?;
    let xp = raw.xp.and_then(|n| u8::try_from(n).ok());
    let deck_limit = raw.deck_limit.unwrap_or(0);
    let quantity = raw.quantity.unwrap_or(1);
    let skill_icons = SkillIcons {
        willpower: raw.skill_willpower.unwrap_or(0),
        intellect: raw.skill_intellect.unwrap_or(0),
        combat: raw.skill_combat.unwrap_or(0),
        agility: raw.skill_agility.unwrap_or(0),
        wild: raw.skill_wild.unwrap_or(0),
    };

    let uses = parse_uses(text).unwrap_or_else(|kind| {
        warnings.uses.push(format!(
            "warning: unmodeled Uses kind {kind:?}; emitting uses: None"
        ));
        None
    });
    let spawn = parse_spawn_name(text).map(|clause| Spawn {
        location: resolve_spawn(clause, name, code, locations, warnings),
    });
    // TODO(#1131): an unmodeled clause should not ingest as `Default`.
    let prey = parse_prey(text)
        .unwrap_or_else(|clause| {
            warnings.prey.push(format!(
                "card-data-pipeline: enemy {code} ({name}): unmodeled Prey clause {clause:?} \
                 — emitting Prey::Default"
            ));
            None
        })
        .unwrap_or_default();

    let is_fast = is_fast_text(text);
    // A period, not a timing point: On the Lam 01010's "Play after your turn
    // begins" names a timing point, which `glossary/Fast.md` reads as a
    // triggering condition ("If the instructions specify when/after a timing
    // point, the card may be played as if the described timing point were a
    // triggering condition for playing the card."), so the card's module
    // declares it and this flag stays clear.
    let play_only_during_turn = text.contains("Play only during your turn");
    // Almost certainly a Fast keyword `is_fast_text` failed to find: a non-Fast
    // card can only be played as an action during its owner's turn already, so
    // the restriction would add nothing.
    if play_only_during_turn && !is_fast {
        warnings.fast_timing.push(format!(
            "card-data-pipeline: {code} ({name}): play_only_during_turn is set but is_fast is not \
             — check the text for a Fast keyword the parser missed"
        ));
    }

    Ok(match raw.type_code.as_deref() {
        Some("investigator") => {
            let skill = |n| i8::try_from(n).unwrap_or(0);
            CardKind::Investigator {
                class,
                skills: Skills {
                    willpower: skill(skill_icons.willpower),
                    intellect: skill(skill_icons.intellect),
                    combat: skill(skill_icons.combat),
                    agility: skill(skill_icons.agility),
                },
                health: raw.health.unwrap_or(0),
                sanity: raw.sanity.unwrap_or(0),
            }
        }
        Some("asset") => CardKind::Asset {
            class,
            cost,
            xp,
            slots: parse_slots(raw.slot.as_deref()),
            health: raw.health,
            sanity: raw.sanity,
            skill_icons,
            is_fast,
            deck_limit,
            uses,
            play_only_during_turn,
        },
        Some("event") => CardKind::Event {
            class,
            cost,
            xp,
            skill_icons,
            is_fast,
            deck_limit,
            play_only_during_turn,
        },
        Some("skill") => CardKind::Skill {
            class,
            xp,
            skill_icons,
            deck_limit,
            commit_limit: parse_commit_limit(text),
            commit_only_to_own_test: is_commit_only_to_own_test(text),
        },
        Some("enemy") => CardKind::Enemy {
            fight: raw.enemy_fight.unwrap_or(0),
            evade: raw.enemy_evade.unwrap_or(0),
            damage: raw.enemy_damage.unwrap_or(0),
            horror: raw.enemy_horror.unwrap_or(0),
            health: raw.health.map(|n| health_value(n, raw)),
            victory: raw.victory,
            spawn,
            // TODO(#138): parse the surge and peril keywords.
            surge: false,
            peril: false,
            hunter: has_keyword(text, "Hunter"),
            retaliate: has_keyword(text, "Retaliate"),
            prey,
            quantity,
        },
        Some("treachery") => CardKind::Treachery {
            // TODO(#138): parse the surge and peril keywords.
            surge: false,
            peril: false,
            quantity,
        },
        Some("location") => CardKind::Location {
            shroud: raw.shroud.unwrap_or(0),
            printed_clues: clue_value(raw.clues.unwrap_or(0), raw),
            victory: raw.victory,
        },
        // An act with no clue value advances on a non-clue objective.
        Some("act") => CardKind::Act {
            printed_clues: raw.clues.map(|n| clue_value(n, raw)),
            victory: raw.victory,
        },
        Some("agenda") => CardKind::Agenda {
            doom_threshold: raw.doom.unwrap_or(0),
        },
        Some(other) => return Err(format!("unknown type_code {other:?} on card {code}")),
        None => return Err(format!("missing type_code on card {code}")),
    })
}

/// Resolve a Spawn clause to the location it names.
///
/// A clause that names no corpus location (out-of-scope forms like "Any empty
/// location" or "Engaged with Prey") becomes [`SpawnLocation::Unrepresented`],
/// which the engine refuses on. It never collapses into `spawn: None`, the
/// *positive* rule "this card prints no Spawn line", which would spawn the
/// enemy engaged with the drawer.
fn resolve_spawn(
    clause: String,
    name: &str,
    code: &str,
    locations: &BTreeMap<String, CardCode>,
    warnings: &mut Warnings,
) -> SpawnLocation {
    if let Some(location) = locations.get(&clause) {
        return SpawnLocation::Specific(location.clone());
    }
    warnings.spawn.push(format!(
        "card-data-pipeline: enemy {code} ({name}): unresolved Spawn location {clause:?} \
         — emitting SpawnLocation::Unrepresented"
    ));
    SpawnLocation::Unrepresented(clause)
}

/// A location's or an act's clues: per investigator unless `ArkhamDB` sets
/// `clues_fixed`.
fn clue_value(clues: u8, raw: &RawCard) -> ClueValue {
    if raw.clues_fixed.unwrap_or(false) {
        ClueValue::Fixed(clues)
    } else {
        ClueValue::PerInvestigator(clues)
    }
}

/// An enemy's health. The polarity is the opposite of [`clue_value`]'s: fixed
/// unless `ArkhamDB` sets `health_per_investigator`.
fn health_value(health: u8, raw: &RawCard) -> HealthValue {
    if raw.health_per_investigator.unwrap_or(false) {
        HealthValue::PerInvestigator(health)
    } else {
        HealthValue::Fixed(health)
    }
}

/// Map `ArkhamDB`'s `subtype_code` to a weakness kind; any other subtype
/// (or none) is not a weakness.
fn map_weakness(subtype_code: Option<&str>) -> Option<WeaknessKind> {
    match subtype_code {
        Some("basicweakness") => Some(WeaknessKind::Basic),
        Some("weakness") => Some(WeaknessKind::Other),
        _ => None,
    }
}

fn map_class(faction: Option<&str>, code: &str) -> Result<Class, String> {
    match faction {
        Some("guardian") => Ok(Class::Guardian),
        Some("seeker") => Ok(Class::Seeker),
        Some("rogue") => Ok(Class::Rogue),
        Some("mystic") => Ok(Class::Mystic),
        Some("survivor") => Ok(Class::Survivor),
        Some("neutral") => Ok(Class::Neutral),
        Some("mythos") => Ok(Class::Mythos),
        Some(other) => Err(format!("unknown faction_code {other:?} on card {code}")),
        None => Err(format!("missing faction_code on card {code}")),
    }
}

fn parse_traits(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return Vec::new() };
    raw.split('.')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Parse upstream's `slot` string into one [`Slot`] per slot the asset takes.
///
/// Upstream notation in Core + Dunwich is one of:
/// - bare slot name: `"Hand"`, `"Accessory"`, `"Ally"`, `"Arcane"`, `"Body"`
/// - multi-slot count: `"Hand x2"` (Shotgun, Lightning Gun, etc.)
///
/// `"Foo xN"` expands to `N` copies of `Foo`. Unknown slot names are
/// dropped silently — Chapter-2 introduced `"Head"` which we don't
/// ingest yet (pipeline reads original Core, not `core_2026`); add a
/// `Head` variant to [`Slot`] when widening coverage.
fn parse_slots(raw: Option<&str>) -> Vec<Slot> {
    let Some(raw) = raw else { return Vec::new() };
    let raw = raw.trim();

    let (name, count) = if let Some((name, suffix)) = raw.rsplit_once(" x") {
        let count = suffix.trim().parse::<usize>().unwrap_or(1);
        (name.trim(), count)
    } else {
        (raw, 1)
    };

    let slot = match name {
        "Hand" => Slot::Hand,
        "Accessory" => Slot::Accessory,
        "Ally" => Slot::Ally,
        "Arcane" => Slot::Arcane,
        "Body" => Slot::Body,
        "Tarot" => Slot::Tarot,
        _ => return Vec::new(),
    };

    vec![slot; count]
}

#[cfg(test)]
mod tests;

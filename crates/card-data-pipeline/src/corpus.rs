//! Building the corpus: raw snapshot entries in, [`CardMetadata`] values out.

use std::collections::BTreeMap;

use card_dsl::card_data::{
    CardCode, CardKind, CardMetadata, CardType, Class, ClueValue, HealthValue, SkillIcons, Skills,
    Slot, Spawn, SpawnLocation, WeaknessKind,
};

use crate::clauses::{
    PrintedLines, ALOOF, COMMIT_LIMIT, COMMIT_ONLY, FAST, HUNTER, MASSIVE, PERIL, PREY, RETALIATE,
    SPAWN, SURGE, TO_OWN_TEST, USES,
};
use crate::notes::{CardNotes, IngestionNote};
use crate::raw::RawCard;

/// What [`build_corpus`] makes of the snapshot's entries.
#[derive(Debug)]
pub(crate) struct Corpus {
    /// Sorted by code.
    pub(crate) cards: Vec<CardMetadata>,
    /// Sorted by card code, and within a card in the order [`build_kind`] reads
    /// the facts.
    pub(crate) notes: Vec<IngestionNote>,
}

/// A snapshot entry that makes a card.
struct CardEntry {
    name: String,
    card_type: CardType,
    raw: RawCard,
}

/// The codes of the locations with each name. Several can share one.
type LocationsByName = BTreeMap<String, Vec<CardCode>>;

/// Build the corpus from the entries of every corpus pack.
///
/// The packs go in together because an enemy's Spawn line names its location,
/// and the location may be in another pack.
///
/// Every fact an entry leaves out, or states in a way the corpus can't hold, has
/// one of three answers. Where absence is itself the printed fact, the value
/// says so and the code says why. Where it can't be right, the build fails. Where
/// the card prints something its value doesn't carry, there is an
/// [`IngestionNote`].
///
/// # Errors
///
/// An entry that can't be a card, one with a number its field can't hold or a
/// field the pipeline doesn't know, or two entries with one code. The error names the card.
pub(crate) fn build_corpus(raw_cards: impl IntoIterator<Item = RawCard>) -> Result<Corpus, String> {
    let mut entries: BTreeMap<String, CardEntry> = BTreeMap::new();
    for mut raw in raw_cards {
        if let Some(field) = raw.unknown_field() {
            return Err(format!(
                "unknown field {field:?} on card {}: read it, or list it among the ignored fields \
                 in `raw.rs`",
                raw.code
            ));
        }
        // An entry with no name is a code upstream has reserved and not filled
        // in, so it prints nothing that could be lost.
        let Some(name) = raw.name.take() else {
            continue;
        };
        // A `scenario` entry is a reference card and a `story` entry is campaign
        // text. Neither is a card a deck or the board holds, so there is no
        // `CardKind` for them, and a reference card's symbols are abilities in
        // its `cards` module (The Gathering 01104). The skip loses the whole card
        // by design, not a fact of one.
        let card_type = map_type(raw.type_code.as_deref(), &raw.code)?;
        if matches!(card_type, CardType::Scenario | CardType::Story) {
            continue;
        }
        let code = raw.code.clone();
        let entry = CardEntry {
            name,
            card_type,
            raw,
        };
        if let Some(prev) = entries.insert(code, entry) {
            return Err(format!("duplicate card code: {}", prev.raw.code));
        }
    }

    let mut locations = LocationsByName::new();
    for entry in entries.values() {
        if entry.card_type == CardType::Location {
            locations
                .entry(entry.name.clone())
                .or_default()
                .push(CardCode::new(entry.raw.code.clone()));
        }
    }

    let mut notes = Vec::new();
    let cards = entries
        .into_values()
        .map(|entry| build_card(entry, &locations, &mut notes))
        .collect::<Result<_, _>>()?;
    Ok(Corpus { cards, notes })
}

fn build_card(
    entry: CardEntry,
    locations: &LocationsByName,
    notes: &mut Vec<IngestionNote>,
) -> Result<CardMetadata, String> {
    let CardEntry {
        name,
        card_type,
        raw,
    } = entry;
    let mut notes = CardNotes {
        code: &raw.code,
        name: &name,
        notes,
    };
    let kind = build_kind(&raw, card_type, locations, &mut notes)?;
    let pack_code = required(raw.pack_code, "pack_code", &raw.code)?;
    let weakness = map_weakness(raw.subtype_code.as_deref(), &raw.code)?;
    Ok(CardMetadata {
        code: CardCode::new(raw.code),
        name,
        traits: parse_traits(raw.traits.as_deref()),
        text: raw.text,
        back_name: raw.back_name,
        back_text: raw.back_text,
        pack_code,
        weakness,
        is_unique: raw.is_unique.unwrap_or(false),
        kind,
    })
}

/// Build the part of a card that depends on its type.
///
/// Every keyword, instruction and encounter fact is read whatever the type is,
/// so one on a type whose [`CardKind`] has no field for it gets a note.
///
/// An `Option` copied from the entry as it stands (a cost, an XP, a health, a
/// victory value) needs no answer here: its `None` already says the card prints
/// none.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per card type, each a literal of that type's fields"
)]
fn build_kind(
    raw: &RawCard,
    card_type: CardType,
    locations: &LocationsByName,
    notes: &mut CardNotes<'_>,
) -> Result<CardKind, String> {
    let code = raw.code.as_str();
    let enemy = card_type == CardType::Enemy;
    let skill = card_type == CardType::Skill;
    let encounter_type = matches!(card_type, CardType::Enemy | CardType::Treachery);

    // Converted whatever the type is, so a number that can't be right is refused on
    // any card.
    let number = |value, field| in_range::<u8>(value, field, code);
    let xp = number(raw.xp, "xp")?;
    let health = number(raw.health, "health")?;
    let sanity = number(raw.sanity, "sanity")?;
    let deck_limit = number(raw.deck_limit, "deck_limit")?;
    let quantity = number(raw.quantity, "quantity")?;
    let shroud = number(raw.shroud, "shroud")?;
    let clues = number(raw.clues, "clues")?;
    let victory = number(raw.victory, "victory")?;
    let doom = number(raw.doom, "doom")?;
    let fight = number(raw.enemy_fight, "enemy_fight")?;
    let evade = number(raw.enemy_evade, "enemy_evade")?;
    let damage = number(raw.enemy_damage, "enemy_damage")?;
    let horror = number(raw.enemy_horror, "enemy_horror")?;
    // `CardMetadata::play_cost` says what a missing or negative cost means. The
    // types that aren't played for a cost have no field for one: the 0 upstream
    // gives the treachery Across Space and Time 02178 is not a printed fact.
    let cost = in_range::<i8>(raw.cost, "cost", code)?;
    // A skill the card prints no icon for adds nothing: Magnifying Glass 01030 has
    // one intellect icon and no combat icon, so its combat is 0.
    let icons = |value, field| number(value, field).map(Option::unwrap_or_default);
    let skill_icons = SkillIcons {
        willpower: icons(raw.skill_willpower, "skill_willpower")?,
        intellect: icons(raw.skill_intellect, "skill_intellect")?,
        combat: icons(raw.skill_combat, "skill_combat")?,
        agility: icons(raw.skill_agility, "skill_agility")?,
        wild: icons(raw.skill_wild, "skill_wild")?,
    };

    // No text prints no keyword and no instruction.
    let text = raw.text.as_deref().unwrap_or("");
    let lines = PrintedLines::new(text);

    // No prey instruction is `Prey::Default`, which says the candidates are equal.
    let prey = notes
        .read(&lines, &PREY, enemy.then_some("Prey::Default"))
        .unwrap_or_default();
    // No spawn instruction stays `None`: `glossary/Spawn.md`, "If an enemy has no
    // spawn instruction, it spawns engaged with the investigator who drew it."
    let spawn = notes
        .read(
            &lines,
            &SPAWN,
            enemy.then_some("SpawnLocation::Unrepresented"),
        )
        .map(|clause| Spawn {
            location: resolve_spawn(clause, locations, notes),
        });

    // A keyword the card doesn't print, it doesn't have.
    let peril = notes
        .read(&lines, &PERIL, encounter_type.then_some("peril: false"))
        .is_some();
    let surge = notes
        .read(&lines, &SURGE, encounter_type.then_some("surge: false"))
        .is_some();
    notes.read(&lines, &ALOOF, None);
    notes.read(&lines, &MASSIVE, None);
    let hunter = notes
        .read(&lines, &HUNTER, enemy.then_some("hunter: false"))
        .is_some();
    let retaliate = notes
        .read(&lines, &RETALIATE, enemy.then_some("retaliate: false"))
        .is_some();
    let playable = matches!(card_type, CardType::Asset | CardType::Event);
    let is_fast = notes
        .read(&lines, &FAST, playable.then_some("is_fast: false"))
        .is_some();
    let uses = notes.read(
        &lines,
        &USES,
        (card_type == CardType::Asset).then_some("uses: None"),
    );

    // A period, not a timing point: On the Lam 01010's "Play after your turn
    // begins" names a timing point, which `glossary/Fast.md` reads as a
    // triggering condition ("If the instructions specify when/after a timing
    // point, the card may be played as if the described timing point were a
    // triggering condition for playing the card."), so the card's module
    // declares it and this flag stays clear.
    let play_only_during_turn = text.contains("Play only during your turn");
    // A non-Fast card can only be played as an action during its owner's turn
    // already, so the restriction would add nothing. The card prints Fast, and
    // the reader missed it.
    if play_only_during_turn && !is_fast {
        return Err(format!(
            "card {code} prints \"Play only during your turn\" and was not read as Fast: \
             check its text for a Fast keyword the parser missed"
        ));
    }

    // A missing value is a printed dash, which the kind can't hold.
    // TODO(#574): a dash means the action can't be attempted, which 0 doesn't say.
    let mut dash_or = |value: Option<u8>, stat: &str| {
        if value.is_none() && enemy {
            notes.lost(format!("{stat} printed as a dash"), Some("0"));
        }
        value.unwrap_or(0)
    };
    let fight = dash_or(fight, "fight");
    let evade = dash_or(evade, "evade");

    if raw.encounter_code.is_some() {
        // How many the scenario uses. On a player card it is how many copies the
        // pack holds, which no card prints.
        let quantity = required(quantity, "quantity", code)?;
        // TODO(#578): carry it on locations and assets.
        if quantity != 1 && !encounter_type {
            notes.lost(format!("quantity {quantity} not modelled"), None);
        }
    }
    let scores = matches!(
        card_type,
        CardType::Enemy | CardType::Location | CardType::Act
    );
    if let Some(victory) = victory.filter(|_| !scores) {
        // TODO(#648): the other types have nowhere to score from.
        notes.lost(format!("victory {victory} not modelled"), None);
    }

    // No limit printed is no limit.
    let commit_limit = notes.read(&lines, &COMMIT_LIMIT, skill.then_some("commit_limit: None"));
    // No restriction printed is no restriction. One that goes on past the part the
    // corpus carries is noted, and that part still holds.
    // TODO(#1625): carry Rise to the Occasion 02192's difficulty condition.
    let commit_only_to_own_test = lines
        .clause(&COMMIT_ONLY)
        .is_some_and(|clause| clause.starts_with(TO_OWN_TEST));
    let emitted = format!("commit_only_to_own_test: {commit_only_to_own_test}");
    notes.read(&lines, &COMMIT_ONLY, skill.then_some(&emitted));

    // Read for every type, so an unknown faction is refused on any of them. The
    // encounter kinds have no class to carry: `glossary/Weakness.md`, "All
    // weaknesses, regardless of their primary cardtype, do not interact with the
    // player card class system".
    let class = map_class(raw.faction_code.as_deref(), code)?;
    let deck_limit = || match deck_limit {
        // A card from an encounter set is no deckbuilding choice, so upstream can
        // leave its limit out (Helpless Passenger 02179).
        None if raw.encounter_code.is_some() => Ok(0),
        limit => required(limit, "deck_limit", code),
    };

    Ok(match card_type {
        CardType::Investigator => CardKind::Investigator {
            class,
            skills: Skills {
                willpower: base_skill(raw.skill_willpower, "skill_willpower", code)?,
                intellect: base_skill(raw.skill_intellect, "skill_intellect", code)?,
                combat: base_skill(raw.skill_combat, "skill_combat", code)?,
                agility: base_skill(raw.skill_agility, "skill_agility", code)?,
            },
            health: required(health, "health", code)?,
            sanity: required(sanity, "sanity", code)?,
        },
        CardType::Asset => CardKind::Asset {
            class,
            cost,
            xp,
            slots: parse_slots(raw.slot.as_deref(), code)?,
            health,
            sanity,
            skill_icons,
            is_fast,
            deck_limit: deck_limit()?,
            uses,
            play_only_during_turn,
        },
        CardType::Event => CardKind::Event {
            class,
            cost,
            xp,
            skill_icons,
            is_fast,
            deck_limit: deck_limit()?,
            play_only_during_turn,
        },
        CardType::Skill => CardKind::Skill {
            class,
            xp,
            skill_icons,
            deck_limit: deck_limit()?,
            commit_limit,
            commit_only_to_own_test,
        },
        CardType::Enemy => CardKind::Enemy {
            fight,
            evade,
            // An enemy that prints no damage or no horror symbol deals none.
            damage: damage.unwrap_or(0),
            horror: horror.unwrap_or(0),
            health: health.map(|n| health_value(n, raw)),
            victory,
            spawn,
            surge,
            peril,
            hunter,
            retaliate,
            prey,
            quantity: required(quantity, "quantity", code)?,
        },
        CardType::Treachery => CardKind::Treachery {
            surge,
            peril,
            quantity: required(quantity, "quantity", code)?,
        },
        CardType::Location => CardKind::Location {
            shroud: required(shroud, "shroud", code)?,
            printed_clues: clue_value(required(clues, "clues", code)?, raw),
            victory,
        },
        // An act with no clue value advances on a non-clue objective.
        CardType::Act => CardKind::Act {
            printed_clues: clues.map(|n| clue_value(n, raw)),
            victory,
        },
        CardType::Agenda => CardKind::Agenda {
            doom_threshold: required(doom, "doom", code)?,
        },
        CardType::Scenario | CardType::Story => {
            return Err(format!(
                "card {code} is a {card_type:?}, which has no CardKind"
            ))
        }
    })
}

/// A fact every card of its type prints. An entry without it is malformed.
fn required<T>(value: Option<T>, field: &str, code: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("missing {field} on card {code}"))
}

/// A number the entry gives, as the type the card's value holds it in.
fn in_range<T: TryFrom<i64>>(
    value: Option<i64>,
    field: &str,
    code: &str,
) -> Result<Option<T>, String> {
    value
        .map(|n| T::try_from(n).map_err(|_| format!("{field} {n} on card {code} is out of range")))
        .transpose()
}

/// One of an investigator's four printed skills.
fn base_skill(value: Option<i64>, field: &str, code: &str) -> Result<i8, String> {
    required(in_range(value, field, code)?, field, code)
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
    locations: &LocationsByName,
    notes: &mut CardNotes<'_>,
) -> SpawnLocation {
    match locations.get(&clause).map(Vec::as_slice) {
        Some([location]) => SpawnLocation::Specific(location.clone()),
        // TODO(#578): which one is meant depends on which is in play.
        Some(same_name @ [.., last]) => {
            let codes: Vec<&str> = same_name.iter().map(CardCode::as_str).collect();
            notes.lost(
                format!("spawn \"{clause}\" names {}", codes.join(" and ")),
                Some(last.as_str()),
            );
            SpawnLocation::Specific(last.clone())
        }
        // TODO(#670): model the shapes that name no one location.
        Some([]) | None => {
            notes.lost(
                format!("spawn \"{clause}\" not resolved"),
                Some("SpawnLocation::Unrepresented"),
            );
            SpawnLocation::Unrepresented(clause)
        }
    }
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

/// Map `ArkhamDB`'s `subtype_code` to a weakness kind. The weakness subtypes are
/// the only ones there are, so a card with no subtype is not a weakness.
fn map_weakness(subtype_code: Option<&str>, code: &str) -> Result<Option<WeaknessKind>, String> {
    match subtype_code {
        Some("basicweakness") => Ok(Some(WeaknessKind::Basic)),
        Some("weakness") => Ok(Some(WeaknessKind::Other)),
        Some(other) => Err(format!("unknown subtype_code {other:?} on card {code}")),
        None => Ok(None),
    }
}

fn map_type(type_code: Option<&str>, code: &str) -> Result<CardType, String> {
    match type_code {
        Some("investigator") => Ok(CardType::Investigator),
        Some("asset") => Ok(CardType::Asset),
        Some("event") => Ok(CardType::Event),
        Some("skill") => Ok(CardType::Skill),
        Some("enemy") => Ok(CardType::Enemy),
        Some("treachery") => Ok(CardType::Treachery),
        Some("location") => Ok(CardType::Location),
        Some("act") => Ok(CardType::Act),
        Some("agenda") => Ok(CardType::Agenda),
        Some("scenario") => Ok(CardType::Scenario),
        Some("story") => Ok(CardType::Story),
        Some(other) => Err(format!("unknown type_code {other:?} on card {code}")),
        None => Err(format!("missing type_code on card {code}")),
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

/// A card with no `traits` field prints no traits ("If it bleeds..." 02225).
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
/// It is a slot name (`"Hand"`), or a name and a count (`"Hand x2"`, Shotgun
/// 01029), which gives that many copies of the slot. An asset with no `slot`
/// takes none: `glossary/Slots.md`, "If an asset has no slot symbols on it, it
/// does not take up any of the above slots."
fn parse_slots(raw: Option<&str>, code: &str) -> Result<Vec<Slot>, String> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let (name, count) = match raw.split_once(" x") {
        None => (raw, 1),
        Some((name, count)) => match count.parse::<usize>() {
            Ok(count) if count > 0 => (name, count),
            _ => return Err(format!("malformed slot count in {raw:?} on card {code}")),
        },
    };
    let slot = match name {
        "Hand" => Slot::Hand,
        "Accessory" => Slot::Accessory,
        "Ally" => Slot::Ally,
        "Arcane" => Slot::Arcane,
        "Body" => Slot::Body,
        "Tarot" => Slot::Tarot,
        _ => return Err(format!("unknown slot {raw:?} on card {code}")),
    };
    Ok(vec![slot; count])
}

#[cfg(test)]
mod tests;

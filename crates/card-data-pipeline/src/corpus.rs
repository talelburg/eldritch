//! Building the corpus out of raw snapshot entries.

use std::collections::BTreeMap;
use std::path::Path;

use crate::clauses::{
    has_keyword, is_commit_only_to_own_test, is_fast_text, parse_commit_limit, parse_prey,
    parse_spawn_name, parse_uses, PreyParse,
};
use crate::raw::RawCard;

#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per independent printed keyword or ArkhamDB flag: `clues_fixed` and \
              `health_per_investigator` are ArkhamDB's, the rest are parsed from card text"
)]
pub(crate) struct NormalizedCard {
    pub(crate) code: String,
    pub(crate) name: String,
    pub(crate) class: &'static str,
    pub(crate) card_type: &'static str,
    pub(crate) cost: Option<i8>,
    pub(crate) xp: Option<u8>,
    pub(crate) text: Option<String>,
    pub(crate) back_name: Option<String>,
    pub(crate) back_text: Option<String>,
    pub(crate) traits: Vec<String>,
    pub(crate) slots: Vec<&'static str>,
    pub(crate) skill_willpower: u8,
    pub(crate) skill_intellect: u8,
    pub(crate) skill_combat: u8,
    pub(crate) skill_agility: u8,
    pub(crate) skill_wild: u8,
    pub(crate) health: Option<u8>,
    pub(crate) sanity: Option<u8>,
    pub(crate) deck_limit: u8,
    pub(crate) quantity: u8,
    pub(crate) pack_code: String,
    pub(crate) is_fast: bool,
    pub(crate) play_only_during_turn: bool,
    /// Limited-use tokens parsed from a `Uses (N <kind>)` clause, as
    /// `(count, UsesKind-variant-name, discard_when_empty)`. `None` when absent
    /// or unmodeled.
    pub(crate) uses: Option<(u8, &'static str, bool)>,
    /// "Max N committed per skill test" cap, parsed from text. `None` when
    /// uncapped. Skill-only in scope.
    pub(crate) commit_limit: Option<u8>,
    /// "Commit only to a skill test you are performing." Skill-only in scope.
    pub(crate) commit_only_to_own_test: bool,
    // Encounter-card stats. `clues` (with `clues_fixed`) is a location's
    // starting clues AND an act's advance threshold (same JSON fields);
    // consumer interprets by kind.
    pub(crate) shroud: Option<u8>,
    pub(crate) clues: Option<u8>,
    pub(crate) clues_fixed: bool,
    pub(crate) victory: Option<u8>,
    pub(crate) doom: Option<u8>,
    pub(crate) enemy_fight: Option<u8>,
    pub(crate) enemy_evade: Option<u8>,
    pub(crate) enemy_damage: Option<u8>,
    pub(crate) enemy_horror: Option<u8>,
    pub(crate) health_per_investigator: bool,
    pub(crate) hunter: bool,
    pub(crate) retaliate: bool,
    pub(crate) prey: PreyParse,
    /// Location name parsed from a `Spawn - <name>.` line (pre-resolution).
    pub(crate) spawn_name: Option<String>,
    /// Spawn location code, resolved from `spawn_name` after all cards load.
    /// `None` alongside a `Some(spawn_name)` means the clause did not name an
    /// in-corpus location — `spawn_lit` emits `SpawnLocation::Unrepresented`
    /// for that pair, never `spawn: None`.
    pub(crate) spawn_code: Option<String>,
    pub(crate) weakness: Option<WeaknessKind>,
}

/// Mirrors `card_dsl::card_data::WeaknessKind`, which this crate does not
/// depend on; [`render_weakness`](crate::emit::render_weakness) emits it by variant name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WeaknessKind {
    /// `ArkhamDB` subtype `"basicweakness"`.
    Basic,
    /// `ArkhamDB` subtype `"weakness"`: signature, story and campaign
    /// weaknesses alike, since the snapshot records nothing finer.
    Other,
}

/// Per-card pipeline step: skip skeleton entries (no `name`),
/// normalize, then insert deduplicated into the accumulator. The
/// `path` is purely for error-context formatting on `normalize`
/// failures.
pub(crate) fn process_raw(
    raw: RawCard,
    all: &mut BTreeMap<String, NormalizedCard>,
    path: &Path,
) -> Result<(), String> {
    // Skip skeleton entries (codes reserved upstream but no populated
    // card data — name is the cheap presence check).
    if raw.name.is_none() {
        return Ok(());
    }
    // Encounter `scenario` / `story` cards have no `CardKind` variant
    // (e.g. the Gathering reference card 01104 — its symbol effects live
    // in an abilities() impl, not metadata). Skip them like skeletons.
    if matches!(raw.type_code.as_deref(), Some("scenario" | "story")) {
        return Ok(());
    }
    let normalized =
        normalize(raw).map_err(|e| format!("normalizing card in {}: {e}", path.display()))?;
    if let Some(prev) = all.insert(normalized.code.clone(), normalized) {
        return Err(format!("duplicate card code: {}", prev.code));
    }
    Ok(())
}

pub(crate) fn normalize(raw: RawCard) -> Result<NormalizedCard, String> {
    let name = raw.name.ok_or("missing name")?;
    let class = map_class(raw.faction_code.as_deref(), &raw.code)?;
    let card_type = map_card_type(raw.type_code.as_deref(), &raw.code)?;
    let cost = raw
        .cost
        .map(|n| {
            i8::try_from(n).map_err(|_| format!("cost {n} on card {} doesn't fit in i8", raw.code))
        })
        .transpose()?;

    let is_fast = raw.text.as_deref().is_some_and(is_fast_text);

    // A period, not a timing point: On the Lam 01010's "Play after your turn
    // begins" names a timing point, which `glossary/Fast.md` reads as a
    // triggering condition ("If the instructions specify when/after a timing
    // point, the card may be played as if the described timing point were a
    // triggering condition for playing the card."), so the card's module
    // declares it and this flag stays clear.
    let play_only_during_turn = raw
        .text
        .as_deref()
        .is_some_and(|t| t.contains("Play only during your turn"));

    // Enemy keyword/prey/spawn data parsed from card text (read before
    // `raw.text` is moved into the struct, mirroring `is_fast`).
    let hunter = raw
        .text
        .as_deref()
        .is_some_and(|t| has_keyword(t, "Hunter"));
    let retaliate = raw
        .text
        .as_deref()
        .is_some_and(|t| has_keyword(t, "Retaliate"));
    let prey = raw.text.as_deref().map_or(PreyParse::None, parse_prey);
    let spawn_name = raw.text.as_deref().and_then(parse_spawn_name);
    let uses = raw.text.as_deref().and_then(parse_uses);
    let commit_limit = raw.text.as_deref().and_then(parse_commit_limit);
    let commit_only_to_own_test = raw.text.as_deref().is_some_and(is_commit_only_to_own_test);

    let weakness = map_weakness(raw.subtype_code.as_deref());

    Ok(NormalizedCard {
        code: raw.code,
        name,
        class,
        card_type,
        cost,
        xp: raw.xp.and_then(|n| u8::try_from(n).ok()),
        text: raw.text,
        back_name: raw.back_name,
        back_text: raw.back_text,
        traits: parse_traits(raw.traits.as_deref()),
        slots: parse_slots(raw.slot.as_deref()),
        skill_willpower: raw.skill_willpower.unwrap_or(0),
        skill_intellect: raw.skill_intellect.unwrap_or(0),
        skill_combat: raw.skill_combat.unwrap_or(0),
        skill_agility: raw.skill_agility.unwrap_or(0),
        skill_wild: raw.skill_wild.unwrap_or(0),
        health: raw.health,
        sanity: raw.sanity,
        deck_limit: raw.deck_limit.unwrap_or(0),
        quantity: raw.quantity.unwrap_or(1),
        pack_code: raw.pack_code,
        is_fast,
        play_only_during_turn,
        uses,
        commit_limit,
        commit_only_to_own_test,
        shroud: raw.shroud,
        clues: raw.clues,
        clues_fixed: raw.clues_fixed.unwrap_or(false),
        victory: raw.victory,
        doom: raw.doom,
        enemy_fight: raw.enemy_fight,
        enemy_evade: raw.enemy_evade,
        enemy_damage: raw.enemy_damage,
        enemy_horror: raw.enemy_horror,
        health_per_investigator: raw.health_per_investigator.unwrap_or(false),
        hunter,
        retaliate,
        prey,
        spawn_name,
        spawn_code: None,
        weakness,
    })
}

/// A card printing "Play only during your turn" but not read as Fast is
/// almost certainly a Fast keyword `is_fast_text` failed to find: a non-Fast
/// card can only be played as an action during its owner's turn already, so
/// the restriction would add nothing. Returns the warning to print.
pub(crate) fn fast_timing_inconsistency(card: &NormalizedCard) -> Option<String> {
    (card.play_only_during_turn && !card.is_fast).then(|| {
        format!(
            "card-data-pipeline: {} ({}): play_only_during_turn is set but is_fast is not \
             — check the text for a Fast keyword the parser missed",
            card.code, card.name
        )
    })
}

/// Map `ArkhamDB`'s `subtype_code` to a weakness kind; any other subtype
/// (or none) is not a weakness.
pub(crate) fn map_weakness(subtype_code: Option<&str>) -> Option<WeaknessKind> {
    match subtype_code {
        Some("basicweakness") => Some(WeaknessKind::Basic),
        Some("weakness") => Some(WeaknessKind::Other),
        _ => None,
    }
}

pub(crate) fn map_class(faction: Option<&str>, code: &str) -> Result<&'static str, String> {
    match faction {
        Some("guardian") => Ok("Guardian"),
        Some("seeker") => Ok("Seeker"),
        Some("rogue") => Ok("Rogue"),
        Some("mystic") => Ok("Mystic"),
        Some("survivor") => Ok("Survivor"),
        Some("neutral") => Ok("Neutral"),
        Some("mythos") => Ok("Mythos"),
        Some(other) => Err(format!("unknown faction_code {other:?} on card {code}")),
        None => Err(format!("missing faction_code on card {code}")),
    }
}

pub(crate) fn map_card_type(type_code: Option<&str>, code: &str) -> Result<&'static str, String> {
    match type_code {
        Some("investigator") => Ok("Investigator"),
        Some("asset") => Ok("Asset"),
        Some("event") => Ok("Event"),
        Some("skill") => Ok("Skill"),
        Some("treachery") => Ok("Treachery"),
        Some("enemy") => Ok("Enemy"),
        Some("location") => Ok("Location"),
        Some("agenda") => Ok("Agenda"),
        Some("act") => Ok("Act"),
        Some("scenario") => Ok("Scenario"),
        Some("story") => Ok("Story"),
        Some(other) => Err(format!("unknown type_code {other:?} on card {code}")),
        None => Err(format!("missing type_code on card {code}")),
    }
}

pub(crate) fn parse_traits(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return Vec::new() };
    raw.split('.')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Parse upstream's `slot` string into a vec of slot variants.
///
/// Upstream notation in Core + Dunwich is one of:
/// - bare slot name: `"Hand"`, `"Accessory"`, `"Ally"`, `"Arcane"`, `"Body"`
/// - multi-slot count: `"Hand x2"` (Shotgun, Lightning Gun, etc.)
///
/// `"Foo xN"` expands to `N` copies of `Foo`. Unknown slot names are
/// dropped silently — Chapter-2 introduced `"Head"` which we don't
/// ingest yet (pipeline reads original Core, not `core_2026`); add a
/// `Head` variant to `card_dsl::card_data::Slot` when widening coverage.
pub(crate) fn parse_slots(raw: Option<&str>) -> Vec<&'static str> {
    let Some(raw) = raw else { return Vec::new() };
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }

    let (name, count) = if let Some((name, suffix)) = raw.rsplit_once(" x") {
        let count = suffix.trim().parse::<usize>().unwrap_or(1);
        (name.trim(), count)
    } else {
        (raw, 1)
    };

    let slot = match name {
        "Hand" => "Hand",
        "Accessory" => "Accessory",
        "Ally" => "Ally",
        "Arcane" => "Arcane",
        "Body" => "Body",
        "Tarot" => "Tarot",
        _ => return Vec::new(),
    };

    vec![slot; count]
}

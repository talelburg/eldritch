//! Reading clauses and keywords out of a card's printed text.
//!
//! A reader of a clause the DSL may have no value for returns
//! `Result<Option<_>, String>`: `Ok(None)` when the text prints no such clause,
//! `Err` with the printed wording when it prints one the DSL doesn't model.

use card_dsl::card_data::{Prey, PreyDirection, PreyMeasure, SkillKind, UseKind, Uses};

/// Strip `ArkhamDB` bold markup so keyword lines can be matched plainly.
fn strip_html_bold(s: &str) -> String {
    s.replace("<b>", "").replace("</b>", "")
}

/// Whether printed text carries the `Fast` keyword: `Fast.` starting the
/// text, a line, or a sentence on a line. Keyword prefixes come
/// before it on the same line (Ace in the Hole 02266, `Exceptional. Fast.`)
/// or on lines of their own (On the Lam 01010, `"Skids" O'Toole deck
/// only.\nFast.`), so a text-start check alone misses both. A `[fast]`
/// ability icon is a different thing and never matches.
pub(crate) fn is_fast_text(text: &str) -> bool {
    text.starts_with("Fast ")
        || text.lines().any(|line| {
            std::iter::once(0)
                .chain(line.match_indices(". ").map(|(i, sep)| i + sep.len()))
                .any(|start| line[start..].starts_with("Fast."))
        })
}

/// True if `text` contains the standalone keyword token `"<kw>."`
/// (e.g. `"Hunter."`). Bold tags are stripped first.
pub(crate) fn has_keyword(text: &str, keyword: &str) -> bool {
    strip_html_bold(text).contains(&format!("{keyword}."))
}

/// Read a printed `Uses (N <kind>)` clause. `Err` holds a kind that has no
/// [`UseKind`].
pub(crate) fn parse_uses(text: &str) -> Result<Option<Uses>, String> {
    let plain = strip_html_bold(text);
    let Some((count, kind_word)) = uses_clause(&plain) else {
        return Ok(None);
    };
    let kind = match kind_word.as_str() {
        "ammo" => UseKind::Ammo,
        "charges" => UseKind::Charges,
        "secrets" => UseKind::Secrets,
        "supplies" => UseKind::Supplies,
        _ => return Err(kind_word),
    };
    // "If <name> has no <kind>, discard it." — a templated depletion clause
    // (RR p.27); tie it to this card's own uses-kind so an unrelated "discard
    // it" elsewhere doesn't trip it.
    let lower = plain.to_ascii_lowercase();
    let discard_when_empty =
        lower.contains(&format!("has no {kind_word}")) && lower.contains("discard");
    Ok(Some(Uses {
        kind,
        count,
        discard_when_empty,
    }))
}

/// The count and lower-cased kind word of a `Uses (N <kind>)` clause. `None`
/// when there is no clause, or its count is not a number.
fn uses_clause(plain: &str) -> Option<(u8, String)> {
    let start = plain.find("Uses (")? + "Uses (".len();
    let inner = &plain[start..];
    let end = inner.find(')')?;
    let body = inner[..end].trim(); // e.g. "4 ammo"
    let (num, kind) = body.split_once(' ')?;
    let count = num.trim().parse().ok()?;
    Some((count, kind.trim().to_ascii_lowercase()))
}

/// Parse a printed `Max N committed per skill test` clause into the cap
/// `N`. Returns `None` when absent (the card is uncapped). The phrase is
/// fixed across the cards that carry it, so a literal scan suffices.
pub(crate) fn parse_commit_limit(text: &str) -> Option<u8> {
    let plain = strip_html_bold(text);
    let start = plain.find("Max ")? + "Max ".len();
    let inner = &plain[start..];
    let end = inner.find(" committed per skill test")?;
    inner[..end].trim().parse().ok()
}

/// Whether `text` prints *"Commit only to a skill test you are performing."*
/// (Opportunist 01053). The phrase is fixed, so a literal scan suffices.
pub(crate) fn is_commit_only_to_own_test(text: &str) -> bool {
    strip_html_bold(text).contains("Commit only to a skill test you are performing")
}

/// Read an enemy's `Prey - <clause>.` line. `Err` holds a clause that has no
/// [`Prey`] value.
pub(crate) fn parse_prey(text: &str) -> Result<Option<Prey>, String> {
    let stripped = strip_html_bold(text);
    let Some(rest) = stripped.split("Prey - ").nth(1) else {
        return Ok(None);
    };
    // The clause runs to the next period.
    let clause = rest.split('.').next().unwrap_or("").trim();
    let highest = |skill| Prey::Ranked {
        direction: PreyDirection::Highest,
        measure: PreyMeasure::Skill(skill),
    };
    match clause {
        "Highest [willpower]" => Ok(Some(highest(SkillKind::Willpower))),
        "Highest [intellect]" => Ok(Some(highest(SkillKind::Intellect))),
        "Highest [combat]" => Ok(Some(highest(SkillKind::Combat))),
        "Highest [agility]" => Ok(Some(highest(SkillKind::Agility))),
        "Lowest remaining health" => Ok(Some(Prey::Ranked {
            direction: PreyDirection::Lowest,
            measure: PreyMeasure::RemainingHealth,
        })),
        "Bearer only" => Ok(Some(Prey::BearerOnly)),
        other => Err(other.to_owned()),
    }
}

/// Parse the location name from a `Spawn - <name>.` line, if present.
pub(crate) fn parse_spawn_name(text: &str) -> Option<String> {
    let stripped = strip_html_bold(text);
    let rest = stripped.split("Spawn - ").nth(1)?;
    Some(rest.split('.').next().unwrap_or("").trim().to_owned())
}

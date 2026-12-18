//! Reading clauses and keywords out of a card's printed text.

/// Strip `ArkhamDB` bold markup so keyword lines can be matched plainly.
pub(crate) fn strip_html_bold(s: &str) -> String {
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

/// Parse a printed `Uses (N <kind>)` clause into `(count, variant)`, where
/// `variant` is the `UsesKind` Rust variant name for code emission. Returns
/// `None` when absent; warns + returns `None` for an unmodeled kind rather
/// than silently approximating.
pub(crate) fn parse_uses(text: &str) -> Option<(u8, &'static str, bool)> {
    let plain = strip_html_bold(text);
    let start = plain.find("Uses (")? + "Uses (".len();
    let inner = &plain[start..];
    let end = inner.find(')')?;
    let body = inner[..end].trim(); // e.g. "4 ammo"
    let (num, kind) = body.split_once(' ')?;
    let count: u8 = num.trim().parse().ok()?;
    let kind_word = kind.trim().to_ascii_lowercase();
    let variant = match kind_word.as_str() {
        "ammo" => "Ammo",
        "charges" => "Charges",
        "secrets" => "Secrets",
        "supplies" => "Supplies",
        other => {
            eprintln!("warning: unmodeled Uses kind {other:?}; emitting uses: None");
            return None;
        }
    };
    // "If <name> has no <kind>, discard it." — a templated depletion clause
    // (RR p.27); tie it to this card's own uses-kind so an unrelated "discard
    // it" elsewhere doesn't trip it.
    let lower = plain.to_ascii_lowercase();
    let discard_when_empty =
        lower.contains(&format!("has no {kind_word}")) && lower.contains("discard");
    Some((count, variant, discard_when_empty))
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

/// Parsed Prey line. `None` = no printed prey (emit `Prey::Default`);
/// `Unrecognized` = a "Prey - …" form we don't model yet (emit
/// `Prey::Default` + warn, matching `surge`/`peril`'s default-stub).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PreyParse {
    None,
    /// `Prey - Highest [<skill>]`; payload is the `SkillKind` ident.
    HighestSkill(&'static str),
    /// `Prey - Lowest remaining health`.
    LowestRemainingHealth,
    /// `Prey - Bearer only` (the basic weaknesses 01101–01103).
    BearerOnly,
    /// A "Prey - …" clause not yet modeled (the clause text, trimmed).
    Unrecognized(String),
}

/// Parse an enemy's Prey line out of `text`.
pub(crate) fn parse_prey(text: &str) -> PreyParse {
    let stripped = strip_html_bold(text);
    let Some(rest) = stripped.split("Prey - ").nth(1) else {
        return PreyParse::None;
    };
    // The clause runs to the next period.
    let clause = rest.split('.').next().unwrap_or("").trim();
    match clause {
        "Highest [willpower]" => PreyParse::HighestSkill("Willpower"),
        "Highest [intellect]" => PreyParse::HighestSkill("Intellect"),
        "Highest [combat]" => PreyParse::HighestSkill("Combat"),
        "Highest [agility]" => PreyParse::HighestSkill("Agility"),
        "Lowest remaining health" => PreyParse::LowestRemainingHealth,
        "Bearer only" => PreyParse::BearerOnly,
        other => PreyParse::Unrecognized(other.to_owned()),
    }
}

/// Parse the location name from a `Spawn - <name>.` line, if present.
pub(crate) fn parse_spawn_name(text: &str) -> Option<String> {
    let stripped = strip_html_bold(text);
    let rest = stripped.split("Spawn - ").nth(1)?;
    Some(rest.split('.').next().unwrap_or("").trim().to_owned())
}

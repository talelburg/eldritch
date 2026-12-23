//! A card as text names it: its printed name, with its level where two cards
//! share a title.
//!
//! Display only, never engine input: the web client's words, and those the
//! server words a page with.

use card_dsl::card_data::{CardCode, CardKind};
use game_core::card_registry::CardRegistry;

/// Printed card name for `code` in `cards`, or the raw code when `cards` has
/// no metadata for it (an unimplemented-stub card).
#[must_use]
pub fn card_name(cards: &CardRegistry, code: &CardCode) -> String {
    cards
        .metadata_for(code)
        .map_or_else(|| code.to_string(), |m| m.name.clone())
}

/// [`card_name`], with the card's level as [`with_level`] adds it.
#[must_use]
pub fn card_name_with_level(cards: &CardRegistry, code: &CardCode) -> String {
    with_level(cards, code, card_name(cards, code))
}

/// `name`, the name of the card `code`, with the card's level after it when it
/// has one above 0, which tells Magnifying Glass 01030 from *"Magnifying Glass
/// (1)"* 01040.
#[must_use]
pub fn with_level(cards: &CardRegistry, code: &CardCode, name: String) -> String {
    let level = cards.metadata_for(code).and_then(|meta| match &meta.kind {
        CardKind::Asset { xp, .. } | CardKind::Event { xp, .. } | CardKind::Skill { xp, .. } => *xp,
        _ => None,
    });
    match level {
        Some(level) if level > 0 => format!("{name} ({level})"),
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use cards::impls::magnifying_glass;
    use cards::REGISTRY;
    use game_core::test_support::TEST_REGISTRY;

    use super::*;

    /// A code that is no card.
    const UNKNOWN_CODE: CardCode = CardCode::from_static("99999");

    #[test]
    fn card_name_returns_printed_name_with_registry() {
        assert_eq!(
            card_name(&REGISTRY, &magnifying_glass::CODE),
            "Magnifying Glass"
        );
    }

    #[test]
    fn card_name_falls_back_to_code_for_unknown() {
        // Unknown code ⇒ no metadata ⇒ the raw code is shown.
        assert_eq!(card_name(&TEST_REGISTRY, &UNKNOWN_CODE), "99999");
    }
}

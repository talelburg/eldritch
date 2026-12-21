use super::*;

mod card;
mod notes;
mod trait_constants;

/// A card with the given `code` and `kind`, and nothing else of note.
fn card(code: &'static str, kind: CardKind) -> CardMetadata {
    CardMetadata {
        code: CardCode::from_static(code),
        name: format!("Card {code}"),
        traits: Vec::new(),
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "core".to_owned(),
        weakness: None,
        is_unique: false,
        kind,
    }
}

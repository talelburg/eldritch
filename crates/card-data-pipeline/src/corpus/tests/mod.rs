//! What each raw entry becomes, seen through [`build_corpus`].

use card_dsl::card_data::{CardType, Prey, PreyDirection, PreyMeasure, SkillKind, UseKind, Uses};

use super::*;

mod card_type;
mod class;
mod clauses;
mod entries;
mod fast;
mod prey;
mod slots;
mod spawn;
mod stats;
mod traits;

/// Minimal `RawCard` fixture with the required fields populated and
/// optional fields cleared. Tweak by mutating the returned value
/// before building it.
fn raw_card(code: &str) -> RawCard {
    RawCard {
        code: code.to_owned(),
        name: Some(format!("Card {code}")),
        text: None,
        traits: None,
        slot: None,
        cost: None,
        xp: None,
        health: None,
        sanity: None,
        deck_limit: None,
        quantity: None,
        back_name: None,
        back_text: None,
        pack_code: "core".to_owned(),
        faction_code: Some("seeker".to_owned()),
        type_code: Some("asset".to_owned()),
        skill_willpower: None,
        skill_intellect: None,
        skill_combat: None,
        skill_agility: None,
        skill_wild: None,
        shroud: None,
        clues: None,
        clues_fixed: None,
        victory: None,
        doom: None,
        enemy_fight: None,
        enemy_evade: None,
        enemy_damage: None,
        enemy_horror: None,
        health_per_investigator: None,
        subtype_code: None,
    }
}

/// [`raw_card`] as a `type_code` card printing `text`.
fn raw_with_text(code: &str, type_code: &str, text: &str) -> RawCard {
    let mut raw = raw_card(code);
    raw.type_code = Some(type_code.to_owned());
    raw.text = Some(text.to_owned());
    raw
}

/// Build one entry on its own, and the warnings it gives.
fn build_with_warnings(raw: RawCard) -> (CardMetadata, Vec<String>) {
    let Corpus { cards, warnings } = build_corpus([raw]).expect("the entry builds");
    let [card] = <[_; 1]>::try_from(cards).expect("one entry makes one card");
    (card, warnings)
}

/// Build one entry that should give no warning.
fn build(raw: RawCard) -> CardMetadata {
    let (card, warnings) = build_with_warnings(raw);
    assert_eq!(warnings, Vec::<String>::new());
    card
}

/// The error from an entry that should be refused.
fn build_error(raw: RawCard) -> String {
    build_corpus([raw]).expect_err("the entry is refused")
}

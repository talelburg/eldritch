//! What each raw entry becomes, seen through [`build_corpus`].

use card_dsl::card_data::{CardType, Prey, PreyDirection, PreyMeasure, SkillKind, UseKind, Uses};
use serde_json::json;

use super::*;

mod card_type;
mod class;
mod clauses;
mod entries;
mod fast;
mod fields;
mod keywords;
mod numbers;
mod prey;
mod required;
mod slots;
mod spawn;
mod stats;
mod traits;

/// Minimal asset `RawCard` fixture with the required fields populated and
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
        deck_limit: Some(2),
        quantity: Some(1),
        back_name: None,
        back_text: None,
        pack_code: Some("core".to_owned()),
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
        is_unique: None,
        encounter_code: None,
        undeclared: BTreeMap::new(),
    }
}

/// [`raw_card`] as a `type_code` card, with the numbers an entry of that type
/// can't leave out.
fn raw_of_type(code: &str, type_code: &str) -> RawCard {
    let mut raw = raw_card(code);
    raw.type_code = Some(type_code.to_owned());
    match type_code {
        "investigator" => {
            raw.skill_willpower = Some(3);
            raw.skill_intellect = Some(3);
            raw.skill_combat = Some(3);
            raw.skill_agility = Some(3);
            raw.health = Some(7);
            raw.sanity = Some(7);
        }
        "enemy" => {
            raw.enemy_fight = Some(3);
            raw.enemy_evade = Some(3);
        }
        "location" => {
            raw.shroud = Some(2);
            raw.clues = Some(1);
        }
        "agenda" => raw.doom = Some(3),
        _ => {}
    }
    raw
}

/// [`raw_of_type`] printing `text`.
fn raw_with_text(code: &str, type_code: &str, text: &str) -> RawCard {
    let mut raw = raw_of_type(code, type_code);
    raw.text = Some(text.to_owned());
    raw
}

/// Build one entry on its own, and the lines of the notes it gives.
fn build_with_notes(raw: RawCard) -> (CardMetadata, Vec<String>) {
    let Corpus { cards, notes } = build_corpus([raw]).expect("the entry builds");
    let [card] = <[_; 1]>::try_from(cards).expect("one entry makes one card");
    (card, notes.iter().map(ToString::to_string).collect())
}

/// Build one entry that should give no note.
fn build(raw: RawCard) -> CardMetadata {
    let (card, notes) = build_with_notes(raw);
    assert_eq!(notes, Vec::<String>::new());
    card
}

/// The lines of the notes a `type_code` card printing `text` gives.
fn notes_of(type_code: &str, text: &str) -> Vec<String> {
    build_with_notes(raw_with_text("TEST01", type_code, text)).1
}

/// The error from an entry that should be refused.
fn build_error(raw: RawCard) -> String {
    build_corpus([raw]).expect_err("the entry is refused")
}

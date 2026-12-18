//! The upstream JSON schema: only the fields the pipeline consumes.

use serde::Deserialize;

/// An entry in `packs.json`. Only the two fields the completeness check
/// needs: which pack, and which cycle it belongs to.
#[derive(Debug, Deserialize)]
pub(crate) struct RawPack {
    pub(crate) code: String,
    pub(crate) cycle_code: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RawCard {
    pub(crate) code: String,
    pub(crate) name: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) back_name: Option<String>,
    pub(crate) back_text: Option<String>,
    pub(crate) traits: Option<String>,
    pub(crate) slot: Option<String>,
    pub(crate) cost: Option<i32>,
    pub(crate) xp: Option<i32>,
    pub(crate) health: Option<u8>,
    pub(crate) sanity: Option<u8>,
    pub(crate) deck_limit: Option<u8>,
    pub(crate) quantity: Option<u8>,
    pub(crate) pack_code: String,
    pub(crate) faction_code: Option<String>,
    pub(crate) type_code: Option<String>,
    pub(crate) skill_willpower: Option<u8>,
    pub(crate) skill_intellect: Option<u8>,
    pub(crate) skill_combat: Option<u8>,
    pub(crate) skill_agility: Option<u8>,
    pub(crate) skill_wild: Option<u8>,
    // Encounter-card stats (locations / acts / agendas / enemies).
    pub(crate) shroud: Option<u8>,
    pub(crate) clues: Option<u8>,
    pub(crate) clues_fixed: Option<bool>,
    pub(crate) victory: Option<u8>,
    pub(crate) doom: Option<u8>,
    pub(crate) enemy_fight: Option<u8>,
    pub(crate) enemy_evade: Option<u8>,
    pub(crate) enemy_damage: Option<u8>,
    pub(crate) enemy_horror: Option<u8>,
    pub(crate) health_per_investigator: Option<bool>,
    pub(crate) subtype_code: Option<String>,
}

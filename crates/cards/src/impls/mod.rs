//! Hand-implemented card effects.
//!
//! Each implemented card lives in its own submodule, exposing a
//! [`CODE`](holy_rosary::CODE) constant, an `abilities()` function
//! returning that card's [`Vec<Ability>`](card_dsl::dsl::Ability), and a
//! `CARD` [`CardRecord`] naming everything the card registers.
//!
//! # Adding a card
//!
//! 1. Write `crates/cards/src/impls/<name>.rs` with `CODE`, `abilities()`
//!    (its list built with [`dsl::abilities!`](card_dsl::dsl::abilities!))
//!    and `pub const CARD: CardRecord = CardRecord::new(CODE, abilities)`.
//!    Chain [`back`](CardRecord::back) for a printed reverse, and
//!    [`effects`](CardRecord::effects) / [`conditions`](CardRecord::conditions)
//!    / [`numbers`](CardRecord::numbers) for each native tag an ability names —
//!    an eligibility's included. The native fns stay private to the module.
//!    A scenario reference card is a module like any other, its symbols built
//!    with [`scenario_symbol`](card_dsl::dsl::scenario_symbol).
//! 2. Declare it below with `pub mod <name>;`, and add `<name>` to the `cards!`
//!    list, which adds its `CARD` to [`ALL`]. Both are in alphabetical order.
//!
//! Spell a native tag `<code>:<kebab-case>`, prefixed with the card's own
//! code, a taboo version's included (`01050-t4:engage`). The crate's corpus tests
//! then check the registration: every tag an ability names resolves in its own
//! namespace, every registered native is referenced, no code or tag is listed
//! twice, and the `cards!` list names exactly the module files here,
//! alphabetically.
//! [`REGISTRY`](crate::REGISTRY)'s playability is membership in `ALL`, so
//! playability and registration cannot disagree.
//!
//! # Module-naming convention
//!
//! Filenames are the card's lowercase snake-case name. When two
//! printings share a name (revised core / Chapter 2 reprints), the
//! later printings get a set suffix: `holy_rosary` for the original
//! core, `holy_rosary_rcore` if a revised-core variant lands. Codes
//! are the disambiguator at the registry level; filenames just stay
//! greppable.
//!
//! An upgrade whose lower-level version has a module takes its level as the
//! suffix: `lucky` for the level-0 card, `lucky_2` for the 2-experience one.
//! An upgrade with no such module takes the plain name, as `hot_streak` does.
//!
//! A taboo version takes the end of its code, the first list with its text:
//! `elusive_t4` is `01050-t4`. It is a card of its own, with its own `CODE`,
//! `CARD` and native tags, and calls the printed card's module for what the two
//! share. Every taboo version of an implemented card's text has a module, which
//! a corpus test checks.

use game_core::card_registry::CardRecord;

pub mod abandoned_and_alone;
pub mod acolyte;
pub mod agnes_baker;
pub mod amnesia;
pub mod ancient_evils;
pub mod arcane_initiate;
pub mod arcane_studies;
pub mod arkham_woods_unhallowed_ground;
pub mod attic;
pub mod automatic_45;
pub mod backstab;
pub mod barricade;
pub mod baseball_bat;
pub mod beat_cop;
pub mod blinding_light;
pub mod blinding_light_2;
pub mod bulletproof_vest;
pub mod burglary;
pub mod cellar;
pub mod cover_up;
pub mod crypt_chill;
pub mod cryptic_research;
pub mod cunning_distraction;
pub mod daisy_walker;
pub mod daisys_tote_bag;
pub mod dark_memory;
pub mod deduction;
pub mod derringer_41;
pub mod dig_deep;
pub mod dissonant_voices;
pub mod dodge;
pub mod downtown_first_bank_of_arkham;
pub mod dr_milan_christopher;
pub mod dr_milan_christopher_t1;
pub mod drawn_to_the_flame;
pub mod dynamite_blast;
pub mod elder_sign_amulet;
pub mod elusive;
pub mod elusive_t4;
pub mod emergency_cache;
pub mod evidence;
pub mod false_lead;
pub mod fearless;
pub mod first_aid;
pub mod flashlight;
pub mod forbidden_knowledge;
pub mod frozen_in_fear;
pub mod grasping_hands;
pub mod graveyard;
pub mod guard_dog;
pub mod guts;
pub mod hard_knocks;
pub mod haunted;
pub mod heirloom_of_hyperborea;
pub mod holy_rosary;
pub mod hospital_debts;
pub mod hot_streak;
pub mod hunting_shadow;
pub mod hyperawareness;
pub mod hypochondria;
pub mod knife;
pub mod leather_coat;
pub mod leo_de_luca;
pub mod leo_de_luca_1;
pub mod lita_chantler;
pub mod look_what_i_found;
pub mod lucky;
pub mod lucky_2;
pub mod machete;
pub mod magnifying_glass;
pub mod manual_dexterity;
pub mod medical_texts;
pub mod mind_over_matter;
pub mod mob_enforcer;
pub mod mysterious_chanting;
pub mod northside;
pub mod obscuring_fog;
pub mod old_book_of_lore;
pub mod on_the_lam;
pub mod on_wings_of_darkness;
pub mod opportunist;
pub mod overpower;
pub mod paranoia;
pub mod parlor;
pub mod perception;
pub mod physical_training;
pub mod pickpocketing;
pub mod psychosis;
pub mod rabbits_foot;
pub mod research_librarian;
pub mod rise_of_the_ghouls;
pub mod roland_38_special;
pub mod roland_banks;
pub mod rotting_remains;
pub mod scavenging;
pub mod scrying;
pub mod shrivelling;
pub mod silver_twilight_acolyte;
pub mod skids_otoole;
pub mod sneak_attack;
pub mod stray_cat;
pub mod stubborn_detective;
pub mod survival_instinct;
pub mod switchblade;
pub mod the_barrier;
pub mod the_gathering;
pub mod the_necronomicon;
pub mod theyre_getting_out;
pub mod trapped;
pub mod unexpected_courage;
pub mod vicious_blow;
pub mod victoria_devereux;
pub mod ward_of_protection;
pub mod wendy_adams;
pub mod wendys_amulet;
pub mod what_have_you_done;
pub mod whats_going_on;
pub mod wizard_of_the_order;
pub mod working_a_hunch;

/// Builds [`ALL`] and `MODULES` from one list of card modules.
///
/// The modules are declared outside it, because `rustfmt` finds files by their
/// `mod` items and sees none inside a macro call: `cargo fmt` would skip every
/// card module.
macro_rules! cards {
    ($($name:ident),* $(,)?) => {
        /// Every implemented card's registration, one entry per card module.
        /// A card is playable iff it is listed here.
        pub const ALL: &[CardRecord] = &[$($name::CARD),*];

        /// Every card module's name, in list order, for the corpus test that
        /// checks the list against the module files.
        #[cfg(test)]
        pub(crate) const MODULES: &[&str] = &[$(stringify!($name)),*];
    };
}

cards! {
    abandoned_and_alone,
    acolyte,
    agnes_baker,
    amnesia,
    ancient_evils,
    arcane_initiate,
    arcane_studies,
    arkham_woods_unhallowed_ground,
    attic,
    automatic_45,
    backstab,
    barricade,
    baseball_bat,
    beat_cop,
    blinding_light,
    blinding_light_2,
    bulletproof_vest,
    burglary,
    cellar,
    cover_up,
    crypt_chill,
    cryptic_research,
    cunning_distraction,
    daisy_walker,
    daisys_tote_bag,
    dark_memory,
    deduction,
    derringer_41,
    dig_deep,
    dissonant_voices,
    dodge,
    downtown_first_bank_of_arkham,
    dr_milan_christopher,
    dr_milan_christopher_t1,
    drawn_to_the_flame,
    dynamite_blast,
    elder_sign_amulet,
    elusive,
    elusive_t4,
    emergency_cache,
    evidence,
    false_lead,
    fearless,
    first_aid,
    flashlight,
    forbidden_knowledge,
    frozen_in_fear,
    grasping_hands,
    graveyard,
    guard_dog,
    guts,
    hard_knocks,
    haunted,
    heirloom_of_hyperborea,
    holy_rosary,
    hospital_debts,
    hot_streak,
    hunting_shadow,
    hyperawareness,
    hypochondria,
    knife,
    leather_coat,
    leo_de_luca,
    leo_de_luca_1,
    lita_chantler,
    look_what_i_found,
    lucky,
    lucky_2,
    machete,
    magnifying_glass,
    manual_dexterity,
    medical_texts,
    mind_over_matter,
    mob_enforcer,
    mysterious_chanting,
    northside,
    obscuring_fog,
    old_book_of_lore,
    on_the_lam,
    on_wings_of_darkness,
    opportunist,
    overpower,
    paranoia,
    parlor,
    perception,
    physical_training,
    pickpocketing,
    psychosis,
    rabbits_foot,
    research_librarian,
    rise_of_the_ghouls,
    roland_38_special,
    roland_banks,
    rotting_remains,
    scavenging,
    scrying,
    shrivelling,
    silver_twilight_acolyte,
    skids_otoole,
    sneak_attack,
    stray_cat,
    stubborn_detective,
    survival_instinct,
    switchblade,
    the_barrier,
    the_gathering,
    the_necronomicon,
    theyre_getting_out,
    trapped,
    unexpected_courage,
    vicious_blow,
    victoria_devereux,
    ward_of_protection,
    wendy_adams,
    wendys_amulet,
    what_have_you_done,
    whats_going_on,
    wizard_of_the_order,
    working_a_hunch,
}

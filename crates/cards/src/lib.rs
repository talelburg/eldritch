//! Card definitions for Eldritch.
//!
//! Two layers:
//!
//! - **Metadata** — what's printed on a card (name, class, cost,
//!   traits, skill icons, …). The shape lives in
//!   [`card_dsl::card_data::CardMetadata`]; the corpus is generated
//!   by the [`card-data-pipeline`] CLI from the pinned `ArkhamDB`
//!   snapshot at `data/arkhamdb-snapshot/`. The generated constants
//!   live in [`generated`]; access them via [`all`] or [`by_code`].
//!
//! - **Effects** — what a card *does* during play. Hand-written, one
//!   submodule per card under [`impls`]. The DSL handles common
//!   patterns; weird cards get a Rust trait impl.
//!
//! A card is *playable* iff it has an effect implementation. The
//! [`is_playable`] check is the deck-import gate: through [`REGISTRY`],
//! scenario start refuses a roster whose investigator or deck holds an
//! unimplemented card.
//!
//! # Engine integration
//!
//! The engine (in `game-core`) can't import this crate directly —
//! that would cycle. Engine code that needs card lookups (`PlayCard`,
//! constant-modifier queries during skill tests, …) goes through
//! [`game_core::card_registry`]. This crate exposes [`REGISTRY`] as a
//! ready-made [`game_core::card_registry::CardRegistry`] value that the host
//! hands to every [`game_core::engine::apply`].
//!
//! [`card-data-pipeline`]: ../../card_data_pipeline/index.html

use std::sync::OnceLock;

use card_dsl::card_data::CardMetadata;
use card_dsl::dsl::Ability;
use game_core::card_registry::{CardRegistry, NativeConditionFn, NativeEffectFn};
#[cfg(feature = "test-support")]
use game_core::engine::Registries;
#[cfg(feature = "test-support")]
use game_core::scenario::ScenarioRegistry;
use game_core::state::CardCode;

pub mod codes;
pub mod decks;
pub mod generated;
pub mod impls;

/// All card metadata in the Eldritch corpus, lazily initialized on
/// first access. Sorted by [`CardMetadata::code`].
pub fn all() -> &'static [CardMetadata] {
    static ALL: OnceLock<Vec<CardMetadata>> = OnceLock::new();
    ALL.get_or_init(generated::all_cards).as_slice()
}

/// Look up a card by its `ArkhamDB` code. O(log n) via binary search.
#[must_use]
pub fn by_code(code: &str) -> Option<&'static CardMetadata> {
    all()
        .binary_search_by(|c| c.code.as_str().cmp(code))
        .ok()
        .map(|i| &all()[i])
}

/// Whether the card with this `ArkhamDB` code prints `trait_name` — a
/// [`CardMetadata::has_trait`] on the corpus entry, `false` for a code not in
/// the corpus.
///
/// Spell the trait with a [`generated::traits`] constant.
///
/// Reads the corpus directly, so card and scenario code asking about an
/// entity's traits (an enemy's, through its code) needs no registry.
#[must_use]
pub fn has_trait(code: &str, trait_name: &str) -> bool {
    by_code(code).is_some_and(|m| m.has_trait(trait_name))
}

/// Look up a card's hand-implemented abilities by code. Returns
/// `None` for unimplemented cards. Re-exported from
/// [`impls::abilities_for`].
#[must_use]
pub fn abilities_for(code: &str) -> Option<Vec<Ability>> {
    impls::abilities_for(code)
}

/// Whether a card has an effect implementation and can therefore be taken into
/// a scenario: whether it has a record in [`impls::ALL`], the same list every
/// registry lookup searches.
///
/// Cards without an implementation still appear in [`all`] (deckbuilding tools
/// list them) but are refused by the deck-import gate.
#[must_use]
pub fn is_playable(code: &str) -> bool {
    impls::record(code).is_some()
}

/// Adapter from [`CardCode`] to [`by_code`].
fn registry_metadata_for(code: &CardCode) -> Option<&'static CardMetadata> {
    by_code(code.as_str())
}

/// Adapter from [`CardCode`] to [`abilities_for`].
fn registry_abilities_for(code: &CardCode) -> Option<Vec<Ability>> {
    abilities_for(code.as_str())
}

/// Adapter from [`CardCode`] to [`impls::back_abilities_for`] — the abilities
/// printed on a card's **reverse side**. See
/// [`game_core::card_registry::CardRegistry::back_abilities_for`] for when the
/// engine reads this side rather than the front.
fn registry_back_abilities_for(code: &CardCode) -> Option<Vec<Ability>> {
    impls::back_abilities_for(code.as_str())
}

/// Adapter from a native-effect tag to its card-local handler.
fn registry_native_effect_for(tag: &str) -> Option<NativeEffectFn> {
    impls::native_effect_for(tag)
}

/// Adapter from a [`Condition::Native`](card_dsl::dsl::Condition::Native) tag to
/// its card-local predicate.
fn registry_native_condition_for(tag: &str) -> Option<NativeConditionFn> {
    impls::native_condition_for(tag)
}

/// Adapter from [`CardCode`] to [`is_playable`].
fn registry_is_playable(code: &CardCode) -> bool {
    is_playable(code.as_str())
}

/// Ready-made [`CardRegistry`] backed by this crate's corpus and
/// implementations. The host passes it to every [`game_core::engine::apply`]
/// inside a [`Registries`].
pub const REGISTRY: CardRegistry = CardRegistry {
    metadata_for: registry_metadata_for,
    abilities_for: registry_abilities_for,
    back_abilities_for: registry_back_abilities_for,
    native_effect_for: registry_native_effect_for,
    native_condition_for: registry_native_condition_for,
    is_playable: registry_is_playable,
    weakness_pool: decks::weakness_pool,
};

/// [`REGISTRY`] with game-core's synthetic test cards composed in.
///
/// The investigator [`TEST_INV`](game_core::test_support::TEST_INV) is in
/// `metadata_for`, and the terminal acts/agendas
/// ([`terminal_code`](game_core::test_support::terminal_code)) are in
/// `abilities_for`. Every real card is served unchanged, so a test seats a
/// plain [`test_investigator`](game_core::test_support::test_investigator)
/// next to the corpus without borrowing a real investigator's code.
///
/// Its playable check and weakness pool are [`CardRegistry::EMPTY`]'s: it
/// accepts every code, so a test deck may hold synthetic probe cards, and its
/// weakness pool is empty. A test of the playable gate or of the random basic
/// weakness draw names [`REGISTRY`], through [`REGISTRIES`].
///
/// The value a real-card test names. Pair it with a scenario registry in
/// [`TEST_REGISTRIES`], or in `scenarios`' pairing for a scenario test.
#[cfg(feature = "test-support")]
pub const TEST_REGISTRY: CardRegistry = CardRegistry {
    metadata_for: test_registry_metadata_for,
    abilities_for: test_registry_abilities_for,
    is_playable: CardRegistry::EMPTY.is_playable,
    weakness_pool: CardRegistry::EMPTY.weakness_pool,
    // `back_abilities_for` and the native slots stay the real ones: the
    // terminal cards have no reverse side and no natives to compose in.
    ..REGISTRY
};

/// [`TEST_REGISTRY`] with no scenario modules: the registries a card test runs
/// against, since no card test needs a scenario module.
#[cfg(feature = "test-support")]
pub const TEST_REGISTRIES: Registries = Registries {
    cards: &TEST_REGISTRY,
    scenarios: &ScenarioRegistry::EMPTY,
};

/// [`REGISTRY`] with no scenario modules.
///
/// These are the registries a test of the playable gate or of the random basic
/// weakness draw runs against, since [`TEST_REGISTRIES`] accepts every code and
/// has an empty weakness pool.
#[cfg(feature = "test-support")]
pub const REGISTRIES: Registries = Registries {
    cards: &REGISTRY,
    scenarios: &ScenarioRegistry::EMPTY,
};

#[cfg(feature = "test-support")]
fn test_registry_metadata_for(code: &CardCode) -> Option<&'static CardMetadata> {
    game_core::test_support::metadata_for_test_inv(code).or_else(|| registry_metadata_for(code))
}

#[cfg(feature = "test-support")]
fn test_registry_abilities_for(code: &CardCode) -> Option<Vec<Ability>> {
    game_core::test_support::abilities_for_terminal(code).or_else(|| registry_abilities_for(code))
}

#[cfg(test)]
mod tests {
    use card_dsl::card_data::{CardType, Class, ClueValue};
    use std::collections::HashSet;
    use std::fs;
    use std::path::Path;

    use card_dsl::dsl::{ActionDesignator, Effect, NativeKind, Trigger};
    use game_core::state::Act;

    use super::*;
    use crate::impls::{
        automatic_45, deduction, holy_rosary, hyperawareness, machete, magnifying_glass,
        physical_training, roland_banks, trapped, what_have_you_done, working_a_hunch, CardRecord,
    };

    /// A code no card has.
    const UNKNOWN_CODE: &str = "99999";

    #[test]
    fn corpus_is_sorted_by_code() {
        let cards = all();
        let mut prev = "";
        for c in cards {
            assert!(
                c.code.as_str() > prev,
                "cards must be sorted unique by code; saw {prev:?} then {:?}",
                c.code
            );
            prev = c.code.as_str();
        }
    }

    #[test]
    fn by_code_finds_a_known_card() {
        // Magnifying Glass, the basic Seeker hand-slot tool from the
        // original Core Set. Used here as a sanity-check that the generated
        // corpus is non-empty and indexable.
        let mag = by_code(magnifying_glass::CODE).expect("Magnifying Glass should exist");
        assert_eq!(mag.name, "Magnifying Glass");
        assert_eq!(mag.class(), Some(Class::Seeker));
        assert_eq!(mag.card_type(), CardType::Asset);
    }

    #[test]
    fn an_act_reads_its_clue_value_as_per_investigator_fixed_or_absent() {
        // Trapped prints 2 per investigator, Finding A Way Inside a fixed 2
        // (`clues_fixed`), and What Have You Done? no clue value: it advances when the Ghoul Priest is defeated.
        let printed = |code| {
            Act::from_metadata(by_code(code).expect("act in corpus"))
                .expect("an act card")
                .printed_clues
        };
        assert_eq!(printed(trapped::CODE), Some(ClueValue::PerInvestigator(2)));
        assert_eq!(
            printed(codes::FINDING_A_WAY_INSIDE),
            Some(ClueValue::Fixed(2))
        );
        assert_eq!(printed(what_have_you_done::CODE), None);
    }

    #[test]
    fn by_code_returns_none_for_unknown() {
        assert!(by_code(UNKNOWN_CODE).is_none());
    }

    #[test]
    fn implemented_cards_are_playable() {
        assert!(is_playable(working_a_hunch::CODE));
        assert!(is_playable(holy_rosary::CODE));
        assert!(is_playable(magnifying_glass::CODE));
        assert!(is_playable(hyperawareness::CODE));
        assert!(is_playable(deduction::CODE));
        assert!(is_playable(roland_banks::CODE));
        assert!(is_playable(automatic_45::CODE));
        assert!(is_playable(physical_training::CODE));
        assert!(is_playable(machete::CODE));
    }

    #[test]
    fn unimplemented_cards_are_not_playable() {
        // Most of the corpus is unimplemented. Fire Axe is Dunwich content,
        // so it stays a stable unimplemented canary as Core assets land.
        assert!(!is_playable(codes::UNIMPLEMENTED_FIRE_AXE));
        assert!(!is_playable(UNKNOWN_CODE));
    }

    #[test]
    fn abilities_for_returns_some_for_implemented() {
        for code in [
            roland_banks::CODE,
            magnifying_glass::CODE,
            hyperawareness::CODE,
            working_a_hunch::CODE,
            deduction::CODE,
            holy_rosary::CODE,
        ] {
            let abilities =
                abilities_for(code).unwrap_or_else(|| panic!("expected abilities for {code}"));
            assert!(
                !abilities.is_empty(),
                "abilities for {code} should be non-empty"
            );
        }
    }

    #[test]
    fn abilities_for_returns_none_for_unimplemented() {
        assert!(abilities_for(UNKNOWN_CODE).is_none());
    }

    /// The `REGISTRY` constant must dispatch lookups to this crate's
    /// `by_code` / `abilities_for` — the whole point of the bridge.
    /// Holy Rosary is the canary because it has both metadata
    /// (Mystic asset) and an ability implementation.
    #[test]
    fn registry_constant_resolves_known_card() {
        let reg = REGISTRY;
        let code = CardCode::new(holy_rosary::CODE);
        let meta = reg
            .metadata_for(&code)
            .expect("Holy Rosary should be in the corpus");
        assert_eq!(meta.code, holy_rosary::CODE);
        assert_eq!(meta.name, "Holy Rosary");

        let abilities = reg
            .abilities_for(&code)
            .expect("Holy Rosary should be playable");
        assert!(!abilities.is_empty());
    }

    // ---- the registration corpus ----------------------------------------
    //
    // Each test walks every `impls::ALL` record and asserts what the engine
    // will see through `REGISTRY`, so a card left out of a namespace, a
    // misspelt tag or a module missing from the `cards!` list fails here
    // rather than when a player first plays the card.

    /// Every ability on both sides of `record`.
    fn record_abilities(record: &CardRecord) -> Vec<Ability> {
        let mut abilities = (record.abilities)();
        if let Some(back) = record.back_abilities {
            abilities.extend(back());
        }
        abilities
    }

    /// Every native tag `record` registers, by namespace.
    fn registered_tags(record: &CardRecord) -> Vec<(NativeKind, &'static str)> {
        let effects = record
            .native_effects
            .iter()
            .map(|(tag, _)| (NativeKind::Effect, *tag));
        let conditions = record
            .native_conditions
            .iter()
            .map(|(tag, _)| (NativeKind::Condition, *tag));
        effects.chain(conditions).collect()
    }

    /// Whether `tag` resolves through `REGISTRY`'s slot for `kind`.
    fn resolves(kind: NativeKind, tag: &str) -> bool {
        match kind {
            NativeKind::Effect => REGISTRY.native_effect_for(tag).is_some(),
            NativeKind::Condition => REGISTRY.native_condition_for(tag).is_some(),
        }
    }

    /// `<5-digit code>:<kebab-case>`, the tail being `[a-z0-9]+` words joined
    /// by single hyphens.
    fn is_well_formed_tag(tag: &str) -> bool {
        let Some((code, name)) = tag.split_once(':') else {
            return false;
        };
        code.len() == 5
            && code.bytes().all(|b| b.is_ascii_digit())
            && name.split('-').all(|word| {
                !word.is_empty()
                    && word
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
    }

    #[test]
    fn every_referenced_native_tag_resolves_in_its_own_namespace() {
        for record in impls::ALL {
            for ability in record_abilities(record) {
                for native in ability.native_refs() {
                    assert!(
                        resolves(native.kind, native.tag),
                        "{}: {:?} tag {:?} is referenced but not registered in that namespace",
                        record.code,
                        native.kind,
                        native.tag,
                    );
                }
            }
        }
    }

    /// A bold action designator is the ability's, but only an `Activated`
    /// ability (an asset's *"\[action\]: **Fight.**"*) or an event's `OnPlay`
    /// ability (*"**Evade.** …"*) prints one. Anywhere else the engine would
    /// ignore it silently, so no card in the corpus may carry one there.
    #[test]
    fn only_activated_and_on_play_abilities_carry_a_designator() {
        use card_dsl::dsl::Trigger;
        for record in impls::ALL {
            for ability in record_abilities(record) {
                if ability.designator.is_some() {
                    assert!(
                        matches!(ability.trigger, Trigger::Activated { .. } | Trigger::OnPlay),
                        "{}: designator {:?} rides a {:?} ability",
                        record.code,
                        ability.designator,
                        ability.trigger,
                    );
                }
            }
        }
    }

    #[test]
    fn every_registered_tag_is_prefixed_with_its_own_code_and_kebab_case() {
        for record in impls::ALL {
            for (kind, tag) in registered_tags(record) {
                assert!(
                    tag.strip_prefix(record.code)
                        .is_some_and(|rest| rest.starts_with(':')),
                    "{}: {kind:?} tag {tag:?} is not prefixed with the card's own code",
                    record.code,
                );
                assert!(
                    is_well_formed_tag(tag),
                    "{}: {kind:?} tag {tag:?} is not `<code>:<kebab-case>`",
                    record.code,
                );
            }
        }
    }

    #[test]
    fn no_code_or_tag_is_registered_twice() {
        let mut codes = HashSet::new();
        let mut tags = HashSet::new();
        for record in impls::ALL {
            assert!(
                codes.insert(record.code),
                "{}: listed in ALL twice",
                record.code
            );
            for (kind, tag) in registered_tags(record) {
                assert!(
                    tags.insert((kind, tag)),
                    "{}: {kind:?} tag {tag:?} is registered twice",
                    record.code,
                );
            }
        }
    }

    #[test]
    fn every_registered_native_is_referenced_by_its_own_card() {
        for record in impls::ALL {
            let abilities = record_abilities(record);
            let referenced: Vec<_> = abilities.iter().flat_map(Ability::native_refs).collect();
            for (kind, tag) in registered_tags(record) {
                assert!(
                    referenced.iter().any(|r| r.kind == kind && r.tag == tag),
                    "{}: {kind:?} tag {tag:?} is registered but no ability of the card references it",
                    record.code,
                );
            }
        }
    }

    /// Lists `src/impls/` at test time: every card module file must be named
    /// in the `cards!` list, which must be alphabetical. The other direction
    /// needs no test, since a listed module with no file fails to compile.
    /// Only file names are read, and subdirectories are ignored.
    #[test]
    fn cards_list_matches_the_module_files_in_order() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/impls");
        let files: Vec<String> = fs::read_dir(&dir)
            .expect("src/impls is readable")
            .map(|entry| entry.expect("directory entry").path())
            .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "rs"))
            .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
            .filter(|module| module != "mod")
            .collect();

        let unlisted: Vec<&str> = files
            .iter()
            .map(String::as_str)
            .filter(|module| !impls::MODULES.contains(module))
            .collect();
        assert!(
            unlisted.is_empty(),
            "impls/ has module files missing from the `cards!` list: {unlisted:?}"
        );
        for pair in impls::MODULES.windows(2) {
            let [earlier, later] = pair else {
                unreachable!("windows(2) yields pairs")
            };
            assert!(
                earlier < later,
                "the `cards!` list is out of alphabetical order: `{earlier}` comes before `{later}`"
            );
        }
    }

    // ---- option labels: distinguishers -------------------------------------
    //
    // A saved game finds each logged pick by its label (ADR 0022), and two
    // abilities on one card that could be offered in one prompt would share a
    // label unless their distinguishers (`GLOSSARY.md`) differ.

    /// One ability list a prompt can offer from: a card's front, its back, or
    /// one grant's abilities. `printed` is the text the list's distinguishers
    /// quote — the side's text, which for a grant is the granting side's.
    struct AbilityList {
        name: String,
        abilities: Vec<Ability>,
        printed: Option<&'static str>,
    }

    /// Every ability list of `record`: its front, its back, and each grant
    /// either side prints. A grant is always a top-level ability's effect, so
    /// this reaches every granted list.
    ///
    /// An act or agenda models its *"1b"* advance effect in its front list
    /// although that text is printed on its back; no such ability carries a
    /// distinguisher, so the front text is the one checked.
    fn ability_lists(record: &CardRecord) -> Vec<AbilityList> {
        let meta = by_code(record.code).expect("every implemented card has metadata");
        let mut sides = vec![("front", (record.abilities)(), meta.text.as_deref())];
        if let Some(back) = record.back_abilities {
            sides.push(("back", back(), meta.back_text.as_deref()));
        }
        let mut lists = Vec::new();
        for (side, abilities, printed) in sides {
            for (index, ability) in abilities.iter().enumerate() {
                if let Effect::Grant { abilities, .. } = &ability.effect {
                    lists.push(AbilityList {
                        name: format!("{} {side} #{index} grant", record.code),
                        abilities: abilities.clone(),
                        printed,
                    });
                }
            }
            lists.push(AbilityList {
                name: format!("{} {side}", record.code),
                abilities,
                printed,
            });
        }
        lists
    }

    /// The uniqueness rule: the index pairs in `abilities` that a prompt would
    /// offer under one label. Two abilities collide when both are offered
    /// (activated, or a reaction or forced ability), their triggers are equal,
    /// their designators print the same word (or neither prints one), and
    /// they do not both carry distinguishers that differ. A colliding pair
    /// needs a distinguisher on each ability, so both options say what they
    /// do. Constant, on-play, revelation and result abilities are never
    /// offered and never collide.
    ///
    /// This mirrors how game-core composes a label, in
    /// `enumerate::activation_label` and `with_distinguisher`; the two change
    /// together.
    fn label_collisions(abilities: &[Ability]) -> Vec<(usize, usize)> {
        let offered = |a: &Ability| {
            matches!(
                a.trigger,
                Trigger::Activated { .. } | Trigger::OnEvent { .. }
            )
        };
        let word = |a: &Ability| a.designator.as_ref().map(ActionDesignator::word);
        let distinct = |a: &Ability, b: &Ability| match (&a.distinguisher, &b.distinguisher) {
            (Some(x), Some(y)) => x != y,
            _ => false,
        };
        let mut collisions = Vec::new();
        for (i, a) in abilities.iter().enumerate() {
            for (j, b) in abilities.iter().enumerate().skip(i + 1) {
                if offered(a)
                    && offered(b)
                    && a.trigger == b.trigger
                    && word(a) == word(b)
                    && !distinct(a, b)
                {
                    collisions.push((i, j));
                }
            }
        }
        collisions
    }

    #[test]
    fn no_two_abilities_on_one_card_would_share_a_label() {
        for record in impls::ALL {
            for list in ability_lists(record) {
                assert_eq!(
                    label_collisions(&list.abilities),
                    [],
                    "{}: these abilities would be offered under one label; give each a \
                     distinguisher quoted from its printed text",
                    list.name,
                );
            }
        }
    }

    /// The rule above has teeth: Knife 01086's two Fights collide unless each
    /// carries a distinguisher and the two differ — when they are equal, when
    /// one is removed, and when both are.
    #[test]
    fn knifes_fights_collide_without_two_distinct_distinguishers() {
        let pristine = (impls::knife::CARD.abilities)();
        assert_eq!(label_collisions(&pristine), []);

        let mut knife = pristine.clone();
        knife[1].distinguisher = knife[0].distinguisher.clone();
        assert_eq!(label_collisions(&knife), [(0, 1)]);

        let mut knife = pristine.clone();
        knife[0].distinguisher = None;
        assert_eq!(label_collisions(&knife), [(0, 1)]);

        let mut knife = pristine;
        knife[0].distinguisher = None;
        knife[1].distinguisher = None;
        assert_eq!(label_collisions(&knife), [(0, 1)]);
    }

    #[test]
    fn every_distinguisher_is_quoted_from_its_sides_printed_text() {
        for record in impls::ALL {
            for list in ability_lists(record) {
                for (index, ability) in list.abilities.iter().enumerate() {
                    let Some(distinguisher) = &ability.distinguisher else {
                        continue;
                    };
                    assert!(
                        list.printed
                            .is_some_and(|printed| printed.contains(distinguisher.as_str())),
                        "{} #{index}: distinguisher {distinguisher:?} is not in the printed \
                         text {:?}",
                        list.name,
                        list.printed,
                    );
                }
            }
        }
    }

    /// The client renders an option label as card text, where `[token]` is a
    /// glyph and `<b>` is bold; a card name a label carries must not read as
    /// either.
    #[test]
    fn no_card_name_contains_markup() {
        for card in all() {
            for name in std::iter::once(&card.name).chain(card.back_name.as_ref()) {
                assert!(
                    !name.contains(['[', ']', '<', '>']),
                    "{}: name {name:?} would render as markup in an option label",
                    card.code,
                );
            }
        }
    }

    #[test]
    fn an_unknown_code_or_tag_resolves_to_none_in_every_slot() {
        let code = CardCode::new(UNKNOWN_CODE);
        assert!(REGISTRY.metadata_for(&code).is_none());
        assert!(REGISTRY.abilities_for(&code).is_none());
        assert!(REGISTRY.back_abilities_for(&code).is_none());
        for kind in [NativeKind::Effect, NativeKind::Condition] {
            assert!(
                !resolves(kind, "99999:unknown"),
                "{kind:?} resolved an unknown tag"
            );
        }
    }
}

//! Card definitions for Eldritch.
//!
//! Two layers:
//!
//! - **Metadata** — what's printed on a card (name, class, cost,
//!   traits, skill icons, …). The shape lives in
//!   [`card_dsl::card_data::CardMetadata`]; the corpus is generated
//!   by the [`card-data-pipeline`] CLI from the pinned `ArkhamDB`
//!   snapshot at `data/arkhamdb-snapshot/`. The generated constants
//!   live in [`generated`]; read them through [`REGISTRY`].
//!
//! - **Effects** — what a card *does* during play. Hand-written, one
//!   submodule per card under [`impls`]. The DSL handles common
//!   patterns; weird cards get a Rust trait impl.
//!
//! A card is *playable* iff it has an effect implementation.
//! [`REGISTRY`]'s [`is_playable`](CardRegistry::is_playable) is the
//! deck-import gate: scenario start refuses a roster whose investigator or
//! deck holds an unimplemented card.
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

use card_dsl::card_data::{CardCode, CardMetadata};
use game_core::card_registry::{CardRegistry, MetadataSource, Playability};
#[cfg(feature = "test-support")]
use game_core::engine::Registries;
#[cfg(feature = "test-support")]
use game_core::test_support::TEST_SCENARIOS;

pub mod codes;
pub mod decklist;
pub mod generated;
pub mod impls;
pub mod night_of_the_zealot_log;
pub mod reprints;
pub mod taboo;
pub mod weakness_pool;

/// All card metadata in the Eldritch corpus, lazily initialized on
/// first access. Sorted by [`CardMetadata::code`].
pub fn all() -> &'static [CardMetadata] {
    static ALL: OnceLock<Vec<CardMetadata>> = OnceLock::new();
    ALL.get_or_init(generated::all_cards).as_slice()
}

/// Whether the card `code` prints `trait_name` — a
/// [`CardMetadata::has_trait`] on `cards`' metadata, `false` for a code `cards`
/// has none for.
///
/// Spell the trait with a [`generated::traits`] constant.
///
/// A native passes the registry the game runs with: a condition or a number is
/// handed it, and an effect reads
/// [`NativeCx::cards`](game_core::engine::NativeCx::cards).
#[must_use]
pub fn has_trait(cards: &CardRegistry, code: &CardCode, trait_name: &str) -> bool {
    cards
        .metadata_for(code)
        .is_some_and(|m| m.has_trait(trait_name))
}

/// Ready-made [`CardRegistry`] backed by this crate's corpus and
/// implementations.
///
/// It holds the records of [`impls::ALL`] and the corpus metadata ([`all`]),
/// with the [`HasRecord`](Playability::HasRecord) playability policy
/// (a card is playable iff it has a record) and the real weakness pool
/// ([`weakness_pool::weakness_pool`]). The host passes it to every
/// [`game_core::engine::apply`] inside a [`Registries`].
pub const REGISTRY: CardRegistry = CardRegistry::EMPTY
    .with_records(impls::ALL)
    .with_metadata(MetadataSource::Lazy(all))
    .with_playability(Playability::HasRecord)
    .with_weakness_pool(weakness_pool::weakness_pool);

/// game-core's test layer
/// ([`TEST_REGISTRY`](game_core::test_support::TEST_REGISTRY)) over
/// [`REGISTRY`].
///
/// The investigator [`TEST_INV`](game_core::test_support::TEST_INV), the
/// cardtype test cards and the terminal acts/agendas
/// ([`terminal_code`](game_core::test_support::terminal_code)) are served from
/// the test layer, and every real card from the corpus unchanged, so a test
/// seats a plain [`test_investigator`](game_core::test_support::test_investigator)
/// next to the corpus without borrowing a real investigator's code.
///
/// It accepts every code ([`AnyCode`](Playability::AnyCode)), so a test deck
/// may hold synthetic probe cards, and its weakness pool is empty. A test of the
/// playable gate, or of a game seated from real decks, names [`REGISTRY`],
/// through [`REGISTRIES`].
///
/// The value a real-card test names, and the base a test's
/// [`MockRegistry`](game_core::test_support::MockRegistry) layers over to put
/// probe cards beside the corpus. Pair it with a scenario registry in
/// [`TEST_REGISTRIES`], or in `scenarios`' pairing for a scenario test.
#[cfg(feature = "test-support")]
pub const TEST_REGISTRY: CardRegistry = game_core::test_support::TEST_REGISTRY
    .over(&REGISTRY)
    .with_playability(Playability::AnyCode)
    .with_weakness_pool(|| &[]);

/// [`TEST_REGISTRY`] with game-core's stock scenario, whose setup does nothing:
/// the registries a card test runs against. No card test needs a real scenario.
#[cfg(feature = "test-support")]
pub const TEST_REGISTRIES: Registries = Registries {
    cards: &TEST_REGISTRY,
    scenarios: &TEST_SCENARIOS,
};

/// [`REGISTRY`] with game-core's stock scenario.
///
/// These are the registries a test of the playable gate runs against, since
/// [`TEST_REGISTRIES`] accepts every code.
#[cfg(feature = "test-support")]
pub const REGISTRIES: Registries = Registries {
    cards: &REGISTRY,
    scenarios: &TEST_SCENARIOS,
};

#[cfg(test)]
mod tests {
    use card_dsl::card_data::{CardType, Class, ClueValue};
    use std::collections::HashSet;
    use std::fs;
    use std::path::Path;

    use card_dsl::dsl::{
        self, Ability, ActionDesignator, ChaosSymbolAbility, ConstantEffect, GrantTarget,
        InitiatedAbility, InvestigatorConstant, NativeKind, Trigger,
    };
    use game_core::card_registry::CardRecord;
    use game_core::state::Act;

    use super::*;
    use crate::impls::{
        automatic_45, deduction, holy_rosary, hyperawareness, machete, magnifying_glass,
        physical_training, roland_banks, trapped, what_have_you_done, working_a_hunch,
    };

    /// A code no card has.
    const UNKNOWN_CODE: CardCode = CardCode::from_static("99999");

    #[test]
    fn corpus_is_sorted_by_code() {
        let cards = all();
        for pair in cards.windows(2) {
            assert!(
                pair[0].code < pair[1].code,
                "cards must be sorted unique by code; saw {:?} then {:?}",
                pair[0].code,
                pair[1].code
            );
        }
    }

    #[test]
    fn registry_finds_a_known_card() {
        // Magnifying Glass, the basic Seeker hand-slot tool from the
        // original Core Set. Used here as a sanity-check that the generated
        // corpus is non-empty and indexable.
        let mag = REGISTRY
            .metadata_for(&magnifying_glass::CODE)
            .expect("Magnifying Glass should exist");
        assert_eq!(mag.name, "Magnifying Glass");
        assert_eq!(mag.class(), Some(Class::Seeker));
        assert_eq!(mag.card_type(), CardType::Asset);
    }

    #[test]
    fn an_act_reads_its_clue_value_as_per_investigator_fixed_or_absent() {
        // Trapped prints 2 per investigator, Finding A Way Inside a fixed 2
        // (`clues_fixed`), and What Have You Done? no clue value: it advances when the Ghoul Priest is defeated.
        let printed = |code| {
            Act::from_metadata(REGISTRY.metadata_for(&code).expect("act in corpus"))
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
    fn implemented_cards_are_playable() {
        for code in [
            working_a_hunch::CODE,
            holy_rosary::CODE,
            magnifying_glass::CODE,
            hyperawareness::CODE,
            deduction::CODE,
            roland_banks::CODE,
            automatic_45::CODE,
            physical_training::CODE,
            machete::CODE,
        ] {
            assert!(REGISTRY.is_playable(&code), "{code} should be playable");
        }
    }

    #[test]
    fn unimplemented_cards_are_not_playable() {
        // Most of the corpus is unimplemented. Fire Axe is Dunwich content,
        // so it stays a stable unimplemented canary as Core assets land.
        for code in [codes::UNIMPLEMENTED_FIRE_AXE, UNKNOWN_CODE] {
            assert!(
                !REGISTRY.is_playable(&code),
                "{code} should not be playable"
            );
        }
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
            let abilities = REGISTRY
                .abilities_for(&code)
                .unwrap_or_else(|| panic!("expected abilities for {code}"));
            assert!(
                !abilities.is_empty(),
                "abilities for {code} should be non-empty"
            );
        }
    }

    /// The `REGISTRY` constant must serve this crate's corpus metadata and
    /// card records — the whole point of the bridge. Holy Rosary is the
    /// canary because it has both metadata (Mystic asset) and an ability
    /// implementation.
    #[test]
    fn registry_constant_resolves_known_card() {
        let reg = REGISTRY;
        let code = holy_rosary::CODE;
        let meta = reg
            .metadata_for(&code)
            .expect("Holy Rosary should be in the corpus");
        assert_eq!(meta.code, code);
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
        let mut abilities = record.front_abilities();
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
        let numbers = record
            .native_numbers
            .iter()
            .map(|(tag, _)| (NativeKind::Number, *tag));
        effects.chain(conditions).chain(numbers).collect()
    }

    /// Whether `tag` resolves through `REGISTRY`'s lookup for `kind`.
    fn resolves(kind: NativeKind, tag: &str) -> bool {
        match kind {
            NativeKind::Effect => REGISTRY.native_effect_for(tag).is_some(),
            NativeKind::Condition => REGISTRY.native_condition_for(tag).is_some(),
            NativeKind::Number => REGISTRY.native_number_for(tag).is_some(),
        }
    }

    /// `<card code>:<kebab-case>`, the tail being `[a-z0-9]+` words joined by
    /// single hyphens. The code is five digits, with `-t` and a list's number
    /// after them for a taboo version's.
    fn is_well_formed_tag(tag: &str) -> bool {
        let Some((code, name)) = tag.split_once(':') else {
            return false;
        };
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let (printed, list) = code
            .split_once("-t")
            .map_or((code, None), |(printed, list)| (printed, Some(list)));
        printed.len() == 5
            && digits(printed)
            && list.is_none_or(digits)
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

    /// Every constant `code` has: `abilities`' own, and those they grant, each
    /// with the code of the card that has it.
    fn constants_by_holder(
        code: &CardCode,
        abilities: &[Ability],
    ) -> Vec<(CardCode, ConstantEffect)> {
        let mut out = Vec::new();
        for constant in abilities.iter().filter_map(Ability::as_constant) {
            if let ConstantEffect::Grant { to, abilities } = &constant.effect {
                let recipient = match to {
                    GrantTarget::SelfCard => code,
                    GrantTarget::Card(recipient) => recipient,
                };
                out.extend(constants_by_holder(recipient, abilities));
            }
            out.push((code.clone(), constant.effect.clone()));
        }
        out
    }

    /// The engine marks an additional action and a first-each-round surcharge
    /// used by the card instance that has it, and names the instance that
    /// permits a play from the discard pile. A location, an enemy, an act and an
    /// agenda are no instance, so none may have one of the three: the engine's
    /// `Reaching::marked_instance` panics on it.
    #[test]
    fn every_constant_used_by_instance_is_on_a_card_with_one() {
        for record in impls::ALL {
            for (holder, effect) in constants_by_holder(&record.code, &record_abilities(record)) {
                let ConstantEffect::Investigators { effect, .. } = &effect else {
                    continue;
                };
                if !matches!(
                    effect,
                    InvestigatorConstant::AdditionalAction { .. }
                        | InvestigatorConstant::ExtraActionCost {
                            first_each_round: true,
                            ..
                        }
                        | InvestigatorConstant::PlayTopmostEventInDiscardPile
                ) {
                    continue;
                }
                let card_type = REGISTRY.metadata_for(&holder).map(CardMetadata::card_type);
                assert!(
                    matches!(
                        card_type,
                        Some(
                            CardType::Investigator
                                | CardType::Asset
                                | CardType::Event
                                | CardType::Skill
                                | CardType::Treachery
                        )
                    ),
                    "{holder}: {effect:?} is used by card instance, and a {card_type:?} is none",
                );
            }
        }
    }

    /// A bold action designator is the ability's, but only an `Activated`
    /// ability (an asset's *"\[action\]: **Fight.**"*) or an event's `OnPlay`
    /// ability (*"**Evade.** …"*) prints one. Anywhere else the engine would
    /// ignore it silently, so no card in the corpus may carry one there.
    #[test]
    fn only_activated_and_on_play_abilities_carry_a_designator() {
        for record in impls::ALL {
            for ability in record_abilities(record)
                .iter()
                .filter_map(Ability::as_initiated)
            {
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
                    tag.strip_prefix(record.code.as_str())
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

    /// Implementing a card implements every taboo version of its text: a deck
    /// on a list is seated with the version, so one left out would be refused
    /// at Start.
    #[test]
    fn every_taboo_version_of_a_playable_card_is_playable() {
        for meta in all() {
            let Some(printed) = taboo::printed_card_of(&meta.code) else {
                continue;
            };
            if REGISTRY.is_playable(&printed) {
                assert!(
                    REGISTRY.is_playable(&meta.code),
                    "{printed} is implemented and its taboo version {} is not",
                    meta.code,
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
                codes.insert(&record.code),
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
    /// needs no test, since a listed module that isn't declared, or has no
    /// file, fails to compile.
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

    /// Whether `record` is a scenario reference card: it has abilities, and each
    /// is a scenario symbol's.
    fn is_reference_card(record: &CardRecord) -> bool {
        let abilities = record_abilities(record);
        !abilities.is_empty()
            && abilities.iter().all(|a| {
                matches!(
                    a,
                    Ability::ChaosSymbol(ChaosSymbolAbility::ScenarioSymbol { .. })
                )
            })
    }

    /// Every ability list of `record`: its front, its back, and each grant
    /// either side prints. A grant is always a top-level constant's effect, so
    /// this reaches every granted list.
    ///
    /// An act or agenda models its *"1b"* advance effect in its front list
    /// although that text is printed on its back; no such ability carries a
    /// distinguisher, so the front text is the one checked.
    ///
    /// Every record has metadata but a reference card's, which the pipeline
    /// skips: none of its abilities is ever offered in a prompt.
    fn ability_lists(record: &CardRecord) -> Vec<AbilityList> {
        let meta = REGISTRY.metadata_for(&record.code);
        assert_eq!(
            meta.is_none(),
            is_reference_card(record),
            "{}: a record has metadata unless it is a scenario reference card",
            record.code,
        );
        let text = meta.and_then(|meta| meta.text.as_deref());
        let back_text = meta.and_then(|meta| meta.back_text.as_deref());
        let mut sides = vec![("front", record.front_abilities(), text)];
        if let Some(back) = record.back_abilities {
            sides.push(("back", back(), back_text));
        }
        let mut lists = Vec::new();
        for (side, abilities, printed) in sides {
            for (index, ability) in abilities.iter().enumerate() {
                if let Some(ConstantEffect::Grant { abilities, .. }) =
                    ability.as_constant().map(|constant| &constant.effect)
                {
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
    /// do. Constant, chaos symbol, on-play, revelation and result abilities are
    /// never offered and never collide.
    ///
    /// This mirrors how game-core composes a label, in
    /// `enumerate::activation_label` and `with_distinguisher`; the two change
    /// together.
    fn label_collisions(abilities: &[Ability]) -> Vec<(usize, usize)> {
        let offered: Vec<(usize, &InitiatedAbility)> = abilities
            .iter()
            .enumerate()
            .filter_map(|(index, ability)| Some((index, ability.as_initiated()?)))
            .filter(|(_, ability)| {
                matches!(
                    ability.trigger,
                    Trigger::Activated { .. } | Trigger::OnEvent { .. }
                )
            })
            .collect();
        let word = |a: &InitiatedAbility| a.designator.as_ref().map(ActionDesignator::word);
        let distinct =
            |a: &InitiatedAbility, b: &InitiatedAbility| match (&a.distinguisher, &b.distinguisher)
            {
                (Some(x), Some(y)) => x != y,
                _ => false,
            };
        let mut collisions = Vec::new();
        for (n, (i, a)) in offered.iter().enumerate() {
            for (j, b) in &offered[n + 1..] {
                if a.trigger == b.trigger && word(a) == word(b) && !distinct(a, b) {
                    collisions.push((*i, *j));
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
        let pristine = impls::knife::CARD.front_abilities();
        assert_eq!(label_collisions(&pristine), []);
        let [Ability::Initiated(fight), Ability::Initiated(discard)] = pristine.as_slice() else {
            unreachable!("Knife 01086 prints two activated abilities")
        };

        let mut same = discard.clone();
        same.distinguisher.clone_from(&fight.distinguisher);
        assert_eq!(
            label_collisions(&dsl::abilities![fight.clone(), same]),
            [(0, 1)]
        );

        let mut bare_fight = fight.clone();
        bare_fight.distinguisher = None;
        assert_eq!(
            label_collisions(&dsl::abilities![bare_fight.clone(), discard.clone()]),
            [(0, 1)]
        );

        let mut bare_discard = discard.clone();
        bare_discard.distinguisher = None;
        assert_eq!(
            label_collisions(&dsl::abilities![bare_fight, bare_discard]),
            [(0, 1)]
        );
    }

    #[test]
    fn every_distinguisher_is_quoted_from_its_sides_printed_text() {
        for record in impls::ALL {
            for list in ability_lists(record) {
                for (index, ability) in list.abilities.iter().enumerate() {
                    let Some(distinguisher) = ability
                        .as_initiated()
                        .and_then(|ability| ability.distinguisher.as_ref())
                    else {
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
    fn an_unknown_code_or_tag_resolves_to_none_in_every_lookup() {
        let code = UNKNOWN_CODE;
        assert!(REGISTRY.metadata_for(&code).is_none());
        assert!(REGISTRY.abilities_for(&code).is_none());
        assert!(REGISTRY.back_abilities_for(&code).is_none());
        for kind in [
            NativeKind::Effect,
            NativeKind::Condition,
            NativeKind::Number,
        ] {
            assert!(
                !resolves(kind, "99999:unknown"),
                "{kind:?} resolved an unknown tag"
            );
        }
    }
}

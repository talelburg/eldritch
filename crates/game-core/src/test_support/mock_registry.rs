//! The mock card registry a test builds; see [`MockRegistry`].

use card_dsl::card_data::{CardCode, CardMetadata};
use card_dsl::dsl::Ability;

use crate::card_registry::{
    CardRecord, CardRegistry, MetadataSource, NativeConditionFn, NativeEffectFn, NativeNumberFn,
    Playability,
};
use crate::test_support::TEST_REGISTRY;

/// A builder for a mock [`CardRegistry`]: a layer of probe cards a test builds
/// and names, over game-core's [`TEST_REGISTRY`] or a base of its choosing.
///
/// ```
/// use card_dsl::dsl::{self, ModifierScope, Stat};
/// use game_core::test_support::MockRegistry;
///
/// let cards = MockRegistry::new()
///     .with_abilities("_doc_probe", || {
///         dsl::abilities![dsl::constant(dsl::modify(
///             Stat::Willpower,
///             1,
///             ModifierScope::WhileInPlay,
///         ))]
///     })
///     .build();
/// # assert!(cards.abilities_for(&"_doc_probe".into()).is_some());
/// ```
///
/// A built mock is a value: build one per test, or cache one per file, and
/// any number coexist in a process. [`build`](Self::build) layers it over
/// [`TEST_REGISTRY`], so `TEST_INV`, the numbered
/// [`test_inv`](super::test_inv) investigators, the cardtype cards and the
/// [`terminal_code`](super::terminal_code) acts/agendas are served without
/// naming them. [`over`](Self::over) layers it over another base —
/// `cards::TEST_REGISTRY` puts probe cards on one board with the real corpus.
///
/// A card's metadata rides [`with_card`](MockRegistry::with_card), which takes a
/// `CardMetadata` the caller builds — there is no shared constructor for one,
/// deliberately.
///
/// **It collapses plumbing only.** Per [ADR 0016] a synthetic fixture models an
/// engine primitive and never impersonates a printed card, and probe cards stay
/// test-local — one per reader, defined in the file that reads them. So this
/// module exposes no named probe cards and no library of them: every code and
/// every `CardMetadata` here comes from the caller. A shared probe library would
/// recreate, in a new location, the shared-fixture problem that [ADR 0016]
/// exists to prevent. Building enforces the other half: a mock that registers
/// what its base already serves panics (see [`over`](Self::over)).
///
/// [ADR 0016]: https://github.com/talelburg/eldritch/blob/main/docs/adr/0016-a-synthetic-fixture-models-a-primitive-never-a-printed-card.md
pub struct MockRegistry {
    metadata: Vec<CardMetadata>,
    records: Vec<CardRecord>,
    native_effects: Vec<(String, NativeEffectFn)>,
    native_conditions: Vec<(String, NativeConditionFn)>,
    native_numbers: Vec<(String, NativeNumberFn)>,
    playability: Playability,
    weakness_pool: fn() -> &'static [CardCode],
}

impl Default for MockRegistry {
    fn default() -> Self {
        Self {
            metadata: Vec::new(),
            records: Vec::new(),
            native_effects: Vec::new(),
            native_conditions: Vec::new(),
            native_numbers: Vec::new(),
            playability: Playability::AnyCode,
            weakness_pool: || &[],
        }
    }
}

impl MockRegistry {
    /// An empty builder: the built layer serves nothing of its own, accepts
    /// every code ([`Playability::AnyCode`]) and has an empty weakness pool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `metadata` under its own [`CardMetadata::code`].
    #[must_use]
    pub fn with_card(mut self, metadata: CardMetadata) -> Self {
        self.metadata.push(metadata);
        self
    }

    /// The record for `code`, added if this mock has none yet.
    fn record_mut(&mut self, code: &CardCode) -> &mut CardRecord {
        if let Some(i) = self.records.iter().position(|record| record.code == *code) {
            return &mut self.records[i];
        }
        self.records.push(CardRecord::bare(code.clone()));
        self.records.last_mut().expect("just pushed")
    }

    /// Register the front-side abilities served for `code`.
    ///
    /// # Panics
    ///
    /// Panics if `code` already has front abilities in this mock.
    #[must_use]
    pub fn with_abilities(
        mut self,
        code: impl Into<CardCode>,
        abilities: fn() -> Vec<Ability>,
    ) -> Self {
        let record = self.record_mut(&code.into());
        assert!(
            record.abilities.is_none(),
            "MockRegistry: `{}` registers front abilities twice",
            record.code
        );
        record.abilities = Some(abilities);
        self
    }

    /// Register the **reverse-side** abilities served for `code`
    /// ([`CardRegistry::back_abilities_for`]) — in effect exactly while a
    /// location is unrevealed, so a probe that models an unrevealed
    /// location declares its barrier here and not on
    /// [`with_abilities`](Self::with_abilities).
    ///
    /// # Panics
    ///
    /// Panics if `code` already has reverse abilities in this mock.
    #[must_use]
    pub fn with_back_abilities(
        mut self,
        code: impl Into<CardCode>,
        abilities: fn() -> Vec<Ability>,
    ) -> Self {
        let record = self.record_mut(&code.into());
        assert!(
            record.back_abilities.is_none(),
            "MockRegistry: `{}` registers reverse abilities twice",
            record.code
        );
        record.back_abilities = Some(abilities);
        self
    }

    /// Register the card-local Rust effect served for the
    /// [`Effect::Native`](card_dsl::dsl::Effect::Native) `tag`. The tag
    /// belongs to no card: registering one adds no code to the mock.
    #[must_use]
    pub fn with_native_effect(mut self, tag: impl Into<String>, effect: NativeEffectFn) -> Self {
        self.native_effects.push((tag.into(), effect));
        self
    }

    /// Register the condition predicate served for the
    /// [`Condition::Native`](card_dsl::dsl::Condition::Native) `tag` — whether
    /// it guards an effect or an ability's
    /// [`eligibility`](card_dsl::dsl::InitiatedAbility::eligibility), since both resolve
    /// in [`CardRegistry::native_condition_for`]. Like
    /// [`with_native_effect`](Self::with_native_effect), it adds no code.
    #[must_use]
    pub fn with_native_condition(
        mut self,
        tag: impl Into<String>,
        condition: NativeConditionFn,
    ) -> Self {
        self.native_conditions.push((tag.into(), condition));
        self
    }

    /// Register the number served for the
    /// [`IntExpr::Native`](card_dsl::dsl::IntExpr::Native) `tag`. Like
    /// [`with_native_effect`](Self::with_native_effect), it adds no code.
    #[must_use]
    pub fn with_native_number(mut self, tag: impl Into<String>, number: NativeNumberFn) -> Self {
        self.native_numbers.push((tag.into(), number));
        self
    }

    /// Serve `pool` as the built registry's weakness pool
    /// ([`CardRegistry::weakness_pool`]) — the layer's own, replacing its
    /// base's. Without this the pool is empty.
    #[must_use]
    pub fn with_weakness_pool(mut self, pool: fn() -> &'static [CardCode]) -> Self {
        self.weakness_pool = pool;
        self
    }

    /// Decide which codes the built registry lets into a scenario
    /// ([`CardRegistry::is_playable`]). Without this it is
    /// [`Playability::AnyCode`]; [`Playability::HasRecord`] counts a record in
    /// any layer, the base's included.
    #[must_use]
    pub fn with_playability(mut self, playability: Playability) -> Self {
        self.playability = playability;
        self
    }

    /// This mock as a value over game-core's [`TEST_REGISTRY`], for a test to
    /// name — on the board
    /// ([`with_registries`](crate::state::GameStateBuilder::with_registries))
    /// or the session. Shorthand for [`over`](Self::over)`(&TEST_REGISTRY)`.
    ///
    /// # Panics
    ///
    /// As [`over`](Self::over).
    #[must_use]
    pub fn build(self) -> &'static CardRegistry {
        self.over(&TEST_REGISTRY)
    }

    /// This mock as a layer over `base`: every lookup the mock doesn't serve
    /// falls through to it. The layer is leaked to `&'static`, which is what a
    /// [`Registries`](crate::engine::Registries) holds; a test process leaks
    /// one per build.
    ///
    /// # Panics
    ///
    /// Panics, naming the code or tag, if the mock registers what `base`
    /// already serves — metadata for a code `base` has metadata for, abilities
    /// for a code `base` has a record for, or a native tag `base` resolves.
    /// A probe never impersonates a card its base knows (ADR 0016). Abilities
    /// for a code whose *metadata* alone the base holds, like `TEST_INV`, are
    /// allowed.
    #[must_use]
    pub fn over(self, base: &'static CardRegistry) -> &'static CardRegistry {
        for metadata in &self.metadata {
            assert!(
                base.metadata_for(&metadata.code).is_none(),
                "MockRegistry: the base already serves `{}`'s metadata; \
                 a probe never impersonates a card its base knows (ADR 0016)",
                metadata.code
            );
        }
        for record in &self.records {
            assert!(
                !base.has_record(&record.code),
                "MockRegistry: the base already has a record for `{}`; \
                 a probe never impersonates a card its base knows (ADR 0016)",
                record.code
            );
        }
        for (tag, _) in &self.native_effects {
            assert!(
                base.native_effect_for(tag).is_none(),
                "MockRegistry: the base already serves the native effect `{tag}`"
            );
        }
        for (tag, _) in &self.native_conditions {
            assert!(
                base.native_condition_for(tag).is_none(),
                "MockRegistry: the base already serves the native condition `{tag}`"
            );
        }
        for (tag, _) in &self.native_numbers {
            assert!(
                base.native_number_for(tag).is_none(),
                "MockRegistry: the base already serves the native number `{tag}`"
            );
        }
        let layer = CardRegistry::EMPTY
            .with_records(self.records.leak())
            .with_metadata(MetadataSource::Slice(self.metadata.leak()))
            .with_native_effects(leak_tags(self.native_effects))
            .with_native_conditions(leak_tags(self.native_conditions))
            .with_native_numbers(leak_tags(self.native_numbers))
            .over(base)
            .with_playability(self.playability)
            .with_weakness_pool(self.weakness_pool);
        Box::leak(Box::new(layer))
    }
}

/// A native table with `&'static` tags, as a layer holds it.
fn leak_tags<F: 'static>(table: Vec<(String, F)>) -> &'static [(&'static str, F)] {
    table
        .into_iter()
        .map(|(tag, f)| (&*String::leak(tag), f))
        .collect::<Vec<_>>()
        .leak()
}

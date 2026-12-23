//! The card registry: the engine ↔ cards crate lookup bridge.
//!
//! The engine (in `game-core`) needs to look up a card's metadata
//! (type, class, traits, …) and abilities ([`Ability`]) by
//! [`CardCode`] when resolving actions like `PlayCard` or computing
//! constant-modifier contributions during a skill test. The card
//! corpus and ability implementations live in the `cards` crate, which
//! depends on `game-core` — so a direct call from `game-core` into
//! `cards` is impossible.
//!
//! This module bridges the gap with a value. The `cards` crate exposes a
//! [`CardRegistry`] holding its per-card [`CardRecord`]s and its corpus
//! metadata, and the host hands it to every
//! [`apply`](crate::engine::apply) inside a
//! [`Registries`](crate::engine::Registries); the engine carries it on its
//! context for the length of the apply. There is no process global, so "no
//! registry" cannot happen and each test chooses the registry it runs
//! against.
//!
//! # Why the registry is data
//!
//! A registry is a **layer**: a table of [`CardRecord`]s, a metadata source,
//! and an optional base layer every lookup falls through to. The lookups are
//! methods that search that data. Two things follow.
//!
//! - **A test owns its registry as a value.** A lookup reads the layer it is
//!   called on, so any number of registries coexist in one process.
//!   `MockRegistry` builds a fresh layer per test, over game-core's test
//!   registry or over the real corpus, and the layer is the whole mock. The
//!   lookups are data rather than `fn` pointers because a `fn` pointer
//!   cannot capture a table: a lookup that is a pointer can only reach a
//!   process-wide one, which a second mock would overwrite.
//! - **The production registry stays a `const`.** A layer is `&'static`
//!   slices, `fn` pointers and enums, so it is [`Copy`], `Sync` and
//!   const-constructible. `cards::REGISTRY` is a `const` the host names, and
//!   [`Registries`](crate::engine::Registries) carries `&'static` references
//!   to it unchanged.
//!
//! A [`CardRecord`] keeps `fn` pointers for what a card *does* — abilities
//! and natives are code — so the data a layer holds is which code each card
//! registers, not how it behaves.
//!
//! # Lookup caches
//!
//! The engine asks for a card's abilities hundreds of thousands of times in
//! one game, so two lookups are cached, beside the registry rather than on
//! it: interior mutability on a layer would stop it being a `const` that
//! `Registries` can hold by `&'static`.
//!
//! - **A record slice → a code → record index**, so finding a code's
//!   [`CardRecord`] is a hash lookup rather than a scan of the slice.
//! - **An abilities `fn` → the abilities it builds**, built once and
//!   leaked, so [`CardRegistry::abilities_for`] lends a `&'static` slice
//!   rather than building a fresh `Vec` per call.
//!
//! Both are keyed by identity — the slice's address and length, the `fn`'s
//! address — and identity is all they rely on. Neither key is guaranteed
//! unique: a `const` slice may be materialised at several addresses, and two
//! identical `fn`s may be merged into one. A duplicate slice only builds a
//! second identical index, and merged `fn`s build identical abilities, so
//! either way a lookup answers as an uncached one would. The cached data is
//! immutable and never freed, which is what lets a lookup lend it as
//! `&'static`, and a mock's leaked slices are never reused, so a key can't
//! come to mean something else.
//!
//! Each cache has two tiers. A thread first reads its own map
//! (`thread_local!`), which takes no shared lock: the lookups are frequent
//! enough that parallel games would queue on one. Only on a miss does the
//! thread lock the process-wide map, which owns the one leaked index or
//! slice per key; a key absent there too is built outside the lock, and the
//! first build stored wins. The thread then copies the `&'static` reference
//! into its own map. So the leak is bounded by the distinct keys — the card
//! definitions and record slices looked up — however many threads come and
//! go, and a thread's own map, holding only references, is freed with the
//! thread.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};

use card_dsl::card_data::{CardCode, CardKind, CardMetadata};
use card_dsl::dsl::{Ability, CardFilter};

use crate::engine::evaluator::EvalContext;
use crate::engine::{EngineOutcome, NativeCx};
use crate::state::GameState;

/// A card-local Rust effect: reads the state and changes the game through the
/// engine exits on [`NativeCx`], returning the resolution outcome.
///
/// Provided by the `cards` crate and dispatched from [`Effect::Native`] via
/// [`CardRegistry::native_effect_for`].
///
/// [`Effect::Native`]: card_dsl::dsl::Effect::Native
pub type NativeEffectFn = fn(&mut NativeCx, &EvalContext) -> EngineOutcome;

/// A card-local read-only predicate backing a [`Condition::Native`] gate:
/// whether the condition holds.
///
/// It reads the board, the [`CardRegistry`] the game runs with (for what it
/// asks of a card's metadata) and the evaluation context.
///
/// Dispatched from `eval_condition` via [`CardRegistry::native_condition_for`],
/// whether the condition guards an effect or an ability's
/// [`eligibility`](card_dsl::dsl::InitiatedAbility::eligibility).
///
/// [`Condition::Native`]: card_dsl::dsl::Condition::Native
pub type NativeConditionFn = fn(&GameState, &CardRegistry, &EvalContext) -> bool;

/// A card-local read-only number backing an [`IntExpr::Native`]: returns the
/// signed number itself, so a printed *"-X"* comes back negative.
///
/// It takes what a [`NativeConditionFn`] takes, and is dispatched from
/// `eval_int_expr` via [`CardRegistry::native_number_for`] at every read.
///
/// [`IntExpr::Native`]: card_dsl::dsl::IntExpr::Native
pub type NativeNumberFn = fn(&GameState, &CardRegistry, &EvalContext) -> i8;

/// One card's whole registration: its code, the abilities on each side, and the
/// native fns its abilities name by tag.
///
/// Each `cards` card module exports one as `CARD`, listed once in
/// `cards::impls::ALL`; a [`CardRegistry`] layer holds a slice of them, and
/// every ability and native lookup is a search over it.
///
/// The three native namespaces stay separate because the engine resolves them
/// through separate lookups — an effect mutates, a condition and a number only
/// read, and each returns its own type — so a tag listed in the wrong slice is never found. Build one with
/// [`CardRecord::new`] and chain only the setters the card needs.
#[derive(Debug, Clone)]
pub struct CardRecord {
    /// The card's `ArkhamDB` code.
    pub code: CardCode,
    /// The abilities printed on the card's front. `None` only for a test
    /// probe that registers a reverse alone, so that
    /// [`CardRegistry::abilities_for`] reports "implements nothing" for its
    /// front; every corpus card has one, through [`CardRecord::new`].
    pub abilities: Option<fn() -> Vec<Ability>>,
    /// The abilities printed on its reverse, for a card that has any.
    pub back_abilities: Option<fn() -> Vec<Ability>>,
    /// [`Effect::Native`](card_dsl::dsl::Effect::Native) tags and their fns.
    pub native_effects: &'static [(&'static str, NativeEffectFn)],
    /// [`Condition::Native`](card_dsl::dsl::Condition::Native) tags and their
    /// predicates.
    pub native_conditions: &'static [(&'static str, NativeConditionFn)],
    /// [`IntExpr::Native`](card_dsl::dsl::IntExpr::Native) tags and their
    /// numbers.
    pub native_numbers: &'static [(&'static str, NativeNumberFn)],
}

impl CardRecord {
    /// A card with front abilities and nothing else registered.
    #[must_use]
    pub const fn new(code: CardCode, abilities: fn() -> Vec<Ability>) -> Self {
        Self {
            code,
            abilities: Some(abilities),
            back_abilities: None,
            native_effects: &[],
            native_conditions: &[],
            native_numbers: &[],
        }
    }

    /// A card with nothing registered yet: no abilities on either side and no
    /// natives. A test probe whose only abilities are on its reverse starts
    /// here and chains [`back`](Self::back).
    #[must_use]
    pub const fn bare(code: CardCode) -> Self {
        Self {
            code,
            abilities: None,
            back_abilities: None,
            native_effects: &[],
            native_conditions: &[],
            native_numbers: &[],
        }
    }

    /// Register the abilities printed on the card's reverse.
    #[must_use]
    pub const fn back(mut self, back_abilities: fn() -> Vec<Ability>) -> Self {
        self.back_abilities = Some(back_abilities);
        self
    }

    /// Register the card's native effects.
    #[must_use]
    pub const fn effects(mut self, effects: &'static [(&'static str, NativeEffectFn)]) -> Self {
        self.native_effects = effects;
        self
    }

    /// Register the card's native conditions: every read-only predicate the
    /// card names by tag, whether a [`Condition::Native`] inside an effect or
    /// an ability's [`eligibility`](card_dsl::dsl::InitiatedAbility::eligibility).
    ///
    /// Before registering one, check the DSL can't say it — see
    /// [`Condition::Native`] for its consumers and the promotion that retires
    /// the compound, target-referencing ones (TODO(#609): promote them to
    /// declarative vocab).
    ///
    /// [`Condition::Native`]: card_dsl::dsl::Condition::Native
    #[must_use]
    pub const fn conditions(
        mut self,
        conditions: &'static [(&'static str, NativeConditionFn)],
    ) -> Self {
        self.native_conditions = conditions;
        self
    }

    /// Register the card's native numbers: every
    /// [`IntExpr::Native`](card_dsl::dsl::IntExpr::Native) the card names by
    /// tag.
    #[must_use]
    pub const fn numbers(mut self, numbers: &'static [(&'static str, NativeNumberFn)]) -> Self {
        self.native_numbers = numbers;
        self
    }

    /// The abilities printed on the card's front, built fresh; empty for a
    /// record that registers none.
    #[must_use]
    pub fn front_abilities(&self) -> Vec<Ability> {
        self.abilities.map(|front| front()).unwrap_or_default()
    }
}

/// A code → record index over one layer's records.
type RecordIndex = HashMap<&'static str, &'static CardRecord>;

/// A record slice's cache key: its address and length.
type SliceKey = (usize, usize);

thread_local! {
    /// This thread's references to the record indexes it has looked up (see
    /// the module docs, "Lookup caches").
    static RECORD_INDEXES: RefCell<BTreeMap<SliceKey, &'static RecordIndex>> =
        const { RefCell::new(BTreeMap::new()) };

    /// This thread's references to the abilities it has looked up, keyed by
    /// the abilities `fn`'s address (see the module docs, "Lookup caches").
    static BUILT_ABILITIES: RefCell<BTreeMap<usize, &'static [Ability]>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// The process's one leaked index per record slice, read on a thread's miss.
static SHARED_RECORD_INDEXES: Mutex<BTreeMap<SliceKey, &'static RecordIndex>> =
    Mutex::new(BTreeMap::new());

/// The process's one leaked abilities slice per abilities `fn`, read on a
/// thread's miss.
static SHARED_BUILT_ABILITIES: Mutex<BTreeMap<usize, &'static [Ability]>> =
    Mutex::new(BTreeMap::new());

/// The code → record index over `records`, built once per process.
///
/// The first record for a code wins, as a scan of the slice in order would
/// find it.
fn record_index(records: &'static [CardRecord]) -> &'static RecordIndex {
    let key = (records.as_ptr() as usize, records.len());
    if let Some(index) = RECORD_INDEXES.with_borrow(|cache| cache.get(&key).copied()) {
        return index;
    }
    let index = shared_entry(
        &SHARED_RECORD_INDEXES,
        key,
        || {
            let mut index = RecordIndex::with_capacity(records.len());
            for record in records {
                index.entry(record.code.as_str()).or_insert(record);
            }
            index
        },
        |index| &*Box::leak(Box::new(index)),
    );
    RECORD_INDEXES.with_borrow_mut(|cache| cache.insert(key, index));
    index
}

/// The abilities `abilities_fn` returns, built once per process and lent from
/// then on.
fn built_abilities(abilities_fn: fn() -> Vec<Ability>) -> &'static [Ability] {
    let key = abilities_fn as usize;
    if let Some(abilities) = BUILT_ABILITIES.with_borrow(|cache| cache.get(&key).copied()) {
        return abilities;
    }
    let abilities = shared_entry(&SHARED_BUILT_ABILITIES, key, abilities_fn, |built| {
        &*built.leak()
    });
    BUILT_ABILITIES.with_borrow_mut(|cache| cache.insert(key, abilities));
    abilities
}

/// The process-wide entry for `key` in `shared`, building and leaking it if
/// no thread has yet.
///
/// `build` runs outside the lock (and outside every thread-local borrow), so
/// an abilities `fn` that itself looks up abilities can't deadlock on the
/// lock or find a cache already borrowed. Two threads that miss together may
/// both build; the first to store its build wins, and only that one is
/// leaked. The map is only ever inserted into, so a panic while it is locked
/// leaves it whole and a poisoned lock is safe to read through.
fn shared_entry<K: Ord, B, T: ?Sized>(
    shared: &Mutex<BTreeMap<K, &'static T>>,
    key: K,
    build: impl FnOnce() -> B,
    leak: impl FnOnce(B) -> &'static T,
) -> &'static T {
    let lock = || shared.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&stored) = lock().get(&key) {
        return stored;
    }
    let fresh = build();
    let stored: &'static T = lock().entry(key).or_insert_with(|| leak(fresh));
    stored
}

/// Where a [`CardRegistry`] layer's printed metadata comes from.
#[derive(Debug, Clone, Copy)]
pub enum MetadataSource {
    /// Built at run time on first use — the corpus, whose
    /// [`CardMetadata`] holds `String`s and `Vec`s and so cannot be a
    /// `const`. The fn caches its slice (behind a `OnceLock`), and the slice
    /// is **sorted by code**: the lookup binary-searches it.
    Lazy(fn() -> &'static [CardMetadata]),
    /// A slice the layer owns, searched in order; a test mock's probe cards.
    Slice(&'static [CardMetadata]),
}

impl MetadataSource {
    fn find(self, code: &CardCode) -> Option<&'static CardMetadata> {
        match self {
            Self::Lazy(all) => {
                let all = all();
                all.binary_search_by(|meta| meta.code.cmp(code))
                    .ok()
                    .map(|i| &all[i])
            }
            Self::Slice(slice) => slice.iter().find(|meta| meta.code == *code),
        }
    }
}

/// Which codes a [`CardRegistry`] lets into a scenario
/// ([`CardRegistry::is_playable`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playability {
    /// A code is playable iff a layer in the chain holds a [`CardRecord`] for
    /// it, so playability can't drift from the record table. The production
    /// registry's policy.
    HasRecord,
    /// Every code is playable, so a test deck of synthetic codes seats.
    AnyCode,
}

/// A card registry layer: the records and metadata it serves, and an optional
/// base it falls through to.
///
/// The `cards` crate provides `cards::REGISTRY` (its records and the corpus);
/// tests build layers through `MockRegistry`. Every lookup checks this layer
/// first and then its base; the playability policy and the weakness pool are
/// this layer's own and do not fall through, so a layer can override its
/// base's (an empty pool over the corpus, say).
#[derive(Debug, Clone, Copy)]
pub struct CardRegistry {
    records: &'static [CardRecord],
    metadata: MetadataSource,
    /// Native tags served by this layer without an owning card: a test mock's
    /// probe natives. A corpus card's natives ride its [`CardRecord`].
    native_effects: &'static [(&'static str, NativeEffectFn)],
    native_conditions: &'static [(&'static str, NativeConditionFn)],
    native_numbers: &'static [(&'static str, NativeNumberFn)],
    base: Option<&'static CardRegistry>,
    playability: Playability,
    weakness_pool: fn() -> &'static [CardCode],
}

impl CardRegistry {
    /// A registry that knows nothing: every lookup returns `None`.
    /// It also refuses nothing: [`is_playable`](Self::is_playable) accepts
    /// every code ([`Playability::AnyCode`]), so a deck of synthetic codes
    /// seats under it. Its [`weakness_pool`](Self::weakness_pool) is empty,
    /// so no random basic weakness can be drawn from it.
    ///
    /// The start of every layer: chain the `with_*` setters for what the layer
    /// serves.
    pub const EMPTY: Self = Self {
        records: &[],
        metadata: MetadataSource::Slice(&[]),
        native_effects: &[],
        native_conditions: &[],
        native_numbers: &[],
        base: None,
        playability: Playability::AnyCode,
        weakness_pool: || &[],
    };

    /// This layer serving `records`.
    #[must_use]
    pub const fn with_records(mut self, records: &'static [CardRecord]) -> Self {
        self.records = records;
        self
    }

    /// This layer serving `metadata`.
    #[must_use]
    pub const fn with_metadata(mut self, metadata: MetadataSource) -> Self {
        self.metadata = metadata;
        self
    }

    /// This layer serving native effects under tags no record owns.
    #[must_use]
    pub const fn with_native_effects(
        mut self,
        effects: &'static [(&'static str, NativeEffectFn)],
    ) -> Self {
        self.native_effects = effects;
        self
    }

    /// This layer serving native conditions under tags no record owns.
    #[must_use]
    pub const fn with_native_conditions(
        mut self,
        conditions: &'static [(&'static str, NativeConditionFn)],
    ) -> Self {
        self.native_conditions = conditions;
        self
    }

    /// This layer serving native numbers under tags no record owns.
    #[must_use]
    pub const fn with_native_numbers(
        mut self,
        numbers: &'static [(&'static str, NativeNumberFn)],
    ) -> Self {
        self.native_numbers = numbers;
        self
    }

    /// This layer falling through to `base` for every lookup it doesn't serve.
    #[must_use]
    pub const fn over(mut self, base: &'static CardRegistry) -> Self {
        self.base = Some(base);
        self
    }

    /// This layer under the playability policy `playability`.
    #[must_use]
    pub const fn with_playability(mut self, playability: Playability) -> Self {
        self.playability = playability;
        self
    }

    /// This layer serving `pool` as its weakness pool.
    #[must_use]
    pub const fn with_weakness_pool(mut self, pool: fn() -> &'static [CardCode]) -> Self {
        self.weakness_pool = pool;
        self
    }

    /// This layer's record for `code`, not its base's.
    fn own_record(&self, code: &CardCode) -> Option<&'static CardRecord> {
        // An empty slice's address is a dangling placeholder that every empty
        // slice may share, so it is no identity to key a cache on; and with
        // nothing to index there is nothing to look up.
        if self.records.is_empty() {
            return None;
        }
        record_index(self.records).get(code.as_str()).copied()
    }

    /// The record for `code` in this layer or any layer below it.
    fn record(&self, code: &CardCode) -> Option<&'static CardRecord> {
        self.own_record(code)
            .or_else(|| self.base.and_then(|base| base.record(code)))
    }

    /// Whether any layer in the chain holds a record for `code`.
    pub(crate) fn has_record(&self, code: &CardCode) -> bool {
        self.record(code).is_some()
    }

    /// The printed metadata for `code`, or `None` for an unknown code.
    #[must_use]
    pub fn metadata_for(&self, code: &CardCode) -> Option<&'static CardMetadata> {
        self.metadata
            .find(code)
            .or_else(|| self.base?.metadata_for(code))
    }

    /// The hand-implemented abilities printed on `code`'s front, or `None`
    /// for an unimplemented (or unknown) card.
    ///
    /// Built once per thread and lent from then on (see the module docs,
    /// "Lookup caches"); a caller that needs to own one clones it.
    #[must_use]
    pub fn abilities_for(&self, code: &CardCode) -> Option<&'static [Ability]> {
        self.record(code)?.abilities.map(built_abilities)
    }

    /// The abilities printed on `code`'s **reverse side**, or `None` for a
    /// card with none implemented — every card but the Parlor 01115 today.
    ///
    /// A location's back is in effect exactly while the location is
    /// **unrevealed**, and its front exactly while it is revealed, so nothing
    /// reads this lookup directly: engine code goes through
    /// `engine::abilities_in_effect`, which owns that choice. Reading
    /// [`abilities_for`](Self::abilities_for) for a location instead is the
    /// bug this separate lookup exists to make impossible to write by accident
    /// — an unrevealed Parlor would offer its front's **Resign**, and would
    /// not carry its back's barrier.
    ///
    /// It is deliberately a second lookup rather than a `side` tag on
    /// [`Ability`]: the side is a property of where the text is printed, not
    /// of the ability, and every non-location card in the corpus would carry
    /// a field that is always `Front`.
    #[must_use]
    pub fn back_abilities_for(&self, code: &CardCode) -> Option<&'static [Ability]> {
        self.record(code)?.back_abilities.map(built_abilities)
    }

    /// The card-local Rust effect registered under an
    /// [`Effect::Native`](card_dsl::dsl::Effect::Native) tag, or `None` for
    /// an unregistered tag.
    #[must_use]
    pub fn native_effect_for(&self, tag: &str) -> Option<NativeEffectFn> {
        find_tag(
            self.records.iter().flat_map(|record| record.native_effects),
            self.native_effects,
            tag,
        )
        .or_else(|| self.base?.native_effect_for(tag))
    }

    /// The card-local predicate registered under a
    /// [`Condition::Native`](card_dsl::dsl::Condition::Native) tag, or `None`
    /// for an unregistered tag.
    ///
    /// The registry's **one** native predicate lookup: every card predicate
    /// the declarative vocabulary can't express resolves here, whether it
    /// guards an effect or an ability's
    /// [`eligibility`](card_dsl::dsl::InitiatedAbility::eligibility). See
    /// [`Condition::Native`](card_dsl::dsl::Condition::Native) for its
    /// consumers. TODO(#609): promote the compound, target-referencing ones to
    /// declarative vocabulary.
    #[must_use]
    pub fn native_condition_for(&self, tag: &str) -> Option<NativeConditionFn> {
        find_tag(
            self.records
                .iter()
                .flat_map(|record| record.native_conditions),
            self.native_conditions,
            tag,
        )
        .or_else(|| self.base?.native_condition_for(tag))
    }

    /// The card-local number registered under an
    /// [`IntExpr::Native`](card_dsl::dsl::IntExpr::Native) tag, or `None` for
    /// an unregistered tag.
    #[must_use]
    pub fn native_number_for(&self, tag: &str) -> Option<NativeNumberFn> {
        find_tag(
            self.records.iter().flat_map(|record| record.native_numbers),
            self.native_numbers,
            tag,
        )
        .or_else(|| self.base?.native_number_for(tag))
    }

    /// Whether `code` has an implementation and may be taken into a scenario,
    /// under this layer's [`Playability`] (which does not fall through).
    /// Scenario start refuses a roster whose investigator or deck holds a code
    /// this rejects, naming every such code, so an unimplemented card is never
    /// seated to sit in play doing nothing.
    ///
    /// The production registry is [`Playability::HasRecord`]; test registries
    /// are [`Playability::AnyCode`], so synthetic test decks seat.
    #[must_use]
    pub fn is_playable(&self, code: &CardCode) -> bool {
        match self.playability {
            Playability::HasRecord => self.has_record(code),
            Playability::AnyCode => true,
        }
    }

    /// Every investigator a deck can be imported for and seated with, by code:
    /// each investigator card a layer in the chain holds a record for, and
    /// this layer's [`is_playable`](Self::is_playable) accepts. A parallel
    /// investigator or a reprint has no record of its own, so is not one:
    /// an import maps a reprint to its original.
    #[must_use]
    pub fn investigators(&self) -> Vec<CardCode> {
        let mut found = BTreeSet::new();
        let mut layer = Some(self);
        while let Some(this) = layer {
            found.extend(
                this.records
                    .iter()
                    .map(|record| &record.code)
                    .filter(|code| {
                        self.is_playable(code)
                            && self.metadata_for(code).is_some_and(|meta| {
                                matches!(meta.kind, CardKind::Investigator { .. })
                            })
                    })
                    .cloned(),
            );
            layer = this.base;
        }
        found.into_iter().collect()
    }

    /// The **weakness pool**: the codes a random basic weakness is drawn
    /// from, one entry per physical copy. This layer's own; it does not fall
    /// through to the base.
    ///
    /// The engine never draws from it: a host deals each investigator's basic
    /// weakness at Begin campaign, with `cards::weakness_pool::deal_basic_weaknesses`,
    /// and the campaign record keeps it. The pool lives here so that a test
    /// can swap it along with the cards.
    ///
    /// The production registry serves `cards::weakness_pool::weakness_pool`; test
    /// registries serve an empty pool unless a test sets one.
    #[must_use]
    pub fn weakness_pool(&self) -> &'static [CardCode] {
        (self.weakness_pool)()
    }
}

/// The fn registered under `tag`, among a layer's records' natives and then its
/// own record-less ones.
fn find_tag<'a, F: Copy + 'a>(
    in_records: impl Iterator<Item = &'a (&'static str, F)>,
    own: &'a [(&'static str, F)],
    tag: &str,
) -> Option<F> {
    in_records
        .chain(own)
        .find(|(registered, _)| *registered == tag)
        .map(|(_, f)| *f)
}

impl Default for CardRegistry {
    /// [`CardRegistry::EMPTY`] — the knows-nothing registry.
    fn default() -> Self {
        Self::EMPTY
    }
}

/// Whether the printed card with `code` matches `filter`
/// ([`CardFilter::matches`] on its registry metadata).
///
/// This is game-core's only registry-backed card-filter check; anything in
/// the engine that asks "is this card a Tome asset?" or "is this enemy
/// Elite?" asks it here, keyed by code, so the kernel never names a trait.
///
/// Returns `false` when `cards` has no metadata for `code`. A filtered deck
/// search then finds nothing rather than panicking.
#[must_use]
pub fn card_matches(cards: &CardRegistry, code: &CardCode, filter: &CardFilter) -> bool {
    cards
        .metadata_for(code)
        .is_some_and(|meta| filter.matches(meta))
}

#[cfg(test)]
mod tests {
    use card_dsl::card_data::{CardType, Class, SkillIcons};
    use card_dsl::dsl::{self, ModifierScope, Stat};

    use super::*;

    /// Build a hand-rolled `CardMetadata` for a fake test card.
    fn fake_metadata() -> CardMetadata {
        CardMetadata {
            code: "TEST1".into(),
            name: "Test Card".to_string(),
            text: None,
            traits: vec![],
            back_name: None,
            back_text: None,
            pack_code: "test".to_string(),
            weakness: None,
            is_unique: false,
            kind: CardKind::Asset {
                class: Class::Neutral,
                cost: Some(0),
                xp: Some(0),
                slots: vec![],
                health: None,
                sanity: None,
                skill_icons: SkillIcons::default(),
                is_fast: false,
                deck_limit: 2,
                uses: None,
                play_only_during_turn: false,
            },
        }
    }

    fn fake_abilities() -> Vec<Ability> {
        dsl::abilities![dsl::constant(dsl::modify(
            Stat::Willpower,
            1,
            ModifierScope::WhileInPlay,
        ))]
    }

    /// A layer serving one card's metadata and record.
    fn fake_registry() -> CardRegistry {
        const RECORDS: &[CardRecord] = &[CardRecord::new(
            CardCode::from_static("TEST1"),
            fake_abilities,
        )];
        CardRegistry::EMPTY
            .with_records(RECORDS)
            .with_metadata(MetadataSource::Slice(Vec::leak(vec![fake_metadata()])))
    }

    #[test]
    fn metadata_lookup_returns_known_card() {
        let reg = fake_registry();
        let code = CardCode::new("TEST1");
        let meta = reg.metadata_for(&code).expect("known code should resolve");
        assert_eq!(meta.code, code);
        assert_eq!(meta.card_type(), CardType::Asset);
    }

    #[test]
    fn metadata_lookup_returns_none_for_unknown_code() {
        let reg = fake_registry();
        let code = CardCode::new("99999");
        assert!(reg.metadata_for(&code).is_none());
    }

    #[test]
    fn abilities_lookup_returns_known_card() {
        let reg = fake_registry();
        let code = CardCode::new("TEST1");
        let abilities = reg.abilities_for(&code).expect("known code should resolve");
        assert_eq!(abilities.len(), 1);
    }

    #[test]
    fn abilities_lookup_returns_none_for_unknown_code() {
        let reg = fake_registry();
        let code = CardCode::new("99999");
        assert!(reg.abilities_for(&code).is_none());
    }

    #[test]
    fn a_record_s_front_abilities_are_its_front_fn_s() {
        assert_eq!(
            CardRecord::new("TEST1".into(), fake_abilities).front_abilities(),
            fake_abilities()
        );
    }

    #[test]
    fn a_record_with_no_front_has_no_front_abilities() {
        assert!(CardRecord::bare("TEST1".into())
            .back(fake_abilities)
            .front_abilities()
            .is_empty());
    }
}

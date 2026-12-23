# Architecture

How this repo is put together: what each crate may depend on, how state changes, how a card becomes behavior, and how the corpus is built. Orientation, not a coding standard — the rules an author follows are in [`standards.md`](standards.md) and the two files it indexes.

## Crate layering — strict kernel/content separation

```
card-dsl  ←  game-core   ←  cards          ←  scenarios
   ↑            ↑              ↑                  ↑
   │            └───────  protocol (consumes game-core, cards)  ←  server, web
   │            └───────  server, web (each consumes all three)
   └────────────────────  card-data-pipeline (depends on card-dsl and no other workspace crate — emits cards/src/generated/)
```

- `card-dsl` — pure data types: the effect DSL (`Ability`, `Effect`, `Trigger`, builders) and static metadata (`CardMetadata`, `CardType`, `Class`, …). No I/O, state, or engine behavior. `game-core`, `cards` and `card-data-pipeline` depend on it.
- `game-core` — the **kernel**: state, action/event enums, apply loop, evaluator. No I/O, no async, compiles to `wasm32`. Never depends on `cards`, `scenarios`, or anything above it.
- `cards` — **content**: pipeline-generated corpus + hand-written `Ability` declarations.
- `protocol` — what `server` and `web` share: the wire messages, and the pure cores behind them: the **live game** (`live.rs`), the **lobby** (`lobby.rs`), the **campaign page** (`campaign_page.rs`), the campaign's **membership** (`membership.rs`), and the **permission** check every command passes (`permission.rs`). It depends on `game-core` and `cards`, and does no I/O, so the web test harnesses run the same game the server does.

Why the direction matters: editing the engine must not recompile 5600 lines of generated card data, and scenarios/tests must consume the engine without the corpus. If you want `game-core` to call into `cards`, you want the **card registry** below.

## CardRegistry — the only cross-crate bridge

`game_core::card_registry::CardRegistry` is data: a **layer** holding `CardRecord`s (a card's code, its front and back ability producers, and its native effects and conditions), a metadata source (the run-time-built corpus, or a slice the layer owns), an optional **base** layer, a playability policy (`HasRecord` or `AnyCode`), and a weakness pool. The lookups are methods — `metadata_for`, `abilities_for`, `back_abilities_for`, `native_effect_for`, `native_condition_for`, `is_playable`, `weakness_pool` — and each one's doc says what it serves. The five card lookups check the layer and then fall through to its base; the policy and the pool are the layer's own. The module doc says why the registry is data rather than `fn` pointers. `native_condition_for` is the one read-only native lookup: a `Condition::Native` resolves there whether it guards an effect or an ability's eligibility. A native *effect* gets a `NativeCx`, not the engine's `Cx`: full read access to the state, and the engine's exits as its only way to change the game. A native that suspends for a choice after calling an exit, or reads the game after an exit left work pending, is `Rejected`, so its writes roll back with the apply. Exits called after that work run once it resolves, in call order (ADR 0020) (standards-engine.md, "A native changes the game only through an engine exit"). A scenario module's `setup` is the same kind of function over a `SetupCx`, which adds the exits only a setup may call. The engine runs it once, as one effect, when the mulligans are done, and round 1 begins when everything it left has resolved. The module's `resolution` is handed the ending and a `ResolutionCx`, which adds the exits only a resolution may call. The engine runs it once, as one effect, when the scenario has ended (ADR 0013). When everything it left has resolved, the engine counts experience and the game is over. `cards` provides `pub const REGISTRY`, the records of `cards::impls::ALL` (one registration record per card, #986) over the corpus, under `HasRecord`. The host hands it, with `scenarios::REGISTRY`, to every `apply` and `start_game`:

```rust
const REGISTRIES: Registries = Registries { cards: &cards::REGISTRY, scenarios: &scenarios::REGISTRY };
let result = game_core::engine::apply(state, action, REGISTRIES);
```

The engine looks the scenario module up once per apply and carries both on `Cx`; a handler reads `cx.cards`, and a read-only query that needs card data takes `cards: &CardRegistry` as a parameter. There is no process global, so "no registry" cannot happen — the only absence is a registry that doesn't know a code — and each test chooses its registry: `.with_registries(..)` on the board builder, or `TestSession::new(state, regs)`. The test registries are layers too: game-core's `test_support::TEST_REGISTRY` holds the synthetic test cards (`TEST_INV` and its numbered variants, `TEST_ASSET`, `TEST_TREACHERY`, the terminal acts/agendas), and `cards::TEST_REGISTRY` is that layer over `cards::REGISTRY`, under `AnyCode` with an empty pool. A test that needs a probe card builds a `MockRegistry` inside the test: `.build()` layers it over game-core's `TEST_REGISTRY`, `.over(base)` over any other, and building panics, naming the code, if the probe re-registers metadata, a record or a native tag its base already serves (ADR 0016). Any number of mocks coexist in one process.

## Event-sourced state — Action → apply → ApplyResult

`apply(state: GameState, action: Action, registries: Registries) -> ApplyResult { state, events, outcome }` (`crates/game-core/src/engine/mod.rs`) is the **only** entry point that mutates state. The server stores no state: a stored game is its creation inputs plus a log of host-owned entries (`protocol::logged_answer`), each a logged answer naming the options and prompt it answered and the RNG checkpoint after it. A load starts the game again from the inputs and replays the log through `LiveGame::replay` (`crates/protocol/src/live.rs`), the live game's own fold over `apply`, which checks each entry, and reproduces state bit-for-bit ([ADR 0022](../adr/0022-a-stored-game-is-its-inputs-and-a-checked-log.md)). Replay is deterministic because every random draw (chaos tokens, deck shuffles) comes from the seeded `RngState` carried in `GameState` (`crates/game-core/src/rng.rs`), not because draws are logged: the action log holds only player input. A game's log is read only to resume it: the answer that finishes a scenario stores the scenario result and the campaign record the game left in its own transaction, merged back into the campaign's record, so nothing the next scenario needs depends on replay ([ADR 0027](../adr/0027-a-finished-scenario-stores-its-result-and-the-record-its-players-left.md)).

**Handler contract — validate-first / mutate-second.** Every dispatch handler in the `crates/game-core/src/engine/dispatch/` module tree:

1. Checks every precondition; on any failure returns `EngineOutcome::Rejected { reason }` with state and events **unchanged**.
2. Mutates state and pushes events only after all validations pass.

Backstopped structurally: `apply_via` (`crates/game-core/src/engine/mod.rs`) snapshots the pristine state before dispatch and restores it (state, events, and RNG position) whenever the outcome is `Rejected` — no handler, including the mutating DSL evaluator, can leak partial state past a rejection. Handlers still follow validate-first as a convention (it keeps rejection cheap and reasons precise; canonical shape: `actions::move::handle`, `actions::investigate::handle`, `cards::play_card`), but mid-resolution mutations before a reject are rolled back at the apply boundary, not merely event-cleared.

**A frame's driver works it by one of two conventions.** The `drive` loop steps the frame on top. An owned driver is handed it by value through `step_owned` and returns a `Step`, `Reject` among them, which puts the frame back as found before returning `Rejected`. An old-convention driver mutates or pops the frame on the stack. Read [ADR 0025](../adr/0025-a-driver-owns-its-frame-while-it-runs.md) before writing a driver or a new frame kind: it says which convention a new one takes and which drivers can't be owned yet.

Every `apply` ends in an `EngineOutcome` (`crates/game-core/src/engine/outcome.rs`); read its variants there rather than a list here. `AwaitingInput` round-trips via `PlayerAction::ResolveInput`. Its request is built from the frame on top by the prompt table (`crates/game-core/src/engine/dispatch/prompt.rs`), and nowhere else: a step that suspends rests its frame and returns `prompt::suspend`, and a step that pushes a prompt frame returns `Done` for the `drive` loop to surface it.

## Hybrid card-effect DSL

`crates/card-dsl/src/dsl.rs` defines `Ability`, which pairs a `Trigger` (when the ability is active) with an `Effect` tree (what it does). An `OnEvent` trigger names the event it listens for with an `EventPattern`. The variants are the enums themselves — read `Trigger`, `Effect` and `EventPattern` in `dsl.rs` rather than a list here. The evaluator (`crates/game-core/src/engine/evaluator.rs`) walks effect trees under the same validate-first contract, and `step_leaf` there is the one exhaustive match that dispatches every `Effect` variant.

An `OnEvent` ability declares the **timing cell** its printed trigger word names (**Timing cell** in [`GLOSSARY.md`](../../GLOSSARY.md)). The conventions an author follows when writing one — checking the declared `EventTiming` against the quoted trigger word, and naming the cell in the module's prose — are in [`standards-engine.md`](standards-engine.md); the *why* is in [ADR 0008](../adr/0008-a-triggering-condition-resolves-inside-its-own-sequence.md), and which conditions are still caller-owned is `TimingEvent::condition_resolution` (`crates/game-core/src/engine/dispatch/emit.rs`). A condition an effect raises opens its `at` and `after` cells only once that whole effect has resolved, so an author who expects an "after" ability to fire between two aspects of one effect, or a test that asserts it, is wrong; which effect it waits for, and in what order the held cells open, is [ADR 0021](../adr/0021-an-effect-resolves-in-full-before-its-consequences.md).

Cards are **Rust source** (typed, compiler-checked), not JSON: each is a module `crates/cards/src/impls/<name>.rs` exposing `CODE: CardCode`, `abilities() -> Vec<Ability>` and a `CARD` registration record listed in `impls::ALL`; the `impls` module header gives the add-a-card procedure. Cards needing primitives the DSL lacks get a Rust impl — and a primitive is added only once a second card wants the same pattern ([`standards-engine.md`](standards-engine.md)).

A card is **playable** iff it has a record in `cards::impls::ALL` (`cards::REGISTRY.is_playable(code)`); unimplemented cards appear in deckbuilding but are refused by the deck-import gate: scenario start rejects a roster whose investigator or deck holds one, naming every such code. `PlayCard` on an unimplemented card rejects loudly. On play: assets land in `cards_in_play` and stay (their `Trigger::Constant` abilities contribute via the registry while in play); events run their `OnPlay` effects then move to `discard` (emit `CardDiscarded { from: Zone::Hand, … }`), or to the bottom of the deck while their owner controls Wendy's Amulet 01014 (emit `CardPlacedOnBottomOfDeck` instead). Every other `CardType` rejects.

## Card-data pipeline

`data/arkhamdb-snapshot/` is a manually-pinned subset of upstream `Kamalisk/arkhamdb-json-data`. **Never auto-sync** — a malformed upstream entry can't surprise the build. What it holds versus what the build compiles is the **Snapshot** / **Corpus** distinction in [`GLOSSARY.md`](../../GLOSSARY.md).

Every vendored pack file is sorted into `PACK_FILES` / `REFERENCE_FILES` / `OUT_OF_SCOPE_FILES`, and `classify` (`crates/card-data-pipeline/src/manifest.rs`) fails on any file in none of them *and* on any in-scope pack from `packs.json` with no vendored file. It runs both in the pipeline and as a test, so CI catches a mis-vendored bump. See `data/arkhamdb-snapshot/SOURCE.md`.

Ingestion translates ArkhamDB's `faction` field to `Class`, which is why nothing downstream of the pipeline says *faction*.

The pipeline writes five files under `crates/cards/src/generated/`: `cards.rs` (the corpus, with a card for each **taboo version** of one, [ADR 0028](../adr/0028-a-taboo-version-is-its-own-card.md)), `traits.rs` (a constant per trait), `reprints.rs` (the reprint map and the parallel investigators, read from every vendored pack file and looked up through `cards::reprints`), `taboo.rs` (which printed card each taboo version is of, on which lists, and the lists' words, read from `taboos.json` and looked up through `cards::taboo`) and `ingestion-notes.txt`. The last has a line for each **ingestion note** ([`GLOSSARY.md`](../../GLOSSARY.md)), a printed fact the corpus doesn't carry. Look a card up there before implementing it, or you build on a wrong printed value: Screeching Byakhee 01175's prey ships as `Prey::Default`.

When ingestion (`crates/card-data-pipeline/src/corpus.rs`) meets a fact that is missing or that it can't read, it does one of three things: gives the value absence means, with the reason in the code; fails, naming the card; or records an ingestion note. A field that is neither read nor on one of the two ignored lists in `raw.rs` fails too.

Making a pack playable: (1) move its files from `REFERENCE_FILES` to `PACK_FILES` (bumping the snapshot first only if you need fresher data), (2) `cargo run -p card-data-pipeline` regenerates the files under `crates/cards/src/generated/`, emitting unplayable stubs for cards without impls, (3) read the lines added to `ingestion-notes.txt`, then replace stubs with DSL/Rust impls, (4) write tests.

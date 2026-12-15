# Coding standards

What this repo expects of the code itself. The `code-review` skill's **Standards** axis reads this file; so should anything else asking "how is code written here?"

Standards live in exactly one place each. A few have a home elsewhere — this file points at those rather than restating them, because a standard copied twice is a standard that drifts. Everything else is defined below.

## Documented elsewhere

| Standard | Where |
|---|---|
| Validate-first / mutate-second handler contract, and the `apply_via` rollback that backstops it | [`architecture.md`](architecture.md) → Event-sourced state |
| Card text and rules citation policy (read the vendored text locally, always read the FAQ, never fetch; a quoted ruling carries its `https://arkhamdb.com/card/<code>` URL, which PR #954's review caught missing from the Mind over Matter ruling quoted in `skill_test.rs` and ADR 0015) | `CLAUDE.md` → Cite card text and rules from the vendored sources |
| Running local checks with CI's exact strict flags | `CLAUDE.md` → Commands |
| Domain vocabulary — use the glossary's words in names and test titles | `GLOSSARY.md` |
| How the docs are written, not the code — the file to read before adding a rule to `CLAUDE.md` or writing an ADR, since both have a bar this file does not state | [`docs/agents/writing.md`](writing.md) |

## Defined here

### Match a card's declared `EventTiming` to its quoted trigger word

Every card module opens with the printed text verbatim. That block is the evidence: **read the declared `EventTiming` against the trigger word the module itself quotes**, and which cell each word names is **Timing cell** in `GLOSSARY.md`. A mismatch in the corpus is a bug.

**Say in prose which cell the ability resolves in, and why.** Write *"the `at` cell of the `EnemyDefeated` condition"* in the paragraph under the quoted text — not a description of the engine window the ability happens to ride. The form is a **bold inline lead-in opening *"Cell: …"***, not a `# Cell` rustdoc heading, so the paragraph sits in the header's flow next to the quoted text rather than opening a section a reader can scroll past. A module declaring two cells writes two such paragraphs, each naming which ability it is for (`the_barrier`, `cover_up`).

A card declaring `EventTiming::When` on a triggering condition whose resolve step has not been migrated to coordinator-owned resolution is **rejected**; migrating that condition is the fix, not retagging the card. See [ADR 0008](../adr/0008-a-triggering-condition-resolves-inside-its-own-sequence.md) and `ConditionResolution::Caller` (`crates/game-core/src/engine/dispatch/emit.rs`) for the per-condition migration and its cost. **No card is licensed to declare one cell and resolve in another**, and none can be.

**Why, and why there is no automated check:** the trigger word is not mechanically derivable from the printed text — *"if … would …"* is when-tier while a bare *"if"* on a settled state is at-tier, a tiering `GLOSSARY.md` argues from the rules rather than quoting. A parser would encode one reading and then be trusted as though it had checked. The six mis-tags #694 audited were not a gap in the evidence: every one of those modules quoted its own trigger word directly above the wrong enum. The failure was an unassigned reading, and this section is where it is assigned.

### Don't add DSL primitives speculatively

A new `Effect` (or `EventPattern`) variant waits until **two or more hand-written cards want the same pattern**. Until then the card gets a Rust impl or a card-local native tag. *"Place N doom on the current agenda"* is the worked case: Ancient Evils 01166 and Silver Twilight Acolyte 01102 each carried a byte-identical `<code>:place-doom` tag until #716 made the second consumer graduate it to `Effect::PlaceDoomOnCurrentAgenda`.

**Why:** a variant added for one card fixes the DSL's shape around a sample of one, and the kernel then has to keep resolving it. One consumer is a card-local detail; two is a pattern.

**The threshold covers executed effects, where a native is the cheap alternative.** A constant the engine *reads* has no such alternative: `Condition::Native` is the only read-only native kind, so no card-local tag can tell the engine what an additional action may pay for. Such a constant gets the smallest declarative variant at its first consumer. The variants under this clause: `AdditionalActionRestriction::ActivatedAbilityOn` (Daisy Walker 01002), `Effect::AdditionalSlots` (Daisy's Tote Bag 01008), `Effect::TreatRevealedToken` and `Restriction::CannotLeavePlay` (both The Necronomicon 01009), `Effect::PlaceEventsOnBottomOfDeck` and `Effect::PlayTopmostEventInDiscardPile` (both Wendy's Amulet 01014), and `Effect::BlankText` (Stubborn Detective 01103).

### A native changes the game only through an engine exit

A native in `cards` gets a `game_core::engine::NativeCx`. It reads the whole state through `NativeCx::state` and the card registry through `NativeCx::cards`, and its only way to change the game is the exits `NativeCx` offers as methods: `discard_from_play`, `remove_from_game`, `place_doom_on_agenda`, `spend_uses`, `deal_harm` and the rest. The compiler enforces this: `state()` is read-only, nothing on `NativeCx` pushes an event, and the engine's `&mut Cx` functions are crate-private. A native that needs a new way to change the game gets a new exit on `NativeCx`, backed by an engine function that owns the rule — for a new way out of play, a sibling verb on the router in `board::leave_play` — never a write in the card module.

A native also **asks before it writes**. One that suspends for a choice is re-run from the top when the choice is answered, so an exit called before the suspend would apply twice. Any exit call marks the context written, and a native that suspends after one is `Rejected` in every build (#571). Read-only helpers such as `resolve_grounded_choice` are free functions on `state()`, so asking never counts as writing.

A native **resolves in the order it is written** ([ADR 0020](../adr/0020-a-native-resolves-in-program-order.md)). An exit that leaves work pending (`deal_harm`'s deal, a move, an encounter card's resolution, an engagement tie left for the lead by a spawn, a relocation, a stranding move, an elimination or `engage_ready_enemies`) starts a deferral, and every exit called after it waits on a tail frame until that work has resolved, then runs in call order. So write the printed text top to bottom: Dynamite Blast 01024 deals its investigators in a forward loop. A deferred exit returns `Done`, meaning queued. After the deferral, a `state()` read or an exit that returns a value (`take_encounter_top`, `discard_from_play`, ...) is `Rejected`, because the board it would show isn't settled yet: read what you need before the first exit that defers.

**Why:** each exit owns a rule a hand-rolled write gets wrong. A card leaving play goes where its **owner** says, with its attachments, and emits one event: Crypt Chill 01167 routed its discarded asset by **controller**, so a Parleyed Lita Chantler 01117 landed in the investigator's discard instead of leaving the game, as her ruling requires (#918). Doom is not placed on an empty agenda deck: They're Getting Out 01107 wrote `agenda_doom` itself and skipped that guard while the rule was only a convention (#1008). And a card with uses is discarded the moment they run out, wherever they were spent from (#353).

### Never hand-edit `crates/cards/src/generated/cards.rs`

It is pipeline output and carries a header comment saying so. Change the impl, or the snapshot and `PACK_FILES`, then re-run `cargo run -p card-data-pipeline` — see [`architecture.md`](architecture.md) → Card-data pipeline.

**Why:** the next pipeline run silently reverts the edit, and nothing between now and then tells you.

### Test layering

In order of importance:

1. **Card tests** — each card needs at least one, and together they **play every printed fact**: each number, skill, cost, limit, and whose test or turn it applies to. A test plays the card, from `crates/cards/tests/` (layer 3) where the real corpus is in reach, and asserts what the board shows; it never asserts on the value `abilities()` returns, which only restates the declaration above it. A printed timing word no board shows, because nothing happens between the two cells, is checked with the session's `timing_cell()`. A fact no board the implemented cards can produce would show is named in the PR with the reason. The `#[cfg(test)]` module in `crates/cards/src/impls/<name>.rs`, inline or split out beneath it (below), holds unit tests of a native's private helpers and nothing else.

   **Why:** a test that compares `abilities()` with a second copy of it passes when the author misread the card, and hides that nothing plays it. Crypt Chill 01167 prints *"Test [willpower] (4)"*, and with the declaration changed to combat, or to 5, no test that reveals it failed. Manual Dexterity 01092 is in two default decks, and with its whole ability removed only its own copy failed (#1495).
2. **Engine unit tests** — per-module `#[cfg(test)]`, inline or split out beneath the module (below). Build the board with `GameStateBuilder` (a production type, reached as `game_core::state::GameStateBuilder`) and drive it with a session: `GameStateBuilder::new().with_registries(TEST_REGISTRIES).with_location(location(HERE)).with_seat(seat(1).at(HERE).hand([..])).open_turn(INV).session()`, with `const HERE: LocationId = LocationId(10)`, `const INV: InvestigatorId = InvestigatorId(1)`, and `test_support::TEST_REGISTRIES` (game-core's test card registry, no scenarios) imported once per test module; `session()` panics on a builder that never named its registries. A location id is named once, as a constant, and never written as a literal beside it. Assert with the **event-assertion macros** `assert_event!` / `assert_no_event!` / `assert_event_count!` / `assert_event_sequence!` (order-insensitive by default; `_sequence` for in-order subsequence). Use `assert_eq!` on the events slice only when you need exact contiguous order.
3. **Integration tests** — `crates/cards/tests/`; a test names `cards::TEST_REGISTRIES` (the real corpus with `TEST_INV` and the synthetic terminal cards composed in, behind the `test-support` feature) on the board builder or the session. The right home for anything needing real card metadata + abilities, which `game-core` can't reach by crate direction. Pattern: `crates/cards/tests/integration/play_card.rs`.
4. **Scenario end-to-end tests** — `crates/scenarios/tests/`; a test names `scenarios::TEST_REGISTRIES` (`cards::TEST_REGISTRY` paired with the real scenario modules), which `cards` can't reach by crate direction. Reserved for tests that exercise **real scenario data in situ** — a Gathering walk, its agenda's doom cascade, its reference card's symbol tokens. The line is *does it drive scenario content*, not *is it a full walk*. A test that needs no scenario content belongs at layer 2 or 3.

**Name a printed card by its impl module's `CODE`, or by a constant in `cards::codes` when it has no module, never by a literal.** Knife is `knife::CODE` (from `cards::impls`), the Hallway `codes::HALLWAY`. A card a test needs that is in neither gets a constant in `crates/cards/src/codes.rs`, checked against the snapshot like any card data. The constants for cards used *because* they are unimplemented carry an `UNIMPLEMENTED_` prefix (`codes::UNIMPLEMENTED_FIRE_AXE`). The rule holds in production code too, and in every crate that can reach `cards`: `cards`, `scenarios`, `protocol` and `server`. It does not reach `game-core`, which can't depend on `cards`, or `web`, whose UI fixtures may show cards nothing implements. A code that is deliberately no card is a test-local `UNKNOWN_CODE`. A transcribed list, such as the default decks in `crates/cards/src/decks.rs`, keeps its codes as transcribed.

**Why:** a code written as a literal is a second copy of a fact the snapshot holds, and nothing checks that the copy is right or that two copies agree. The Hallway was declared four times in production, and #1504 counted 483 code consts in `cards` tests, 437 of them repeating a module's `CODE`.

**Seat investigators with `with_seat(seat(id)…)`, never a hand-built `Investigator`.** `seat` starts from `test_investigator(id)`; `.at(loc)`, `.hand([..])`, `.deck([..])`, `.clues(n)`, `.actions(n)`, `.resources(n)`, `.harm(d, h)` and `.status(..)` set its state, and `.skill(SkillKind::Combat, 5)` changes one skill of the stock 3/3/3/3. `.as_card(code)` seats a printed investigator with its printed skills, for a test about that investigator, and no skill can be set after it. `.in_play([..])` and `.threat_area([..])` place cards, optionally with state (`(COVER_UP, clues(3))`, `(FIRST_AID, uses(UseKind::Supplies, 3))`), and the builder mints their instance ids. Find a seated card again by what it is, with `state.card_in_play(investigator, CODE)` for the card, `state.in_play(investigator, CODE)` for its id or `state.card(investigator, CODE)` for its `CardInstance` anchor, and `state.name_of(investigator)` for the name a seat is shown by (import `BoardLookup as _`); a test that seats two copies places them with `in_play_as(id, ..)`. `build` panics if two staged cards share an id.

**Stage enemies and locations the same way, with `with_enemy(enemy(id)…)` and `with_location(location(id)…)`.** A stager starts **stock**, a synthetic primitive whose printed fields a test may set to isolate one mechanism (`enemy(3).hunter()`, `location(HERE).shroud(4)`). `.as_card(code)` makes it **printed**: its printed fields are the card's, read at `build` once every seat is known (so a per-investigator health scales to the final table), and no printed-field setter compiles after it. A test that needs other numbers stages a probe card. Board state is set on either: `.at(loc)`, `.engaged_with(inv)`, `.damage(n)`, `.exhausted()`, `.owner(..)` on an enemy; `.clues(n)`, `.unrevealed()`, `.connections([..])` on a location, which is staged revealed with no clues unless told otherwise. A stock stager's `.code(c)` takes a synthetic code and panics on an ArkhamDB-shaped one. Read a piece again with `state.enemy(id)` / `state.location(id)`, which panic listing the ids there. `.mint(..)` gives a bare `Enemy` / `Location` for a test with no board, and `state.place(stager, registries)` adds one to an already-built state.

**Stage the act and agenda decks with `with_act_deck([..])` and `with_agenda_deck([..])`, top card first.** A printed card is its code, its threshold read at `build`; a stock card is `act(code, clues)`, `objective_act(code)` or `agenda(code, doom_threshold)`, a synthetic code with the threshold the test states, and panics on an ArkhamDB-shaped code as `.code(c)` does. A stock act's clues are fixed, whoever is seated; an act with no clue objective is `objective_act`, and `act(code, 0)` panics pointing to it. `with_agenda_doom(n)` puts doom on the current agenda, and `with_encounter_deck([..])` sets the encounter deck, top card first.

**Stage the moment with the builder setter that means it,** so the session settles where the test begins: `open_turn(inv)` for a turn, `with_open_window` for a Fast window, `ending_enemy_phase` / `ending_upkeep_phase` for a phase end, `with_phase_anchor` plus a window for a mid-phase moment, `with_mythos_draw_remaining` for an encounter draw, `with_mulligan_remaining` for setup's mulligan. **A seated start**, a setup state and a roster as a game begins, is `test_support::seat_roster(setup, &roster, registries, lead)`: it seats the roster through `seat_and_open`, keeps every opening hand, and rests where the engine rests after the mulligans, and it changes nothing about the setup state, so a test that wants a fixed chaos bag sets it there first. Only a test whose subject is seating or the mulligan calls `seat_and_open` itself; #1504 counted 17 places that hand-rolled the sequence. **Then drive the event the way play makes it happen:** a test about entering a location takes the `Move` (`open_turn` + `take(&TurnAction::Move { .. })`), a test about the end of a turn takes `EndTurn`, a test about a phase end stages that phase's end. `fire_at` is for an event no practical drive isolates, and then fires on a staged turn or phase, with a comment saying why the real trigger is impractical (`crates/game-core/tests/forced_triggers.rs`: the Investigation phase end, which runs straight on into the Enemy phase end). Only the harness's own tests, `crates/game-core/tests/test_session.rs` and `crates/game-core/tests/fire_at.rs`, start from an empty stack. A test that only reads `legal_actions` or a predicate stays a plain `.build()`, with its phase set on the builder rather than written after it. `with_frame` stages a raw continuation frame, and only for a test whose subject is that the frame produces its prompt (`crates/game-core/tests/staged_prompts.rs`); any other test drives the event that pushes the frame.

**Why:** an empty stack settles to `Done` without complaint, where a fixture with an unresumable frame on top panics, so a test missing its staging still passes — and it then asserts a moment no game reaches. `forced_triggers.rs`' on-enter tests fired `EnteredLocation` over an empty stack and asserted `Done` and `events.is_empty()`, though a real arrival always comes inside a `Move`, with that move's events, on a turn that goes on afterwards. #1013 counted 32 files staging `with_active_investigator` with no turn open.

**Drive the engine through `test_support::TestSession`, one step at a time.** Construction settles the built state to where the engine would rest, and each step applies once and rests where the engine first stops: the turn menu, `Done`, a rejection, or the first prompt the step opens. Nothing answers a prompt on the test's behalf. The steps are the methods of `TestSession` (`crates/game-core/src/test_support/session.rs`) whose doc starts "Step:", and each says where it applies and how it names what it answers; the readers are listed on `TestSession`'s own doc. The rules for choosing between them:

- **From the turn menu,** `take(&TurnAction)`. `submit_off_menu` is for the two uses its doc names, and nothing else.
- **At a prompt,** `pick(OptionTarget)`, naming the board entity the option is anchored to. `pick_nth(n)` is for a Decision only ([ADR 0015](../adr/0015-a-choice-printed-on-one-card-is-a-decision-not-a-selection.md)), where printed order is the meaning.
- **At a deal's assignment of damage and horror,** `assign([(card, Share::damage(1)), ..])`, naming each card and its whole share at once. Answer the prompt itself only in a test whose subject is that prompt.
- **One ability offered to several investigators** on one anchor, in a reaction or Fast window, is picked by investigator: `pick_for(investigator, anchor)`. Each option in a window several answer names the investigator it is offered to (ADR 0019).
- **Several options sharing one anchor** otherwise — several abilities printed on one card (two reactions, or two forced abilities in a lead-ordered run), or identical copies of a card in hand — are options `pick` cannot tell apart. `pick_nth_at(anchor, n)` is the narrow escape hatch for exactly those cases: the anchor names the entity and `n` the option, in the order the prompt offers them (printed order, for abilities on one card). It panics unless at least two options sit at the anchor, so it cannot stand in for `pick`.
- **An option with no anchor**, because its source has no board entity (a scenario token's ST.7 result, or a card result whose card is in limbo), is picked by label with `pick_unanchored(label)`. It is the one step that matches on a label, and only on un-anchored options: it panics unless exactly one un-anchored option carries the label, so it cannot stand in for `pick`. The label is a fair key there, because replay already finds an option by its label ([ADR 0022](../adr/0022-a-stored-game-is-its-inputs-and-a-checked-log.md)).
- **At any other prompt a step stops at,** the step named for the answer: `commit(&[..])` at a skill test's commit window (`&[]` commits nothing), `choose_from_hand(&[..])` at a mulligan or hand-size discard, `choose_turn(investigator)` at the lead's choice of who takes the next turn, `confirm()` at an acknowledgement, and `skip()` to pass a window for everyone holding an option in it, or `skip_for(investigator)` for one of them. A flow of several prompts is stepped through, one step per prompt.

Assert on `prompt()`, `offered_at(&OptionTarget)`, `offered_targets()`, `offered_labels()` (a Decision's alternatives), `timing_cell()` (the timing cell being resolved, for a trigger word no board shows), `state()`, `events()` and `expect_rejected()`, and read the continuation stack only in a test whose subject is a stack invariant (no stranded frames, the active window on top). A step that comes back to the turn menu is checked by the state it left (`assert_at_turn_menu(inv)` where resting there is the claim), not by an outcome: `Done` means the game is over. A step that runs through a round end is checked with `assert_at_encounter_draw()`, and one that stops at an engagement tie with `assert_lead_asked_between(lead, &[..])`. A handler's own rejection is `assert_rejects(|s| s.submit_off_menu(&action))`, which returns the reason and checks that nothing moved. Never write a local copy of a session reader. `crates/cards/tests/integration/dodge.rs` and `crates/cards/tests/integration/roland_elder_sign.rs` show the whole shape.

**Why:** about 15 test files each carried their own `pick` / `resolve` helper, and several matched on option labels, the string coupling [ADR 0011](../adr/0011-the-engine-names-the-surface-a-prompt-renders-on.md) rejects (#938). A positional pick names nothing a reviewer can check, a hand-picked instance id names nothing either, and a test that reads the stack breaks on a kernel refactor that changed no behaviour.

**A unit test module moves out of its file once the file's test code passes 500 lines** — counted across all of the file's `#[cfg(test)]` modules, and all of them move together, so no file has some tests inline and some not. The file keeps a single `#[cfg(test)] mod tests;`. A single topic goes in a flat `foo/tests.rs`. Several topics go in a `foo/tests/` directory, one file per topic named without a `_tests` suffix (`encounter/tests/spawn_enemy.rs`), with `tests/mod.rs` holding only the shared `use` block, the module declarations, and any shared helpers; `use super::*;` at each level carries the parent's names down, so a moved test body is unchanged. (A `mod.rs` or crate root puts them beside itself: `engine/tests/`, `card-data-pipeline/src/tests/`.) **Split into topics only when the split is simple:** each group exercises a nameable production item (a function, handler, or type) with roughly three or more tests, and no test body needs editing to move. Banners are hints; the production item decides. Every group that passes splits off, and the rest pool into one remainder file — named for its theme if it genuinely has one, `other.rs` if not. A new test goes to the topic it exercises; the remainder is never the default. Unit tests stay unit tests — moving one into `crates/<crate>/tests/` would cost it access to private items.

**Why:** inline modules grew until they buried the code they test. `engine/mod.rs` was 325 lines of engine followed by a 4,857-line `mod tests`, and `encounter.rs` spread six test modules through its production functions (#915).

`game-core::test_support` is unconditionally `pub` (no feature flag).

**A synthetic fixture may model an engine primitive; it may not impersonate a printed card.** If the thing you are hand-writing has a code in `data/arkhamdb-snapshot/pack/`, use the real card and the real `cards::REGISTRY`. Behind the line sits the criterion that decides what it doesn't reach: **a test's substrate is chosen by what its failure should mean.** A test asking *does the hunter-movement rule work* wants an enemy whose only interesting property is `Hunter`; a test asking *does The Gathering play* wants The Gathering. Realism is not the axis.

Synthetic material sorts into three kinds, each with its own rule:

- **Primitive builders are shared, unconditional and mandatory.** The stagers (`seat`, `enemy`, `location`, `act`, `agenda`) build entities, not cards, starting from the stock fixtures in `game_core::test_support`. `Investigator`, `Enemy` and `Location` are `#[non_exhaustive]`, so downstream test crates cannot construct them by literal and go through the stagers, and `game-core` cannot reach `cards` by crate direction — there is no real-card alternative at the kernel. **A real investigator code is never a placeholder**: `test_investigator` resolves under every test registry, so a test seats a printed investigator only when it is about that investigator (#934).
- **Probe cards are test-local**, defined in the one test file that reads them, with a per-file code prefix (`_tc_*`, `_cd_*`, `SRC*` — see `crates/cards/tests/timing_cells.rs`). A probe exists to fire one cell in isolation, which no printed card does cleanly. Never promote one into a shared fixture module.
- **A mock scenario shares its module shell, never its state.** The no-op `ScenarioModule` is shared; the `setup()` state is composed per test with `GameStateBuilder`. `test_setup` and `module_for` in `crates/server/tests/integration/common/mod.rs` are the model.

**A fixture that is transitional says so inline and names its terminal condition** — the ticket that retires it, and which tests flip when it lands.

**Why:** the synthetic Cover Up fixture cloned real 01007's eligibility predicate byte-for-byte and dropped the card's printed Revelation; a later author hit the gap and wrote a comment about it rather than fixing it. *"Never silently approximate a card"* below is this same rule on the production side. [ADR 0016](../adr/0016-a-synthetic-fixture-models-a-primitive-never-a-printed-card.md) carries the rest of the evidence and the reasoning.

### A test that pins incidental behaviour is not a contract

Prompt option order, and any test expectation that pins behaviour no card text, ruling or rule asks for, records what the code happens to do today. **A change that moves it edits those tests in the same PR**, and names them in its description, rather than bending its design to keep them passing. A spec or ticket doesn't promise such an order "unchanged" either ([`to-spec.md`](to-spec.md)).

The exception is a test whose expectation is printed. A Decision's option order is the card's printed order (`pick_nth`, under Test layering above), so that order is a contract, and moving it is a gate (`CLAUDE.md` → Gates).

**Why:** three times, in PRs #984 and #999, a design was compromised to keep "the test / option order unchanged", and each time the user overrode the compromise. The tests were never protecting a rule, only the order an earlier implementation produced.

### Stub deferred functionality with a TODO that names the issue

When a variant, handler, or effect can't be implemented yet because the supporting infrastructure doesn't exist, return `EngineOutcome::Rejected` (or the analogous rejection) with a message in the form `TODO(#NN): <variant> needs <thing> (lands with #MM)`. Where several variants share a blocker, share a small helper rather than copy-pasting the prose.

Reserve `unreachable!()` for invariant violations — corruption, not unimplemented work. A `todo!()` panic and a silent no-op are both wrong: the first crashes on a path the engine should reject cleanly, the second pretends the feature works.

**Why:** each new piece of infrastructure depends on later infrastructure, so the gaps are numerous and long-lived. A loud rejection carrying a precise pointer keeps every gap visible and greppable.

### Never silently approximate a card

When a card can't be honestly expressed in the current DSL, there are two acceptable moves: ship the parts the DSL *can* express and document the gap in a `# Module gap` section in the card's module, or leave the card unimplemented and note the dependency. File the missing primitive as a follow-up issue either way.

Approximating is the one thing that isn't allowed. The playability gate would then hand a player a card the simulator resolves incorrectly — a wrong answer presented as a right one.

**Why:** caught twice in Phase 2. Holy Rosary's `sanity: 2` was read as +2 max sanity when it is horror-soak capacity, and Magnifying Glass's "+1 [intellect] while investigating" was flattened to a permanent +1 intellect, which over-applies to every other intellect test. Both were caught by the user, not by tooling.

### Verify card data against the snapshot before implementing

Before writing a card impl — or a card issue's body — confirm the card's code, name, and text against `data/arkhamdb-snapshot/pack/`. When the plan, the issue, or your recollection disagrees with the snapshot, **the snapshot wins**.

**Why:** during Phase-2 issue creation, 4 of 5 planned card codes were wrong — 01054 was Leo De Luca rather than Holy Rosary, 01045 was Burglary rather than Hyperawareness, 01039 was Deduction rather than Working a Hunch. Each would have produced a confidently-implemented wrong card. A single grep catches all of them.

### Prefer no example to a wrong one

When citing a card by name to illustrate a pattern — in a comment, doc, issue, or PR body — verify it first, per the citation policy above. If a quick check doesn't surface a card that genuinely exemplifies the pattern, write the generic description instead. "Card-derived investigate effects" beats naming a card that turns out not to do that.

Treat card citations in existing comments and docs as unverified until checked, particularly ones an agent wrote.

**Why:** a confabulated "Magnifying Glass's *Action: Investigate*" reached both a memory file and a code comment before being caught. Wrong examples are worse than absent ones — they propagate into reviewers' mental models and become facts the project has to unlearn.

### Escape an icon inside a card quote; backtick it in prose

**Inside a verbatim card quote, an icon is escaped:** `*"\[reaction\] After you defeat an enemy: …"*` (Roland Banks 01001). **In prose outside a quote, it is backticked:** `` `[reaction]` ``. Inside a ```` ```text ```` block it is written as printed, because a code block links nothing. Clippy's `doc_markdown` would read an escaped `elder_sign`, `elder_thing`, `auto_fail` or `per_investigator` as an identifier missing its backticks, so the root `clippy.toml` lists those four as valid words.

**Why:** rustdoc reads a bare `[reaction]` as an intra-doc link, and the `doc` job fails on it as a broken one: PRs #1129 and #1134 each lost a CI round to an unescaped icon. That failure fires only in a public library item's doc comment, which is how bare icons survived in test files and private items. The spelling is the same in every comment anyway, so the neighbour a new author copies is always the right one, and the escape keeps a quote reading as the printed sentence rather than a code span inside it. #1148 found 52 backticked and 65 bare icons inside quotes, against 159 escaped, and converted them, so every icon inside a quote in `crates/` is now escaped.

### Emit a timing point in tail position; put post-emit work on a frame

`queue_event` (and `queue_forced_triggers` beneath it) **queues** an ability — it pushes a continuation frame — and returns. It does not resolve anything; the contract is stated once, on `queue_event`'s doc (`crates/game-core/src/engine/dispatch/emit.rs`). Any work a handler does after the emit is pushed **above** the abilities it just queued and therefore runs **first**.

So a call site with post-emit work arms its own resume point *before* emitting, and emits as the last thing it does: re-park a phase anchor at a new resume (`enemy_phase_end`, `upkeep_phase_end`), flag the frame it is already riding (`end_turn`'s `InvestigatorTurn { ending: true }`), or push a dedicated frame for the tail (`move::perform`'s `MoveEnter`). Nothing checked after the emit is a substitute for any of that: the ability sits unresolved on the stack, and `queue_event` returns nothing to inspect. `queue_forced_triggers`' `Done` means queued too, so `debug_assert!(matches!(out, Done))` passes while the ability has not run.

A debug assertion on `ContinuationStack::push` backstops the class: pushing a phase anchor while a queued ability frame is on the stack panics at the push. See `docs/adr/0003-emitting-a-timing-point-queues-abilities.md`, and **Queued ability** in `GLOSSARY.md`.

**Why:** four call sites believed the emit resolved, and each carried a comment asserting a loud guard that had not existed since the effect-frame migration. The worst pushed the Upkeep phase anchor over agenda 01107's forced Ghoul movement, stranding it at the bottom of the stack — that ability never fired in a real game of The Gathering (#569).

### Insert a fn above another by matching its doc block, not its signature

Rust `///` comments attach to the *next* item, so an `Edit` whose `old_string` matches only the existing function's signature line drops the new function **between** that function's doc block and its `fn` — silently re-attaching the existing doc to the new function and leaving the existing one undocumented. Either include the whole `///` block in `old_string` and place the new function cleanly before it, or insert after an unambiguous boundary (the prior function's closing `}` plus a blank line) and then check that every `fn` still carries its own doc.

**Why:** nothing is broken, only misattributed, so `RUSTDOCFLAGS="-D warnings" cargo doc` says nothing — this is caught by eye or not at all. Review caught the same mistake twice: `drive_fast_window` inserted above `enumerate_fast_plays` (#476), and `run_mythos_draws` above `anchor_on_child_pop` (#482).

### Check `doc` and doctests after narrowing visibility or deleting a re-export

Making a module private, demoting an item to `pub(crate)`, or deleting a re-export breaks two things `cargo check` and `cargo clippy` never compile: **intra-doc links** that named the item by its old path, and **doctests** that imported it through the old path. Both dangle in files the diff never touched. Run `scripts/ci-local.sh --only doc,test` before moving on.

**Why:** the #900 import sweep (PR #910) ran a ten-minute full gauntlet three times, and each failed only on `doc` or a doctest: an unresolved link to `GameStateBuilder`, a `builder.rs` doctest importing through a deleted facade, and `card-dsl` links to `Ability`. #925 repeated the pattern: a public doc on `top_of` linked to the crate-private `top_mut`.

### Code prose: a comment says what is true now

This covers every Rust comment, `//`, `///` and `//!`. The docs under `docs/` are `writing.md`'s.

**A `//!` header says what the module owns today, and its first paragraph is one sentence.** It doesn't describe the scope the module was first written for or the work still planned for it. Point at the enum or function that holds a list rather than copying it, so the list can't drift from the code.

**A doc says what is true now, and why.** Renames, slice and PR names, retired plan vocabulary ("Phase-3 set", "C1a", "Slice D") and "since #N" belong in git. "Used to" in its past-tense sense and "formerly" are history too. "No longer" and "previously" are allowed only for present-tense game state (*"an investigator no longer `Active`"*) or inside a verbatim quote, and never for the code's own past. A gap that is still open becomes a `TODO(#N):` where an open issue holds it, and "not modelled" where none does.

**An issue number appears in a comment in exactly two forms:**

- **`TODO(#N): …`, with issue N open.** It may sit anywhere in a comment, in production or test code. It is written unbackticked and followed by a colon: `` `TODO(#609)` `` mid-sentence is not the form.
- **`Regression for #N: …`, followed by the behaviour the test pins, in the present tense.** Only in test code, and only for a bug that shipped. It goes on the doc of the test fn that reproduces the bug, or on the file's `//!` header when the whole file pins that one bug.

Any other `#N` is a violation, whether issue N is open or closed. **A PR number has no allowed form.** A feature test is described by the behaviour it checks, not by the ticket that added it.

**Test code** is a file under a `tests/` directory, whether a crate's `tests/` or an out-of-line `src/**/tests/` module, plus every `#[cfg(test)]` module. That includes `game-core/src/test_support/tests/`. The rest of `test_support` counts as production code: it compiles into every build, with no `cfg(test)` around it.

**Tell a shipped bug from a feature by reading the issue,** whatever its label says. It is a shipped bug if the issue body describes wrong behaviour that was on `main`. When in doubt, describe the behaviour and drop the number.

**Production code that exists because of a bug cites the rules clause it enforces**, quoted per `CLAUDE.md` → Cite card text and rules, and its test carries the issue number. A guard with no rules clause behind it, such as a UI invariant, states that invariant in the present tense instead.

The rule covers comments, not strings. A rejection reason that carries `TODO(#N)` with N open is the convention [Stub deferred functionality](#stub-deferred-functionality-with-a-todo-that-names-the-issue) sets, and it stays.

**Why:** an agent editing a file reads its comments as the truth about the code beside them. At main 86332221, the evaluator's header said it implemented three `Effect` variants and rejected the rest, when `step_leaf` had an arm for all 37. The DSL's `Trigger::OnEvent` doc said the engine ignored `OnEvent` abilities, which 35 cards use. `EngineOutcome::Done` was documented as "the action resolved fully", where the contract is that the game is over. Comments under `crates/` carried 2,220 issue references in neither form, and 106 of them pointed at an open issue, so a number told the reader nothing about whether its work was done. The two forms are syntactic so that a scan can check them offline; only "the TODO's issue is open" needs `gh`.

### Remove a deleted symbol's mentions, and a changed behaviour's, in the same PR

When a diff deletes or renames a symbol, a module, or a mechanism, grep for its name across `docs/adr/`, `GLOSSARY.md`, `docs/agents/`, and the Rust comments. Bring every hit up to date in the same PR. **A behaviour change is the same case:** the PR removes or rewrites the prose that describes the old behaviour, wherever it sits. An ADR describing the removed shape is **folded**, per [`writing.md`](writing.md) → Fold, don't append. If the deletion contradicts the decision itself, that is a gate (`CLAUDE.md` → Gates, item 3), not a fold. Review reads the diff's deletions for exactly this.

**Why:** these mentions sit in files the diff never touched, so neither the compiler nor `cargo doc` sees them. PR #968 deleted `forced_point` and the per-zone collector scans. Its review then found ADR 0009 still calling a `forced_point()` returning `Some` "dead code", `initiation.rs` still describing collector arms, and `GLOSSARY.md` still pointing the reaction lead-proxy binding at `reaction_windows.rs`. Fixing them took a separate round after review.

### Let an absent derive speak for itself

When a type deliberately omits a derive — `PartialEq` on `GameState`, say, because comparing large trees is expensive — don't add a comment explaining the omission. If the reason matters, it belongs in the commit message or PR description, where archaeology will find it.

**Why:** comments about code that isn't there go stale, can't be checked, and imply a positive assertion where there is only a default.

### Never mark a first-party enum `#[non_exhaustive]`

A struct may carry the attribute, when it is meant to be built through a constructor, builder or stager: there it blocks the struct literal outside the defining crate. An enum never does, and needs no comment saying so.

**Why:** nothing in the workspace is published, so on an enum the attribute protects no outside consumer. It only forces a `_ =>` arm on every match in another crate, and that arm hides the next variant from the compiler. With the attribute on `ScenarioEnding`, a third ending would have compiled and shown players "Scenario ended" without naming it, and a new `Prey` shape would have reached an `unreachable!` mid-game.

### Import types by full path; reach functions through their parent module

Six rules. The first is adopted verbatim from The Rust Programming Language ch. 7.4, "Creating Idiomatic use Paths"; the rest are house rules the book says nothing about.

> Bringing the function's parent module into scope with `use` means we have to specify the parent module when calling the function. Specifying the parent module when calling the function makes it clear that the function isn't locally defined while still minimizing repetition of the full path. […] On the other hand, when bringing in structs, enums, and other items with `use`, it's idiomatic to specify the full path.

1. **Noun/verb split.** Types — structs, enums, traits — are imported by full path and used bare: `use crate::state::Continuation;`, then `Continuation`. Functions are reached through their parent: `use crate::engine::enumerate;`, then `enumerate::options(…)`. This holds across the crate seam too: `game_core::state::GameState` used in `cards` is imported once and written bare, so the layering is stated in the `use` block rather than at every mention. **The escape hatch is a genuine same-name collision in one scope**, where both items go module-qualified (`fmt::Result` / `io::Result`) — the rule never asks you to choose between it and code that compiles. **The verb half yields where the function's own name is already in scope** — a re-export (`engine::mod.rs`'s `apply_player_action`) or a `use super::*;` test module — because `unused_qualifications` rejects the module prefix there; the bare call is correct, and this is the one place the two disagree.
2. **Placement.** Imports sit at the top of the module that uses them, and **never inside a function** — the sole exception is a trait imported solely so one function's method call resolves. A `#[cfg(test)]` module keeps its own imports, `use super::*;` included, and they belong at *the module's* top, not in each `#[test]` fn: hoist on the second use rather than letting every test re-import the same name. Check what `use super::*;` already reaches before adding one — a name the parent module imports is in scope already. (#892 found `use crate::state::CardCode;` repeated in six separate test fns of `phases.rs`'s `hand_size_tests`, and deleted 98 such re-imports across `engine/dispatch/`.)
3. **`super::` is for `use super::*;` in a `#[cfg(test)]` module, and nothing else.** That one is relative on purpose — it names *the module I am testing* without restating its path, so it survives the module moving. Every other `super::` is written as an absolute `crate::` path — not only the shapes that stack (`use super::super::Cx`) or descend (`use super::card::CardCode`), but plain `use super::Item;` too, which compiles and is still worse: `use super::Cx;` stood in 18 `engine/dispatch/` files and resolved only because `dispatch/mod.rs` happened to import `Cx` privately. An absolute path resolves without knowing how deep the reading module sits, or what its parent chose to import.
4. **`as _` for method-only trait imports.** A trait imported purely for method resolution claims no name: `use wasm_bindgen::JsCast as _;`.
5. **One `use` per base path per scope.** `use crate::engine::dispatch::{cards, combat, cursor};`, not three lines — `combat.rs` carried seven consecutive `use crate::engine::dispatch::…;` before #892. Imports fall into at most three groups, in this order, separated by one blank line and with no blank lines inside: `std`, then external crates (first-party workspace crates like `game_core` included), then `crate::`. That is `rustfmt`'s `StdExternalCrate` order — `server/src/ws.rs` is a worked example. The one forced duplicate: a `#[cfg(…)]` attribute attaches to a single `use` statement, so an import gated differently from its siblings takes its own line under the same base path (`web/src/app.rs` carries two `use crate::decision::…`).
6. **Reach an item through the module that defines it, not through a re-export** — `crate::engine::outcome::EngineOutcome`, `crate::engine::dispatch::emit::TimingEvent`, `evaluator::location_id_by_code` — unless the defining module is private and the re-export is the only way in (`crate::engine::Cx`; `engine::cx` is not `pub`). `game_core::test_support` is built on that escape: its helper submodules are private, so `test_support::test_investigator` is the one spelling. A re-export across a crate seam gets no pass — `card_dsl::dsl` is `pub`, so it is reached as `card_dsl::dsl`, never through a `game_core` re-export. (#900 found that module spelled three ways — `crate::dsl`, `game_core::dsl`, `card_dsl::dsl` — across some 140 files, all through re-exports of one `pub` module.) Two spellings of one item read as two items, and they collide the moment they meet: hoisting a function-body import in #892 produced `error[E0252]: the name OptionId is defined multiple times`, because the file already had it from `crate::engine::outcome` and the inner `use` took it from the `crate::engine` re-export.

**Ordering is `rustfmt`'s job; grouping and granularity are yours.** `reorder_imports` is on by default on stable and sorts both the statements in a group and the names inside a brace, so never hand-order either — that is also why the groups need blank lines between them: without one, `crate::` sorts above every external crate. The order *of* the groups is not something stable `rustfmt` checks, so it is yours to get right. `imports_granularity` and `group_imports`, which would automate rule 5 entirely, are nightly-only and this repo pins stable.

`unused_qualifications` is on in `[workspace.lints]` and catches the narrow redundant case — `foo::Bar` where `Bar` is already imported in that file. It is a backstop, not an enforcer: it is blind to a fully-qualified inline path the file never imported, which is the bulk of rule 1.

**Why:** rule 1's evidence is adoption, not incident (rules 2, 3, 5 and 6 carry their own, inline). The book is candid that the idiom has no deeper justification — *"There's no strong reason behind this idiom: It's just the convention that has emerged, and folks have gotten used to reading and writing Rust code this way."* That convention is exactly what is being bought: a shape every Rust reader already parses without effort, which no house style beats by being cleverer. Before #891 this repo had no written import rule at all, so each new file picked one from whichever neighbour its author read, and a reviewer had only a preference to express.

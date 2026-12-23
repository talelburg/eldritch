# Coding standards: engine and cards

What engine code, the card DSL, a card module and a scenario module follow. [`standards.md`](standards.md) indexes the coding standards and holds the ones every Rust change follows.

### Match a card's declared `EventTiming` to its quoted trigger word

Every card module opens with the printed text verbatim. That block is the evidence: **read the declared `EventTiming` against the trigger word the module itself quotes**, and which cell each word names is **Timing cell** in `GLOSSARY.md`. A mismatch in the corpus is a bug.

**Say in prose which cell the ability resolves in, and why.** Write *"the `at` cell of the `EnemyDefeated` condition"* in the paragraph under the quoted text — not a description of the engine window the ability happens to ride. The form is a **bold inline lead-in opening *"Cell: …"***, not a `# Cell` rustdoc heading, so the paragraph sits in the header's flow next to the quoted text rather than opening a section a reader can scroll past. A module declaring two cells writes two such paragraphs, each naming which ability it is for (`the_barrier`, `cover_up`).

A card declaring `EventTiming::When` on a triggering condition whose resolve step has not been migrated to coordinator-owned resolution is **rejected**; migrating that condition is the fix, not retagging the card. See [ADR 0008](../adr/0008-a-triggering-condition-resolves-inside-its-own-sequence.md) and `ConditionResolution::Caller` (`crates/game-core/src/engine/dispatch/emit.rs`) for the per-condition migration and its cost. **No card is licensed to declare one cell and resolve in another**, and none can be.

**Why, and why there is no automated check:** the trigger word is not mechanically derivable from the printed text — *"if … would …"* is when-tier while a bare *"if"* on a settled state is at-tier, a tiering `GLOSSARY.md` argues from the rules rather than quoting. A parser would encode one reading and then be trusted as though it had checked. The six mis-tags #694 audited were not a gap in the evidence: every one of those modules quoted its own trigger word directly above the wrong enum. The failure was an unassigned reading, and this section is where it is assigned.

### Don't add DSL primitives speculatively

A new `Effect` (or `EventPattern`) variant waits until **two or more hand-written cards want the same pattern**, with the two exceptions below: a native that would be a single engine exit, and a constant the engine reads. Until then the card gets a Rust impl or a card-local native tag.

**Why:** a variant added for one card fixes the DSL's shape around a sample of one, and the kernel then has to keep resolving it. One consumer is a card-local detail; two is a pattern.

**An upgrade counts as a second card.** Two versions of one card at different levels are two printings with their own codes and modules, so a pattern both print meets the threshold: Blinding Light 01066 and 01069 share `Effect::LoseActions` and `EnemyTarget::JustEvaded`.

**A native that would be a single engine exit is declared in the DSL at its first consumer.** When a new card's native would call one exit, with only literals or targets the DSL already names as arguments, it gets an `Effect` variant instead of the native. Anything compound still waits for two consumers. Existing natives are not swept. A scenario reference card's symbols follow the same rule as any card.

**Why:** the exit already fixes the shape the threshold guards against guessing, so waiting only buys a tag, a registration and a function that repeat the exit's name. Paranoia 01097's native is one call to `discard_all_resources`, and Abandoned and Alone 01015's is one call to `remove_discard_pile_from_game`. Ancient Evils 01166 and Silver Twilight Acolyte 01102 each carried a byte-identical `<code>:place-doom` tag over one exit until #716 replaced both with `Effect::PlaceDoomOnCurrentAgenda`.

**The threshold covers executed effects, where a native is the cheap alternative.** A constant the engine *reads* has no such alternative: the read-only native kinds are `Condition::Native`, a yes or no, and `IntExpr::Native`, a number, so no card-local tag can tell the engine what an additional action may pay for. Such a constant gets the smallest declarative variant at its first consumer. The variants under this clause: `AdditionalActionRestriction::ActivatedAbilityOn` (Daisy Walker 01002), `InvestigatorConstant::AdditionalSlots` (Daisy's Tote Bag 01008), `InvestigatorConstant::TreatRevealedToken` and `ConstantEffect::CannotLeavePlay` (both The Necronomicon 01009), `InvestigatorConstant::PlaceEventsOnBottomOfDeck` and `InvestigatorConstant::PlayTopmostEventInDiscardPile` (both Wendy's Amulet 01014), and `InvestigatorConstant::BlankText` (Stubborn Detective 01103). A new one joins the group of what it affects, and names whom it reaches there ([ADR 0029](../adr/0029-a-constants-effect-is-its-own-type-grouped-by-what-it-affects.md)).

### A native changes the game only through an engine exit

A native in `cards` gets a `game_core::engine::NativeCx`. It reads the whole state through `NativeCx::state` and the card registry through `NativeCx::cards`, and its only way to change the game is the exits `NativeCx` offers as methods: `discard_from_play`, `remove_from_game`, `place_doom_on_agenda`, `spend_uses`, `deal_harm` and the rest. The compiler enforces this: `state()` is read-only, nothing on `NativeCx` pushes an event, and the engine's `&mut Cx` functions are crate-private. A native that needs a new way to change the game gets a new exit on `NativeCx`, backed by an engine function that owns the rule — for a new way out of play, a sibling verb on the router in `board::leave_play` — never a write in the card module. A scenario's setup gets a `SetupCx`: the same exits, and the ones only a setup may call (`put_location_into_play`, `start_investigators_at`, `set_act_deck` and the rest), which a native can't reach. An exit only a setup prints goes on `SetupCx`. A scenario's resolution gets a `ResolutionCx`, and an exit only a resolution prints goes there.

A native also **asks before it writes**. One that suspends for a choice is re-run from the top when the choice is answered, so an exit called before the suspend would apply twice. Any exit call marks the context written, and a native that suspends after one is `Rejected` in every build (#571). Read-only helpers such as `resolve_grounded_choice` are free functions on `state()`, so asking never counts as writing.

A native **resolves in the order it is written** ([ADR 0020](../adr/0020-a-native-resolves-in-program-order.md)). An exit that leaves work pending (`deal_harm`'s deal, an enemy's defeat by `deal_damage_to_enemy`, a move, an encounter card's resolution, an engagement tie left for the lead by a spawn, a relocation, a stranding move, an elimination or `engage_ready_enemies`) starts a deferral, and every exit called after it waits on a tail frame until that work has resolved, then runs in call order. So write the printed text top to bottom: They're Getting Out 01107 defeats the investigators, then has each suffer the trauma. Harm that hits several at once is one deal, not a loop of `deal_harm`: call `deal_harm_to_each`, as Dynamite Blast 01024 does, or the second recipient assigns after the first's harm has landed ([ADR 0009](../adr/0009-damage-is-assigned-then-placed.md)). A defeat of several is one call too, `defeat_investigators` with all of them, or the lead passes to someone the card is about to defeat. A deferred exit returns `Done`, meaning queued. After the deferral, a `state()` read or an exit that returns a value (`take_encounter_top`, `discard_from_play`, ...) is `Rejected`, because the board it would show isn't settled yet: read what you need before the first exit that defers.

**Why:** each exit owns a rule a hand-rolled write gets wrong. A card leaving play goes where its **owner** says, with its attachments, and emits one event: Crypt Chill 01167 routed its discarded asset by **controller**, so a Parleyed Lita Chantler 01117 landed in the investigator's discard instead of leaving the game, as her ruling requires (#918). Doom is not placed on an empty agenda deck: They're Getting Out 01107 wrote `agenda_doom` itself and skipped that guard while the rule was only a convention (#1008). And a card with uses is discarded the moment they run out, wherever they were spent from (#353).

### Never hand-edit `cards.rs`, `traits.rs`, `reprints.rs`, `taboo.rs` or `ingestion-notes.txt` in `crates/cards/src/generated/`

They are pipeline output. A line leaves the notes when the pipeline learns to carry the fact, never by deleting it. Change the impl, or the snapshot and `PACK_FILES`, then re-run `cargo run -p card-data-pipeline` — see [`architecture.md`](architecture.md) → Card-data pipeline.

**Why:** the next pipeline run reverts the edit, so the drift check (`crates/card-data-pipeline/src/tests.rs`) fails `cargo test` on any difference between the checked-in files and what the pinned snapshot generates.

### Implementing a card implements every taboo version of its text

Look the card up in `crates/cards/src/generated/taboo.rs` before starting. Each version listed there gets a module of its own in the same PR, named for the end of its code (`elusive_t4` is `01050-t4`), with its own `CODE`, `CARD` and native tags. The two share code through the printed card's module, as `elusive_t4` and `dr_milan_christopher_t1` do. The version's module quotes the printed text and the list's words, both verbatim, and says how it reads the one onto the other wherever the list leaves that open. A version is a card like any other, so its tests play it. [ADR 0028](../adr/0028-a-taboo-version-is-its-own-card.md) says why a version is its own card.

`every_taboo_version_of_a_playable_card_is_playable` (`crates/cards/src/lib.rs`) fails for a version left out.

**Why:** a deck on a taboo list is seated with the versions, so a missing one can't be played: the deck imports, because its decklist holds the printed code, and then Start refuses it. Playing the printed card instead breaks the rule the player opted into: *"if an investigator chooses to do so, they must do so in full"* (`data/official-faq/The_List_of_Taboos.md`).

### Never silently approximate a card

When a card can't be honestly expressed in the current DSL, there are two acceptable moves: ship the parts the DSL *can* express and document the gap in a `# Module gap` section in the card's module, or leave the card unimplemented and note the dependency. File the missing primitive as a follow-up issue either way.

Approximating is the one thing that isn't allowed. The playability gate would then hand a player a card the simulator resolves incorrectly — a wrong answer presented as a right one.

**Why:** caught twice in Phase 2. Holy Rosary's `sanity: 2` was read as +2 max sanity when it is horror-soak capacity, and Magnifying Glass's "+1 [intellect] while investigating" was flattened to a permanent +1 intellect, which over-applies to every other intellect test. Both were caught by the user, not by tooling.

### Verify card data against the snapshot before implementing

Before writing a card impl — or a card issue's body — confirm the card's code, name, and text against `data/arkhamdb-snapshot/pack/`. When the plan, the issue, or your recollection disagrees with the snapshot, **the snapshot wins**.

**Why:** during Phase-2 issue creation, 4 of 5 planned card codes were wrong — 01054 was Leo De Luca rather than Holy Rosary, 01045 was Burglary rather than Hyperawareness, 01039 was Deduction rather than Working a Hunch. Each would have produced a confidently-implemented wrong card. A single grep catches all of them.

### Emit a timing point in tail position; put post-emit work on a frame

`queue_event` (and `queue_forced_triggers` beneath it) **queues** an ability — it pushes a continuation frame — and returns. It does not resolve anything; the contract is stated once, on `queue_event`'s doc (`crates/game-core/src/engine/dispatch/emit.rs`). Any work a handler does after the emit is pushed **above** the abilities it just queued and therefore runs **first**.

So a call site with post-emit work arms its own resume point *before* emitting, and emits as the last thing it does: re-park a phase anchor at a new resume (`enemy_phase_end`, `upkeep_phase_end`), flag the frame it is already riding (`end_turn`'s `InvestigatorTurn { ending: true }`), or push a dedicated frame for the tail (`move::perform`'s `MoveEnter`). Nothing checked after the emit is a substitute for any of that: the ability sits unresolved on the stack, and `queue_event` returns nothing to inspect. `queue_forced_triggers`' `Done` means queued too, so `debug_assert!(matches!(out, Done))` passes while the ability has not run.

**Arming before emitting binds only an old-convention driver**, one that finds its frame on top of the stack. A driver that takes its frame owned through `step_owned` returns `Step::Keep(frame)`, and the step function puts the frame back beneath whatever the driver pushed, so its cursor may move before or after the emit with the same result. Which drivers are owned is in `docs/adr/0025-a-driver-owns-its-frame-while-it-runs.md`. This paragraph is transitional: once the last driver ADR 0025 lists as blocked takes its frame owned, its old-convention clause goes and it keeps only what it says of an owned driver.

A debug assertion on `ContinuationStack::push` backstops the class: pushing a phase anchor while a queued ability frame is on the stack panics at the push. See `docs/adr/0003-emitting-a-timing-point-queues-abilities.md`, and **Queued ability** in `GLOSSARY.md`.

**Why:** four call sites believed the emit resolved, and each carried a comment asserting a loud guard that had not existed since the effect-frame migration. The worst pushed the Upkeep phase anchor over agenda 01107's forced Ghoul movement, stranding it at the bottom of the stack — that ability never fired in a real game of The Gathering (#569).

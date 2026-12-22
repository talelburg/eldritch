# Coding standards

What this repo expects of the code itself. The `code-review` skill's **Standards** axis reads this file and the two it indexes; so should anything else asking "how is code written here?"

The rules are in three files, each short enough for one `cat` to return whole. Code that touches what a file covers is held to it, and for almost every rule only review catches a miss:

| File | Covers |
|---|---|
| this one | every Rust change: faults and stubs, comments and citations, imports, enums |
| [`standards-testing.md`](standards-testing.md) | any test: which layer it belongs to, how it stages a board and drives the engine |
| [`standards-engine.md`](standards-engine.md) | `crates/cards`, `crates/card-dsl`, `crates/game-core` and scenario modules: timing cells, DSL primitives, natives, card data |

Standards live in exactly one place each. A few have a home elsewhere — this file points at those rather than restating them, because a standard copied twice is a standard that drifts. Everything else is defined in one of the three.

## Documented elsewhere

| Standard | Where |
|---|---|
| Validate-first / mutate-second handler contract, and the `apply_via` rollback that backstops it | [`architecture.md`](architecture.md) → Event-sourced state |
| Card text and rules citation policy (read the vendored text locally, always read the FAQ, never fetch; a quoted ruling carries its `https://arkhamdb.com/card/<code>` URL, which PR #954's review caught missing from the Mind over Matter ruling quoted in `skill_test.rs` and ADR 0015) | `CLAUDE.md` → Cite card text and rules from the vendored sources |
| Running local checks with CI's exact strict flags | `CLAUDE.md` → Commands |
| Domain vocabulary — use the glossary's words in names and test titles | `GLOSSARY.md` |
| How the docs are written, not the code — the file to read before adding a rule to `CLAUDE.md` or writing an ADR, since both have a bar this file does not state | [`docs/agents/writing.md`](writing.md) |

## Defined here

### Stub deferred functionality with a TODO that names the issue

When a variant, handler, or effect can't be implemented yet because the supporting infrastructure doesn't exist, return `EngineOutcome::Rejected` (or the analogous rejection). **The reason names what is missing, in plain words, with no issue number** — *"a designated Move is not implemented: …"*, *"… carries a usage limit, which is not supported yet …"*. **The issue goes in a comment beside the rejection**, in the form `TODO(#NN): <variant> needs <thing> (lands with #MM)`. Where several variants share a blocker, share a small helper rather than copy-pasting the prose.

A `todo!()` panic and a silent no-op are both wrong: the first crashes on a path the engine should reject cleanly, the second pretends the feature works. Which faults panic instead is [One fault posture](#one-fault-posture-client-input-a-content-fault-an-engine-invariant) below.

**Why:** each new piece of infrastructure depends on later infrastructure, so the gaps are numerous and long-lived. A loud rejection keeps every gap visible, and the `TODO(#NN)` beside it keeps it greppable. The issue number stays out of the reason because a reason reaches the player: an engine rejection is shown in the status bar as `Refusal::Engine(reason)`, and eight reasons once showed players text like `TODO(#1031): ActivateAbility: …'s … on an [action] ability needs …`.

### One fault posture: client input, a content fault, an engine invariant

Every fault a handler meets is one of three, and each has one answer.

1. **Client input** — an unknown id, an option the prompt doesn't offer, an action that isn't legal now → `EngineOutcome::Rejected`. The client is untrusted, so nothing it sends may panic the engine.
2. **A content fault** — card data or a registry the engine can't act on, that no test can rule out ahead of time → `Rejected`, **never swallowed into a default answer**. An `unwrap_or(false)` or `unwrap_or(0)` over such a fault presents a wrong answer as a right one, which is [Never silently approximate a card](standards-engine.md#never-silently-approximate-a-card) in the engine.
3. **An engine invariant**, including a content guarantee a test proves ahead of time → `unreachable!` or `expect`, worded `"<fn>: <invariant>"`: *"apply_follow_up_step: the SkillTest frame must exist"*. A content guarantee names the test that proves it. An unregistered `Condition::Native` tag is the model: the cards crate's `every_referenced_native_tag_resolves_in_its_own_namespace` proves every corpus tag is registered, so `eval_condition` panics on one, naming the tag and that test.

A condition that simply doesn't hold is none of these. `Condition::SkillTestKind` with no skill test in flight is `false`, not a fault: *"during a Fight test"* doesn't hold when no test is happening.

The posture applies to code as it is written or touched. Existing panic sites are not swept to the new wording.

**Why:** with nothing written down, each call site picked a posture by copying its neighbour. `eval_condition` returned `Result<bool, String>` for two causes, and its callers handled them three ways: `Effect::If` rejected, the eligibility gate did `debug_assert!(false)` and then refused, and the constant-ability sweep turned the error into `false`. `eval_int_expr` carried the same `Result` only to pass it on, so its six callers each grew an error arm or an `unwrap_or` default for an error none of them could act on.

### Prefer no example to a wrong one

When citing a card by name to illustrate a pattern — in a comment, doc, issue, or PR body — verify it first, per the citation policy above. If a quick check doesn't surface a card that genuinely exemplifies the pattern, write the generic description instead. "Card-derived investigate effects" beats naming a card that turns out not to do that.

Treat card citations in existing comments and docs as unverified until checked, particularly ones an agent wrote.

**Why:** a confabulated "Magnifying Glass's *Action: Investigate*" reached both a memory file and a code comment before being caught. Wrong examples are worse than absent ones — they propagate into reviewers' mental models and become facts the project has to unlearn.

### Escape an icon inside a card quote; backtick it in prose

**Inside a verbatim card quote, an icon is escaped:** `*"\[reaction\] After you defeat an enemy: …"*` (Roland Banks 01001). **In prose outside a quote, it is backticked:** `` `[reaction]` ``. Inside a ```` ```text ```` block it is written as printed, because a code block links nothing. Clippy's `doc_markdown` would read an escaped `elder_sign`, `elder_thing`, `auto_fail` or `per_investigator` as an identifier missing its backticks, so the root `clippy.toml` lists those four as valid words.

**Why:** rustdoc reads a bare `[reaction]` as an intra-doc link, and the `doc` job fails on it as a broken one: PRs #1129 and #1134 each lost a CI round to an unescaped icon. That failure fires only in a public library item's doc comment, which is how bare icons survived in test files and private items. The spelling is the same in every comment anyway, so the neighbour a new author copies is always the right one, and the escape keeps a quote reading as the printed sentence rather than a code span inside it. #1148 found 52 backticked and 65 bare icons inside quotes, against 159 escaped, and converted them, so every icon inside a quote in `crates/` is now escaped.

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

The rule covers comments, not strings. A rejection reason's `TODO(#N)` sits in a comment beside it rather than in the string, per [Stub deferred functionality](#stub-deferred-functionality-with-a-todo-that-names-the-issue).

**Why:** an agent editing a file reads its comments as the truth about the code beside them. At main 86332221, the evaluator's header said it implemented three `Effect` variants and rejected the rest, when `step_leaf` had an arm for all 37. The DSL's `Trigger::OnEvent` doc said the engine ignored `OnEvent` abilities, which 35 cards use. `EngineOutcome::Done` was documented as "the action resolved fully", where the contract is that the game is over. Comments under `crates/` carried 2,220 issue references in neither form, and 106 of them pointed at an open issue, so a number told the reader nothing about whether its work was done. The two forms are syntactic so that a scan can check them offline; only "the TODO's issue is open" needs `gh`.

### A rules citation names the vendored file, never a page

A comment that cites a rule names the file under `data/rules-reference/rules/` that holds the clause. For a glossary entry that is the bare `glossary/<Entry>.md`, as in `glossary/Enemy_Engagement.md`. For a section it is the file's name, as in `Appendix_II_Timing_and_Gameplay.md`. A citation never names a page of the printed Rules Reference, so `RR p.7` is not a citation. A citation that spells out the full `data/rules-reference/rules/glossary/…` path is not wrong and is left as it is.

**No new page citation is added, and an existing one is converted when a PR touches the rule it cites.** There is no sweep, so a page citation in code the diff doesn't touch stays until its rule is touched. What to read before citing and how to quote it is `CLAUDE.md` → Cite card text and rules.

**Why:** the vendored rules reference is one file per entry, and no file says which printed page its entry came from. A reader holding `RR p.7` has no way from the page to the clause short of the PDF the repo keeps only as provenance. #1554 counted about 294 page citations under `crates/`, 31 of them `RR p.7`, against about 652 that name an entry file. A new author copies the citation in the code beside them, and until this rule nothing written down said which of the two forms to copy. Converting a page citation when its rule is touched, and adding none, means the count only falls.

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

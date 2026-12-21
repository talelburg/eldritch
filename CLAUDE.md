# CLAUDE.md

Guidance for Claude Code (claude.ai/code) working in this repository. This file is the index plus the rules you would break before knowing to look them up; everything else is one hop away and each pointer below says what you'd get wrong by not taking it.

## Workflow

Work runs on the `mattpocock-skills` suite. `/ask-matt` maps the flows when it's unclear which applies. Pure questions and trivial one-liners skip all of this — use judgment.

**The flow entry points are the user's to start.** A suite skill missing from your available-skills listing is user-invocation-only — ask the user to run it and wait ([ADR 0001](docs/adr/0001-workflow-runs-on-mattpocock-skills.md) for why the boundary sits there). The skills that *are* listed should be **actually invoked** via the Skill tool, since a skill you follow from memory is a skill you follow approximately.

**Planning a phase.** Pick the entry point by how much fog the phase has, gauged by its own **Open questions** section: `/wayfinder` when the route to the destination isn't visible yet (architectural questions unresolved), `/grill-with-docs` when it is and only ordering and scope are open. Wayfinder is slow and dense — never reach for it for a well-scoped feature.

**Running `/implement-spec`.** Read [`docs/agents/implement-spec.md`](docs/agents/implement-spec.md) before the first dispatch. It explains how to finish exploring and put every open question to the user before dispatching any implementer, so none surfaces after the user has left. It also gives the merge recipe that keeps mergers from moving the integration branch under your checkout. The upstream skill does neither.

**Writing a spec or tickets.** Read [`docs/agents/to-spec.md`](docs/agents/to-spec.md) before `/to-spec` or `/to-tickets` publishes. It says which claims about current code to grep before they go out: counts, "unchanged", "passes without edits", whether each acceptance criterion can be reached, and whether each ticket's test can pass where the ticket order puts it. A claim a grep would have refuted comes back as a gate when `/implement-spec` starts, after the user has approved the breakdown it rests on.

**Gates.** Two kinds of interruption, treated differently. **Permission questions** — "want me to push?", "shall I open the PR?" — are already answered: branching, the local gauntlet, pushing, and `gh pr create --draft` proceed uninterrupted. The two exceptions are `gh pr ready` after a pre-ready review, which waits for the user to approve the surfaced review (step 3), and merging (step 6). **Decision questions** are the gates, and they belong *during* the work rather than after it. Stop and put the decision to the user when:

1. **A seam is unconfirmed.** No test is written at a seam the user hasn't agreed to (the `tdd` skill's rule).
2. **A card's text or a rules question is ambiguous** — the sources disagree, or a ruling doesn't settle the case.
3. **Code contradicts a phase doc or an ADR.** Surface it rather than silently overriding (`docs/agents/domain.md`).
4. **A ticket turns out to be a different size or shape than specified** — that invalidates a breakdown the user already approved. This applies once tickets are approved. During a grill there is no breakdown yet: a size finding is a note for `/to-tickets`, not a question.

Every gate arrives as **options with a recommendation**, never an open question. **It opens on the concrete card or test it affects**, and the abstraction comes after. **A recommendation that rests on a rules reading quotes the clause**, or names the ADR that settled it. #1148 counted at least six gates the user couldn't follow until they were re-explained from a concrete case, and five requests for the rules behind a recommendation. One recommended option turned out wrong once the rules were read. Stopping to ask something you could have looked up in the snapshot or the rules reference is a bug in the gate, not diligence.

Not every judgement call is a gate. Where a rule is already **pre-decided** — the DSL-primitive threshold in `docs/agents/standards.md`, the missing-card-source rule under the citation mandate below — apply the rule rather than asking.

## Commands

CI runs seven jobs (`fmt`, `clippy`, `test`, `doc`, `wasm-build`, `wasm-test`, `wasm-clippy`), all warnings-as-errors. **Before `gh pr ready`, run `scripts/ci-local.sh`** — it diffs against `origin/main` and runs the subset of those seven the change can plausibly break, using CI's exact invocations and strict flags. `wasm-build` is **CI-only by default**: it is the slowest job to run locally and the least likely to fail unpredictably, so push to the PR to run it. `wasm-test` runs locally whenever the diff implicates it, engine-crate diffs included. **Branch protection on `main` requires exactly these seven, strict, so adding a `ci` job means adding it to branch protection too**: Dependabot's `gh pr merge --auto` waits for that list and nothing else, and would merge without the new job.

```sh
scripts/ci-local.sh              # the jobs this diff implicates
scripts/ci-local.sh --list       # print the plan, run nothing
scripts/ci-local.sh --all        # force the full seven-job gauntlet, CI-only jobs included
scripts/ci-local.sh --base <ref> # diff against <ref> instead of origin/main
scripts/ci-local.sh --only doc,test --fail-fast  # re-run just the jobs that failed
scripts/watch-ci.sh <PR#>        # wait for the PR's ci run and report each job
```

**The main session runs both scripts with `run_in_background`** and waits for the completion notification. **A subagent runs `ci-local.sh` in the foreground, with the Bash `timeout` at `600000`, and its exit status is the verdict.** In a subagent, a background command ends the turn. The loops written to wait it out polled for a word the script never prints, hit the 600 s limit, and once ran for about 20 hours, and each wait cost the orchestrator a filler turn (#1148 counted about 150 loops and 240 such turns). If a foreground run hits the timeout, rerun the jobs it didn't reach with `--only`. Only one run does its jobs at a time across all worktrees, so a run that is queued behind another spends its timeout waiting. If it timed out before printing its first `==> <job>` line, it reached no jobs and should be rerun whole. Off a terminal, `ci-local.sh` prints only each job's status and a failing job's errors, and writes full logs to `target/ci-local/logs/<job>.log`. Its last line starts `passed…` or `failed: <jobs> …`, so one run is enough. `watch-ci.sh` exists because `gh pr checks --watch` started straight after a push returns on the Dependabot `auto-merge` check before `ci` has registered.

The posture: **local catches what the diff predicts; pushed CI is the source of truth.** Reach for `--all` when the diff is unusual enough that the mapping's assumptions may not hold — a merge with a long-lived branch, or anything whose blast radius you can't picture. A change to `.github/workflows/`, `.cargo/`, or `rust-toolchain.toml` forces the full gauntlet on its own, since those invalidate the mapping wholesale.

Ways a local pass of the wasm jobs is weaker than a CI pass, all reported at the end of a run rather than left implicit: CI pins `trunk@0.21.14` and `wasm-pack@0.15.0` while the script takes them from `$PATH`, so any run that includes `wasm-test` (and, under `--all`, `wasm-build`) is only as good as your installed versions. If `trunk` is missing entirely, `wasm-build` falls back to a debug `cargo build` and is flagged as degraded. If `wasm-pack` or `firefox` is missing, `wasm-test` runs nothing and is flagged degraded the same way, and so is a geckodriver that fails to start (the snap build's *driver failed to bind port during startup*): its tests compiled, but none ran.

Don't skip the script and run `cargo test` by hand: it passes even when `doc`/`clippy` fail in CI, and the host `clippy` job never sees `#[cfg(target_arch = "wasm32")]` code (only `wasm-clippy` does). The scoping rule is written against the reverse-dependency closure rather than the touched paths, because `web` sits downstream of `game-core`, `protocol`, `cards`, and `scenarios` — see the header comment in `scripts/ci-local.sh`, which is where that mapping is maintained.

The underlying invocations, if you need to run one directly:

```sh
# Match CI's strict flags. The script also sets CARGO_PROFILE_DEV_DEBUG=0 (as CI does)
# and CARGO_TARGET_DIR=target/ci-local, so its RUSTFLAGS don't invalidate the dev build cache.
# CI passes --locked to every cargo invocation but fmt's, which rejects it.
RUSTFLAGS="-D warnings"     cargo test --locked --all --all-features
                            cargo clippy --locked --all-targets --all-features -- -D warnings
                            cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings"  cargo doc --locked --workspace --no-deps --all-features
                            cargo build --locked -p web --target wasm32-unknown-unknown   # quick check; CI's wasm-build job actually runs `trunk build --release --locked` (release profile + asset pipeline — can fail where the debug cargo build passes)
                            wasm-pack test --headless --firefox crates/web --locked   # headless browser tests (6th CI job); args after the path go to cargo test
                            cargo clippy --locked -p web --all-targets --target wasm32-unknown-unknown --all-features -- -D warnings   # lints wasm-only code (7th CI job)

# Single test (binary name from `cargo test` output)
cargo test -p game-core <test_fn_name>
cargo test -p cards --test integration play_card::<test_fn_name>     # one module of crates/cards/tests/integration/

cargo run -p card-data-pipeline    # regenerate the corpus (only after bumping data/arkhamdb-snapshot)

# Dev loop (two terminals) — hot-reload on :3000, proxying to the server
cargo run -p server -- --dev-auth                    # API + WS on :8000, with the dev sign-in
cd crates/web && trunk serve                         # WASM + hot-reload on :3000
# then open http://localhost:3000 — proxy config is in crates/web/Trunk.toml
# Single-port alternative (no hot-reload; what production serves):
#   cd crates/web && trunk build  &&  cargo run -p server -- --dev-auth   # open :8000
```

## Architecture

**The crate layering is strict and one-directional: `card-dsl ← game-core ← cards ← scenarios`.** `game-core` is the kernel and never depends on `cards`, `scenarios`, or anything above it; the only cross-crate bridge is `game_core::card_registry`, a `CardRegistry` value of card records and metadata the host passes into every `apply` (with the scenario registry, as a `Registries` value). Reach the other way and you'll write code that compiles locally and inverts the layering the whole build is arranged around. Everything else about how the pieces fit — the registry, the event-sourced `Action → apply → ApplyResult` loop and its validate-first handler contract (backstopped by snapshot rollback on `Rejected`, so a late rejection never leaves half-applied state), the card-effect DSL, and the card-data pipeline — is in [`docs/agents/architecture.md`](docs/agents/architecture.md). Read it before touching the engine or adding a card; the rules an author follows while doing so are in [`docs/agents/standards.md`](docs/agents/standards.md).

## Cite card text and rules from the vendored sources

**The sources for card text and for rules are vendored in-repo. Read them locally — never fetch, and never paraphrase from memory.** A summarising fetch cannot be quoted verbatim: `WebFetch` converts a page to markdown and then answers a prompt against it with a small fast model, so what comes back is a summary, and a summarised rules clause is a wrong rules clause. Everything below assumes you open a file and read all of it.

**Whenever you reference or quote a card's text or effect — in code, comments, commit messages, PR descriptions, or chat — you MUST look it up first** (memory is unreliable; PR review has caught real divergences — renamed traits, off-by-one stats, dropped sub-clauses). Two files, both local:

- **Printed text and metadata: the pinned snapshot, `data/arkhamdb-snapshot/pack/*/`.** It is what the build compiles from, so it is authoritative for corpus membership and pipeline-ingested metadata alike.
- **Rulings: `data/arkhamdb-faq/<pack>/<code>.md`. ALWAYS read these too, not just the printed text** — rulings are load-bearing and routinely *not* derivable from the text alone (e.g. Mind over Matter 01036: substituting makes it an Intellect *test*, so intellect icons/bonuses apply, and the choice is made before the test begins). **A card with no file has no rulings** — `data/arkhamdb-faq/no-rulings.txt` records that explicitly, so absence is an answer rather than a gap. Cite a ruling as `https://arkhamdb.com/card/<code>`, the page it came from.

Copy text verbatim where it appears in a quote.

**The publisher's own FAQ document is vendored too: `data/official-faq/`.** Read `data/rules-reference/rules/` first — it is indexed per entry, and it already contains the FAQ's complete numbered rules sections, so it answers most procedural questions on its own. Go to the Official FAQ when it doesn't, and in particular to `data/official-faq/Frequently_Asked_Questions.md`: its 145 Q&A pairs appear in **no other vendored source**, and a rule that is "missing" from the rules reference is very often answered there. #672 was filed because that lookup had nowhere to go. **The Official FAQ wins on conflict** — *"the text of this document takes precedence"* over the Rules Reference — and **absence there is a real answer**, not a gap: if neither source has it, say so rather than reconstructing it. `data/official-faq/README.md` indexes every section and every question.

**The campaign guides are vendored too: `data/campaign-guides/<campaign>/`.** They are the source for scenario setup, resolutions, what a resolution records in the campaign log, and the chaos bags. Each campaign's `README.md` indexes every file and section. **Read the markdown, never the PDF beside it**: a plain extraction interleaves its two columns with the "DO NOT READ" boxes beside them, and its chaos-token icons come out as unnamed codepoints. The 2026-12-14 architecture review couldn't read which token The Devourer Below adds for this reason (#1575). A line marked *[Transcriber: …]* describes a printed image and is not the guide's words. **The Official FAQ's *Campaign Guide Errata* (`data/official-faq/Notes_and_Errata.md`) wins on conflict, and an absent entry is an answer**: the guide then stands as printed.

**The 2016 Learn to Play's starter decklists are vendored in `data/learn-to-play/`**, transcribed verbatim in `starter_decks.md`. They are the source The Gathering walks' hand-built decks cite; the book's rules are not a source.

When implementing or citing **rules behavior** — ability timing, trigger windows, framework events, skill-test resolution, action structure, anything procedural — verify before asserting; don't trust memory. **Read `data/rules-reference/rules/`**, ArkhamDB's rules reference ingested verbatim: the printed Rules Reference plus the rules added by deluxe expansions and by the official FAQ, one small file per section and per glossary entry, indexed by [`data/rules-reference/rules/README.md`](data/rules-reference/rules/README.md). Filenames are ArkhamDB anchor ids, so an old reference to `#Skill_Test_Timing` names its own file. Read the whole entry — every file is small enough to. Quote the load-bearing clause verbatim in PR descriptions and engine doc-comments where the rule shapes behavior; elision is fine for decorative surrounding clauses, but never substitute words. Lower-tier mirrors (Rulepop, fan wikis) lag and sometimes disagree — avoid them, and see **Rules text** in `GLOSSARY.md` for why the *rules reference* PDF is provenance only. (The official FAQ PDF under `data/official-faq/` is a different case — it is the current edition, and the markdown beside it is converted from it.) When the user asks for a rules-based judgment call, the citation belongs in the answer.

**If the answer genuinely isn't in the vendored text, stop and say so.** Don't fetch it, and don't reconstruct it. A real gap means the data is stale or the question was misunderstood, and both want the maintainer's attention — a network fetch papers over exactly the problem the vendoring solves. Provenance and refresh procedures: [`data/rules-reference/SOURCE.md`](data/rules-reference/SOURCE.md), [`data/arkhamdb-faq/SOURCE.md`](data/arkhamdb-faq/SOURCE.md) and [`data/official-faq/SOURCE.md`](data/official-faq/SOURCE.md).

## Phase plan, milestones, and PR procedure

Work is tracked against GitHub milestones (`phase-0-foundations` → `phase-10-dunwich-and-iteration`). Each phase has a plan doc at **`docs/phases/phase-N-<slug>.md`** (ordered work, status, open questions) — read the relevant one when picking up an issue; `docs/phases/README.md` indexes the arc and unmilestoned work. Design decisions live in `docs/adr/`, not in the phase docs. PRs squash-merge; commit subjects follow `scope: description` (e.g. `engine: registries passed per apply`); the body's `Closes #NN` line auto-closes the issue. **Every PR closes at least one issue** — file it first, including for infrastructure and bootstrap work, so the tracker stays a trustworthy record of what's been done.

Follow this order for every non-trivial PR — skipping steps has cost real iterations. The **gates** under Workflow interrupt this order wherever they fire: resolve the gate, then resume.

1. **Open a draft PR before the work.** Branch `<scope>/<short-slug>` (`<scope>` matches the commit scope; slug is a 2–4-word hyphenated descriptor, e.g. `engine/play-card`), one branch per issue. Make an empty `<scope>: start #NN` commit, push, and `gh pr create --draft` with a placeholder body and `Closes #NN` — GitHub won't open a PR for a branch with no commits beyond `main`, and the squash-merge drops the empty one. Pass the placeholder inline with `--body`, so no body file exists yet when the real body is written; `docs/agents/issue-tracker.md` → Create says how a stale body file got published three times. The PR # exists from here on.
2. **Commit and push as you go.** Commit body explains the *why* and ends with `Closes #NN.` Every push runs the full CI on the draft, which is how the CI-only `wasm-build` job gets run. **A phase-doc edit lands with the code it describes**, not in a separate final commit; what it may contain — and the three-part test a load-bearing choice must pass to become an ADR instead — is specified by [`docs/phases/README.md`](docs/phases/README.md), "Maintaining these docs". Above all, **no PR retro**: how the PR went belongs in its description, never in the phase doc.
3. **Review.** Code review for routine PRs happens **before `gh pr ready`** — `/implement` closes out by running `code-review` — so skip the post-ready `review-agent` then. Reserve a post-ready review for: PRs prepared without a pre-ready review, an explicit request for a second look, or escalation skills (`/security-review` for sensitive areas, `/ultrareview` at milestone exits) — all user-triggered.

   Whenever a review reports back — pre-ready, post-ready, or an escalation — **surface its findings to the user in full, in the reviewer's own severity buckets**, alongside which you actioned or will action and which you skipped, with your reasoning where it differs. Fixes may land before the user sees this, but for a pre-ready review the user **approves the review and those decisions before `gh pr ready`**. A finding the user would rather see fixed, or a kept deviation from the spec, is cheapest to settle while the PR is still a draft. A finding you disagree with is still signal for the merge decision, and the file:line citations and rationale are what the user reads a review for; a condensed verdict throws away both. Even a clean approval gets its reasoning surfaced. **A finding against a type or shape the spec chose is weighed on its merits like any other.** The spec printing a type is not a ruling on it: PR #1080 skipped a Primitive Obsession flag on `exhausted: Option<bool>` with *"Skip. The spec prints that exact type."*, and the user's own review raised it again.
4. **Run `scripts/ci-local.sh`, describe, then mark ready.** Run the script once the review fixes are in (see Commands, which says why `cargo test` alone isn't enough — the `doc` job in particular has caught broken intra-doc links local runs miss). Write the body with the `pr` skill and set it with `gh pr edit --body-file`, keeping the `Closes #NN` line. Once the user has approved the review (step 3), run `gh pr ready`: a ready PR is reviewed, approved, locally green, and described.
5. **Watch CI** with `scripts/watch-ci.sh <PR#>` in the background, and **fix failures with follow-up commits to the same branch** — don't amend/force-push unless asked.
6. **Merge only after explicit user approval**, via `gh pr merge <PR#> --squash --delete-branch`. Confirm the issue auto-closed and `git pull` on `main`.

## Agent skills

**Every dispatch prompt for a write-capable subagent says the subagent does all the work itself and delegates to no subagent of its own.** The prompt is the only lever: the default `general-purpose` type carries the Agent tool, and the built-in types that exclude it (`Explore`, `Plan`) are read-only, so none can implement. Without the line, an implementer dispatch recursed roughly six levels deep in PR #460.

**A dispatch prompt for a worktree-isolated subagent also gives its shell rules.** Its working directory is already its worktree, so it never `cd`s, and it writes every path out literally rather than through a shell variable. It edits files with Edit/Write, or with a script written to a file and run as `python3 -I <script> <path>`. It runs one plain `git` command per call, and passes `gh` bodies with `--body-file`. The isolation guard refuses anything it can't verify stays inside the worktree ("too complex to verify"): heredocs, `$(...)`, `xargs`, `find -exec`, interpreters fed on stdin, chained `git … && git …`, `cd <own worktree>; …`, and `f=…; sed -n … $f`. Subagents have rediscovered this one refusal at a time: about 80 refusals across the #925, #938 and #962 runs, and 134 more in #1148's period, 65 of them a `cd` into the subagent's own worktree and about 25 a path passed through a variable.

**The dispatch prompt for a long-running subagent has it write its report to `/tmp/<run>/` before handing back.** That covers explorers, reviewers and survey walkers. A subagent's report otherwise lives only in its parent's context, so a reload or a usage limit loses it: both reviews of PR #1057 were redone after a reload, and five finished survey walkers' reports were lost in another session. `Explore` and `Plan` can't write files, so these subagents are dispatched as `general-purpose` and told to stay read-only in the repo.

- **`docs/agents/standards.md`** — how code is written here, and what `code-review`'s Standards axis reads. Nothing in it is compiler-checked, so a PR that skips it fails review rather than the build.
- **`docs/agents/writing.md`** — the house style for the docs an agent reads. Read it before **adding a rule to this file** (there is an admission bar, and the PR names which route the rule passes) or **writing an ADR** (this repo overrides the skill suite's `ADR-FORMAT.md` on size, and `writing.md` is the spec that wins).
- **[`GLOSSARY.md`](GLOSSARY.md)** — the domain glossary, plus `docs/adr/` for decisions. **Read it before naming a domain concept**, in code, tests, issue titles, or chat: every term in it has already caused a mistake in PR review, and it is the single home for them. Check `docs/adr/` before working in an area it touches. See `docs/agents/domain.md`.
- **[`docs/product-decisions.md`](docs/product-decisions.md)** — the standing product, legal, and hosting posture. Read it before proposing anything that changes what the project *is* to its players — its scope, how they get in, how decks arrive, or what it depends on from third parties.
- **`docs/agents/issue-tracker.md`** and **`docs/agents/triage-labels.md`** — GitHub Issues on `talelburg/eldritch` via the `gh` CLI, the repo's label taxonomy, and the five canonical triage roles. Guess a label string or a `gh` incantation and you'll file an issue the tracker's own queries don't find.

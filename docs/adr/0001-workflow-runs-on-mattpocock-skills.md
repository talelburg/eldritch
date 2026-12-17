# Workflow doctrine runs on the mattpocock-skills suite

The repo previously mandated the `superpowers` skills (brainstorm → TDD plan → task-by-task execution) in `CLAUDE.md`, and the plugin injected a session-start instruction reinforcing it. We replaced that with the `mattpocock-skills` suite, disabled the `superpowers` plugin, and moved the domain terminology that had accumulated in `CLAUDE.md` into a real glossary at `GLOSSARY.md`. The reason is that most of what `CLAUDE.md` carried was never workflow — it was domain vocabulary and verification discipline sharing a file with process instructions, and the suite gives each of those a proper home (`GLOSSARY.md`, `docs/adr/`, `docs/agents/`).

## Considered options

**Keeping `superpowers` enabled alongside the suite** was rejected because its plugin-provided `SessionStart` hook mandates invoking superpowers skills before responding — a standing instruction that would actively fight the new doctrine every session. Half-migrating was not available; the hook lives and dies with the plugin toggle.

**Deleting `docs/superpowers/`** (254 tracked plan and spec files) was rejected while phase 7 was the active phase, because phase docs 5, 6 and 7 cited the tree as working context. The archive was deleted once no living doc cited it. The few references that still need its content point at commit-pinned permalinks, and git keeps the rest.

**Retiring `docs/phases/`** was rejected because the suite has no analogue for the phase-level narrative — status, goal, what shipped, dependencies, done-criteria — or for the "read this before picking up an issue" entry point. The suite does cover the phase docs' other jobs, so their role narrowed instead: ordering lives in ticket blocking edges, and design decisions now become ADRs.

## Consequences

Four superpowers skills had no analogue and were consciously dropped: `verification-before-completion` (covered more strictly by the CI-gauntlet rule in `CLAUDE.md`), `finishing-a-development-branch` (covered by the PR procedure), `using-git-worktrees` and `dispatching-parallel-agents` (tool-level habits, not doctrine).

Every flow entry point in the suite — `grill-with-docs`, `to-spec`, `to-tickets`, `implement`, `wayfinder`, `triage` — is user-invocation-only. An agent cannot start one; it must ask. This is a deliberate shift of the agency boundary toward the user, replacing an earlier preference for running non-trivial issues straight through to an opened PR without pausing.

Closed phase docs are **stubs**: Status, Goal and What "done" looked like. Their "Decisions made" entries were not migrated into ADRs. What was still true moved to the code, a living doc or an ADR, and git keeps the rest. New decisions become ADRs.

*Folded: #922, #1568.*

# Phase 4 — Scenario plumbing

## Status

✅ Closed 2026-06-04. Milestone: [phase-4-scenario-plumbing](https://github.com/talelburg/eldritch/milestone/5).

## Goal

A synthetic toy scenario plays setup → resolution in tests, demonstrating that the engine drives all four phases through real scenario data — encounter deck draws, treachery + enemy resolution, hunter movement, doom progression, and act/agenda transitions.

## What "done" looked like

A synthetic toy scenario (1 location, 1 enemy, 1 act, 1 agenda, 1 synthetic treachery, 1 spawn-bearing enemy card) played setup through a resolution in `crates/scenarios/tests/`:

- The engine cycled Mythos → Investigation → Enemy → Upkeep → Mythos.
- Mythos drew from the encounter deck and resolved treacheries and spawned enemies, Surge included.
- Investigation let the investigator move, investigate, fight and evade, reusing the Phase-3 actions.
- In the Enemy phase engaged enemies attacked and hunters moved toward their prey.
- Upkeep readied, drew, gained a resource and bumped the round counter.
- Doom advanced the agenda each Mythos phase, and spending clues advanced the act. Reaching a terminal act or agenda's printed resolution point resolved the scenario, Won or Lost, once.
- Mid-scenario state serialized and replayed to an identical state.

The synthetic fixture and its two walks have since been deleted ([ADR 0016](../adr/0016-a-synthetic-fixture-models-a-primitive-never-a-printed-card.md)); a replay-determinism check runs on a real Gathering walk instead.

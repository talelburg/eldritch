# Phase 3 — Skill-test end-to-end

## Status

✅ Closed 2026-05-21. Milestone: [phase-3-skill-test-end-to-end](https://github.com/talelburg/eldritch/milestone/4).

## Goal

Full skill test sequence runs through the engine in tests — with real-card metadata + abilities end-to-end.

## What "done" looked like

Skill tests ran through the engine against real-card metadata and abilities, demonstrated by integration tests in `crates/cards/tests/`:

- Magnifying Glass 01030: *"You get +1 [intellect] while investigating."*
- Hyperawareness 01034: *"[fast] Spend 1 resource: You get +1 [intellect] for this skill test."*
- Deduction 01039, committed from hand: *"If this skill test is successful while investigating a location, discover 1 additional clue at that location."*
- Roland Banks 01001's reaction: *"[reaction] After you defeat an enemy: Discover 1 clue at your location. (Limit once per round.)"*

Study 01111 was planned for this phase and moved out of it.

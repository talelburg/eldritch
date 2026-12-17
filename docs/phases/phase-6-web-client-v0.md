# Phase 6 — Web client v0

## Status

✅ Closed 2026-06-09, with PR #210. Milestone: [phase-6-web-client-v0](https://github.com/talelburg/eldritch/milestone/7).

## Goal

The Phase-4 **synthetic toy scenario** plays solo in a browser:
Move / Investigate / PlayCard / EndTurn / Mulligan clickable, the
scenario runs to a resolution (Won via `AdvanceAct`, or Lost via
accumulating doom), and reconnecting mid-scenario restores the board.

## What "done" looked like

- The synthetic toy scenario loaded in the browser from `POST /games` +
  WebSocket connect.
- Move / Investigate / PlayCard / EndTurn / Mulligan were clickable; the
  scenario ran to a visible resolution (Won/Lost).
- Closing the tab and reopening picked up where the session left off
  (reconnect → `Hello` restored the board, including any in-flight
  `AwaitingInput`).
- Headless `wasm-bindgen-test` covered component render + click→submit
  wiring; the 6th CI job was green.

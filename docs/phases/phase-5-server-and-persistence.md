# Phase 5 — Server + persistence

## Status

✅ Closed 2026-06-07. Milestone: [phase-5-server-and-persistence](https://github.com/talelburg/eldritch/milestone/6).

## Goal

Engine on Axum + SQLite event log; reconnect works. **Headless** this
phase — proven with Rust WebSocket integration-test clients. The browser
client is Phase 6; auth + per-seat enforcement are Phase 8.

## What "done" looked like

- Two Rust WS clients connected to one running game and received identical event streams.
- Closing both clients, restarting the server, and reconnecting reproduced the exact state via action-log replay.
- A single client reconnecting mid-scenario received the in-flight `AwaitingInput` and could resolve it.

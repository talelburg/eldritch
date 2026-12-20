//! Eldritch rules engine.
//!
//! This crate is the heart of the simulator. It owns the game state, action
//! and event types, the apply loop, and the effect system. It has no I/O and
//! no async; everything here is pure and deterministic, so the same code
//! compiles to native (server) and `wasm32` (client).
//!
//! Outside tests, its collections are ordered ones (`BTreeMap`, `BTreeSet`,
//! `Vec`), never a std `HashMap` or `HashSet`: those iterate in an order seeded per process, so
//! code that iterated one would play out differently on the server, in the
//! client and on a replay. Randomness goes through [`rng::RngState`] alone.
//!
//! # Layout
//!
//! - [`state`] — pure data: [`GameState`](state::GameState) and the entities it contains.
//! - [`action`] — the [`Action`](action::Action) enum (the alphabet of the action log),
//!   which wraps a [`PlayerAction`](action::PlayerAction) (human input).
//! - [`creation`] — what a game is created from, which
//!   [`start_game`](engine::start_game) takes.
//! - [`event`] — the [`Event`](event::Event) enum (state-change records emitted by the
//!   engine as actions resolve).
//! - [`engine`] — the [`apply`](engine::apply) loop and
//!   [`EngineOutcome`](engine::EngineOutcome) terminal status.

// A `let _` discard of a `#[must_use]` value is how a refused or suspended step
// goes unnoticed, so in the kernel every such discard either
// goes or says why it is safe. Here rather than in the workspace lints: the
// pipeline's `let _ = writeln!(String, …)` discards are infallible.
#![warn(clippy::let_underscore_must_use)]

pub mod action;
pub mod card_registry;
pub mod creation;
pub mod engine;
pub mod event;
pub mod rng;
pub mod scenario;
pub mod state;

pub mod test_support;
mod wire;

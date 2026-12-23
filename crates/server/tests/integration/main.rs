//! The server's integration tests, built as one binary.
//!
//! Each file in this directory is a module of it, so `common`'s helpers are
//! checked for dead code once, against every test that could use them. A new
//! test file goes here, with its `mod` line below.

mod common;

mod accounts;
mod auth;
mod campaign;
mod closing_demo;
mod config;
mod connect_pool;
mod dev_campaign;
mod game_session;
mod github;
mod health;
mod lifecycle;
mod lobby;
mod migrations;
mod presence;
mod provider_sign_in;
mod registries;
mod replay_panic;
mod resume;
mod scenario_result;
mod setup_events;
mod setup_failure;
mod setup_fingerprint;
mod static_files;
mod stored_game;
mod ws;
mod your_games;

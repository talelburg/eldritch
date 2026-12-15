//! Eldritch web client library: Leptos CSR components, compiled to WASM.
//!
//! The binary (`main.rs`) is a thin entrypoint that mounts [`app::App`].
//! Components live here so integration tests in `tests/` can import them.

pub mod app;
pub mod assign_layout;
pub mod assigned_harm;
pub mod badge;
pub mod board;
pub mod card;
pub mod card_image;
pub mod card_modal;
pub mod choice_row;
pub mod composition;
pub mod controls;
pub mod decision;
pub mod delete_game;
pub mod drag;
pub mod drawn_card;
pub mod enemy_card;
pub mod event_log;
pub mod glyph;
pub mod interaction;
pub mod investigator_block;
pub mod map;
pub mod modified_stats;
pub mod more_menu;
pub mod names;
pub mod option_home;
pub mod pile;
pub mod popover;
pub mod prompt_layout;
pub mod registry;
pub mod scenario_row;
pub mod sign_in;
pub mod skill_line;
pub mod skill_test_ladder;
pub mod skill_test_numbers;
pub mod skill_test_panel;
pub mod socket_ending;
pub mod status_bar;
pub mod store;
pub mod turn_tracker;
pub mod url;

#[cfg(target_arch = "wasm32")]
pub mod transport;

#[cfg(target_arch = "wasm32")]
pub mod prompt_strip;

#[cfg(target_arch = "wasm32")]
pub mod board_menu;

#[cfg(target_arch = "wasm32")]
pub mod home;

#[cfg(target_arch = "wasm32")]
pub mod lobby;

#[cfg(target_arch = "wasm32")]
pub mod start_strip;

#[cfg(target_arch = "wasm32")]
pub mod toast;

#[cfg(target_arch = "wasm32")]
pub mod version_mismatch;

#[cfg(target_arch = "wasm32")]
pub mod unresumable;

#[cfg(test)]
mod test_table;

//! Eldritch web client library: Leptos CSR components, compiled to WASM.
//!
//! The binary (`main.rs`) is a thin entrypoint that mounts [`app::App`].
//! Components live here so integration tests in `tests/` can import them.

pub mod abandon;
pub mod app;
pub mod assign_layout;
pub mod assigned_harm;
pub mod badge;
pub mod board;
pub mod board_menu;
pub mod campaign_introduction;
pub mod campaign_log_drawer;
pub mod campaign_page;
pub mod card;
pub mod card_image;
pub mod card_modal;
pub mod choice_row;
pub mod chronicle;
pub mod composition;
pub mod confirm_dialog;
pub mod controls;
pub mod dates;
pub mod decision;
pub mod delete_campaign;
pub mod drag;
pub mod drawn_card;
pub mod enemy_card;
pub mod event_log;
pub mod glyph;
pub mod guide_text;
pub mod history;
pub mod interaction;
pub mod introduction_overlay;
pub mod investigator_block;
pub mod lobby;
pub mod map;
pub mod modified_stats;
pub mod more_menu;
pub mod names;
pub mod offer_panel;
pub mod option_home;
pub mod pile;
pub mod popover;
pub mod prompt_layout;
pub mod prompt_strip;
pub mod registry;
pub mod resolution_overlay;
pub mod scenario_row;
pub mod sender;
pub mod sign_in;
pub mod skill_line;
pub mod skill_test_ladder;
pub mod skill_test_numbers;
pub mod skill_test_panel;
pub mod socket_ending;
pub mod start_strip;
pub mod status_bar;
pub mod store;
pub mod taboo_lists;
pub mod turn_tracker;
pub mod unresumable_summary;
pub mod update_dialog;
pub mod url;

#[cfg(target_arch = "wasm32")]
pub mod transport;

#[cfg(target_arch = "wasm32")]
pub mod home;

#[cfg(target_arch = "wasm32")]
pub mod toast;

#[cfg(target_arch = "wasm32")]
pub mod version_mismatch;

#[cfg(target_arch = "wasm32")]
pub mod unresumable;

#[cfg(test)]
mod test_recorder;
#[cfg(test)]
mod test_table;

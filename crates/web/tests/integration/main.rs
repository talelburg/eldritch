//! The web crate's integration tests, as one test binary.
//!
//! Each file in this directory is a module of this root. Its own
//! `#![cfg(target_arch = …)]` line decides where it runs: the files gated
//! `not(target_arch = "wasm32")` build into the native binary that
//! `cargo test` runs, and the files gated `target_arch = "wasm32"` build into
//! the wasm binary that `wasm-pack test` runs in one headless-browser page.
//!
//! The browser tests share that page, so a test asserts only on the root it
//! mounted, never on the whole document. A board leaves the page when its test
//! drops the handle (`common::BoardHandle`); anything else a test mounts stays.
//! Don't empty `<body>` to reset the page instead: that deletes the `#output`
//! element `wasm-bindgen-test` reports results through, so the runner can't
//! tell that the tests ran.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

mod abandon;
mod act_agenda_images;
mod amulet_menu;
mod assign_prompt;
mod assigned_harm;
mod board;
mod board_is_the_input_surface;
mod board_surfaces;
mod campaign_log_drawer;
mod campaign_page;
mod card;
mod card_at_location;
mod card_backs;
mod card_modal;
mod committed_cards;
#[cfg(target_arch = "wasm32")]
mod common;
mod context_menu;
mod decision_modal;
mod delete_campaign;
mod double_click;
mod drawn_card;
mod encounter_deck;
mod enemy_card;
mod entity_names;
mod event_log;
mod hand_images;
mod in_play_card;
mod in_play_images;
mod input_lockout;
mod introduction;
mod investigator_panel;
mod lobby;
mod location_card;
mod log_hides_hidden;
mod looked_at_face_down;
mod map;
mod map_images;
mod map_node_layout;
mod more_menu;
mod multi_select;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod panel_controls;
mod pile;
mod prompt_layout;
mod prompt_strip;
mod provisional_verdict;
mod rail_markers;
mod reassign;
mod registry_smoke;
mod resolution;
mod scavenging;
mod scenario_row;
mod scenario_row_layout;
mod search_face_down;
mod sign_in;
mod skill_test_ladder;
mod skill_test_numbers;
mod skill_test_panel;
mod skill_test_panel_layout;
mod skill_test_pictures;
mod skill_test_pill;
mod skill_test_result_across_batches;
mod smoke;
mod status_bar;
mod store;
mod taboo_words;
mod tabs;
mod tiles;
mod tracking_warnings;
mod turn_tracker;
mod unmounting;
mod unresumable;
mod version_mismatch;
mod your_games;

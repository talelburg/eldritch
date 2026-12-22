//! The scenarios crate's integration tests, built as one test binary.
//!
//! Each file in this directory is a module of the binary. A test that needs a
//! probe card builds a `MockRegistry` inside the test, as a value, so it is a
//! module here like any other.

mod act_clues_per_investigator;
mod common;
mod hand_built_decks;
mod helper_commits;
mod introductions;
mod issue_476_fast_window;
mod issue_482_advance;
mod resolution_texts;
mod st7_result_order;
mod test_registries;
mod the_gathering;
mod the_gathering_hand_built_decks;
mod the_gathering_playouts;
mod the_gathering_resolutions;
mod the_gathering_symbols;

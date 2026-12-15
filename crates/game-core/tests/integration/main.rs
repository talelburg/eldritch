//! game-core's integration tests that run on a real or hand-built registry,
//! built as one test binary.
//!
//! Each file in this directory is a module of the binary. A `MockRegistry` is a
//! value a test builds, so a test that builds one can be a module here too.

mod clue_allocation;
mod hunter_move_tie_break;
mod open_turn_builder;
mod player_order;
mod registries_per_apply;
mod resolution_module;
mod token_result;
mod turn_choice;
mod upkeep_cascade;
mod upkeep_hand_size;

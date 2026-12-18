// State types the test files share that the module itself does not import:
// `CardCode` here, the rest under `crate::state` below.
use card_dsl::card_data::CardCode;

use super::*;
use crate::state::{AbilityAddress, AbilitySource, Phase};

mod candidate_source;
mod fast_plays;
mod turn_window_advance;
mod withdraw_suppressed_candidates;

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::SkillTestKind;
use game_core::engine::{
    ChoiceOption, HarmAmount, InputRequest, OptionId, OptionTarget, PickCount, Responder,
};
use game_core::state::{
    CardInPlay, CardInstanceId, CommittedCard, CommittedIndex, Continuation, DeckIndex,
    DiscardIndex, EnemyId, GameState, GameStateBuilder, LocationId, Owner, SkillTestId, Verdict,
};
use game_core::test_support::{self, enemy, location};
use protocol::AccountId;

use crate::prompt_layout::{OpenTab, TabPick};
use crate::store::ClientState;
use crate::test_table::{
    daisy_drew_ancient_evils, seated_in_the_study, seen_at, seen_by, watching, AGNES, ALEX, DAISY,
    ROLAND, SAM, STUDY, TAL,
};

use super::*;

mod home;
mod strip;

/// A prompt asking Roland to pick one of `options`.
fn rolands_pick(prompt: &str, options: Vec<ChoiceOption>) -> InputRequest {
    InputRequest::pick_single(prompt, options).answered_by(Responder::Investigator(ROLAND))
}

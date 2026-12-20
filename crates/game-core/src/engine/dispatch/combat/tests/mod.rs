use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;

use super::*;
use crate::action::InputResponse;
use crate::engine::dispatch::combat::harm::place_damage;
use crate::engine::dispatch::emit::{ConditionResolution, TimingEvent};
use crate::engine::outcome::{EngineOutcome, HarmAmount, OptionId};
use crate::engine::{self, dispatch, Cx};
use crate::event::Event;
use crate::state::{
    Assignment, AttackLoopFrame, AttackLoopStage, Continuation, DamageSource, DealDamageFrame,
    DealDamageStep, EnemyAttackSource, EnemyId, EnemyResume, EnemyShare, GameStateBuilder,
    InvestigatorId, InvestigatorShare,
};
use crate::{assert_event, assert_no_event, test_support};

mod attack_loop;
mod damage_assignment;
mod deal_damage;
mod enemy_defeat;

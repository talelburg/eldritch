use card_dsl::dsl::{self, InvestigatorTarget};

use super::*;
use crate::action::InputResponse;
use crate::engine::modified_value::ModifiedQuantity;
use crate::engine::{dispatch, InputKind};
use crate::event::Event;
use crate::state::{
    GameStateBuilder, LastingEffect, LastingEffectKind, SkillSubstitution, SkillTestId,
};
use crate::test_support;

mod advance;
mod other;
mod substitution;

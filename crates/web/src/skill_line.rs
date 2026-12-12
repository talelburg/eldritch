//! A line of text with one skill's icon in it, as the skill-test panel and the
//! event log name the skill a test is of.

use card_dsl::card_data::SkillKind;
use leptos::prelude::*;

use crate::card;

/// Some text, a skill's icon, then more text: *"Roland Banks — "*, the combat
/// icon, *" 4 vs 3"*. Each side carries its own space beside the icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillLine {
    /// The text ahead of the icon, empty where the icon heads the line.
    pub before: String,
    /// The skill whose icon the line shows.
    pub skill: SkillKind,
    /// The text after the icon.
    pub after: String,
}

impl SkillLine {
    /// `before`, then `skill`'s icon, then `after`.
    #[must_use]
    pub fn new(before: impl Into<String>, skill: SkillKind, after: impl Into<String>) -> Self {
        Self {
            before: before.into(),
            skill,
            after: after.into(),
        }
    }
}

/// `line` with its skill as the coloured icon a card tile shows, which names
/// the skill in its title and its label. The text around it is drawn as it is.
pub fn view(line: SkillLine) -> impl IntoView {
    let SkillLine {
        before,
        skill,
        after,
    } = line;
    (before, card::skill_icon(skill), after)
}

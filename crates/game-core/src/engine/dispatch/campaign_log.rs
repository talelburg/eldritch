//! The engine's writes to the campaign log.
//!
//! Each announces itself, and only when it changed the log.

use crate::engine::Cx;
use crate::event::Event;
use crate::state::CampaignNote;

/// Record `note` in the campaign log and emit [`Event::CampaignNoteRecorded`].
/// Does nothing when it is already recorded. A card-local native reaches it as
/// [`NativeCx::record_note`](crate::engine::NativeCx::record_note).
pub(crate) fn record_note(cx: &mut Cx, note: CampaignNote) {
    if cx.state.campaign_record.log_mut().record(note.clone()) {
        cx.events.push(Event::CampaignNoteRecorded { note });
    }
}

/// Cross `note` out of the campaign log and emit
/// [`Event::CampaignNoteCrossedOut`]. Does nothing when it isn't recorded. A
/// card-local native reaches it as
/// [`NativeCx::cross_out_note`](crate::engine::NativeCx::cross_out_note).
pub(crate) fn cross_out_note(cx: &mut Cx, note: CampaignNote) {
    if cx.state.campaign_record.log_mut().cross_out(&note) {
        cx.events.push(Event::CampaignNoteCrossedOut { note });
    }
}

use super::*;
use crate::state::{DiscardPile, Zone};

/// The Study, where [`STUDY_ATTACHMENT`] sits.
const STUDY: LocationId = LocationId(3);
/// A location attachment, which a seat cannot place, so it carries one named
/// id.
const STUDY_ATTACHMENT: CardInstanceId = CardInstanceId(9);

/// "Discard this card", resolved by `INV` with `source` as "this card".
fn discard_from(source: CardInstanceId) -> (EvalContext, Effect) {
    (
        EvalContext::for_controller_with_source(INV, AbilitySource::InPlay(source)),
        Effect::DiscardSelf,
    )
}

#[test]
fn discard_self_removes_threat_area_instance_to_encounter_discard() {
    // An encounter card the unit registry does not know, so the seat files
    // it as the encounter deck's.
    let session = at_turn_menu(seat(1).threat_area(["01165"])).session();
    let (eval_ctx, effect) = discard_from(session.state().in_play(INV, "01165"));

    let session = session.resolve_in(eval_ctx, &effect);

    assert!(session.state().investigators[&INV].threat_area.is_empty());
    assert_eq!(
        session.state().encounter_discard,
        vec![CardCode::new("01165")]
    );
    assert_event!(
        session.events(),
        Event::CardDiscarded { from: Zone::ThreatArea, to: DiscardPile::Encounter, code } if code.as_str() == "01165"
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn discard_self_removes_location_attachment_to_encounter_discard() {
    let loc = location(STUDY).attachments([CardInPlay::enter_play(
        CardCode::new("01168"),
        STUDY_ATTACHMENT,
        Owner::EncounterDeck,
    )]);
    let (eval_ctx, effect) = discard_from(STUDY_ATTACHMENT);

    let session = at_turn_menu(seat(1))
        .with_location(loc)
        .session()
        .resolve_in(eval_ctx, &effect);

    assert!(session.state().locations[&STUDY].attachments.is_empty());
    assert_eq!(
        session.state().encounter_discard,
        vec![CardCode::new("01168")]
    );
    assert_event!(
        session.events(),
        Event::CardDiscarded { from: Zone::LocationAttachment, to: DiscardPile::Encounter, code } if code.as_str() == "01168"
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn discard_self_rejects_without_source() {
    let session = at_turn_menu(seat(1))
        .session()
        .resolve(INV, &Effect::DiscardSelf);

    session.expect_rejected();
    session.assert_at_turn_menu(INV);
}

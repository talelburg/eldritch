use super::*;

/// A two-agenda board with the given doom threshold on the current one, at
/// investigator 1's turn menu.
fn agenda_board(threshold: u8) -> GameStateBuilder {
    at_turn_menu(seat(1)).with_agenda_deck([agenda("ag1", threshold), agenda("ag2", 9)])
}

/// "Place `n` doom on the current agenda", which may advance it when
/// `may_advance` says the card prints that it can.
fn place(n: i8, may_advance: bool) -> Effect {
    Effect::PlaceDoomOnCurrentAgenda {
        count: IntExpr::Lit(n),
        may_advance,
    }
}

#[test]
fn place_doom_on_current_agenda_below_threshold_only_places() {
    let session = agenda_board(3).session().resolve(INV, &place(1, true));

    assert_eq!(session.state().agenda_doom(), 1);
    assert_eq!(
        session.state().agenda_index,
        0,
        "1 of 3 doom does not advance"
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn place_doom_on_current_agenda_advances_at_threshold() {
    // The test registry serves no reverse for the agenda, so its advance
    // drives straight through.
    let session = agenda_board(1).session().resolve(INV, &place(1, true));

    assert_eq!(
        session.state().agenda_index,
        1,
        "Ancient Evils 01166: `This effect can cause the current agenda to advance`"
    );
    assert_eq!(session.state().agenda_doom(), 0, "doom reset on advance");
    session.assert_at_turn_menu(INV);
}

/// The `may_advance: false` half — Silver Twilight Acolyte 01102's bare
/// *"Place 1 doom on the current agenda."*, which
/// `data/rules-reference/rules/glossary/Doom.md` leaves waiting for Mythos:
///
/// > Unless a card otherwise specifies that it can advance the agenda, this
/// > is the only time at which the agenda can advance.
///
/// So the doom lands and stays landed, even sitting on the threshold.
#[test]
fn place_doom_without_the_advance_clause_does_not_advance_at_threshold() {
    let session = agenda_board(1).session().resolve(INV, &place(1, false));

    assert_eq!(
        session.state().agenda_index,
        0,
        "no printed advance clause ⇒ the threshold check waits for Mythos 1.3"
    );
    assert_eq!(
        session.state().agenda_doom(),
        1,
        "the doom is placed, and stays"
    );
    session.assert_at_turn_menu(INV);
}

/// Offer of Power 01178's *"place 2 doom"* is one placement of two, so the
/// threshold is checked once, after both — the second doom is not placed on
/// an agenda the first already advanced past.
#[test]
fn place_doom_places_the_whole_count_before_checking_the_threshold() {
    let session = agenda_board(2).session().resolve(INV, &place(2, true));

    assert_eq!(
        session.state().agenda_index,
        1,
        "both doom landed, then it advanced"
    );
    assert_eq!(session.state().agenda_doom(), 0);
}

/// A computed count is read at resolution, not at declaration — the reason
/// the variant carries an [`IntExpr`] rather than a `u8`.
#[test]
fn place_doom_evaluates_a_computed_count() {
    let mut eval_ctx = EvalContext::for_controller(INV);
    eval_ctx.set_failed_by(3);

    let session = agenda_board(9).session().resolve_in(
        eval_ctx,
        &Effect::PlaceDoomOnCurrentAgenda {
            count: IntExpr::Count(Quantity::SkillTestFailedBy),
            may_advance: true,
        },
    );

    assert_eq!(session.state().agenda_doom(), 3);
}

/// The point of the variant over a card-local `Native` tag: it
/// nests. Saracenic Script 02240's act back places its doom as the last
/// step of a `Seq`; Offer of Power 01178 places 2 inside a `ChooseOne`
/// branch; Blood on the Altar 02195 places 1 under an `If`-on-failure.
#[test]
fn place_doom_composes_as_a_sub_effect() {
    let session = agenda_board(9)
        .session()
        .resolve(INV, &Effect::Seq(vec![place(1, true), place(2, true)]));

    assert_eq!(session.state().agenda_doom(), 3);
}

/// The `ChooseOne` and `If` halves of the nesting claim. `ChooseOne` with a
/// single branch auto-resolves, so this needs no input round-trip.
#[test]
fn place_doom_nests_in_choose_one_and_if() {
    let session = agenda_board(9)
        .session()
        .resolve(INV, &dsl::choose_one([("Place 1 doom", place(1, true))]));
    session.assert_at_turn_menu(INV);

    let session = session.resolve(
        INV,
        &Effect::If {
            // No `Condition::Always`; a tautology stands in.
            condition: Condition::Compare {
                quantity: Quantity::CluesAtControllerLocation,
                op: CmpOp::Ge,
                value: 0,
            },
            then: Box::new(place(1, true)),
            else_: None,
        },
    );
    session.assert_at_turn_menu(INV);

    assert_eq!(
        session.state().agenda_doom(),
        2,
        "both nestings placed their doom"
    );
}

/// A zero count is a full no-op, threshold check included: it must not
/// advance an agenda already sitting at its threshold on the strength of
/// doom it never placed.
#[test]
fn place_doom_of_zero_does_not_run_the_threshold_check() {
    let session = agenda_board(1)
        .with_agenda_doom(1)
        .session()
        .resolve(INV, &place(0, true));

    assert_eq!(
        session.state().agenda_index,
        0,
        "no placement ⇒ no check ⇒ no advance"
    );
    assert_eq!(session.state().agenda_doom(), 1);
}

#[test]
fn place_doom_without_an_agenda_deck_is_a_no_op() {
    let session = at_turn_menu(seat(1)).session();
    assert!(session.state().agenda_deck.is_empty());

    let session = session.resolve(INV, &place(1, true));

    assert_eq!(
        session.rejection(),
        None,
        "no agenda modeled ⇒ no rejection"
    );
    assert_eq!(session.state().agenda_doom(), 0);
    session.assert_at_turn_menu(INV);
}

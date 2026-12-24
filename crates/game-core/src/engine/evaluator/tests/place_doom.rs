use super::*;

/// A two-agenda board with the given doom threshold on the current one, at
/// investigator 1's turn menu.
fn agenda_board(threshold: u8) -> GameStateBuilder {
    at_turn_menu(seat(1)).with_agenda_deck([agenda("ag1", threshold), agenda("ag2", 9)])
}

/// "Place `n` doom on the current agenda", which may advance it when
/// `may_advance` says the card prints that it can.
fn place(n: i8, may_advance: bool) -> Effect {
    Effect::PlaceDoom {
        count: IntExpr::Lit(n),
        target: DoomTarget::CurrentAgenda { may_advance },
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
        &Effect::PlaceDoom {
            count: IntExpr::Count(Quantity::SkillTestFailedBy),
            target: DoomTarget::CurrentAgenda { may_advance: true },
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

/// Where the enemy away from [`INV`] stands.
const ELSEWHERE: LocationId = LocationId(11);
/// A second enemy beside [`INV`].
const SECOND: EnemyId = EnemyId(101);
/// An enemy at [`ELSEWHERE`].
const FAR: EnemyId = EnemyId(102);

/// An asset for [`INV`] to have in play.
const HOLDER: &str = "_pd_holder";

/// [`INV`]'s turn with [`HOLDER`] in play, [`ENEMY`] and [`SECOND`] beside them
/// and [`FAR`] elsewhere, under an agenda that one doom would advance.
fn enemies_board() -> TestSession {
    at_turn_menu(seat(1).at(HERE).in_play([HOLDER]))
        .with_location(location(HERE))
        .with_location(location(ELSEWHERE))
        .with_enemy(enemy(ENEMY.0).at(HERE))
        .with_enemy(enemy(SECOND.0).at(HERE))
        .with_enemy(enemy(FAR.0).at(ELSEWHERE))
        .with_agenda_deck([agenda("ag1", 1), agenda("ag2", 9)])
        .session()
}

/// The doom on `id`.
fn doom_on(session: &TestSession, id: EnemyId) -> u8 {
    session.state().enemies[&id].in_play.doom
}

/// Each placement of doom the last step logged: on which card, and how much.
fn doom_placed(session: &TestSession) -> Vec<(AbilitySource, u8)> {
    session
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::DoomPlaced { on, amount } => Some((*on, *amount)),
            _ => None,
        })
        .collect()
}

/// *"Place 1 doom on it."* (Acolyte 01169), where "it" is the card with the
/// ability, whichever kind of card that is. The doom waits for Mythos step
/// 1.3, though it already meets the agenda's threshold.
#[test]
fn place_doom_on_this_card_places_it_on_the_source() {
    let holder = AbilitySource::InPlay(enemies_board().state().in_play(INV, HOLDER));
    for source in [
        holder,
        AbilitySource::Location(HERE),
        AbilitySource::Enemy(ENEMY),
        AbilitySource::Agenda,
    ] {
        let session = enemies_board().resolve_in(
            EvalContext::for_controller_with_source(INV, source),
            &dsl::place_doom_on_this_card(2u8),
        );
        assert_eq!(doom_placed(&session), [(source, 2)]);
        assert_eq!(board::doom_in_play(session.state()), 2);
        assert_eq!(session.state().agenda_index, 0, "{source:?}");
        session.assert_at_turn_menu(INV);
    }
}

#[test]
fn place_doom_on_this_card_is_a_no_op_once_the_card_has_left_play() {
    let session = enemies_board().resolve_in(
        EvalContext::for_controller_with_source(INV, AbilitySource::Enemy(EnemyId(999))),
        &dsl::place_doom_on_this_card(1u8),
    );
    assert_eq!(doom_placed(&session), []);
    assert_eq!(board::doom_in_play(session.state()), 0);
    session.assert_at_turn_menu(INV);
}

#[test]
fn place_doom_on_this_card_rejects_an_effect_with_no_source() {
    enemies_board().assert_rejects(|s| s.resolve(INV, &dsl::place_doom_on_this_card(1u8)));
}

#[test]
fn place_doom_on_a_chosen_enemy_places_it_on_the_pick() {
    let asked = enemies_board().resolve(
        INV,
        &dsl::place_doom_on_enemy(EnemyTarget::chosen_at_your_location(), 1u8),
    );
    assert_eq!(
        asked.offered_targets(),
        [
            Some(OptionTarget::Enemy(ENEMY)),
            Some(OptionTarget::Enemy(SECOND))
        ]
    );

    let session = asked.pick(OptionTarget::Enemy(SECOND));
    assert_eq!(doom_placed(&session), [(AbilitySource::Enemy(SECOND), 1)]);
    assert_eq!(
        (doom_on(&session, ENEMY), doom_on(&session, SECOND)),
        (0, 1)
    );
    assert_eq!(session.state().agenda_index, 0, "no advance clause");
    session.assert_at_turn_menu(INV);
}

#[test]
fn place_doom_on_each_enemy_of_a_fan_out() {
    let session = enemies_board().resolve(
        INV,
        &dsl::for_each(
            EnemyScope::at(LocationSet::Here),
            dsl::place_doom_on_enemy(EnemyTarget::Each, 1u8),
        ),
    );
    assert_eq!(
        doom_placed(&session),
        [
            (AbilitySource::Enemy(ENEMY), 1),
            (AbilitySource::Enemy(SECOND), 1)
        ]
    );
    assert_eq!(doom_on(&session, FAR), 0, "outside the scope");
    session.assert_at_turn_menu(INV);
}

#[test]
fn place_doom_on_an_enemy_that_has_left_play_is_a_no_op() {
    let mut bound = ctx();
    bound.set_each(EachBinding::Enemy(EnemyId(999)));
    let session =
        enemies_board().resolve_in(bound, &dsl::place_doom_on_enemy(EnemyTarget::Each, 1u8));
    assert_eq!(doom_placed(&session), []);
    session.assert_at_turn_menu(INV);
}

/// Zero doom does nothing at all, so there is no enemy to choose either.
#[test]
fn place_doom_of_zero_or_less_is_a_no_op_on_every_target() {
    for count in [0, -1] {
        for target in [
            DoomTarget::ThisCard,
            DoomTarget::Enemy(EnemyTarget::chosen_at_your_location()),
            DoomTarget::CurrentAgenda { may_advance: true },
        ] {
            let session = enemies_board().resolve_in(
                EvalContext::for_controller_with_source(INV, AbilitySource::Enemy(ENEMY)),
                &Effect::PlaceDoom {
                    count: IntExpr::Lit(count),
                    target,
                },
            );
            assert_eq!(doom_placed(&session), []);
            assert_eq!(board::doom_in_play(session.state()), 0);
            session.assert_at_turn_menu(INV);
        }
    }
}

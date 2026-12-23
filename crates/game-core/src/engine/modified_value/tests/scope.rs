use super::*;

/// A Magnifying-Glass-shaped card: *"+1 \[intellect\] while
/// investigating."* Contributes during an Investigate test and
/// nowhere else.
#[test]
fn a_while_investigating_modifier_contributes_only_to_an_investigate_read() {
    let (state, id) = state_with_cards_in_play(&["intellect-plus-1-while-investigating"]);
    let read = |context| {
        modified_value(
            &state,
            mock_registry(),
            ModifierTarget::Investigator(id),
            ModifiedQuantity::Skill(SkillKind::Intellect),
            context,
        )
        .total()
    };
    assert_eq!(read(ReadContext::DuringTest(SkillTestKind::Investigate)), 4);
    assert_eq!(read(ReadContext::DuringTest(SkillTestKind::Plain)), 3);
    assert_eq!(read(ReadContext::DuringTest(SkillTestKind::Fight)), 3);
    assert_eq!(read(ReadContext::OutsideTest), 3);
}

/// *"While investigating"* is answered from the read's context, not from the
/// test in flight: the investigator dock and the prey ranking read outside a
/// test while an investigation is running, and must not count the bonus.
#[test]
fn an_outside_a_test_read_during_an_investigation_leaves_the_bonus_out() {
    let mut state = state_with_test(DifficultyBasis::Shroud(LocationId(3)));
    let id = InvestigatorId(1);
    state
        .investigators
        .get_mut(&id)
        .expect("seated")
        .cards_in_play
        .push(CardInPlay::enter_play(
            CardCode::new("intellect-plus-1-while-investigating"),
            CardInstanceId(900),
            Owner::Investigator(id),
        ));
    let read = |context| {
        modified_value(
            &state,
            mock_registry(),
            ModifierTarget::Investigator(id),
            ModifiedQuantity::Skill(SkillKind::Intellect),
            context,
        )
        .total()
    };
    assert_eq!(read(ReadContext::from_state(&state)), 4);
    assert_eq!(read(ReadContext::OutsideTest), 3);
}

/// Holy-Rosary-shaped: a modifier with no condition contributes to
/// every read, inside a test or out of one.
#[test]
fn an_unconditional_modifier_contributes_to_every_read() {
    let (state, id) = state_with_cards_in_play(&["willpower-plus-1"]);
    for context in [
        ReadContext::OutsideTest,
        ReadContext::DuringTest(SkillTestKind::Investigate),
        ReadContext::DuringTest(SkillTestKind::Fight),
        ReadContext::DuringTest(SkillTestKind::Evade),
        ReadContext::DuringTest(SkillTestKind::Plain),
    ] {
        assert_eq!(
            modified_value(
                &state,
                mock_registry(),
                ModifierTarget::Investigator(id),
                ModifiedQuantity::Skill(SkillKind::Willpower),
                context,
            )
            .total(),
            4,
            "an unconditional modifier should apply in {context:?}",
        );
    }
}

/// Condition and stat are independent filters: the right test kind does
/// not make a modifier apply to the wrong skill.
#[test]
fn a_while_investigating_modifier_still_respects_the_stat() {
    let (state, id) = state_with_cards_in_play(&["intellect-plus-1-while-investigating"]);
    assert_eq!(
        modified_value(
            &state,
            mock_registry(),
            ModifierTarget::Investigator(id),
            ModifiedQuantity::Skill(SkillKind::Willpower),
            ReadContext::DuringTest(SkillTestKind::Investigate),
        )
        .total(),
        3,
    );
}

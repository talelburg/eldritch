use super::*;

/// A tag the walker should report as an [`Effect::Native`].
fn effect_ref(tag: &str) -> NativeRef<'_> {
    NativeRef {
        kind: NativeKind::Effect,
        tag,
    }
}

/// A tag the walker should report as a [`Condition::Native`].
fn condition_ref(tag: &str) -> NativeRef<'_> {
    NativeRef {
        kind: NativeKind::Condition,
        tag,
    }
}

/// A tag the walker should report as an [`IntExpr::Native`].
fn number_ref(tag: &str) -> NativeRef<'_> {
    NativeRef {
        kind: NativeKind::Number,
        tag,
    }
}

#[test]
fn an_effect_native_inside_a_seq_is_reported_as_an_effect() {
    let ability = Ability::from(on_play(seq([
        draw_cards(InvestigatorTarget::You, 1u8),
        native("x:in-seq"),
    ])));
    assert_eq!(ability.native_refs(), [effect_ref("x:in-seq")]);
}

#[test]
fn an_effect_native_under_a_choose_investigator_is_reported_as_an_effect() {
    let ability = Ability::from(activated(
        1,
        vec![],
        choose_investigator(
            LocationSet::Anywhere,
            seq([native("x:first"), native("x:second")]),
        ),
    ));
    assert_eq!(
        ability.native_refs(),
        [effect_ref("x:first"), effect_ref("x:second")]
    );
}

#[test]
fn an_ability_with_no_natives_references_nothing() {
    let ability = Ability::from(activated_as(
        fight(
            IntExpr::cond(control_status("01117", ControlStatus::ByAPlayer), 1, 0),
            1u8,
        ),
        1,
        vec![],
        if_(
            Condition::SkillTestKind(SkillTestKind::Fight),
            discard_self(),
        ),
    ));
    assert_eq!(ability.native_refs(), []);
}

#[test]
fn a_granted_abilitys_native_eligibility_is_reported_as_a_condition() {
    let granted = reaction_on_event(EventPattern::RoundEnded, EventTiming::When, Effect::Cancel)
        .with_eligibility(native_condition("x:granted-gate"));
    let ability = Ability::from(constant(grant(GrantTarget::SelfCard, abilities![granted])));
    assert_eq!(ability.native_refs(), [condition_ref("x:granted-gate")]);
}

#[test]
fn a_constants_native_condition_is_reported_as_a_condition() {
    let ability = Ability::from(
        constant(controller_gets(Stat::Willpower, 1)).with_condition(native_condition("x:while")),
    );
    assert_eq!(ability.native_refs(), [condition_ref("x:while")]);
}

#[test]
fn a_native_condition_inside_an_int_expr_cond_is_reported_as_a_condition() {
    let ability = Ability::from(on_play(deal_damage(
        InvestigatorTarget::You,
        IntExpr::cond(native_condition("x:in-cond"), 2, 1),
    )));
    assert_eq!(ability.native_refs(), [condition_ref("x:in-cond")]);
}

#[test]
fn a_native_condition_inside_a_draw_count_is_reported_as_a_condition() {
    let ability = Ability::from(on_play(draw_cards(
        InvestigatorTarget::You,
        IntExpr::cond(native_condition("x:in-draw"), 2, 1),
    )));
    assert_eq!(ability.native_refs(), [condition_ref("x:in-draw")]);
}

#[test]
fn a_native_number_inside_a_doom_count_is_reported_as_a_number() {
    let count = IntExpr::Native {
        tag: "x:in-doom".into(),
    };
    let ability = Ability::from(on_play(place_doom_on_this_card(count)));
    assert_eq!(ability.native_refs(), [number_ref("x:in-doom")]);
}

#[test]
fn a_native_condition_inside_an_if_is_reported_as_a_condition() {
    let ability = Ability::from(on_play(if_(native_condition("x:in-if"), discard_self())));
    assert_eq!(ability.native_refs(), [condition_ref("x:in-if")]);
}

#[test]
fn an_effect_native_inside_a_choose_one_branch_is_reported_as_an_effect() {
    let ability = Ability::from(on_play(choose_one([
        ("Draw", draw_cards(InvestigatorTarget::You, 1u8)),
        ("Native", native("x:in-branch")),
    ])));
    assert_eq!(ability.native_refs(), [effect_ref("x:in-branch")]);
}

#[test]
fn an_effect_native_inside_a_for_each_is_reported_as_an_effect() {
    let ability = Ability::from(on_play(for_each(
        InvestigatorTargetSet::All,
        native("x:in-for-each"),
    )));
    assert_eq!(ability.native_refs(), [effect_ref("x:in-for-each")]);
}

#[test]
fn a_native_condition_carried_by_an_action_designator_is_reported_as_a_condition() {
    let ability = Ability::from(activated_as(
        fight(
            0u8,
            IntExpr::cond(native_condition("x:in-designator"), 1, 0),
        ),
        1,
        vec![],
        seq([]),
    ));
    assert_eq!(ability.native_refs(), [condition_ref("x:in-designator")]);
}

/// The walk reads the ability's designator whichever trigger it rides, so an
/// event's designated `OnPlay` ability reports its natives too.
#[test]
fn a_native_condition_in_an_on_play_designator_is_reported() {
    let ability = Ability::from(on_play_as(
        fight(IntExpr::cond(native_condition("x:on-play"), 1, 0), 0u8),
        seq([]),
    ));
    assert_eq!(ability.native_refs(), [condition_ref("x:on-play")]);
}

/// An Evade designator's reveal and success clauses are effects the test
/// resolves, so their natives are walked too.
#[test]
fn an_evade_designators_reveal_and_success_clauses_are_walked() {
    let ability = Ability::from(on_play_as(
        evade()
            .with_reveal_clause(RevealClause {
                symbols: ChaosSymbol::ALL_BUT_ELDER_SIGN.to_vec(),
                effect: Box::new(native("x:revealed")),
            })
            .on_success(native("x:succeeded")),
        seq([]),
    ));
    assert_eq!(
        ability.native_refs(),
        [effect_ref("x:revealed"), effect_ref("x:succeeded")]
    );
}

#[test]
fn an_elder_signs_modifier_and_effect_arms_are_all_walked() {
    let ability = Ability::from(elder_sign_with(TokenOutcome {
        modifier: IntExpr::cond(native_condition("x:in-modifier"), 1, 0),
        immediate: Some(native("x:immediate")),
        on_success: Some(native("x:on-success")),
        on_fail: Some(native("x:on-fail")),
    }));
    assert_eq!(
        ability.native_refs(),
        [
            condition_ref("x:in-modifier"),
            effect_ref("x:immediate"),
            effect_ref("x:on-success"),
            effect_ref("x:on-fail"),
        ]
    );
}

#[test]
fn a_native_number_is_reported_as_a_number() {
    let ability = Ability::from(on_play(draw_cards(
        InvestigatorTarget::You,
        native_number("x:in-draw"),
    )));
    assert_eq!(ability.native_refs(), [number_ref("x:in-draw")]);
}

#[test]
fn a_native_number_inside_a_negation_is_reported_as_a_number() {
    let ability = Ability::from(on_play(draw_cards(
        InvestigatorTarget::You,
        minus(native_number("x:in-neg")),
    )));
    assert_eq!(ability.native_refs(), [number_ref("x:in-neg")]);
}

#[test]
fn a_scenario_symbols_modifier_and_effect_arms_are_all_walked() {
    let ability = Ability::from(scenario_symbol(
        ScenarioSymbol::Skull,
        TokenOutcome {
            modifier: native_number("x:modifier"),
            immediate: Some(if_(
                native_condition("x:in-immediate"),
                native("x:immediate"),
            )),
            on_success: Some(native("x:on-success")),
            on_fail: Some(native("x:on-fail")),
        },
    ));
    assert_eq!(
        ability.native_refs(),
        [
            number_ref("x:modifier"),
            condition_ref("x:in-immediate"),
            effect_ref("x:immediate"),
            effect_ref("x:on-success"),
            effect_ref("x:on-fail"),
        ]
    );
}

/// An effect that waits until after the test is walked for the natives in its
/// body.
#[test]
fn a_native_in_an_after_this_test_effect_is_reported() {
    let ability = Ability::from(on_play(after_this_test(native("x:waiting"))));
    assert_eq!(ability.native_refs(), [effect_ref("x:waiting")]);
}

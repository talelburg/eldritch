use super::*;

/// Sequence composition: a hypothetical "gain 1 resource AND
/// discover 1 clue at your location" combined effect.
#[test]
fn seq_composition_nests_two_effects() {
    let effect = seq([
        gain_resources(InvestigatorTarget::You, 1),
        discover_clue(LocationTarget::YourLocation, 1),
    ]);
    match effect {
        Effect::Seq(inner) => assert_eq!(inner.len(), 2),
        _ => panic!("expected Seq"),
    }
}

/// `if_` and `if_else` build the same variant; only `else_` differs.
#[test]
fn conditional_branches_box_the_inner_effects() {
    let bare = if_(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        discover_clue(LocationTarget::YourLocation, 1),
    );
    let with_else = if_else(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        discover_clue(LocationTarget::YourLocation, 1),
        gain_resources(InvestigatorTarget::You, 1),
    );
    assert!(matches!(bare, Effect::If { else_: None, .. }));
    assert!(matches!(with_else, Effect::If { else_: Some(_), .. }));
}

/// `for_each` boxes its body and takes an investigator set as an investigator
/// fan-out.
#[test]
fn for_each_runs_body_per_target() {
    let effect = for_each(
        InvestigatorTargetSet::All,
        gain_resources(InvestigatorTarget::Each, 1),
    );
    assert!(matches!(
        effect,
        Effect::ForEach {
            targets: ForEachTargets::Investigators(InvestigatorTargetSet::All),
            ..
        }
    ));
}

/// `for_each` takes an enemy scope as an enemy fan-out (Elusive 01050).
#[test]
fn for_each_over_an_enemy_scope_is_an_enemy_fan_out() {
    let effect = for_each(EnemyScope::engaged_with_you(), disengage(EnemyTarget::Each));
    assert_eq!(
        effect,
        Effect::ForEach {
            targets: ForEachTargets::Enemies(EnemyScope::engaged_with_you()),
            body: Box::new(Effect::Disengage {
                target: EnemyTarget::Each
            }),
        }
    );
}

/// `choose_investigator` boxes the effect the pick is kept for, under the
/// scope the pick is offered from (Scrying 01061's *"any investigator's
/// deck"*).
#[test]
fn choose_investigator_keeps_the_pick_for_its_then() {
    let effect = choose_investigator(LocationSet::Anywhere, native("x:in-choose-investigator"));
    assert_eq!(
        effect,
        Effect::ChooseInvestigator {
            scope: LocationSet::Anywhere,
            then: Box::new(Effect::Native {
                tag: "x:in-choose-investigator".into()
            }),
        }
    );
}

/// `choose_investigator` survives a serde round trip.
#[test]
fn choose_investigator_round_trips_through_serde_json() {
    let effect = choose_investigator(
        LocationSet::Here,
        gain_resources(InvestigatorTarget::You, 1),
    );
    let json = serde_json::to_string(&effect).expect("serialize");
    let recovered: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(effect, recovered);
}

/// *"that investigator"* names the kept pick inside `choose_investigator`'s
/// `then`, through a skill test's result branches (Medical Texts 01035), and
/// the whole tree survives a serde round trip.
#[test]
fn that_names_the_kept_pick_through_a_skill_tests_branches() {
    let effect = choose_investigator(
        LocationSet::Here,
        skill_test(
            SkillKind::Intellect,
            2,
            Some(heal_damage(InvestigatorTarget::That, 1)),
            Some(deal_damage(InvestigatorTarget::That, 1u8)),
        ),
    );
    let Effect::ChooseInvestigator { then, .. } = &effect else {
        panic!("expected ChooseInvestigator, got {effect:?}");
    };
    let Effect::SkillTest { on_fail, .. } = then.as_ref() else {
        panic!("expected SkillTest, got {then:?}");
    };
    assert!(matches!(
        on_fail.as_deref(),
        Some(Effect::Deal {
            target: InvestigatorTarget::That,
            ..
        })
    ));
    let json = serde_json::to_string(&effect).expect("serialize");
    let recovered: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(effect, recovered);
}

/// `choose_one` accepts an iterable like `seq`.
#[test]
fn choose_one_collects_alternatives() {
    let effect = choose_one([
        (
            "Gain 2 resources",
            gain_resources(InvestigatorTarget::You, 2),
        ),
        (
            "Discover 1 clue",
            discover_clue(LocationTarget::YourLocation, 1),
        ),
    ]);
    match effect {
        Effect::ChooseOne(alts) => {
            assert_eq!(alts.len(), 2);
            assert_eq!(alts[0].label, "Gain 2 resources");
            assert_eq!(alts[1].label, "Discover 1 clue");
        }
        _ => panic!("expected ChooseOne"),
    }
}

/// `InvestigatorTarget::You` and `Active` are distinct
/// variants — they coincide during the controller's own turn but
/// differ during reactions across turns. The compiler enforces
/// the difference at every match site; this test pins the
/// distinction at the type level.
#[test]
fn investigator_target_controller_and_active_are_distinct() {
    assert_ne!(InvestigatorTarget::You, InvestigatorTarget::Active);
    let controller_effect = gain_resources(InvestigatorTarget::You, 1);
    let active_effect = gain_resources(InvestigatorTarget::Active, 1);
    assert_ne!(controller_effect, active_effect);
}

/// A deeply-nested effect tree round-trips through `serde_json`.
/// Cheap insurance against `Box<Effect>` × nested-variant × serde
/// derive surprises.
#[test]
fn deeply_nested_effect_round_trips_through_serde_json() {
    let original = seq([
        if_else(
            Condition::SkillTestKind(SkillTestKind::Investigate),
            for_each(
                InvestigatorTargetSet::All,
                gain_resources(InvestigatorTarget::Active, 1),
            ),
            modify(Stat::Intellect, -1, ModifierScope::ThisSkillTest),
        ),
        choose_one([
            (
                "Discover 1 clue",
                discover_clue(LocationTarget::YourLocation, 1),
            ),
            (
                "Gain 2 resources",
                gain_resources(InvestigatorTarget::You, 2),
            ),
        ]),
    ]);
    let json = serde_json::to_string(&original).expect("serialize");
    let recovered: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(original, recovered);
}

#[test]
fn native_effect_round_trips_through_serde_json() {
    let effect = native("01108:board-build");
    let json = serde_json::to_string(&effect).expect("serialize");
    let recovered: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(effect, recovered);
}

/// `Condition::Native` round-trips, and composes inside an
/// [`IntExpr::Cond`] — the position Machete 01020 uses it from.
#[test]
fn native_condition_round_trips_through_serde_json() {
    let expr = IntExpr::cond(native_condition("01020:sole-engaged-target"), 1, 0);
    assert!(matches!(
        &expr,
        IntExpr::Cond {
            when: Condition::Native { tag },
            then: 1,
            otherwise: 0,
        } if tag == "01020:sole-engaged-target"
    ));
    let json = serde_json::to_string(&expr).expect("serialize");
    let recovered: IntExpr = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(expr, recovered);
}

/// `Effect::BoostAttackDamage` (Vicious Blow 01025's "+1 damage")
/// round-trips through serde, and the builder constructs the variant.
#[test]
fn boost_attack_damage_round_trips_through_serde_json() {
    let effect = boost_attack_damage(1);
    assert_eq!(effect, Effect::BoostAttackDamage(1));
    let json = serde_json::to_string(&effect).expect("serialize");
    let recovered: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(effect, recovered);
}

/// `Effect::DiscoverAdditionalClues` (Deduction 01039's "1 additional
/// clue") round-trips through serde, and the builder constructs the
/// variant.
#[test]
fn discover_additional_clues_round_trips_through_serde_json() {
    let effect = discover_additional_clues(1);
    assert_eq!(effect, Effect::DiscoverAdditionalClues(1));
    let json = serde_json::to_string(&effect).expect("serialize");
    let recovered: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(effect, recovered);
}

#[test]
fn choose_surface_serde_round_trips() {
    let inv = InvestigatorTarget::chosen_anywhere();
    let here = InvestigatorTarget::Chosen(Choose {
        scope: LocationSet::Here,
    });
    for t in [inv, here] {
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(
            serde_json::from_str::<InvestigatorTarget>(&json).unwrap(),
            t
        );
    }
}

#[test]
fn heal_serde_round_trips() {
    let e = heal(
        HarmKind::Horror,
        InvestigatorTarget::chosen_at_your_location(),
        1,
    );
    assert_eq!(
        e,
        Effect::Heal {
            kind: HarmKind::Horror,
            target: InvestigatorTarget::chosen_at_your_location(),
            count: 1,
        }
    );
    let json = serde_json::to_string(&e).unwrap();
    assert_eq!(serde_json::from_str::<Effect>(&json).unwrap(), e);
}

#[test]
fn deal_builders_produce_the_kinded_effect_and_round_trip() {
    let dmg = deal_damage(InvestigatorTarget::You, 2u8);
    let hor = deal_horror(InvestigatorTarget::You, 3u8);
    assert_eq!(
        dmg,
        Effect::Deal {
            kind: HarmKind::Damage,
            target: InvestigatorTarget::You,
            amount: IntExpr::Lit(2),
            direct: false,
        }
    );
    assert_eq!(
        hor,
        Effect::Deal {
            kind: HarmKind::Horror,
            target: InvestigatorTarget::You,
            amount: IntExpr::Lit(3),
            direct: false,
        }
    );
    for e in [dmg, hor] {
        let json = serde_json::to_string(&e).unwrap();
        assert_eq!(serde_json::from_str::<Effect>(&json).unwrap(), e);
    }
}

#[test]
fn deal_damage_to_enemy_serde_round_trips() {
    let e = deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1);
    assert_eq!(
        e,
        Effect::DealDamageToEnemy {
            target: EnemyTarget::Chosen(Choose {
                scope: EnemyScope::at(LocationSet::Here)
            }),
            amount: 1,
        }
    );
    let json = serde_json::to_string(&e).unwrap();
    assert_eq!(serde_json::from_str::<Effect>(&json).unwrap(), e);
}

/// `Effect::DrawCards` (Guts/Perception/… "draw 1 card") round-trips
/// through serde, and the builder constructs the variant.
#[test]
fn draw_cards_round_trips_through_serde_json() {
    let effect = draw_cards(InvestigatorTarget::You, 1u8);
    assert_eq!(
        effect,
        Effect::DrawCards {
            target: InvestigatorTarget::You,
            count: IntExpr::Lit(1),
        },
    );
    let json = serde_json::to_string(&effect).expect("serialize");
    let recovered: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(effect, recovered);
}

#[test]
fn search_deck_builder_and_serde_round_trip() {
    let e = search_deck(
        InvestigatorTarget::chosen_at_your_location(),
        SearchScope::Top(3),
        None,
    );
    assert!(matches!(
        e,
        Effect::SearchDeck {
            target: InvestigatorTarget::Chosen(_),
            scope: SearchScope::Top(3),
            filter: None,
        }
    ));
    let json = serde_json::to_string(&e).expect("serialize");
    let back: Effect = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(e, back);

    let filtered = search_deck(
        InvestigatorTarget::You,
        SearchScope::EntireDeck,
        Some(CardFilter {
            trait_: Some("Tome".into()),
            kind: Some(CardType::Asset),
            non_weakness: false,
        }),
    );
    let json = serde_json::to_string(&filtered).expect("serialize");
    assert_eq!(
        filtered,
        serde_json::from_str::<Effect>(&json).expect("deserialize")
    );
}

#[test]
fn barricade_dsl_variants_round_trip() {
    let attach = attach_self_to_location();
    assert_eq!(attach, Effect::AttachSelfToLocation);
    let json = serde_json::to_string(&attach).expect("ser");
    assert_eq!(attach, serde_json::from_str::<Effect>(&json).expect("de"));
    let block =
        |exempt| ConstantEffect::Location(LocationConstant::EnemyMovementBlocked { exempt });
    for block in [block(None), block(Some(CardFilter::with_trait("Elite")))] {
        let json = serde_json::to_string(&block).expect("ser");
        assert_eq!(
            block,
            serde_json::from_str::<ConstantEffect>(&json).expect("de")
        );
    }
    let pat = EventPattern::LeftLocation;
    let json = serde_json::to_string(&pat).expect("ser");
    assert_eq!(
        pat,
        serde_json::from_str::<EventPattern>(&json).expect("de")
    );
}

/// Effects clone deeply (the recursive Box doesn't break Clone).
#[test]
fn deeply_nested_effect_clones() {
    let original = seq([
        if_else(
            Condition::SkillTestKind(SkillTestKind::Investigate),
            for_each(
                InvestigatorTargetSet::All,
                gain_resources(InvestigatorTarget::Active, 1),
            ),
            modify(Stat::Intellect, -1, ModifierScope::ThisSkillTest),
        ),
        choose_one([
            (
                "Discover 1 clue",
                discover_clue(LocationTarget::YourLocation, 1),
            ),
            (
                "Gain 2 resources",
                gain_resources(InvestigatorTarget::You, 2),
            ),
        ]),
    ]);
    let cloned = original.clone();
    assert_eq!(original, cloned);
}

#[test]
fn draw_encounter_card_builders_and_serde_round_trip() {
    let filter = CardFilter::with_trait("Cultist").and_kind(CardType::Enemy);
    let top = draw_top_encounter_card();
    assert_eq!(
        top,
        Effect::DrawEncounterCard {
            source: EncounterDrawSource::TopOfDeck
        }
    );
    let search = search_for_encounter_card(filter.clone());
    assert_eq!(
        search,
        Effect::DrawEncounterCard {
            source: EncounterDrawSource::SearchDeckAndDiscard(filter)
        }
    );
    for effect in [top, search] {
        let json = serde_json::to_string(&effect).expect("serialize");
        assert_eq!(
            serde_json::from_str::<Effect>(&json).expect("deserialize"),
            effect
        );
    }
}

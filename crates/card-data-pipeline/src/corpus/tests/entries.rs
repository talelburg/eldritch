use super::*;

#[test]
fn an_entry_becomes_a_card_value() {
    // Beat Cop 01018, from the snapshot.
    let mut raw = raw_card("01018");
    raw.name = Some("Beat Cop".to_owned());
    raw.text = Some(
        "You get +1 [combat].\n[fast] Discard Beat Cop: Deal 1 damage to an enemy at your \
         location."
            .to_owned(),
    );
    raw.traits = Some("Ally. Police.".to_owned());
    raw.slot = Some("Ally".to_owned());
    raw.cost = Some(4);
    raw.xp = Some(0);
    raw.health = Some(2);
    raw.sanity = Some(2);
    raw.deck_limit = Some(2);
    raw.quantity = Some(1);
    raw.faction_code = Some("guardian".to_owned());
    raw.skill_combat = Some(1);

    assert_eq!(
        build(raw),
        CardMetadata {
            code: CardCode::from_static("01018"),
            name: "Beat Cop".to_owned(),
            traits: vec!["Ally".to_owned(), "Police".to_owned()],
            text: Some(
                "You get +1 [combat].\n[fast] Discard Beat Cop: Deal 1 damage to an enemy at \
                 your location."
                    .to_owned()
            ),
            back_name: None,
            back_text: None,
            pack_code: "core".to_owned(),
            weakness: None,
            is_unique: false,
            kind: CardKind::Asset {
                class: Class::Guardian,
                cost: Some(4),
                xp: Some(0),
                slots: vec![Slot::Ally],
                health: Some(2),
                sanity: Some(2),
                skill_icons: SkillIcons {
                    combat: 1,
                    ..SkillIcons::default()
                },
                is_fast: false,
                deck_limit: 2,
                uses: None,
                play_only_during_turn: false,
            },
        }
    );
}

#[test]
fn the_reverse_side_is_carried() {
    let mut raw = raw_of_type("01105", "agenda");
    raw.faction_code = Some("mythos".to_owned());
    raw.back_name = Some("A Lapse in Time".to_owned());
    raw.back_text = Some("The lead investigator must decide…".to_owned());
    let card = build(raw);
    assert_eq!(card.back_name.as_deref(), Some("A Lapse in Time"));
    assert_eq!(
        card.back_text.as_deref(),
        Some("The lead investigator must decide…")
    );
}

#[test]
fn the_subtype_says_whether_a_card_is_a_weakness() {
    for (subtype, expected) in [
        (Some("weakness"), Some(WeaknessKind::Other)),
        (Some("basicweakness"), Some(WeaknessKind::Basic)),
        (None, None),
    ] {
        let mut raw = raw_card("01007");
        raw.subtype_code = subtype.map(str::to_owned);
        assert_eq!(build(raw).weakness, expected, "{subtype:?}");
    }
}

#[test]
fn the_unique_flag_says_whether_a_card_is_unique() {
    // Both entries from the snapshot, less their flavor and illustrator. It
    // leaves the flag off a card that isn't unique.
    let herman_collins = json!({
        "code": "01138",
        "encounter_code": "cultists",
        "encounter_position": 2,
        "enemy_damage": 1,
        "enemy_evade": 4,
        "enemy_fight": 3,
        "enemy_horror": 1,
        "faction_code": "mythos",
        "health": 4,
        "is_unique": true,
        "name": "Herman Collins",
        "pack_code": "core",
        "position": 138,
        "quantity": 1,
        "subname": "The Undertaker",
        "text": "<b>Spawn</b> - Graveyard.\n[action] Choose and discard 4 cards from your hand: <b>Parley.</b> Add Herman Collins to the victory display.",
        "traits": "Humanoid. Cultist.",
        "type_code": "enemy",
        "victory": 1
    });
    let wizard_of_the_order = json!({
        "code": "01170",
        "encounter_code": "pentagram",
        "encounter_position": 4,
        "enemy_damage": 1,
        "enemy_evade": 2,
        "enemy_fight": 4,
        "faction_code": "mythos",
        "health": 2,
        "name": "Wizard of the Order",
        "pack_code": "core",
        "position": 170,
        "quantity": 1,
        "text": "<b>Spawn</b> - Any empty location.\nRetaliate.\n<b>Forced</b> - At the end of the mythos phase: Place 1 doom on Wizard of the Order.",
        "traits": "Humanoid. Cultist.",
        "type_code": "enemy"
    });
    for (entry, expected) in [(herman_collins, true), (wizard_of_the_order, false)] {
        let raw = serde_json::from_value(entry).expect("a snapshot entry deserializes");
        // Built alone, Herman gives a note: no Graveyard is in the corpus.
        let (card, _notes) = build_with_notes(raw);
        assert_eq!(card.is_unique, expected, "{}", card.name);
    }
}

#[test]
fn an_unknown_subtype_is_refused() {
    let mut raw = raw_card("01007");
    raw.subtype_code = Some("wibble".to_owned());
    let err = build_error(raw);
    assert!(err.contains("subtype_code"), "{err}");
    assert!(err.contains("wibble"), "{err}");
    assert!(err.contains("01007"), "{err}");
}

#[test]
fn cards_come_out_sorted_by_code() {
    let corpus = build_corpus(["02002", "01121b", "01121a"].map(raw_card)).expect("builds");
    let codes: Vec<&str> = corpus.cards.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(codes, ["01121a", "01121b", "02002"]);
}

#[test]
fn an_entry_with_no_name_is_skipped() {
    // Skeleton entries are reserved-code placeholders upstream, not an error.
    let mut raw = raw_card("01999");
    raw.name = None;
    let corpus = build_corpus([raw]).expect("a skeleton entry is not an error");
    assert_eq!(corpus.cards, []);
}

#[test]
fn scenario_and_story_cards_are_skipped() {
    for type_code in ["scenario", "story"] {
        let mut raw = raw_card("01104");
        raw.type_code = Some(type_code.to_owned());
        let corpus = build_corpus([raw]).expect("the skip is not an error");
        assert_eq!(corpus.cards, [], "{type_code}");
    }
}

#[test]
fn two_entries_with_one_code_are_refused() {
    let err = build_corpus([raw_card("01001"), raw_card("01001")]).expect_err("a duplicate");
    assert!(err.contains("duplicate"), "{err}");
    assert!(err.contains("01001"), "{err}");
}

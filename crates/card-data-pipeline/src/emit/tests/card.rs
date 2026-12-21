use card_dsl::card_data::{PreyDirection, SkillKind};

use super::*;

const TREACHERY: CardKind = CardKind::Treachery {
    surge: false,
    peril: true,
    quantity: 2,
};

/// What [`emit`] writes between the corpus module's `vec![` and its `]`.
fn card_literals(cards: &[CardMetadata]) -> String {
    let source = emit(cards);
    let (_, rest) = source.split_once("    vec![\n").expect("the vec opens");
    let literals = rest.strip_suffix("    ]\n}\n").expect("the vec closes");
    literals.to_owned()
}

#[test]
fn a_card_is_one_literal_with_every_field() {
    let mut priest = card(
        "01116",
        CardKind::Enemy {
            fight: 4,
            evade: 4,
            damage: 2,
            horror: 2,
            health: Some(HealthValue::PerInvestigator(5)),
            victory: Some(2),
            spawn: None,
            surge: false,
            peril: false,
            hunter: true,
            retaliate: true,
            prey: Prey::Ranked {
                direction: PreyDirection::Highest,
                measure: PreyMeasure::Skill(SkillKind::Combat),
            },
            quantity: 1,
        },
    );
    priest.name = "Ghoul Priest".to_owned();
    priest.traits = vec!["Humanoid".to_owned(), "Monster".to_owned()];
    assert_eq!(
        card_literals(&[priest]),
        "        CardMetadata {
            code: CardCode::from_static(\"01116\"),
            name: \"Ghoul Priest\".to_owned(),
            traits: vec![\"Humanoid\".to_owned(), \"Monster\".to_owned()],
            text: None,
            back_name: None,
            back_text: None,
            pack_code: \"core\".to_owned(),
            weakness: None,
            is_unique: false,
            kind: CardKind::Enemy { fight: 4, evade: 4, damage: 2, horror: 2, \
         health: Some(HealthValue::PerInvestigator(5)), victory: Some(2), spawn: None, \
         surge: false, peril: false, hunter: true, retaliate: true, \
         prey: Prey::Ranked { direction: PreyDirection::Highest, \
         measure: PreyMeasure::Skill(SkillKind::Combat) }, quantity: 1 },
        },
"
    );
}

#[test]
fn quotes_and_newlines_in_text_are_escaped() {
    let mut quoted = card("01010", TREACHERY);
    quoted.text = Some("\"Skids\" O'Toole deck only.\nFast.".to_owned());
    let source = card_literals(&[quoted]);
    assert!(
        source.contains(r#"text: Some("\"Skids\" O'Toole deck only.\nFast.".to_owned()),"#),
        "got:\n{source}"
    );
}

/// `surge` and `peril` are written from the value. Ingestion gives `false` for
/// both today, so the corpus itself can't show it.
#[test]
fn a_treachery_is_written_from_its_value() {
    let source = card_literals(&[card("01167", TREACHERY)]);
    assert!(
        source.contains("kind: CardKind::Treachery { surge: false, peril: true, quantity: 2 },"),
        "got:\n{source}"
    );
}

#[test]
fn cards_are_written_in_the_order_given() {
    let source = card_literals(&[card("01002", TREACHERY), card("01001", TREACHERY)]);
    let codes: Vec<&str> = source
        .lines()
        .filter(|l| l.contains("code: CardCode"))
        .collect();
    assert_eq!(
        codes,
        [
            "            code: CardCode::from_static(\"01002\"),",
            "            code: CardCode::from_static(\"01001\"),",
        ]
    );
}

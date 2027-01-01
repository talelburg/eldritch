//! `Effect::AddEnemyToVictoryDisplay`: an enemy leaves play undefeated.

use super::*;
use crate::state::{DiscardPile, Zone};

const ATTACHMENT: &str = "_vd_attachment";

/// [`INV`]'s turn with `enemy` beside them, added to the victory display by its
/// own ability.
fn added(enemy: test_support::StagedEnemy) -> TestSession {
    at_turn_menu(seat(1).at(HERE))
        .with_location(location(HERE))
        .with_enemy(enemy.at(HERE))
        .session()
        .resolve_in(
            EvalContext::for_controller_with_source(INV, AbilitySource::Enemy(ENEMY)),
            &dsl::add_enemy_to_victory_display(EnemyTarget::ThisEnemy),
        )
}

/// `glossary/Leaves_Play.md`: *"All attachments on the card are discarded."*
#[test]
fn an_enemy_added_to_the_victory_display_discards_its_attachments() {
    let attachment = CardInPlay::enter_play(
        CardCode::new(ATTACHMENT),
        CardInstanceId(900),
        Owner::Investigator(INV),
    );
    let session = added(
        enemy(ENEMY)
            .code("_vd_foe")
            .victory(2)
            .attachments([attachment]),
    );

    session.assert_at_turn_menu(INV);
    let state = session.state();
    assert!(state.enemies.is_empty());
    assert_eq!(state.victory_display, [CardCode::new("_vd_foe")]);
    assert_eq!(
        state.investigators[&INV].discard,
        [CardCode::new(ATTACHMENT)]
    );
    assert_event!(
        session.events(),
        Event::EnteredVictoryDisplay { victory: 2, .. }
    );
    assert_event!(
        session.events(),
        Event::CardDiscarded {
            from: Zone::EnemyAttachment,
            to: DiscardPile::Investigator(INV),
            ..
        }
    );
    assert_no_event!(session.events(), Event::EnemyDefeated { .. });
}

#[test]
fn an_enemy_with_no_victory_value_enters_worth_0() {
    let session = added(enemy(ENEMY));
    assert_eq!(session.state().victory_display.len(), 1);
    assert_event!(
        session.events(),
        Event::EnteredVictoryDisplay { victory: 0, .. }
    );
}

#[test]
fn a_chosen_enemy_is_the_one_added() {
    let other = EnemyId(101);
    let session = at_turn_menu(seat(1).at(HERE))
        .with_location(location(HERE))
        .with_enemy(enemy(ENEMY).at(HERE))
        .with_enemy(enemy(other).at(HERE))
        .session()
        .resolve(
            INV,
            &dsl::add_enemy_to_victory_display(EnemyTarget::chosen_at_your_location()),
        )
        .pick(OptionTarget::Enemy(other));
    assert!(session.state().enemies.contains_key(&ENEMY));
    assert!(!session.state().enemies.contains_key(&other));
}

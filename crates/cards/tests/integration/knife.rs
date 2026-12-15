//! Knife 01086's two attacks and their option labels against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01086):
//!
//! > \[action\]: <b>Fight.</b> You get +1 \[combat\] for this attack.
//! > \[action\] Discard Knife: <b>Fight.</b> You get +2 \[combat\] for this
//! > attack. This attack deals +1 damage.
//!
//! Both abilities print the Fight designator, so the word alone would label
//! them alike; each carries a distinguisher quoted from its own line.
//!
//! No rulings (`data/arkhamdb-faq/no-rulings.txt`).
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::impls::knife;
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::TurnAction;
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, ChaosBag, ChaosToken, EnemyId, GameStateBuilder,
    InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{self, seat, BoardLookup as _, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

/// Attack a fight-3 enemy with Knife's printed ability `index` at combat 3 and
/// a `Numeric(0)` token, so the margin is the attack's own \[combat\] bonus.
/// The enemy has enough health to survive, and play is back at the turn menu.
fn attack(index: u8) -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Combat, 3)
                .in_play([knife::CODE]),
        )
        .with_location(test_support::location(HERE))
        .with_enemy(
            test_support::enemy(ENEMY)
                .fight(3)
                .health(5)
                .engaged_with(INV),
        )
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session();
    let source = AbilitySource::InPlay(session.state().in_play(INV, knife::CODE));
    let session = session
        .take(&TurnAction::ActivateAbility {
            investigator: INV,
            source,
            address: AbilityAddress::Printed(index),
        })
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    session
}

#[test]
fn the_plain_attack_gets_one_combat_and_keeps_knife() {
    let session = attack(0);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 1, .. }
    );
    assert_eq!(session.state().enemy(ENEMY).damage, 1, "base damage");
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.actions_remaining, 2, "1 of 3 actions spent");
    assert!(inv
        .cards_in_play
        .iter()
        .any(|c| c.code == CardCode::new(knife::CODE)));
    assert!(inv.discard.is_empty());
}

#[test]
fn discarding_knife_gets_two_combat_and_one_extra_damage() {
    let session = attack(1);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 2, .. }
    );
    assert_eq!(session.state().enemy(ENEMY).damage, 2, "1 + 1 damage");
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.actions_remaining, 2, "1 of 3 actions spent");
    assert!(inv.cards_in_play.is_empty());
    assert_eq!(inv.discard, [CardCode::new(knife::CODE)]);
}

#[test]
fn the_turn_menu_tells_knifes_two_fights_apart() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).in_play([knife::CODE]))
        .with_location(test_support::location(HERE))
        .with_enemy(test_support::enemy(ENEMY).engaged_with(INV))
        .open_turn(INV)
        .session();

    let knife: Vec<&str> = session
        .offered_labels()
        .into_iter()
        .filter(|label| label.starts_with("Knife: Fight"))
        .collect();
    assert_eq!(
        knife,
        ["Knife: Fight — +1 [combat]", "Knife: Fight — Discard Knife"],
        "offered: {:?}",
        session.offered_labels()
    );
}

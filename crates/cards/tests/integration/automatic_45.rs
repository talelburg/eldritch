//! .45 Automatic 01016: a firearm whose Fight spends 1 ammo, gives +1
//! `[combat]`, and deals +1 damage.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01016):
//! > Uses (4 ammo).
//! > \[action\] Spend 1 ammo: **Fight.** You get +1 \[combat\] for this attack.
//! > This attack deals +1 damage.
//!
//! No rulings (`data/arkhamdb-faq/no-rulings.txt`).
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::TurnAction;
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId,
    LocationId, SkillKind, UseKind,
};
use game_core::test_support::{enemy, location, seat, uses, BoardLookup as _};

const AUTOMATIC: &str = "01016";

const INV: InvestigatorId = InvestigatorId(1);
const ENEMY: EnemyId = EnemyId(100);
const HERE: LocationId = LocationId(10);

/// Combat 3 + 1 = 4 vs fight 3: a hit by 1, for 1 + 1 = 2 damage. It costs one
/// action and one of the 4 ammo.
#[test]
fn the_attack_spends_one_ammo_and_gets_plus_one_combat_and_damage() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Combat, 3)
                .in_play([(AUTOMATIC, uses(UseKind::Ammo, 4))]),
        )
        .with_location(location(HERE))
        .with_enemy(enemy(ENEMY).fight(3).health(5).engaged_with(INV))
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session();
    let source = AbilitySource::InPlay(session.state().in_play(INV, AUTOMATIC));
    let session = session
        .take(&TurnAction::ActivateAbility {
            investigator: INV,
            source,
            address: AbilityAddress::Printed(0),
        })
        .commit(&[]);
    session.assert_at_turn_menu(INV);

    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 1, .. }
    );
    assert_eq!(session.state().enemy(ENEMY).damage, 2);
    let weapon = session.state().card_in_play(INV, AUTOMATIC);
    assert_eq!(
        weapon.uses.get(&UseKind::Ammo),
        Some(&3),
        "1 of 4 ammo spent"
    );
    assert_eq!(
        session.state().investigators[&INV].actions_remaining,
        2,
        "1 of 3 actions spent"
    );
}

use card_dsl::dsl::{self, Ability, Stat};

use super::*;

#[test]
fn persistence_is_derived_from_non_revelation_abilities() {
    let one_shot: Vec<Ability> = dsl::abilities![dsl::revelation(dsl::native("x:rev"))];
    assert!(!treachery_is_persistent(&one_shot));

    let persistent: Vec<Ability> = dsl::abilities![
        dsl::revelation(dsl::native("y:rev")),
        dsl::constant(dsl::controller_gets(Stat::Willpower, 1)),
    ];
    assert!(treachery_is_persistent(&persistent));
}

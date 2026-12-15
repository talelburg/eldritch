//! [`TEST_REGISTRY`] serves what its doc promises. Its terminal records are
//! built by `test_records!`, which spells the code prefix as a literal because
//! `concat!` takes no `const`; this pins that copy to [`terminal_code`].

use crate::test_support::{terminal_code, TEST_REGISTRY};

#[test]
fn the_test_registry_serves_every_terminal_code_from_1_to_9() {
    for n in 1..=9 {
        assert!(
            TEST_REGISTRY.abilities_for(&terminal_code(n)).is_some(),
            "no record for {}",
            terminal_code(n).as_str()
        );
    }
}

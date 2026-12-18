use std::collections::{BTreeMap, HashSet};

use super::*;

/// A code written as a `const`.
const STATIC: CardCode = CardCode::from_static("_static");

/// A `const` code and one built at runtime from the same string are the
/// same code: equal, and keying the same map and set entry.
#[test]
fn a_const_code_is_the_same_code_as_one_built_at_runtime() {
    let runtime = CardCode::new(String::from("_static"));
    assert_eq!(STATIC, runtime);

    let by_order = BTreeMap::from([(runtime.clone(), "probe")]);
    assert_eq!(by_order.get(&STATIC), Some(&"probe"));

    let by_hash = HashSet::from([runtime]);
    assert!(by_hash.contains(&STATIC));
}

/// A `const` code goes over the wire as the bare string, and comes back
/// as the same code.
#[test]
fn a_const_code_round_trips_through_the_wire_as_its_string() {
    let json = serde_json::to_value(&STATIC).expect("serialize");
    assert_eq!(json, serde_json::json!("_static"));
    assert_eq!(
        serde_json::from_value::<CardCode>(json).expect("deserialize"),
        STATIC,
    );
}

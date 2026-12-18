use super::*;

/// The traits of a card whose `traits` field is `traits`.
fn traits_of(traits: &str) -> Vec<String> {
    let mut raw = raw_card("TEST01");
    raw.traits = Some(traits.to_owned());
    build(raw).traits
}

#[test]
fn missing_and_empty_traits_are_none() {
    assert!(build(raw_card("TEST01")).traits.is_empty());
    assert!(traits_of("").is_empty());
    assert!(traits_of("   ").is_empty());
}

#[test]
fn a_single_trait_loses_its_dot() {
    assert_eq!(traits_of("Detective."), ["Detective"]);
}

#[test]
fn several_traits_split_on_their_dots() {
    // ArkhamDB convention: trailing dot on each trait.
    assert_eq!(traits_of("Item. Tool. Relic."), ["Item", "Tool", "Relic"]);
}

#[test]
fn whitespace_only_fragments_are_skipped() {
    // The split on '.' produces an empty trailing element after
    // the final dot; the filter drops it. Also drop interior
    // whitespace-only fragments. Not a known real upstream shape,
    // just defensive against malformed data.
    assert_eq!(traits_of("Item.  . Tool."), ["Item", "Tool"]);
}

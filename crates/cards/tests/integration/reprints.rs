//! The reprint map and the parallel investigators, as the importer reaches
//! them. Expected codes are read off the pinned snapshot's `duplicate_of` and
//! `alternate_of` fields.

use card_dsl::card_data::CardCode;
use cards::reprints::{original_of, parallel_of};

fn code(s: &'static str) -> CardCode {
    CardCode::from_static(s)
}

#[test]
fn a_revised_core_reprint_maps_to_its_original() {
    // rcore.json: 01516 `"duplicate_of": "01016"`, 01501 `"duplicate_of": "01001"`.
    assert_eq!(original_of(&code("01516")), Some(code("01016")));
    assert_eq!(original_of(&code("01501")), Some(code("01001")));
}

#[test]
fn reprints_outside_the_revised_core_are_mapped_too() {
    // core_2026.json: 12020 → 01020. rcore.json: 01695 → Dunwich's 02157.
    assert_eq!(original_of(&code("12020")), Some(code("01020")));
    assert_eq!(original_of(&code("01695")), Some(code("02157")));
}

#[test]
fn a_reprint_of_a_reprint_maps_to_the_first_printing() {
    // tom.json: 60169 → 12025; core_2026.json: 12025 → Vicious Blow 01025.
    assert_eq!(original_of(&code("60169")), Some(code("01025")));
}

#[test]
fn an_original_printing_is_not_a_reprint() {
    assert_eq!(original_of(&code("01001")), None);
    assert_eq!(original_of(&code("99999")), None);
}

#[test]
fn a_parallel_investigator_maps_to_the_investigator_it_is_a_parallel_of() {
    // pack/parallel: btb 90024 → Roland 01001, rod 90001 → Daisy 01002,
    // rtr 90037 → Wendy 01005.
    assert_eq!(parallel_of(&code("90024")), Some(code("01001")));
    assert_eq!(parallel_of(&code("90001")), Some(code("01002")));
    assert_eq!(parallel_of(&code("90037")), Some(code("01005")));
}

#[test]
fn a_revised_core_investigator_is_a_reprint_not_a_parallel() {
    // rcore 01501 carries `alternate_of` too, but only `pack/parallel` is read.
    assert_eq!(parallel_of(&code("01501")), None);
    assert_eq!(parallel_of(&code("01001")), None);
}

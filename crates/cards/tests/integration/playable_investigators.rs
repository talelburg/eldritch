//! The investigators a campaign can play are the corpus's investigators with
//! an implementation: Roland, Daisy, Skids, Agnes and Wendy. Dunwich's are in
//! the corpus's metadata, but a deck for them can't be imported yet.

use cards::impls::{agnes_baker, daisy_walker, roland_banks, skids_otoole, wendy_adams};

#[test]
fn the_playable_investigators_are_the_five_of_the_core_set() {
    assert_eq!(
        cards::REGISTRY.investigators().collect::<Vec<_>>(),
        [
            &roland_banks::CODE,
            &daisy_walker::CODE,
            &skids_otoole::CODE,
            &agnes_baker::CODE,
            &wendy_adams::CODE,
        ]
    );
}

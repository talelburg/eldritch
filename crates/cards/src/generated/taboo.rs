//! GENERATED FILE — do not edit by hand.
//!
//! Produced by `cargo run -p card-data-pipeline` from `taboos.json` in the
//! pinned snapshot at `data/arkhamdb-snapshot/`. Read it through
//! `cards::taboo`.

use crate::taboo::TabooVersion;

/// The number of the newest taboo list in the snapshot.
pub(crate) const NEWEST_TABOO_LIST: u32 = 10;

/// Every taboo version of a corpus card, sorted by code.
pub(crate) const TABOO_VERSIONS: &[TabooVersion] = &[
    TabooVersion {
        code: "01033-t1",
        printed: "01033",
        lists: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        words: "This card's [reaction] ability now reads: \"After you successfully investigate, exhaust Dr. Milan Christopher...\"",
    },
    TabooVersion {
        code: "01050-t4",
        printed: "01050",
        lists: &[4, 5, 6, 7, 8, 9, 10],
        words: "This card now reads: \"Disengage from each enemy engaged with you and move to a connecting location with no enemies.\"",
    },
    TabooVersion {
        code: "02029-t5",
        printed: "02029",
        lists: &[5, 6, 7, 8, 9, 10],
        words: "This card now reads \"a symbol\" instead of the list of indicated symbols.",
    },
    TabooVersion {
        code: "02111-t1",
        printed: "02111",
        lists: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        words: "This card gains: \"Group limit 2 copies of Delve Too Deep in the victory display.\"",
    },
    TabooVersion {
        code: "02153-t6",
        printed: "02153",
        lists: &[6, 7, 8, 9, 10],
        words: "This card now reads \"a symbol\" instead of the list of indicated symbols.",
    },
    TabooVersion {
        code: "02226-t4",
        printed: "02226",
        lists: &[4, 5, 6, 7, 8, 9, 10],
        words: "This card's [action] ability gains: \"This attack may target a non-[[Elite]] enemy up to one location away from its standard range, ignoring the aloof and retaliate keywords.\"",
    },
    TabooVersion {
        code: "02229-t1",
        printed: "02229",
        lists: &[1, 2],
        words: "This card gains: “Max 1 committed per skill test.”",
    },
    TabooVersion {
        code: "02229-t3",
        printed: "02229",
        lists: &[3, 4, 5, 6, 7, 8, 9, 10],
        words: "At the end of its ability, this card gains: \"(max once per round).\"",
    },
    TabooVersion {
        code: "02263-t5",
        printed: "02263",
        lists: &[5, 6, 7, 8, 9, 10],
        words: "This card's fight ability now reads \"+1 damage\" instead of \"+2 damage.\"",
    },
    TabooVersion {
        code: "02266-t1",
        printed: "02266",
        lists: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        words: "This card gains: \"Max once per round.\"",
    },
    TabooVersion {
        code: "02269-t5",
        printed: "02269",
        lists: &[5, 6, 7, 8, 9, 10],
        words: "This card now reads \"a symbol\" instead of the list of indicated symbols.",
    },
];

use super::*;

#[test]
fn each_note_is_one_line() {
    let note = |code, name: &str, lost: &str, emitted: &str| IngestionNote {
        code: CardCode::from_static(code),
        name: name.to_owned(),
        lost: lost.to_owned(),
        emitted: emitted.to_owned(),
    };
    let notes = [
        note(
            "01175",
            "Screeching Byakhee",
            "prey \"Lowest remaining sanity\" not modelled",
            "Prey::Default",
        ),
        note("02323", "Yog-Sothoth", "evade printed as a dash", "0"),
    ];
    assert_eq!(
        render_notes(&notes),
        "01175 Screeching Byakhee: prey \"Lowest remaining sanity\" not modelled, \
         emitted Prey::Default\n\
         02323 Yog-Sothoth: evade printed as a dash, emitted 0\n"
    );
}

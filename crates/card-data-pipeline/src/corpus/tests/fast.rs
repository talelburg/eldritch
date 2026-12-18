use super::*;

#[test]
fn fast_starting_the_text_is_the_keyword() {
    // Magnifying Glass 01030.
    let card = build(raw_with_text(
        "01030",
        "asset",
        "Fast.\nYou get +1 [intellect] while investigating.",
    ));
    assert!(card.is_fast());
}

#[test]
fn the_fast_ability_icon_is_not_the_keyword() {
    // Hyperawareness 01034.
    let card = build(raw_with_text(
        "01034",
        "asset",
        "[fast] Spend 1 resource: You get +1 [intellect] for this skill test.",
    ));
    assert!(!card.is_fast());
}

/// Regression for #576: `Fast.` leading the line after a deck-only line reads
/// as the keyword.
#[test]
fn fast_leading_a_line_after_a_deck_only_line_is_the_keyword() {
    // On the Lam 01010, printed text verbatim from the snapshot.
    let card = build(raw_with_text(
        "01010",
        "event",
        "\"Skids\" O'Toole deck only.\nFast. Play after your turn begins.\n\
         Until the end of the round, non-[[Elite]] enemies cannot attack you.",
    ));
    assert!(card.is_fast(), "`Fast.` starts the second line");
    assert!(
        !card.play_only_during_turn(),
        "\"Play after your turn begins\" is a timing point, not a period: \
         the card module declares it"
    );
}

/// Regression for #576: `Fast.` after a keyword prefix on the same line reads
/// as the keyword.
#[test]
fn fast_after_a_keyword_on_the_same_line_is_the_keyword() {
    // Ace in the Hole 02266, printed text verbatim from the snapshot. `build`
    // checks that its turn restriction gives no warning.
    let card = build(raw_with_text(
        "02266",
        "event",
        "Exceptional. Fast. Play only during your turn.\n\
         You may take an additional 3 actions this turn.",
    ));
    assert!(card.is_fast(), "`Fast.` starts the line's second sentence");
    assert!(card.play_only_during_turn());
}

#[test]
fn fast_ending_a_sentence_is_not_the_keyword() {
    // Synthetic: "Fast." ends a sentence rather than starting one.
    let card = build(raw_with_text(
        "TEST02",
        "event",
        "Your next move is Fast. Draw 1 card.",
    ));
    assert!(!card.is_fast());
}

#[test]
fn a_turn_restriction_without_fast_warns() {
    // Synthetic: a turn-only play restriction on a card the pipeline
    // didn't read as Fast — the shape a missed `Fast.` keyword takes.
    let (_, warnings) = build_with_warnings(raw_with_text(
        "TEST03",
        "event",
        "Mystery. Play only during your turn.",
    ));
    assert_eq!(
        warnings,
        [
            "card-data-pipeline: TEST03 (Card TEST03): play_only_during_turn is set but is_fast \
             is not — check the text for a Fast keyword the parser missed"
        ]
    );
}

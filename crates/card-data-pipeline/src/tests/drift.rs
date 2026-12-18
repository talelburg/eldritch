//! The drift check: the checked-in generated files are what the pinned
//! snapshot produces.

use super::*;

/// The first line at which a checked-in file and its regenerated contents
/// disagree. A side that has already ended is `None`.
#[derive(Debug, PartialEq, Eq)]
struct LineDifference<'a> {
    /// Counted from 1.
    number: usize,
    checked_in: Option<&'a str>,
    generated: Option<&'a str>,
}

/// Compare byte for byte. Lines keep their `\n`, so a missing final newline
/// is a difference too.
fn first_difference<'a>(checked_in: &'a str, generated: &'a str) -> Option<LineDifference<'a>> {
    let mut ours = checked_in.split_inclusive('\n');
    let mut theirs = generated.split_inclusive('\n');
    let mut number = 0;
    loop {
        number += 1;
        match (ours.next(), theirs.next()) {
            (None, None) => return None,
            (checked_in, generated) if checked_in == generated => {}
            (checked_in, generated) => {
                return Some(LineDifference {
                    number,
                    checked_in,
                    generated,
                })
            }
        }
    }
}

/// What to tell whoever broke the file at `path`, or `None` if it matches.
fn drift_report(path: &str, checked_in: &str, generated: &str) -> Option<String> {
    let show = |line: Option<&str>| match line {
        None => "(end of file)".to_owned(),
        Some(line) => line.strip_suffix('\n').map_or_else(
            || format!("{line} (no newline at end of file)"),
            str::to_owned,
        ),
    };
    first_difference(checked_in, generated).map(|d| {
        format!(
            "{path} is not what the pinned snapshot generates. First difference, line {}:\n  \
             checked in: {}\n  \
             generated:  {}\n\
             Regenerate it with `cargo run -p card-data-pipeline`.",
            d.number,
            show(d.checked_in),
            show(d.generated),
        )
    })
}

#[test]
fn equal_files_have_no_difference() {
    assert_eq!(first_difference("a\nb\n", "a\nb\n"), None);
}

#[test]
fn the_first_changed_line_is_the_one_reported() {
    assert_eq!(
        first_difference("a\nb\nc\n", "a\nB\nC\n"),
        Some(LineDifference {
            number: 2,
            checked_in: Some("b\n"),
            generated: Some("B\n"),
        })
    );
}

#[test]
fn a_longer_side_differs_where_the_other_ends() {
    assert_eq!(
        first_difference("a\nb\n", "a\n"),
        Some(LineDifference {
            number: 2,
            checked_in: Some("b\n"),
            generated: None,
        })
    );
    assert_eq!(
        first_difference("a\n", "a\nb\n"),
        Some(LineDifference {
            number: 2,
            checked_in: None,
            generated: Some("b\n"),
        })
    );
}

#[test]
fn a_missing_final_newline_is_a_difference() {
    assert_eq!(
        first_difference("a", "a\n"),
        Some(LineDifference {
            number: 1,
            checked_in: Some("a"),
            generated: Some("a\n"),
        })
    );
}

#[test]
fn the_report_names_the_file_the_line_and_the_command_only() {
    assert_eq!(
        drift_report("cards.rs", "a\nb\nc\n", "a\n").as_deref(),
        Some(
            "cards.rs is not what the pinned snapshot generates. First difference, line 2:\n  \
             checked in: b\n  \
             generated:  (end of file)\n\
             Regenerate it with `cargo run -p card-data-pipeline`."
        )
    );
}

/// The guard on the corpus itself: a hand edit, a parser change or a
/// snapshot bump that was not followed by a regeneration fails here.
#[test]
fn the_checked_in_files_match_the_real_snapshot() {
    let root = repo_root().expect("repo root");
    let generated = generate(&root).expect("generating from the pinned snapshot");
    let drifted: Vec<String> = generated
        .files
        .iter()
        .filter_map(|file| {
            let checked_in = fs::read_to_string(root.join(file.path))
                .unwrap_or_else(|e| panic!("reading {}: {e}", file.path));
            drift_report(file.path, &checked_in, &file.contents)
        })
        .collect();
    assert!(drifted.is_empty(), "\n{}", drifted.join("\n\n"));
}

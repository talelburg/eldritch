//! Card-data ingestion CLI.
//!
//! Reads the pinned `ArkhamDB` snapshot at `data/arkhamdb-snapshot/`,
//! builds it into [`CardMetadata`](card_dsl::card_data::CardMetadata) values
//! ([`build_corpus`]), and emits those as Rust source
//! ([`emit`](emit::emit)).
//!
//! # Determinism
//!
//! Same snapshot input must produce byte-identical output every run.
//! That means: cards are sorted by code; field order in generated
//! source is fixed; no timestamps or other run-dependent data leaks
//! into the output.
//!
//! # Run
//!
//! ```sh
//! cargo run -p card-data-pipeline
//! ```
//!
//! Inputs (relative to repo root): the Core + Dunwich player files and
//! their `*_encounter.json` companions (see [`PACK_FILES`]). Encounter
//! `scenario`/`story`-type cards are skipped (no `CardKind` variant).
//!
//! Output:
//! - `crates/cards/src/generated/cards.rs`
//! - `crates/cards/src/generated/traits.rs`: one constant per distinct
//!   corpus trait (see [`render_traits`])
//! - `crates/cards/src/generated/ingestion-notes.txt`: one line per printed fact
//!   the corpus doesn't carry (see [`IngestionNote`](notes::IngestionNote))
//!
//! # Snapshot vs. corpus
//!
//! The snapshot holds all of Chapter 1; the **corpus** — what this
//! pipeline ingests and the build compiles — is only [`PACK_FILES`].
//! Everything else is pinned as planning input, so that decisions about
//! the DSL and the engine can be made against the full set of cards
//! Eldritch will eventually support. [`PACK_FILES`] is what decides
//! which of it gets compiled; [`classify`] only checks that every
//! vendored file has been deliberately sorted into one of the three
//! lists, and fails on any that has not.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use crate::corpus::build_corpus;
use crate::emit::{emit, render_notes, render_traits};
use crate::manifest::{classify, read_packs, vendored_pack_files, PACK_FILES};
use crate::raw::RawCard;

mod clauses;
mod corpus;
mod emit;
mod manifest;
mod notes;
mod raw;

const SNAPSHOT_DIR: &str = "data/arkhamdb-snapshot";
const OUTPUT_PATH: &str = "crates/cards/src/generated/cards.rs";
const TRAITS_OUTPUT_PATH: &str = "crates/cards/src/generated/traits.rs";
const NOTES_OUTPUT_PATH: &str = "crates/cards/src/generated/ingestion-notes.txt";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("card-data-pipeline: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Regenerate the checked-in files: [`generate`], then [`write_files`].
fn run() -> Result<(), String> {
    let repo_root = repo_root()?;
    let generated = generate(&repo_root)?;
    write_files(&repo_root, &generated.files)?;

    eprintln!(
        "card-data-pipeline: wrote {} cards to {}",
        generated.card_count,
        repo_root.join(OUTPUT_PATH).display()
    );
    eprintln!(
        "card-data-pipeline: wrote {} ingestion notes to {}",
        generated.note_count,
        repo_root.join(NOTES_OUTPUT_PATH).display()
    );
    Ok(())
}

/// One checked-in file the pipeline owns, and what it should hold.
struct GeneratedFile {
    /// Relative to the repo root.
    path: &'static str,
    contents: String,
}

/// Everything one run over the snapshot produces.
struct Generated {
    card_count: usize,
    note_count: usize,
    /// Every generated file. Both [`write_files`] and the drift check walk this
    /// list, so a file added here is written and checked.
    files: Vec<GeneratedFile>,
}

/// Write each file to its place under `repo_root`.
fn write_files(repo_root: &Path, files: &[GeneratedFile]) -> Result<(), String> {
    for file in files {
        let path = repo_root.join(file.path);
        fs::write(&path, &file.contents).map_err(|e| format!("writing {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Produce the contents of every generated file from the pinned snapshot
/// under `repo_root`, writing none of them. A snapshot it refuses therefore
/// leaves the checked-in files untouched.
fn generate(repo_root: &Path) -> Result<Generated, String> {
    let snapshot = repo_root.join(SNAPSHOT_DIR);

    let vendored = vendored_pack_files(&snapshot)?;
    let packs = read_packs(&snapshot)?;
    classify(&vendored, &packs).map_err(|ds| {
        let lines: Vec<String> = ds.iter().map(|d| format!("  - {d}")).collect();
        format!(
            "snapshot and manifest disagree ({} discrepancies):\n{}",
            ds.len(),
            lines.join("\n")
        )
    })?;

    let mut raw_cards: Vec<RawCard> = Vec::new();
    for rel in PACK_FILES {
        let path = snapshot.join(rel);
        let raw =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let cards: Vec<RawCard> =
            serde_json::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))?;
        raw_cards.extend(cards);
    }
    let corpus = build_corpus(raw_cards)?;

    Ok(Generated {
        card_count: corpus.cards.len(),
        note_count: corpus.notes.len(),
        files: vec![
            GeneratedFile {
                path: OUTPUT_PATH,
                contents: emit(&corpus.cards),
            },
            GeneratedFile {
                path: TRAITS_OUTPUT_PATH,
                contents: render_traits(&corpus.cards)?,
            },
            GeneratedFile {
                path: NOTES_OUTPUT_PATH,
                contents: render_notes(&corpus.notes),
            },
        ],
    })
}

fn repo_root() -> Result<PathBuf, String> {
    // The pipeline is meant to be run via `cargo run -p
    // card-data-pipeline` from the workspace root. We trust
    // `CARGO_MANIFEST_DIR` to point at the binary's own crate
    // directory; the repo root is two levels up from there.
    let manifest_dir = env::var("CARGO_MANIFEST_DIR")
        .map_err(|_| "CARGO_MANIFEST_DIR is not set; run via `cargo run -p card-data-pipeline`")?;
    Path::new(&manifest_dir)
        .ancestors()
        .nth(2)
        .map(Path::to_path_buf)
        .ok_or_else(|| "could not derive repo root from CARGO_MANIFEST_DIR".into())
}

#[cfg(test)]
mod tests;

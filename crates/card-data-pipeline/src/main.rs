//! Card-data ingestion CLI.
//!
//! Reads the pinned `ArkhamDB` snapshot at `data/arkhamdb-snapshot/`,
//! builds it into [`CardMetadata`](card_dsl::card_data::CardMetadata) values
//! ([`build_corpus`](corpus::build_corpus)), and emits those as Rust source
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
//! their `*_encounter.json` companions (see [`PACK_FILES`]), and the taboo
//! lists in `taboos.json`. Encounter `scenario`/`story`-type cards are skipped
//! (no `CardKind` variant).
//!
//! Output:
//! - `crates/cards/src/generated/cards.rs`
//! - `crates/cards/src/generated/traits.rs`: one constant per distinct
//!   corpus trait (see [`render_traits`](emit::render_traits))
//! - `crates/cards/src/generated/ingestion-notes.txt`: one line per printed fact
//!   the corpus doesn't carry (see [`IngestionNote`](notes::IngestionNote))
//! - `crates/cards/src/generated/reprints.rs`: the reprint map, the
//!   parallel investigators and the basic weaknesses, read from every
//!   vendored pack file (see [`reprints`])
//! - `crates/cards/src/generated/taboo.rs`: the taboo versions of the corpus's
//!   cards, which `cards.rs` holds too, each as a card of its own (see
//!   [`taboo`])
//!
//! # Snapshot vs. corpus
//!
//! The snapshot holds all of Chapter 1; the **corpus** — what this
//! pipeline ingests and the build compiles — is only [`PACK_FILES`].
//! Everything else is pinned as planning input, so that decisions about
//! the DSL and the engine can be made against the full set of cards
//! Eldritch will eventually support. [`PACK_FILES`] is what decides
//! which of it gets compiled; [`classify`](manifest::classify) only
//! checks that every vendored file has been deliberately sorted into one
//! of the three lists, and fails on any that has not.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use crate::corpus::Corpus;
use crate::manifest::PACK_FILES;
use crate::raw::{RawCard, RawPrinting};
use crate::taboo::TabooLists;

mod clauses;
mod corpus;
mod emit;
mod manifest;
mod notes;
mod raw;
mod reprints;
mod taboo;

const SNAPSHOT_DIR: &str = "data/arkhamdb-snapshot";
const OUTPUT_PATH: &str = "crates/cards/src/generated/cards.rs";
const TRAITS_OUTPUT_PATH: &str = "crates/cards/src/generated/traits.rs";
const NOTES_OUTPUT_PATH: &str = "crates/cards/src/generated/ingestion-notes.txt";
const REPRINTS_OUTPUT_PATH: &str = "crates/cards/src/generated/reprints.rs";
const TABOO_OUTPUT_PATH: &str = "crates/cards/src/generated/taboo.rs";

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

/// Build the corpus from the [`PACK_FILES`] of `snapshot`: every printed card,
/// and no taboo version.
fn read_corpus(snapshot: &Path) -> Result<Corpus, String> {
    let mut raw_cards: Vec<RawCard> = Vec::new();
    for rel in PACK_FILES {
        let path = snapshot.join(rel);
        let raw =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let cards: Vec<RawCard> =
            serde_json::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))?;
        raw_cards.extend(cards);
    }
    corpus::build_corpus(raw_cards)
}

/// Read every taboo list of `snapshot`.
fn read_taboo_lists(snapshot: &Path) -> Result<TabooLists, String> {
    let path = snapshot.join("taboos.json");
    let raw = fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let lists =
        serde_json::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))?;
    TabooLists::new(lists)
}

/// Produce the contents of every generated file from the pinned snapshot
/// under `repo_root`, writing none of them. A snapshot it refuses therefore
/// leaves the checked-in files untouched.
fn generate(repo_root: &Path) -> Result<Generated, String> {
    let snapshot = repo_root.join(SNAPSHOT_DIR);

    let vendored = manifest::vendored_pack_files(&snapshot)?;
    let packs = manifest::read_packs(&snapshot)?;
    manifest::classify(&vendored, &packs).map_err(|ds| {
        let lines: Vec<String> = ds.iter().map(|d| format!("  - {d}")).collect();
        format!(
            "snapshot and manifest disagree ({} discrepancies):\n{}",
            ds.len(),
            lines.join("\n")
        )
    })?;

    let corpus = read_corpus(&snapshot)?;
    let taboo_lists = read_taboo_lists(&snapshot)?;
    let taboo_versions = taboo::versions(&corpus.cards, &taboo_lists)?;
    let cards = taboo::with_versions(corpus.cards, &taboo_versions);

    // Every vendored file, not only the corpus's: a reprint or a parallel is
    // by definition a printing the corpus doesn't hold.
    let mut printings: Vec<(String, RawPrinting)> = Vec::new();
    for rel in &vendored {
        let path = snapshot.join(rel);
        let raw =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let entries: Vec<RawPrinting> =
            serde_json::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))?;
        let rel = manifest::slash_path(rel);
        printings.extend(entries.into_iter().map(|p| (rel.clone(), p)));
    }
    let reprints = reprints::reprint_map(printings.iter().map(|(_, p)| p))?;
    let parallels = reprints::parallel_map(printings.iter().map(|(path, p)| (path.as_str(), p)))?;
    let basic_weaknesses = reprints::basic_weakness_map(printings.iter().map(|(_, p)| p))?;

    Ok(Generated {
        card_count: cards.len(),
        note_count: corpus.notes.len(),
        files: vec![
            GeneratedFile {
                path: OUTPUT_PATH,
                contents: emit::emit(&cards),
            },
            GeneratedFile {
                path: TRAITS_OUTPUT_PATH,
                contents: emit::render_traits(&cards)?,
            },
            GeneratedFile {
                path: NOTES_OUTPUT_PATH,
                contents: emit::render_notes(&corpus.notes),
            },
            GeneratedFile {
                path: REPRINTS_OUTPUT_PATH,
                contents: reprints::render(&reprints, &parallels, &basic_weaknesses),
            },
            GeneratedFile {
                path: TABOO_OUTPUT_PATH,
                contents: taboo::render(&taboo_versions, &taboo_lists),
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

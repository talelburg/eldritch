//! Card-data ingestion CLI.
//!
//! Reads the pinned `ArkhamDB` snapshot at `data/arkhamdb-snapshot/`,
//! normalizes it into Eldritch's card-metadata shape, and emits Rust
//! source at `crates/cards/src/generated/cards.rs`.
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

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use serde::Deserialize;

const SNAPSHOT_DIR: &str = "data/arkhamdb-snapshot";
const OUTPUT_PATH: &str = "crates/cards/src/generated/cards.rs";
const TRAITS_OUTPUT_PATH: &str = "crates/cards/src/generated/traits.rs";

/// Pack files we read: the player files plus their `*_encounter.json`
/// companions (the in-scope Core + Dunwich snapshot). Encounter
/// `scenario`/`story`-type cards have no `CardKind` variant and are
/// skipped in `process_raw`; everything else (locations/acts/agendas/
/// enemies/treacheries/story-assets) is ingested.
const PACK_FILES: &[&str] = &[
    "pack/core/core.json",
    "pack/dwl/dwl.json",
    "pack/dwl/tmm.json",
    "pack/dwl/tece.json",
    "pack/dwl/bota.json",
    "pack/dwl/uau.json",
    "pack/dwl/wda.json",
    "pack/dwl/litas.json",
    "pack/core/core_encounter.json",
    "pack/dwl/dwl_encounter.json",
    "pack/dwl/tmm_encounter.json",
    "pack/dwl/tece_encounter.json",
    "pack/dwl/bota_encounter.json",
    "pack/dwl/uau_encounter.json",
    "pack/dwl/wda_encounter.json",
    "pack/dwl/litas_encounter.json",
];

/// Chapter 1 pack files vendored as **planning input**: pinned so we can
/// see what the engine will eventually have to support, but deliberately
/// not ingested. Widening [`PACK_FILES`] is what makes a pack playable;
/// moving an entry from here to there is the whole promotion.
const REFERENCE_FILES: &[&str] = &[
    "pack/eoe/eoec.json",
    "pack/eoe/eoep.json",
    "pack/fhv/fhvc.json",
    "pack/fhv/fhvp.json",
    "pack/investigator/har.json",
    "pack/investigator/jac.json",
    "pack/investigator/nat.json",
    "pack/investigator/ste.json",
    "pack/investigator/win.json",
    "pack/parallel/aof.json",
    "pack/parallel/aon.json",
    "pack/parallel/aon_encounter.json",
    "pack/parallel/bad.json",
    "pack/parallel/bad_encounter.json",
    "pack/parallel/btb.json",
    "pack/parallel/btb_encounter.json",
    "pack/parallel/enc.json",
    "pack/parallel/enc_encounter.json",
    "pack/parallel/hfa.json",
    "pack/parallel/ltr.json",
    "pack/parallel/ltr_encounter.json",
    "pack/parallel/otr.json",
    "pack/parallel/pap.json",
    "pack/parallel/ptr.json",
    "pack/parallel/rod.json",
    "pack/parallel/rod_encounter.json",
    "pack/parallel/rop.json",
    "pack/parallel/rop_encounter.json",
    "pack/parallel/rtr.json",
    "pack/parallel/rtr_encounter.json",
    "pack/promo/bob.json",
    "pack/promo/dre.json",
    "pack/promo/hoth.json",
    "pack/promo/iotv.json",
    "pack/promo/promo.json",
    "pack/promo/tdg.json",
    "pack/promo/tdor.json",
    "pack/promo/tftbw.json",
    "pack/ptc/apot.json",
    "pack/ptc/apot_encounter.json",
    "pack/ptc/bsr.json",
    "pack/ptc/bsr_encounter.json",
    "pack/ptc/dca.json",
    "pack/ptc/dca_encounter.json",
    "pack/ptc/eotp.json",
    "pack/ptc/eotp_encounter.json",
    "pack/ptc/ptc.json",
    "pack/ptc/ptc_encounter.json",
    "pack/ptc/tpm.json",
    "pack/ptc/tpm_encounter.json",
    "pack/ptc/tuo.json",
    "pack/ptc/tuo_encounter.json",
    "pack/return/rtdwl.json",
    "pack/return/rtdwl_encounter.json",
    "pack/return/rtnotz.json",
    "pack/return/rtnotz_encounter.json",
    "pack/return/rtptc.json",
    "pack/return/rtptc_encounter.json",
    "pack/return/rttcu.json",
    "pack/return/rttcu_encounter.json",
    "pack/return/rttfa.json",
    "pack/return/rttfa_encounter.json",
    "pack/side/blbe.json",
    "pack/side/blbe_encounter.json",
    "pack/side/blob_encounter.json",
    "pack/side/coh_encounter.json",
    "pack/side/cotr_encounter.json",
    "pack/side/film_fatale_encounter.json",
    "pack/side/fof_encounter.json",
    "pack/side/guardians_encounter.json",
    "pack/side/hotel_encounter.json",
    "pack/side/lol_encounter.json",
    "pack/side/mtt_encounter.json",
    "pack/side/tmg_encounter.json",
    "pack/side/wog_encounter.json",
    "pack/tcu/bbt.json",
    "pack/tcu/bbt_encounter.json",
    "pack/tcu/fgg.json",
    "pack/tcu/fgg_encounter.json",
    "pack/tcu/icc.json",
    "pack/tcu/icc_encounter.json",
    "pack/tcu/tcu.json",
    "pack/tcu/tcu_encounter.json",
    "pack/tcu/tsn.json",
    "pack/tcu/tsn_encounter.json",
    "pack/tcu/uad.json",
    "pack/tcu/uad_encounter.json",
    "pack/tcu/wos.json",
    "pack/tcu/wos_encounter.json",
    "pack/tdc/tdcc.json",
    "pack/tdc/tdcp.json",
    "pack/tde/dsm.json",
    "pack/tde/dsm_encounter.json",
    "pack/tde/pnr.json",
    "pack/tde/pnr_encounter.json",
    "pack/tde/sfk.json",
    "pack/tde/sfk_encounter.json",
    "pack/tde/tde.json",
    "pack/tde/tde_encounter.json",
    "pack/tde/tsh.json",
    "pack/tde/tsh_encounter.json",
    "pack/tde/wgd.json",
    "pack/tde/wgd_encounter.json",
    "pack/tde/woc.json",
    "pack/tde/woc_encounter.json",
    "pack/tfa/hote.json",
    "pack/tfa/hote_encounter.json",
    "pack/tfa/sha.json",
    "pack/tfa/sha_encounter.json",
    "pack/tfa/tbb.json",
    "pack/tfa/tbb_encounter.json",
    "pack/tfa/tcoa.json",
    "pack/tfa/tcoa_encounter.json",
    "pack/tfa/tdoy.json",
    "pack/tfa/tdoy_encounter.json",
    "pack/tfa/tfa.json",
    "pack/tfa/tfa_encounter.json",
    "pack/tfa/tof.json",
    "pack/tfa/tof_encounter.json",
    "pack/tic/def.json",
    "pack/tic/def_encounter.json",
    "pack/tic/hhg.json",
    "pack/tic/hhg_encounter.json",
    "pack/tic/itd.json",
    "pack/tic/itd_encounter.json",
    "pack/tic/itm.json",
    "pack/tic/itm_encounter.json",
    "pack/tic/lif.json",
    "pack/tic/lif_encounter.json",
    "pack/tic/lod.json",
    "pack/tic/lod_encounter.json",
    "pack/tic/tic.json",
    "pack/tic/tic_encounter.json",
    "pack/tsk/tskc.json",
    "pack/tsk/tskp.json",
];

/// Pack files present in the snapshot but belonging to neither the
/// corpus nor the Chapter 1 reference set. Two reasons, both documented
/// at length in `data/arkhamdb-snapshot/SOURCE.md`:
///
/// - `core_2026*.json` and the five `investigator_decks_ch2` decks are
///   Chapter 2 content. They ride along because we vendor whole upstream
///   directories, and `pack/investigator/` mixes both chapters.
/// - `rcore.json` is in a Chapter 1 cycle, but all 116 entries are
///   skeletons — code, position, quantity and a pointer at the matching
///   `010xx` card, with no name, type or class. There is nothing to plan
///   against.
///
/// Kept distinct from [`REFERENCE_FILES`] so that anything sampling "every
/// Chapter 1 card" cannot silently draw from Chapter 2.
const OUT_OF_SCOPE_FILES: &[&str] = &[
    "pack/core/core_2026.json",
    "pack/core/core_2026_encounter.json",
    "pack/core/rcore.json",
    "pack/investigator/and.json",
    "pack/investigator/car.json",
    "pack/investigator/mar.json",
    "pack/investigator/mig.json",
    "pack/investigator/tom.json",
];

/// Cycles outside Eldritch's scope: the Asmodee Chapter 2 line. A pack in
/// one of these is not expected to be vendored, so its absence is not a
/// discrepancy.
const OUT_OF_SCOPE_CYCLES: &[&str] = &["core_ch2", "investigator_decks_ch2"];

/// In-scope packs that `packs.json` lists but upstream ships no file for.
/// Each is a new-format Investigator/Campaign Expansion whose
/// `reprint_packs` array names the old-format packs we already vendor —
/// `ArkhamDB` never catalogued content it already has. Without this list
/// the completeness check would demand files that do not exist.
const PACKS_WITHOUT_FILES: &[&str] = &[
    "dwlp", "dwlc", "ptcp", "ptcc", "tfap", "tfac", "tcup", "tcuc", "tdep", "tdec", "ticp", "ticc",
];

/// The three lists that classify every vendored pack file, plus the two
/// exception lists the completeness check needs. Parameterized so tests
/// can exercise [`classify_against`] with small fixtures instead of the
/// real snapshot.
struct Manifest<'a> {
    corpus: &'a [&'a str],
    reference: &'a [&'a str],
    out_of_scope: &'a [&'a str],
    out_of_scope_cycles: &'a [&'a str],
    packs_without_files: &'a [&'a str],
}

const MANIFEST: Manifest<'static> = Manifest {
    corpus: PACK_FILES,
    reference: REFERENCE_FILES,
    out_of_scope: OUT_OF_SCOPE_FILES,
    out_of_scope_cycles: OUT_OF_SCOPE_CYCLES,
    packs_without_files: PACKS_WITHOUT_FILES,
};

/// A disagreement between the vendored snapshot tree and the manifest
/// that classifies it.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Discrepancy {
    /// A pack file is vendored but appears in none of the three lists —
    /// someone added a directory without saying what it is for.
    Unclassified(String),
    /// The manifest lists a file the snapshot does not contain.
    Missing(String),
    /// An in-scope pack from `packs.json` has no vendored file at all.
    MissingPack { code: String, cycle: String },
}

impl fmt::Display for Discrepancy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unclassified(path) => write!(
                f,
                "{path} is vendored but classified nowhere — add it to PACK_FILES, \
                 REFERENCE_FILES or OUT_OF_SCOPE_FILES"
            ),
            Self::Missing(path) => write!(
                f,
                "{path} is listed in the manifest but not vendored — drop the entry \
                 or restore the file"
            ),
            Self::MissingPack { code, cycle } => write!(
                f,
                "pack {code} (cycle {cycle}) is in scope but has no vendored file — \
                 vendor it, or add it to PACKS_WITHOUT_FILES if upstream ships none"
            ),
        }
    }
}

/// Check the vendored snapshot tree against [`MANIFEST`].
///
/// Called from [`generate`], so regenerating the corpus fails fast, and
/// asserted by a test, so a PR that vendors an unclassified directory
/// fails in CI. The latter is the one that matters day to day: the
/// pipeline binary only runs when someone bumps the snapshot.
fn classify(vendored: &[PathBuf], packs: &[RawPack]) -> Result<(), Vec<Discrepancy>> {
    classify_against(vendored, packs, &MANIFEST)
}

/// [`classify`] against an arbitrary manifest. The lists are a parameter
/// so tests can exercise the real logic with four-file fixtures instead
/// of the whole snapshot.
fn classify_against(
    vendored: &[PathBuf],
    packs: &[RawPack],
    manifest: &Manifest<'_>,
) -> Result<(), Vec<Discrepancy>> {
    let present: BTreeSet<String> = vendored.iter().map(|p| slash_path(p)).collect();
    let listed: BTreeSet<String> = manifest
        .corpus
        .iter()
        .chain(manifest.reference)
        .chain(manifest.out_of_scope)
        .map(|s| (*s).to_owned())
        .collect();

    let mut out: Vec<Discrepancy> = Vec::new();
    out.extend(
        present
            .difference(&listed)
            .map(|p| Discrepancy::Unclassified(p.clone())),
    );
    out.extend(
        listed
            .difference(&present)
            .map(|p| Discrepancy::Missing(p.clone())),
    );

    let have: BTreeSet<&str> = present.iter().map(|p| pack_code(p)).collect();
    for p in packs {
        if manifest
            .out_of_scope_cycles
            .contains(&p.cycle_code.as_str())
            || manifest.packs_without_files.contains(&p.code.as_str())
            || have.contains(p.code.as_str())
        {
            continue;
        }
        out.push(Discrepancy::MissingPack {
            code: p.code.clone(),
            cycle: p.cycle_code.clone(),
        });
    }

    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}

/// The pack a file belongs to: its stem, minus the `_encounter` suffix
/// that marks a pack's encounter-side companion file.
fn pack_code(rel: &str) -> &str {
    let file_name = rel.rsplit('/').next().unwrap_or(rel);
    let stem = file_name.strip_suffix(".json").unwrap_or(file_name);
    stem.strip_suffix("_encounter").unwrap_or(stem)
}

/// Snapshot-relative path with forward slashes, so it compares against
/// the manifest's string literals on any platform.
fn slash_path(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Every `*.json` anywhere under the snapshot's `pack/`, as
/// snapshot-relative paths.
///
/// Deliberately recursive rather than assuming upstream's
/// one-directory-per-cycle layout: the point of the classification check
/// is to notice a bump that arrives in an unexpected shape, so a file
/// dropped straight into `pack/` — or nested a level deeper — has to
/// reach [`classify`] and be reported unclassified, not be quietly
/// skipped by the scan.
fn vendored_pack_files(snapshot: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    collect_json(&snapshot.join("pack"), Path::new("pack"), &mut out)?;
    out.sort();
    Ok(out)
}

/// Walk `dir`, appending every `*.json` it contains to `out` as `rel`
/// joined with the file's path relative to `dir`.
fn collect_json(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("reading {}: {e}", dir.display()))?;
        let name = entry.file_name();
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            collect_json(&path, &rel.join(name), out)?;
        } else if path.extension().is_some_and(|e| e == "json") {
            out.push(rel.join(name));
        }
    }
    Ok(())
}

/// The `packs.json` entries the completeness check runs against.
fn read_packs(snapshot: &Path) -> Result<Vec<RawPack>, String> {
    let path = snapshot.join("packs.json");
    let raw = fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))
}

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

    let mut all: BTreeMap<String, NormalizedCard> = BTreeMap::new();

    for rel in PACK_FILES {
        let path = snapshot.join(rel);
        let raw =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let cards: Vec<RawCard> =
            serde_json::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))?;
        for raw in cards {
            process_raw(raw, &mut all, &path)?;
        }
    }

    // Resolve enemy Spawn-location names to location codes now that every
    // card is loaded. Unresolved names (out-of-scope forms like "Any empty
    // location" or "Engaged with Prey") stay None here and warn, and
    // `spawn_lit` turns them into `SpawnLocation::Unrepresented` — a loud
    // stub the engine refuses on, not a silent collapse into "no spawn
    // instruction".
    let loc_index: BTreeMap<String, String> = all
        .values()
        .filter(|c| c.card_type == "Location")
        .map(|c| (c.name.clone(), c.code.clone()))
        .collect();
    let mut resolutions: Vec<(String, Option<String>)> = Vec::new();
    for c in all.values() {
        if let Some(name) = &c.spawn_name {
            if let Some(code) = loc_index.get(name) {
                resolutions.push((c.code.clone(), Some(code.clone())));
            } else {
                eprintln!(
                    "card-data-pipeline: enemy {} ({}): unresolved Spawn location {name:?} \
                     — emitting SpawnLocation::Unrepresented",
                    c.code, c.name
                );
                resolutions.push((c.code.clone(), None));
            }
        }
    }
    for (code, spawn_code) in resolutions {
        if let Some(c) = all.get_mut(&code) {
            c.spawn_code = spawn_code;
        }
    }
    // Warn on Prey lines we parsed but do not model yet.
    for c in all.values() {
        if let PreyParse::Unrecognized(clause) = &c.prey {
            eprintln!(
                "card-data-pipeline: enemy {} ({}): unmodeled Prey clause {clause:?} \
                 — emitting Prey::Default",
                c.code, c.name
            );
        }
    }

    // Warn on a turn-only play restriction without Fast.
    for warning in all.values().filter_map(fast_timing_inconsistency) {
        eprintln!("{warning}");
    }

    Ok(Generated {
        card_count: all.len(),
        files: vec![
            GeneratedFile {
                path: OUTPUT_PATH,
                contents: render(&all),
            },
            GeneratedFile {
                path: TRAITS_OUTPUT_PATH,
                contents: render_traits(&all)?,
            },
        ],
    })
}

/// Per-card pipeline step: skip skeleton entries (no `name`),
/// normalize, then insert deduplicated into the accumulator. The
/// `path` is purely for error-context formatting on `normalize`
/// failures.
fn process_raw(
    raw: RawCard,
    all: &mut BTreeMap<String, NormalizedCard>,
    path: &Path,
) -> Result<(), String> {
    // Skip skeleton entries (codes reserved upstream but no populated
    // card data — name is the cheap presence check).
    if raw.name.is_none() {
        return Ok(());
    }
    // Encounter `scenario` / `story` cards have no `CardKind` variant
    // (e.g. the Gathering reference card 01104 — its symbol effects live
    // in an abilities() impl, not metadata). Skip them like skeletons.
    if matches!(raw.type_code.as_deref(), Some("scenario" | "story")) {
        return Ok(());
    }
    let normalized =
        normalize(raw).map_err(|e| format!("normalizing card in {}: {e}", path.display()))?;
    if let Some(prev) = all.insert(normalized.code.clone(), normalized) {
        return Err(format!("duplicate card code: {}", prev.code));
    }
    Ok(())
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

// ---- upstream JSON schema (only the fields we consume) ------------

/// An entry in `packs.json`. Only the two fields the completeness check
/// needs: which pack, and which cycle it belongs to.
#[derive(Debug, Deserialize)]
struct RawPack {
    code: String,
    cycle_code: String,
}

#[derive(Debug, Deserialize)]
struct RawCard {
    code: String,
    name: Option<String>,
    text: Option<String>,
    back_name: Option<String>,
    back_text: Option<String>,
    traits: Option<String>,
    slot: Option<String>,
    cost: Option<i32>,
    xp: Option<i32>,
    health: Option<u8>,
    sanity: Option<u8>,
    deck_limit: Option<u8>,
    quantity: Option<u8>,
    pack_code: String,
    faction_code: Option<String>,
    type_code: Option<String>,
    skill_willpower: Option<u8>,
    skill_intellect: Option<u8>,
    skill_combat: Option<u8>,
    skill_agility: Option<u8>,
    skill_wild: Option<u8>,
    // Encounter-card stats (locations / acts / agendas / enemies).
    shroud: Option<u8>,
    clues: Option<u8>,
    clues_fixed: Option<bool>,
    victory: Option<u8>,
    doom: Option<u8>,
    enemy_fight: Option<u8>,
    enemy_evade: Option<u8>,
    enemy_damage: Option<u8>,
    enemy_horror: Option<u8>,
    health_per_investigator: Option<bool>,
    subtype_code: Option<String>,
}

// ---- normalized shape we emit -----------------------------------

#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per independent printed keyword or ArkhamDB flag: `clues_fixed` and \
              `health_per_investigator` are ArkhamDB's, the rest are parsed from card text"
)]
struct NormalizedCard {
    code: String,
    name: String,
    class: &'static str,
    card_type: &'static str,
    cost: Option<i8>,
    xp: Option<u8>,
    text: Option<String>,
    back_name: Option<String>,
    back_text: Option<String>,
    traits: Vec<String>,
    slots: Vec<&'static str>,
    skill_willpower: u8,
    skill_intellect: u8,
    skill_combat: u8,
    skill_agility: u8,
    skill_wild: u8,
    health: Option<u8>,
    sanity: Option<u8>,
    deck_limit: u8,
    quantity: u8,
    pack_code: String,
    is_fast: bool,
    play_only_during_turn: bool,
    /// Limited-use tokens parsed from a `Uses (N <kind>)` clause, as
    /// `(count, UsesKind-variant-name, discard_when_empty)`. `None` when absent
    /// or unmodeled.
    uses: Option<(u8, &'static str, bool)>,
    /// "Max N committed per skill test" cap, parsed from text. `None` when
    /// uncapped. Skill-only in scope.
    commit_limit: Option<u8>,
    /// "Commit only to a skill test you are performing." Skill-only in scope.
    commit_only_to_own_test: bool,
    // Encounter-card stats. `clues` (with `clues_fixed`) is a location's
    // starting clues AND an act's advance threshold (same JSON fields);
    // consumer interprets by kind.
    shroud: Option<u8>,
    clues: Option<u8>,
    clues_fixed: bool,
    victory: Option<u8>,
    doom: Option<u8>,
    enemy_fight: Option<u8>,
    enemy_evade: Option<u8>,
    enemy_damage: Option<u8>,
    enemy_horror: Option<u8>,
    health_per_investigator: bool,
    hunter: bool,
    retaliate: bool,
    prey: PreyParse,
    /// Location name parsed from a `Spawn - <name>.` line (pre-resolution).
    spawn_name: Option<String>,
    /// Spawn location code, resolved from `spawn_name` after all cards load.
    /// `None` alongside a `Some(spawn_name)` means the clause did not name an
    /// in-corpus location — `spawn_lit` emits `SpawnLocation::Unrepresented`
    /// for that pair, never `spawn: None`.
    spawn_code: Option<String>,
    weakness: Option<WeaknessKind>,
}

/// Mirrors `card_dsl::card_data::WeaknessKind`, which this crate does not
/// depend on; [`render_weakness`] emits it by variant name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeaknessKind {
    /// `ArkhamDB` subtype `"basicweakness"`.
    Basic,
    /// `ArkhamDB` subtype `"weakness"`: signature, story and campaign
    /// weaknesses alike, since the snapshot records nothing finer.
    Other,
}

/// Map `ArkhamDB`'s `subtype_code` to a weakness kind; any other subtype
/// (or none) is not a weakness.
fn map_weakness(subtype_code: Option<&str>) -> Option<WeaknessKind> {
    match subtype_code {
        Some("basicweakness") => Some(WeaknessKind::Basic),
        Some("weakness") => Some(WeaknessKind::Other),
        _ => None,
    }
}

/// Render a weakness kind as the `CardMetadata.weakness` field literal.
fn render_weakness(weakness: Option<WeaknessKind>) -> &'static str {
    match weakness {
        None => "None",
        Some(WeaknessKind::Basic) => "Some(WeaknessKind::Basic)",
        Some(WeaknessKind::Other) => "Some(WeaknessKind::Other)",
    }
}

fn normalize(raw: RawCard) -> Result<NormalizedCard, String> {
    let name = raw.name.ok_or("missing name")?;
    let class = map_class(raw.faction_code.as_deref(), &raw.code)?;
    let card_type = map_card_type(raw.type_code.as_deref(), &raw.code)?;
    let cost = raw
        .cost
        .map(|n| {
            i8::try_from(n).map_err(|_| format!("cost {n} on card {} doesn't fit in i8", raw.code))
        })
        .transpose()?;

    let is_fast = raw.text.as_deref().is_some_and(is_fast_text);

    // A period, not a timing point: On the Lam 01010's "Play after your turn
    // begins" names a timing point, which `glossary/Fast.md` reads as a
    // triggering condition ("If the instructions specify when/after a timing
    // point, the card may be played as if the described timing point were a
    // triggering condition for playing the card."), so the card's module
    // declares it and this flag stays clear.
    let play_only_during_turn = raw
        .text
        .as_deref()
        .is_some_and(|t| t.contains("Play only during your turn"));

    // Enemy keyword/prey/spawn data parsed from card text (read before
    // `raw.text` is moved into the struct, mirroring `is_fast`).
    let hunter = raw
        .text
        .as_deref()
        .is_some_and(|t| has_keyword(t, "Hunter"));
    let retaliate = raw
        .text
        .as_deref()
        .is_some_and(|t| has_keyword(t, "Retaliate"));
    let prey = raw.text.as_deref().map_or(PreyParse::None, parse_prey);
    let spawn_name = raw.text.as_deref().and_then(parse_spawn_name);
    let uses = raw.text.as_deref().and_then(parse_uses);
    let commit_limit = raw.text.as_deref().and_then(parse_commit_limit);
    let commit_only_to_own_test = raw.text.as_deref().is_some_and(is_commit_only_to_own_test);

    let weakness = map_weakness(raw.subtype_code.as_deref());

    Ok(NormalizedCard {
        code: raw.code,
        name,
        class,
        card_type,
        cost,
        xp: raw.xp.and_then(|n| u8::try_from(n).ok()),
        text: raw.text,
        back_name: raw.back_name,
        back_text: raw.back_text,
        traits: parse_traits(raw.traits.as_deref()),
        slots: parse_slots(raw.slot.as_deref()),
        skill_willpower: raw.skill_willpower.unwrap_or(0),
        skill_intellect: raw.skill_intellect.unwrap_or(0),
        skill_combat: raw.skill_combat.unwrap_or(0),
        skill_agility: raw.skill_agility.unwrap_or(0),
        skill_wild: raw.skill_wild.unwrap_or(0),
        health: raw.health,
        sanity: raw.sanity,
        deck_limit: raw.deck_limit.unwrap_or(0),
        quantity: raw.quantity.unwrap_or(1),
        pack_code: raw.pack_code,
        is_fast,
        play_only_during_turn,
        uses,
        commit_limit,
        commit_only_to_own_test,
        shroud: raw.shroud,
        clues: raw.clues,
        clues_fixed: raw.clues_fixed.unwrap_or(false),
        victory: raw.victory,
        doom: raw.doom,
        enemy_fight: raw.enemy_fight,
        enemy_evade: raw.enemy_evade,
        enemy_damage: raw.enemy_damage,
        enemy_horror: raw.enemy_horror,
        health_per_investigator: raw.health_per_investigator.unwrap_or(false),
        hunter,
        retaliate,
        prey,
        spawn_name,
        spawn_code: None,
        weakness,
    })
}

fn map_class(faction: Option<&str>, code: &str) -> Result<&'static str, String> {
    match faction {
        Some("guardian") => Ok("Guardian"),
        Some("seeker") => Ok("Seeker"),
        Some("rogue") => Ok("Rogue"),
        Some("mystic") => Ok("Mystic"),
        Some("survivor") => Ok("Survivor"),
        Some("neutral") => Ok("Neutral"),
        Some("mythos") => Ok("Mythos"),
        Some(other) => Err(format!("unknown faction_code {other:?} on card {code}")),
        None => Err(format!("missing faction_code on card {code}")),
    }
}

fn map_card_type(type_code: Option<&str>, code: &str) -> Result<&'static str, String> {
    match type_code {
        Some("investigator") => Ok("Investigator"),
        Some("asset") => Ok("Asset"),
        Some("event") => Ok("Event"),
        Some("skill") => Ok("Skill"),
        Some("treachery") => Ok("Treachery"),
        Some("enemy") => Ok("Enemy"),
        Some("location") => Ok("Location"),
        Some("agenda") => Ok("Agenda"),
        Some("act") => Ok("Act"),
        Some("scenario") => Ok("Scenario"),
        Some("story") => Ok("Story"),
        Some(other) => Err(format!("unknown type_code {other:?} on card {code}")),
        None => Err(format!("missing type_code on card {code}")),
    }
}

fn parse_traits(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return Vec::new() };
    raw.split('.')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Parse upstream's `slot` string into a vec of slot variants.
///
/// Upstream notation in Core + Dunwich is one of:
/// - bare slot name: `"Hand"`, `"Accessory"`, `"Ally"`, `"Arcane"`, `"Body"`
/// - multi-slot count: `"Hand x2"` (Shotgun, Lightning Gun, etc.)
///
/// `"Foo xN"` expands to `N` copies of `Foo`. Unknown slot names are
/// dropped silently — Chapter-2 introduced `"Head"` which we don't
/// ingest yet (pipeline reads original Core, not `core_2026`); add a
/// `Head` variant to `card_dsl::card_data::Slot` when widening coverage.
fn parse_slots(raw: Option<&str>) -> Vec<&'static str> {
    let Some(raw) = raw else { return Vec::new() };
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }

    let (name, count) = if let Some((name, suffix)) = raw.rsplit_once(" x") {
        let count = suffix.trim().parse::<usize>().unwrap_or(1);
        (name.trim(), count)
    } else {
        (raw, 1)
    };

    let slot = match name {
        "Hand" => "Hand",
        "Accessory" => "Accessory",
        "Ally" => "Ally",
        "Arcane" => "Arcane",
        "Body" => "Body",
        "Tarot" => "Tarot",
        _ => return Vec::new(),
    };

    vec![slot; count]
}

// ---- code generation --------------------------------------------

fn render(all: &BTreeMap<String, NormalizedCard>) -> String {
    let mut out = String::new();
    out.push_str(GENERATED_HEADER);
    out.push_str(
        "use card_dsl::card_data::{\n    \
         CardCode, CardKind, CardMetadata, Class, ClueValue, HealthValue, Prey, PreyDirection,\n    \
         PreyMeasure, SkillIcons, SkillKind, Skills, Slot, Spawn, SpawnLocation, UseKind, Uses,\n    \
         WeaknessKind,\n};\n\n\
         /// Every card from the pinned snapshot, sorted by code.\n\
         #[must_use]\n\
         pub fn all_cards() -> Vec<CardMetadata> {\n    vec![\n",
    );
    for card in all.values() {
        render_card(&mut out, card);
    }
    out.push_str("    ]\n}\n");
    out
}

/// Render the trait-constants module: one `pub const` per distinct
/// trait across `all`, named by [`trait_constant_name`] and holding the
/// exact parsed trait string, sorted by name.
///
/// The constants come out of the same pass as the card data, so a
/// change to how traits are parsed changes both together.
///
/// # Errors
///
/// A trait the naming rule refuses, or two traits that map to one
/// constant name.
fn render_traits(all: &BTreeMap<String, NormalizedCard>) -> Result<String, String> {
    let traits: BTreeSet<&str> = all
        .values()
        .flat_map(|c| c.traits.iter().map(String::as_str))
        .collect();
    let mut by_name: BTreeMap<String, &str> = BTreeMap::new();
    for t in traits {
        let name = trait_constant_name(t)?;
        if let Some(prev) = by_name.insert(name.clone(), t) {
            return Err(format!(
                "traits {prev:?} and {t:?} both map to the constant {name}"
            ));
        }
    }

    let mut out = String::new();
    out.push_str(TRAITS_HEADER);
    for (name, t) in &by_name {
        let _ = writeln!(out, "pub const {name}: &str = {};", str_lit(t));
    }
    Ok(out)
}

/// The constant name for a trait: uppercased, spaces become `_`
/// (`Ancient One` → `ANCIENT_ONE`).
///
/// Only ASCII letters and spaces are accepted, and the name must start
/// with a letter. Anything else (`R'lyeh`, `Mi-Go`, `Montréal`, `???`)
/// is refused, naming the trait, so that the snapshot bump that first
/// brings one into the corpus decides how to spell it rather than
/// inheriting a guess.
///
/// # Errors
///
/// An empty trait, one that does not start with a letter, or one with
/// a character outside `[A-Za-z ]`.
fn trait_constant_name(t: &str) -> Result<String, String> {
    if !t.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err(format!(
            "trait {t:?} has no constant name: it must start with an ASCII letter"
        ));
    }
    if let Some(bad) = t.chars().find(|c| !(c.is_ascii_alphabetic() || *c == ' ')) {
        return Err(format!(
            "trait {t:?} has no constant name: {bad:?} is outside [A-Za-z ]; \
             extend `trait_constant_name` deliberately"
        ));
    }
    Ok(t.to_ascii_uppercase().replace(' ', "_"))
}

/// Write a single [`CardMetadata`] literal into `out`.
///
/// Split out from [`render_card`] so the snapshot test can call it
/// against a synthetic [`NormalizedCard`] without running the full
/// pipeline.
#[cfg(test)]
fn emit_card(out: &mut String, c: &NormalizedCard) {
    render_card(out, c);
}

fn render_card(out: &mut String, c: &NormalizedCard) {
    let _ = writeln!(out, "        CardMetadata {{");
    let _ = writeln!(
        out,
        "            code: CardCode::from_static({}),",
        str_lit(&c.code)
    );
    let _ = writeln!(out, "            name: {}.to_owned(),", str_lit(&c.name));
    let _ = writeln!(out, "            traits: {},", string_vec(&c.traits));
    let _ = writeln!(
        out,
        "            text: {},",
        opt_owned_str(c.text.as_deref())
    );
    let _ = writeln!(
        out,
        "            back_name: {},",
        opt_owned_str(c.back_name.as_deref())
    );
    let _ = writeln!(
        out,
        "            back_text: {},",
        opt_owned_str(c.back_text.as_deref())
    );
    let _ = writeln!(
        out,
        "            pack_code: {}.to_owned(),",
        str_lit(&c.pack_code)
    );
    let _ = writeln!(
        out,
        "            weakness: {},",
        render_weakness(c.weakness)
    );
    let _ = writeln!(out, "            kind: {},", render_kind(c));
    let _ = writeln!(out, "        }},");
}

/// Render the `CardKind` literal for `c`, dispatched on its card type.
///
/// Enemy `hunter`/`retaliate`/`prey`/`spawn`/`health` are parsed from card
/// text; `surge`/`peril` emit a `false` default (TODO(#138): parse the surge
/// and peril keywords).
fn render_kind(c: &NormalizedCard) -> String {
    let icons = format!(
        "SkillIcons {{ willpower: {}, intellect: {}, combat: {}, agility: {}, wild: {} }}",
        c.skill_willpower, c.skill_intellect, c.skill_combat, c.skill_agility, c.skill_wild,
    );
    match c.card_type {
        "Investigator" => format!(
            "CardKind::Investigator {{ class: Class::{}, \
             skills: Skills {{ willpower: {}, intellect: {}, combat: {}, agility: {} }}, \
             health: {}, sanity: {} }}",
            c.class,
            i8::try_from(c.skill_willpower).unwrap_or(0),
            i8::try_from(c.skill_intellect).unwrap_or(0),
            i8::try_from(c.skill_combat).unwrap_or(0),
            i8::try_from(c.skill_agility).unwrap_or(0),
            c.health.unwrap_or(0),
            c.sanity.unwrap_or(0),
        ),
        "Asset" => format!(
            "CardKind::Asset {{ class: Class::{}, cost: {}, xp: {}, slots: {}, \
             health: {}, sanity: {}, skill_icons: {}, is_fast: {}, deck_limit: {}, uses: {}, \
             play_only_during_turn: {} }}",
            c.class,
            opt_i8(c.cost),
            opt_u8(c.xp),
            slot_vec(&c.slots),
            opt_u8(c.health),
            opt_u8(c.sanity),
            icons,
            c.is_fast,
            c.deck_limit,
            uses_lit(c.uses),
            c.play_only_during_turn,
        ),
        "Event" => format!(
            "CardKind::Event {{ class: Class::{}, cost: {}, xp: {}, \
             skill_icons: {}, is_fast: {}, deck_limit: {}, play_only_during_turn: {} }}",
            c.class,
            opt_i8(c.cost),
            opt_u8(c.xp),
            icons,
            c.is_fast,
            c.deck_limit,
            c.play_only_during_turn,
        ),
        "Skill" => format!(
            "CardKind::Skill {{ class: Class::{}, xp: {}, skill_icons: {}, deck_limit: {}, \
             commit_limit: {}, commit_only_to_own_test: {} }}",
            c.class,
            opt_u8(c.xp),
            icons,
            c.deck_limit,
            opt_u8(c.commit_limit),
            c.commit_only_to_own_test,
        ),
        "Enemy" => format!(
            "CardKind::Enemy {{ fight: {}, evade: {}, damage: {}, horror: {}, \
             health: {}, victory: {}, spawn: {}, surge: false, peril: false, \
             hunter: {}, retaliate: {}, prey: {}, quantity: {} }}",
            c.enemy_fight.unwrap_or(0),
            c.enemy_evade.unwrap_or(0),
            c.enemy_damage.unwrap_or(0),
            c.enemy_horror.unwrap_or(0),
            health_value_opt_lit(c.health, c.health_per_investigator),
            opt_u8(c.victory),
            spawn_lit(c.spawn_name.as_deref(), c.spawn_code.as_deref()),
            c.hunter,
            c.retaliate,
            prey_lit(&c.prey),
            c.quantity,
        ),
        "Treachery" => format!(
            "CardKind::Treachery {{ surge: false, peril: false, quantity: {} }}",
            c.quantity,
        ),
        "Location" => format!(
            "CardKind::Location {{ shroud: {}, printed_clues: {}, victory: {} }}",
            c.shroud.unwrap_or(0),
            clue_value_lit(c.clues.unwrap_or(0), c.clues_fixed),
            opt_u8(c.victory),
        ),
        "Act" => format!(
            "CardKind::Act {{ printed_clues: {}, victory: {} }}",
            opt_clue_value_lit(c.clues, c.clues_fixed),
            opt_u8(c.victory),
        ),
        "Agenda" => format!(
            "CardKind::Agenda {{ doom_threshold: {} }}",
            c.doom.unwrap_or(0),
        ),
        other => panic!(
            "card {}: card_type {other:?} has no CardKind variant \
             (`scenario`/`story` are skipped in process_raw)",
            c.code
        ),
    }
}

fn str_lit(s: &str) -> String {
    // Use Rust's debug formatting which produces a properly escaped
    // double-quoted string literal for arbitrary unicode.
    format!("{s:?}")
}

fn opt_owned_str(s: Option<&str>) -> String {
    match s {
        Some(text) => format!("Some({}.to_owned())", str_lit(text)),
        None => "None".into(),
    }
}

fn opt_i8(v: Option<i8>) -> String {
    match v {
        Some(n) => format!("Some({n})"),
        None => "None".into(),
    }
}

fn opt_u8(v: Option<u8>) -> String {
    match v {
        Some(n) => format!("Some({n})"),
        None => "None".into(),
    }
}

/// Emit the `Option<Uses>` literal for an asset's parsed `uses`.
fn uses_lit(uses: Option<(u8, &'static str, bool)>) -> String {
    match uses {
        Some((count, variant, discard_when_empty)) => format!(
            "Some(Uses {{ kind: UseKind::{variant}, count: {count}, \
             discard_when_empty: {discard_when_empty} }})"
        ),
        None => "None".into(),
    }
}

/// Emit the `ClueValue` literal for a location's or an act's clues.
fn clue_value_lit(clues: u8, fixed: bool) -> String {
    if fixed {
        format!("ClueValue::Fixed({clues})")
    } else {
        format!("ClueValue::PerInvestigator({clues})")
    }
}

/// Emit the `Option<ClueValue>` literal for an act's clues: `None` when the
/// act prints no clue value (it advances on a non-clue objective).
fn opt_clue_value_lit(clues: Option<u8>, fixed: bool) -> String {
    match clues {
        Some(n) => format!("Some({})", clue_value_lit(n, fixed)),
        None => "None".into(),
    }
}

/// Strip `ArkhamDB` bold markup so keyword lines can be matched plainly.
fn strip_html_bold(s: &str) -> String {
    s.replace("<b>", "").replace("</b>", "")
}

/// Whether printed text carries the `Fast` keyword: `Fast.` starting the
/// text, a line, or a sentence on a line. Keyword prefixes come
/// before it on the same line (Ace in the Hole 02266, `Exceptional. Fast.`)
/// or on lines of their own (On the Lam 01010, `"Skids" O'Toole deck
/// only.\nFast.`), so a text-start check alone misses both. A `[fast]`
/// ability icon is a different thing and never matches.
fn is_fast_text(text: &str) -> bool {
    text.starts_with("Fast ")
        || text.lines().any(|line| {
            std::iter::once(0)
                .chain(line.match_indices(". ").map(|(i, sep)| i + sep.len()))
                .any(|start| line[start..].starts_with("Fast."))
        })
}

/// A card printing "Play only during your turn" but not read as Fast is
/// almost certainly a Fast keyword `is_fast_text` failed to find: a non-Fast
/// card can only be played as an action during its owner's turn already, so
/// the restriction would add nothing. Returns the warning to print.
fn fast_timing_inconsistency(card: &NormalizedCard) -> Option<String> {
    (card.play_only_during_turn && !card.is_fast).then(|| {
        format!(
            "card-data-pipeline: {} ({}): play_only_during_turn is set but is_fast is not \
             — check the text for a Fast keyword the parser missed",
            card.code, card.name
        )
    })
}

/// True if `text` contains the standalone keyword token `"<kw>."`
/// (e.g. `"Hunter."`). Bold tags are stripped first.
fn has_keyword(text: &str, keyword: &str) -> bool {
    strip_html_bold(text).contains(&format!("{keyword}."))
}

/// Parse a printed `Uses (N <kind>)` clause into `(count, variant)`, where
/// `variant` is the `UsesKind` Rust variant name for code emission. Returns
/// `None` when absent; warns + returns `None` for an unmodeled kind rather
/// than silently approximating.
fn parse_uses(text: &str) -> Option<(u8, &'static str, bool)> {
    let plain = strip_html_bold(text);
    let start = plain.find("Uses (")? + "Uses (".len();
    let inner = &plain[start..];
    let end = inner.find(')')?;
    let body = inner[..end].trim(); // e.g. "4 ammo"
    let (num, kind) = body.split_once(' ')?;
    let count: u8 = num.trim().parse().ok()?;
    let kind_word = kind.trim().to_ascii_lowercase();
    let variant = match kind_word.as_str() {
        "ammo" => "Ammo",
        "charges" => "Charges",
        "secrets" => "Secrets",
        "supplies" => "Supplies",
        other => {
            eprintln!("warning: unmodeled Uses kind {other:?}; emitting uses: None");
            return None;
        }
    };
    // "If <name> has no <kind>, discard it." — a templated depletion clause
    // (RR p.27); tie it to this card's own uses-kind so an unrelated "discard
    // it" elsewhere doesn't trip it.
    let lower = plain.to_ascii_lowercase();
    let discard_when_empty =
        lower.contains(&format!("has no {kind_word}")) && lower.contains("discard");
    Some((count, variant, discard_when_empty))
}

/// Parse a printed `Max N committed per skill test` clause into the cap
/// `N`. Returns `None` when absent (the card is uncapped). The phrase is
/// fixed across the cards that carry it, so a literal scan suffices.
fn parse_commit_limit(text: &str) -> Option<u8> {
    let plain = strip_html_bold(text);
    let start = plain.find("Max ")? + "Max ".len();
    let inner = &plain[start..];
    let end = inner.find(" committed per skill test")?;
    inner[..end].trim().parse().ok()
}

/// Whether `text` prints *"Commit only to a skill test you are performing."*
/// (Opportunist 01053). The phrase is fixed, so a literal scan suffices.
fn is_commit_only_to_own_test(text: &str) -> bool {
    strip_html_bold(text).contains("Commit only to a skill test you are performing")
}

/// Parsed Prey line. `None` = no printed prey (emit `Prey::Default`);
/// `Unrecognized` = a "Prey - …" form we don't model yet (emit
/// `Prey::Default` + warn, matching `surge`/`peril`'s default-stub).
#[derive(Debug, PartialEq, Eq)]
enum PreyParse {
    None,
    /// `Prey - Highest [<skill>]`; payload is the `SkillKind` ident.
    HighestSkill(&'static str),
    /// `Prey - Lowest remaining health`.
    LowestRemainingHealth,
    /// `Prey - Bearer only` (the basic weaknesses 01101–01103).
    BearerOnly,
    /// A "Prey - …" clause not yet modeled (the clause text, trimmed).
    Unrecognized(String),
}

/// Parse an enemy's Prey line out of `text`.
fn parse_prey(text: &str) -> PreyParse {
    let stripped = strip_html_bold(text);
    let Some(rest) = stripped.split("Prey - ").nth(1) else {
        return PreyParse::None;
    };
    // The clause runs to the next period.
    let clause = rest.split('.').next().unwrap_or("").trim();
    match clause {
        "Highest [willpower]" => PreyParse::HighestSkill("Willpower"),
        "Highest [intellect]" => PreyParse::HighestSkill("Intellect"),
        "Highest [combat]" => PreyParse::HighestSkill("Combat"),
        "Highest [agility]" => PreyParse::HighestSkill("Agility"),
        "Lowest remaining health" => PreyParse::LowestRemainingHealth,
        "Bearer only" => PreyParse::BearerOnly,
        other => PreyParse::Unrecognized(other.to_owned()),
    }
}

/// Emit the `Prey` literal for a parsed prey line.
fn prey_lit(p: &PreyParse) -> String {
    match p {
        // TODO(#1131): an unrecognised clause should not ingest as `Default`.
        PreyParse::None | PreyParse::Unrecognized(_) => "Prey::Default".to_owned(),
        PreyParse::HighestSkill(skill) => format!(
            "Prey::Ranked {{ direction: PreyDirection::Highest, \
             measure: PreyMeasure::Skill(SkillKind::{skill}) }}"
        ),
        PreyParse::LowestRemainingHealth => "Prey::Ranked { direction: PreyDirection::Lowest, \
             measure: PreyMeasure::RemainingHealth }"
            .to_owned(),
        PreyParse::BearerOnly => "Prey::BearerOnly".to_owned(),
    }
}

/// Parse the location name from a `Spawn - <name>.` line, if present.
fn parse_spawn_name(text: &str) -> Option<String> {
    let stripped = strip_html_bold(text);
    let rest = stripped.split("Spawn - ").nth(1)?;
    Some(rest.split('.').next().unwrap_or("").trim().to_owned())
}

/// Emit the `Option<Spawn>` literal for an enemy's spawn instruction.
///
/// Three cases, and the middle one is the point: `spawn: None` is the
/// *positive* rule "this card prints no Spawn line", so it is emitted only
/// when `spawn_name` is absent. A printed clause we could not resolve to a
/// location code becomes `SpawnLocation::Unrepresented`, which the engine
/// refuses on, rather than collapsing into the no-instruction rule and
/// spawning the enemy engaged with the drawer.
fn spawn_lit(spawn_name: Option<&str>, spawn_code: Option<&str>) -> String {
    match (spawn_name, spawn_code) {
        (None, _) => "None".to_owned(),
        (Some(_), Some(code)) => format!(
            "Some(Spawn {{ location: SpawnLocation::Specific(CardCode::from_static({})) }})",
            str_lit(code)
        ),
        (Some(name), None) => format!(
            "Some(Spawn {{ location: SpawnLocation::Unrepresented({}.to_owned()) }})",
            str_lit(name)
        ),
    }
}

/// Emit the `Option<HealthValue>` literal for an enemy's health, mirroring
/// `clue_value_lit`. Polarity is the opposite of clues: per-investigator
/// only when `ArkhamDB`'s `health_per_investigator` is set.
fn health_value_opt_lit(health: Option<u8>, per_investigator: bool) -> String {
    match health {
        None => "None".to_owned(),
        Some(n) if per_investigator => format!("Some(HealthValue::PerInvestigator({n}))"),
        Some(n) => format!("Some(HealthValue::Fixed({n}))"),
    }
}

fn string_vec(xs: &[String]) -> String {
    if xs.is_empty() {
        return "Vec::new()".into();
    }
    let inner = xs
        .iter()
        .map(|s| format!("{}.to_owned()", str_lit(s)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("vec![{inner}]")
}

fn slot_vec(xs: &[&str]) -> String {
    if xs.is_empty() {
        return "Vec::new()".into();
    }
    let inner = xs
        .iter()
        .map(|s| format!("Slot::{s}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("vec![{inner}]")
}

const GENERATED_HEADER: &str = "\
//! GENERATED FILE — do not edit by hand.
//!
//! Produced by `cargo run -p card-data-pipeline` from the pinned
//! snapshot at `data/arkhamdb-snapshot/`. To refresh, re-run the
//! pipeline; review the diff in your PR.

#![expect(
    clippy::too_many_lines,
    reason = \"`all_cards` is one generated literal per corpus card\"
)]

";

const TRAITS_HEADER: &str = "\
//! GENERATED FILE — do not edit by hand.
//!
//! Produced by `cargo run -p card-data-pipeline` from the pinned
//! snapshot at `data/arkhamdb-snapshot/`: one constant per distinct
//! trait in the corpus, holding the exact trait string the card data
//! carries. Unused constants are expected.

";

#[cfg(test)]
mod tests;

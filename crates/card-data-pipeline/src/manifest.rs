//! The snapshot manifest: which vendored pack files the pipeline ingests, and
//! the check that every one of them is accounted for.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fmt, fs};

use crate::raw::RawPack;

/// Pack files we read: the player files plus their `*_encounter.json`
/// companions (the in-scope Core + Dunwich snapshot). Encounter
/// `scenario`/`story`-type cards have no `CardKind` variant and are
/// skipped in [`build_corpus`](crate::corpus::build_corpus); everything
/// else (locations/acts/agendas/enemies/treacheries/story-assets) is
/// ingested.
pub(crate) const PACK_FILES: &[&str] = &[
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
pub(crate) enum Discrepancy {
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
/// Called from [`generate`](crate::generate), so regenerating the corpus fails fast, and
/// asserted by a test, so a PR that vendors an unclassified directory
/// fails in CI. The latter is the one that matters day to day: the
/// pipeline binary only runs when someone bumps the snapshot.
pub(crate) fn classify(vendored: &[PathBuf], packs: &[RawPack]) -> Result<(), Vec<Discrepancy>> {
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
pub(crate) fn slash_path(p: &Path) -> String {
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
pub(crate) fn vendored_pack_files(snapshot: &Path) -> Result<Vec<PathBuf>, String> {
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
pub(crate) fn read_packs(snapshot: &Path) -> Result<Vec<RawPack>, String> {
    let path = snapshot.join("packs.json");
    let raw = fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))
}

#[cfg(test)]
mod tests;

//! The reprint map, the parallel investigators and the basic weaknesses:
//! which card each printing outside the corpus stands for, and which
//! printings the campaign supplies.
//!
//! A deck built on arkham.build or `ArkhamDB` names a reprint by its own
//! code, such as the Revised Core's Roland Banks 01501. The importer maps it
//! to the corpus card it reprints, and leaves out a basic weakness from any
//! cycle, so these tables are read from every vendored pack file, not only
//! the corpus's.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::raw::RawPrinting;

/// The directory whose `alternate_of` entries are parallel investigators.
/// `rcore.json` carries `alternate_of` too, on its five reprinted
/// investigators, which are reprints rather than parallels.
const PARALLEL_DIR: &str = "pack/parallel/";

/// Every reprint, mapped to the first printing it reprints, keyed by the
/// reprint's code.
///
/// A reprint of a reprint resolves to the first printing (60169 → 12025 →
/// 01025), so one lookup finds the original. A code listed twice must name
/// the same card both times.
///
/// # Errors
///
/// A code listed twice with different originals, or a cycle of reprints.
pub(crate) fn reprint_map<'a>(
    printings: impl IntoIterator<Item = &'a RawPrinting>,
) -> Result<BTreeMap<String, String>, String> {
    let direct = code_map(
        printings
            .into_iter()
            .filter_map(|p| Some((&p.code, p.duplicate_of.as_ref()?))),
        "duplicate_of",
    )?;
    direct
        .keys()
        .map(|reprint| {
            let mut original = &direct[reprint];
            let mut hops = 0;
            while let Some(next) = direct.get(original) {
                hops += 1;
                if hops > direct.len() {
                    return Err(format!("the reprints of {reprint} form a cycle"));
                }
                original = next;
            }
            Ok((reprint.clone(), original.clone()))
        })
        .collect()
}

/// Every parallel investigator, mapped to the investigator it is a parallel
/// of, keyed by the parallel's code. Reads only the entries of files under
/// `pack/parallel/`; `printings` pairs each entry with its snapshot-relative
/// path.
///
/// # Errors
///
/// A code listed twice with different investigators.
pub(crate) fn parallel_map<'a>(
    printings: impl IntoIterator<Item = (&'a str, &'a RawPrinting)>,
) -> Result<BTreeMap<String, String>, String> {
    code_map(
        printings
            .into_iter()
            .filter(|(path, _)| path.starts_with(PARALLEL_DIR))
            .filter_map(|(_, p)| Some((&p.code, p.alternate_of.as_ref()?))),
        "alternate_of",
    )
}

/// The `subtype_code` that marks a basic weakness.
const BASIC_WEAKNESS: &str = "basicweakness";

/// Every basic weakness, mapped to its name, keyed by its code. An entry
/// with no name, a reprint's skeleton, is left out: a deck naming the reprint
/// is mapped to the card it reprints first.
///
/// # Errors
///
/// A code listed twice with different names.
pub(crate) fn basic_weakness_map<'a>(
    printings: impl IntoIterator<Item = &'a RawPrinting>,
) -> Result<BTreeMap<String, String>, String> {
    code_map(
        printings
            .into_iter()
            .filter(|p| p.subtype_code.as_deref() == Some(BASIC_WEAKNESS))
            .filter_map(|p| Some((&p.code, p.name.as_ref()?))),
        "name",
    )
}

/// Collect `(code, target)` pairs, refusing a code that names two targets.
fn code_map<'a>(
    pairs: impl Iterator<Item = (&'a String, &'a String)>,
    field: &str,
) -> Result<BTreeMap<String, String>, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for (code, target) in pairs {
        if let Some(prev) = out.insert(code.clone(), target.clone()) {
            if prev != *target {
                return Err(format!(
                    "{code} is listed twice with different `{field}`: {prev} and {target}"
                ));
            }
        }
    }
    Ok(out)
}

/// Render the module holding the three tables, each sorted by its key so
/// the lookups in `cards::reprints` can binary-search it.
pub(crate) fn render(
    reprints: &BTreeMap<String, String>,
    parallels: &BTreeMap<String, String>,
    basic_weaknesses: &BTreeMap<String, String>,
) -> String {
    let mut out = String::new();
    out.push_str(HEADER);
    render_table(
        &mut out,
        "/// Every reprint in the snapshot, from its code to the first printing's,\n\
         /// sorted by the reprint's code.",
        "REPRINTS",
        reprints,
    );
    out.push('\n');
    render_table(
        &mut out,
        "/// Every parallel investigator in `pack/parallel`, from its code to the\n\
         /// investigator it is a parallel of, sorted by the parallel's code.",
        "PARALLEL_INVESTIGATORS",
        parallels,
    );
    out.push('\n');
    render_table(
        &mut out,
        "/// Every basic weakness in the snapshot, from its code to its name,\n\
         /// sorted by its code.",
        "BASIC_WEAKNESSES",
        basic_weaknesses,
    );
    out
}

fn render_table(out: &mut String, doc: &str, name: &str, table: &BTreeMap<String, String>) {
    let _ = writeln!(out, "{doc}");
    let _ = writeln!(out, "pub(crate) const {name}: &[(&str, &str)] = &[");
    for (key, value) in table {
        let _ = writeln!(out, "    ({key:?}, {value:?}),");
    }
    out.push_str("];\n");
}

const HEADER: &str = "\
//! GENERATED FILE — do not edit by hand.
//!
//! Produced by `cargo run -p card-data-pipeline` from the `duplicate_of`,
//! `alternate_of` and `subtype_code` fields of every pack file in the pinned
//! snapshot at `data/arkhamdb-snapshot/`. Read the tables through
//! `cards::reprints`.

";

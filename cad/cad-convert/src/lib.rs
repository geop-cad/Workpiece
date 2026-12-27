//! Reads the files of other CAD programs as Workpiece parts.
//!
//! A `.wpc` file is a list of steps that Workpiece builds the part from;
//! it holds no geometry. So a file's history becomes steps, the part is
//! built, and what it builds to is measured against the file's final
//! shape. Where a feature has no steps yet, or the shapes are not the
//! same, the final shape is imported instead, from a STEP file beside
//! the part, and it is said why.
//!
//! * [`source`]: the file, read by [cadmpeg](https://github.com/cadmpeg/cadmpeg).
//!   All that depends on it is there.
//! * [`history`]: the history as this crate takes it.
//! * [`sketch`], [`map`]: that history as steps.
//! * [`check`]: the result against the final shape.
//!
//! cadmpeg is large: only the desktop application depends on this crate.

pub mod check;
pub mod history;
pub mod map;
mod reader;
pub mod sketch;
pub mod source;

use std::path::Path;

use workpiece_ops_step::{ImportStep, ImportStepArgs};
use workpiece_part::Part;

use map::{Fate, Outcome};

/// How sure it is that the part is the design.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The history was rebuilt, and measures as the final shape does.
    Rebuilt,
    /// The history was rebuilt, but there is nothing to hold it against:
    /// why.
    Unchecked(String),
    /// The final shape is imported: why.
    Imported(String),
}

/// A design converted.
pub struct Converted {
    /// The part.
    pub part: Part,
    /// The final shape, which the part imports, if it does.
    pub step: Option<String>,
    /// What became of each feature.
    pub outcomes: Vec<Outcome>,
    /// How sure the result is.
    pub verdict: Verdict,
}

/// Converts `history` (none for a design without one), of the final
/// shape `step`. The part names the STEP file it may import `beside`.
pub fn convert(
    history: Option<&history::History>,
    step: anyhow::Result<String>,
    beside: &str,
) -> anyhow::Result<Converted> {
    let history = history.filter(|h| !h.features.is_empty());
    let mapped = history.map(map::part).transpose()?;
    let (step, want) = match step.and_then(|s| Ok((measured(&s)?, s))) {
        Ok((sizes, step)) => (Some(step), Ok(sizes)),
        Err(e) => (None, Err(format!("{e:#}"))),
    };
    let why = match &mapped {
        None => "the design has no history".to_owned(),
        Some(m) => match (&m.stopped, &want) {
            (Some(why), _) => format!("not all of its history has steps: {why}"),
            (None, Ok(want)) => match check::difference(&check::sizes(&m.world)?, want) {
                Some(how) => format!("rebuilt, it is not the design: {how}"),
                None => String::new(),
            },
            (None, Err(_)) => match &m.doubt {
                Some(doubt) => format!("nothing to check it against, and {doubt}"),
                None => String::new(),
            },
        },
    };
    let mut outcomes = mapped
        .as_ref()
        .map(|m| m.outcomes.clone())
        .unwrap_or_default();
    if let (Some(m), true) = (mapped, why.is_empty()) {
        return Ok(Converted {
            part: m.part,
            step: None,
            outcomes,
            verdict: match want {
                Ok(_) => Verdict::Rebuilt,
                Err(e) => Verdict::Unchecked(e),
            },
        });
    }
    let Some(step) = step else {
        let no = want.err().unwrap_or_default();
        anyhow::bail!("{why}; and its final shape cannot be imported: {no}");
    };
    for o in outcomes.iter_mut().filter(|o| o.fate == Fate::Mapped) {
        o.fate = Fate::Frozen;
        o.steps.clear();
        o.notes.push("the whole part is imported".to_owned());
    }
    Ok(Converted {
        part: Part::new(vec![import(beside)]),
        step: Some(step),
        outcomes,
        verdict: Verdict::Imported(why),
    })
}

fn import(path: &str) -> workpiece_part::AnyOperation {
    ImportStep {
        id: "imported".to_owned(),
        args: ImportStepArgs {
            path: path.to_owned(),
        },
    }
    .into()
}

/// The shape of a STEP file, as Workpiece imports it.
pub fn imported(step: &str) -> anyhow::Result<std::sync::Arc<workpiece_core::World>> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("shape.step");
    std::fs::write(&path, step)?;
    map::build(&Part::new(vec![import(&path.to_string_lossy())]))
}

/// Measures the shape of a STEP file, as Workpiece imports it.
fn measured(step: &str) -> anyhow::Result<check::Sizes> {
    let sizes = check::sizes(&*imported(step)?)?;
    anyhow::ensure!(sizes.pieces > 0, "it has no solids");
    Ok(sizes)
}

/// Reads the file at `input` as a part, naming the STEP file it may need
/// `beside` the part.
pub fn convert_file(input: &Path, beside: &str) -> anyhow::Result<Converted> {
    let read = source::read(input)?;
    anyhow::ensure!(!read.is_assembly(), "assemblies are not supported yet");
    convert(read.history().as_ref(), read.step(), beside)
}

/// The endings of the files that can be read.
const ENDINGS: [&str; 11] = [
    "sldprt",
    "f3d",
    "ipt",
    "prt",
    "catpart",
    "fcstd",
    "onshape-bundle",
    "par",
    "psm",
    "sldasm",
    "iam",
];

/// Whether `path` ends as a file of another CAD program that can be read
/// does. (Creo ends its files with a number besides: `part.prt.3`.)
pub fn is_foreign(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    let name = match lower.rsplit_once('.') {
        Some((name, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => lower.as_str(),
    };
    ENDINGS
        .iter()
        .any(|e| name.strip_suffix(e).is_some_and(|n| n.ends_with('.')))
}

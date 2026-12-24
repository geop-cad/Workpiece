//! Converts one file, and says what became of each feature:
//! `cargo run --release -p workpiece-convert --example convert -- convert part.f3d -o part.wpc`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, bail};
use serde_json::{Value, json};
use workpiece_convert::{Converted, Verdict, convert_file};

const USAGE: &str = "\
convert convert FILE [-o PART.wpc] [--json]

Writes a Workpiece part from a file of another CAD program. Where its history
cannot be rebuilt, the part imports the final shape from a STEP file
written beside it, and the report says why.";

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> anyhow::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    match args.first().map(String::as_str) {
        Some("convert") => {
            let input = args.get(1).filter(|a| !a.starts_with('-')).context(USAGE)?;
            let input = Path::new(input);
            let out = args.iter().position(|a| a == "-o");
            let out = match out {
                Some(k) => PathBuf::from(args.get(k + 1).context(USAGE)?),
                None => input.with_extension("wpc"),
            };
            let beside = out.with_extension("step");
            let name = beside.file_name().context("no name for the part")?;
            let done = convert_file(input, &name.to_string_lossy())?;
            std::fs::write(&out, done.part.to_text()?)
                .with_context(|| format!("writing {}", out.display()))?;
            if let Some(step) = &done.step {
                std::fs::write(&beside, step)
                    .with_context(|| format!("writing {}", beside.display()))?;
            }
            if json {
                println!("{}", report(&done));
            } else {
                say(&done, &out);
            }
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}

fn verdict(done: &Converted) -> (&'static str, &str) {
    match &done.verdict {
        Verdict::Rebuilt => ("rebuilt", ""),
        Verdict::Unchecked(why) => ("unchecked", why),
        Verdict::Imported(why) => ("imported", why),
    }
}

fn report(done: &Converted) -> Value {
    let (result, why) = verdict(done);
    let features: Vec<Value> = done
        .outcomes
        .iter()
        .map(|o| {
            json!({ "source_id": o.id, "name": o.name, "kind": o.kind,
                "outcome": o.fate.name(), "steps": o.steps, "notes": o.notes })
        })
        .collect();
    json!({ "result": result, "why": why, "features": features })
}

fn say(done: &Converted, out: &Path) {
    let (result, why) = verdict(done);
    let colon = if why.is_empty() { "" } else { ": " };
    println!("{}: {result}{colon}{why}", out.display());
    for o in &done.outcomes {
        println!("  {:<10} {} ({})", o.fate.name(), o.name, o.kind);
        for note in &o.notes {
            println!("             {note}");
        }
    }
}

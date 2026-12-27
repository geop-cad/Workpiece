//! What of one file of another CAD program can be read, rebuilt and held
//! against the shape it keeps, as a line of JSON, each stage by itself:
//! `survey part.sldprt [the same.step]`. `bench/convert` runs it over a
//! folder of files.

use std::path::Path;
use std::time::Instant;

use serde_json::{Value, json};
use workpiece_convert::{check, imported, map, source};
use workpiece_core::World;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let file = args
        .first()
        .ok_or_else(|| anyhow::anyhow!("survey FILE [STEP]"))?;
    let mut out = json!({ "file": file });
    // (Each stage is said as it is done: what a crash or a time limit
    // leaves is what came before it.)
    let mut say = |key: &str, value: Value| {
        out[key] = value;
        println!("{out}");
    };
    let start = Instant::now();
    let read = match source::read(Path::new(file)) {
        Ok(read) => read,
        Err(e) => {
            say("unreadable", json!(format!("{e:#}")));
            return Ok(());
        }
    };
    let c = read.contents();
    let features: Vec<Value> = c
        .features
        .iter()
        .map(|(kind, read, out)| json!([kind, format!("{read:?}"), out]))
        .collect();
    say(
        "contents",
        json!({ "assembly": c.assembly, "products": c.products, "occurrences": c.occurrences,
            "external": c.external, "bodies": c.bodies, "faces": c.faces, "edges": c.edges,
            "meshes": c.meshes, "features": features, "losses": c.losses,
            "seconds": start.elapsed().as_secs_f64() }),
    );
    let stored = read.step().and_then(|step| imported(&step));
    let want = stored.as_ref().map_err(|e| format!("{e:#}"));
    let want = want.and_then(|w| check::sizes(w).map_err(|e| format!("{e:#}")));
    match &want {
        Ok(s) => say(
            "stored",
            json!({ "solids": s.pieces, "volume": s.volume, "area": s.area,
            "each": stored.as_ref().ok().and_then(|w| check::volumes(w).ok()) }),
        ),
        Err(e) => say("stored", json!({ "error": e })),
    }
    if let (Some(step), Ok(stored)) = (args.get(1), &stored) {
        let same = std::fs::read_to_string(step)
            .map_err(anyhow::Error::from)
            .and_then(|s| imported(&s))
            .and_then(|given| against(stored, &given));
        say(
            "beside",
            same.unwrap_or_else(|e| json!({ "error": format!("{e:#}") })),
        );
    }
    let Some(history) = read.history() else {
        say("rebuilt", json!({ "error": "no history" }));
        return Ok(());
    };
    let known: Vec<Value> = history
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .map(|f| json!([f.kind, f.what.as_ref().err()]))
        .collect();
    say("known", json!(known));
    if c.assembly {
        return Ok(());
    }
    match map::part(&history) {
        Ok(m) => {
            say(
                "rebuilt",
                json!({ "stopped": m.stopped, "steps": m.part.program.len() }),
            );
            if let (None, Ok(stored)) = (&m.stopped, &stored) {
                let same = against(&m.world, stored);
                say(
                    "same",
                    same.unwrap_or_else(|e| json!({ "error": format!("{e:#}") })),
                );
            }
        }
        Err(e) => say("rebuilt", json!({ "error": format!("{e:#}") })),
    }
    say("seconds", json!(start.elapsed().as_secs_f64()));
    Ok(())
}

/// How `got` compares with `want`: as they measure, and edge by edge.
fn against(got: &World, want: &World) -> anyhow::Result<Value> {
    let (g, w) = (check::sizes(got)?, check::sizes(want)?);
    let (off, of) = check::strays(got, want)?;
    let (missing, all) = check::strays(want, got)?;
    Ok(
        json!({ "solids": w.pieces, "differs": check::difference(&g, &w),
        "extra": [off.len(), of], "missing": [missing.len(), all],
        "extra_at": &off[..off.len().min(5)], "missing_at": &missing[..missing.len().min(5)] }),
    )
}

//! What a harness is written as: its wires as a table — the cut list —
//! and its diagram as a picture.

use std::fmt::Write as _;
use std::rc::Rc;

use workpiece_core::Cache;
use workpiece_core::handles::{Export, Ink};
use workpiece_core::operation::Facts;
use workpiece_core::world::harness::Harness;

use super::diagram::{Diagram, Status};
use super::{Bench, HarnessArgs};

/// The files the diagram of `bench` can be written as; `ink` is what is
/// on it.
pub(super) fn exports(bench: &Rc<Bench>, ink: &Rc<Vec<Ink>>) -> Vec<Export> {
    let (table, picture, ink) = (bench.clone(), bench.clone(), ink.clone());
    vec![
        Export {
            label: "Cut list (CSV)",
            extension: "csv",
            write: Rc::new(move || Ok(cut_list(&table.args.harness, &table.status).into_bytes())),
        },
        Export {
            label: "SVG",
            extension: "svg",
            write: Rc::new(move || Ok(svg(&ink, picture.laid.size).into_bytes())),
        },
    ]
}

impl HarnessArgs {
    /// The diagram as an SVG picture, and the cut list as a table (CSV),
    /// of the harness of the step `id` with what of it is placed and
    /// routed in the part that `facts` are of, whose `cache` says how
    /// long its wires are.
    pub fn written(&self, id: &str, facts: &Facts, cache: &Cache) -> [String; 2] {
        let status = Status::of(facts, cache, id);
        let laid = Diagram::of(&self.harness, self.paper.size());
        [
            svg(&laid.ink(&self.harness, &status), laid.size),
            cut_list(&self.harness, &status),
        ]
    }
}

/// A cell of a table.
fn cell(text: &str) -> String {
    if text.contains([',', '"', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// The wires of `harness`, a row each: what to cut and where it goes,
/// conductor by conductor from pin to pin.
fn cut_list(harness: &Harness, status: &Status) -> String {
    let unit = status.unit.label();
    let mut out =
        format!("label,type,diameter {unit},length {unit},laid {unit},from,plug,to,plug,pins\n");
    for wire in &harness.wires {
        let kind = harness.kind(&wire.kind);
        // (Plugged onto a lead of a part, it is shorter by that.)
        let laid = status.routed.get(&wire.id).and_then(|r| r.1);
        let said = |length: Option<f64>| length.map_or(String::new(), |l| status.length(l));
        let length = laid.map(|l| (l - harness.onto_leads(wire)).max(0.0));
        let pin = |which: usize, k: usize| {
            let end = &wire.ends[which];
            let at = end.pin(k).unwrap_or(k);
            harness
                .port(end)
                .and_then(|p| p.pins.get(at))
                .map_or_else(|| (at + 1).to_string(), |p| p.name.clone())
        };
        let pins: Vec<String> = (0..kind.map_or(0, |t| t.conductors.len()))
            .map(|k| format!("{} - {}", pin(0, k), pin(1, k)))
            .collect();
        let plug = |which: usize| {
            harness
                .plug(wire, which)
                .unwrap_or_else(|| "own lead".to_owned())
        };
        let cells = [
            wire.label.clone(),
            kind.map_or(String::new(), said_type),
            kind.map_or(String::new(), |t| t.diameter.to_string()),
            said(length),
            said(laid),
            harness.end_said(&wire.ends[0]),
            plug(0),
            harness.end_said(&wire.ends[1]),
            plug(1),
            pins.join("; "),
        ];
        out.push_str(&cells.map(|c| cell(&c)).join(","));
        out.push('\n');
    }
    out
}

/// What a type of wire is called on a cut list: with its shield, where it
/// has one that its name does not say.
fn said_type(kind: &workpiece_core::world::harness::WireType) -> String {
    match kind.shielded && !kind.name.to_lowercase().contains("shield") {
        true => format!("{}, shielded", kind.name),
        false => kind.name.clone(),
    }
}

/// `ink` on a sheet of `size` as a picture, true to size.
fn svg(ink: &[Ink], [w, h]: [f64; 2]) -> String {
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>\n"
    );
    let path = |points: &[workpiece_core::math::Point2]| {
        points
            .iter()
            .map(|p| format!("{:.2},{:.2}", p.x, h - p.y))
            .collect::<Vec<_>>()
            .join(" ")
    };
    for item in ink {
        // (Writing to a string does not fail.)
        let _ = match item {
            Ink::Fill { corners, colour } => {
                let [r, g, b] = *colour;
                let colour = format!("#{r:02x}{g:02x}{b:02x}");
                // (A hair over its edge: between two beside each other what
                // is under them would show as a thin line.)
                writeln!(
                    out,
                    "<polygon points=\"{}\" fill=\"{colour}\" stroke=\"{colour}\" stroke-width=\"0.05\"/>",
                    path(corners)
                )
            }
            Ink::Stroke { points, width, .. } => writeln!(
                out,
                "<polyline points=\"{}\" fill=\"none\" stroke=\"#0c0e12\" stroke-width=\"{width}\"/>",
                path(points)
            ),
            Ink::Text {
                at,
                text,
                height,
                anchor,
                room,
                ..
            } => {
                let size = height / 0.7;
                let set = match anchor[0] {
                    a if a < 0.25 => "start",
                    a if a > 0.75 => "end",
                    _ => "middle",
                };
                // (Narrower where it would be wider than its room.)
                let wide = text.chars().count() as f64 * size * 0.56;
                let narrow = if wide > *room && *room > 0.0 {
                    format!(" textLength=\"{room:.2}\" lengthAdjust=\"spacingAndGlyphs\"")
                } else {
                    String::new()
                };
                let said = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                writeln!(
                    out,
                    "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"sans-serif\" font-size=\"{size:.2}\" text-anchor=\"{set}\"{narrow}>{said}</text>",
                    at.x,
                    h - at.y + anchor[1] * height,
                )
            }
            Ink::Image { .. } => Ok(()),
        };
    }
    out.push_str("</svg>\n");
    out
}

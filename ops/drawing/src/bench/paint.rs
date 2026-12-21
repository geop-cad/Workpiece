//! What the workbench draws: the sheet as it is laid out, true to size,
//! and over it what is selected, what the pointer would pick and what
//! the tool in hand is about to make.

use workpiece_core::handles::{CanvasShape, CanvasView, Ink, Tone};
use workpiece_core::math::Point2;

use super::events::{anchors, laid_view, sheet_of};
use super::pick::{Mark, Sheeted, marks};
use super::{Bench, Grip, Selected, Tool};
use crate::lay::{Laid, Placing};

/// How many pixels a millimetre of the sheet a picture on it has as the
/// workbench shows it (the PDF's are finer).
const PREVIEW_PER_MM: f64 = 6.0;

/// The sheet `laid` as ink: its filled areas, its lines, its text.
pub(crate) fn ink(laid: &Laid) -> Vec<Ink> {
    let mut out = Vec::new();
    // Shaded pictures (of assembly instructions) as images: of their
    // faces, what is nearest shows at each point, which triangles drawn
    // one over another in order of how far they are do not always show.
    let mut imaged = vec![false; laid.fills.len()];
    for picture in &laid.pictures {
        let deep = laid
            .fills
            .get(picture.fills.clone())
            .is_some_and(|f| f.iter().any(|f| f.depth.is_some()));
        if !deep {
            continue;
        }
        // (Its lines stay lines; as fine as a screen needs.)
        let only_faces = crate::lay::raster::LaidPicture {
            strokes: 0..0,
            per_mm: picture.per_mm.min(PREVIEW_PER_MM),
            made: None,
            ..picture.clone()
        };
        let image = crate::lay::raster::image(laid, &only_faces);
        out.push(Ink::Image {
            lo: picture.lo,
            hi: picture.hi,
            size: [image.width, image.height],
            rgb: std::sync::Arc::new(image.rgb),
        });
        for k in picture.fills.clone() {
            if let Some(i) = imaged.get_mut(k) {
                *i = true;
            }
        }
    }
    for (fill, _) in laid.fills.iter().zip(&imaged).filter(|(_, i)| !**i) {
        out.push(Ink::Fill {
            corners: fill.corners,
            colour: fill.colour,
        });
    }
    // Lines that run on from one another are drawn as one: a curve of
    // many short pieces is one stroke of the pen.
    let mut k = 0;
    while k < laid.strokes.len() {
        let first = laid.strokes[k];
        let mut points = vec![first.a, first.b];
        let mut last = first.b;
        k += 1;
        while let Some(next) = laid.strokes.get(k)
            && next.pen == first.pen
            && next.preview == first.preview
            && next.a.distance(last) < 1e-9
        {
            points.push(next.b);
            last = next.b;
            k += 1;
        }
        // (A chain line's long dashes fitted to its length.)
        let length: f64 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        out.push(Ink::Stroke {
            points,
            width: first.pen.width(laid.wide),
            dashes: first.pen.fitted_dashes(laid.wide, length),
            preview: first.preview,
        });
    }
    for text in &laid.texts {
        out.push(Ink::Text {
            at: text.at,
            text: text.text.clone(),
            height: text.height,
            anchor: text.anchor,
            angle: text.angle,
            // (No wider than the sheet lays it out, so that what follows
            // it on its line is not written over it.)
            room: crate::lay::text_width(&text.text, text.height),
            preview: text.preview,
        });
    }
    out
}

/// The box from `lo` to `hi`, `by` wider all around, as a closed line.
fn boxed(lo: Point2, hi: Point2, by: f64, tone: Tone, width: f32) -> CanvasShape {
    let (lo, hi) = (lo - Point2::splat(by), hi + Point2::splat(by));
    CanvasShape::Polyline {
        points: vec![lo, Point2::new(hi.x, lo.y), hi, Point2::new(lo.x, hi.y), lo],
        tone,
        width,
        dashed: false,
    }
}

/// The circle of `radius` about `centre`, as a closed line.
fn ring(centre: Point2, radius: f64, tone: Tone, width: f32) -> CanvasShape {
    let points = (0..=48)
        .map(|k| {
            let (sin, cos) = libm::sincos(f64::from(k) * std::f64::consts::TAU / 48.0);
            centre + Point2::new(cos, sin) * radius
        })
        .collect();
    CanvasShape::Polyline {
        points,
        tone,
        width,
        dashed: false,
    }
}

fn line(a: Point2, b: Point2, tone: Tone, width: f32) -> CanvasShape {
    CanvasShape::Polyline {
        points: vec![a, b],
        tone,
        width,
        dashed: false,
    }
}

/// What is selected, with the points of it that are dragged: where it
/// points, where its lines start and end.
pub(crate) fn grips(bench: &Bench) -> Vec<(Grip, Point2)> {
    let (sheet, laid) = (&bench.sheet, &bench.laid);
    let mut grips = Vec::new();
    match &bench.state.selected {
        // What a detail shows larger: to be dragged.
        Some(Selected::View(id)) => {
            if let Some(view) = sheet.view(id) {
                grips = anchors(laid, view);
            }
        }
        Some(Selected::Note { index, kind }) => {
            let Some(n) = laid
                .notes
                .iter()
                .find(|n| n.preview.is_none() && n.index == *index && n.kind == *kind)
            else {
                return grips;
            };
            // Where it points — a leader's end, an arrow on what it is
            // of — and the ends of a line: to be dragged.
            for (k, tip) in n.tips.iter().enumerate() {
                let grip = Grip::Tip {
                    index: *index,
                    kind: kind.clone(),
                    k,
                };
                grips.push((grip, *tip));
            }
            if let (Placing::Line(_), [(a, b)]) = (&n.kind, &n.path[..]) {
                grips.push((
                    Grip::End {
                        index: *index,
                        k: 0,
                    },
                    *a,
                ));
                grips.push((
                    Grip::End {
                        index: *index,
                        k: 1,
                    },
                    *b,
                ));
            }
            // Where its extension lines start: to be dragged.
            if let (Placing::Note, Some(linear), Some(placed)) =
                (kind, n.linear, sheet.notes.get(*index))
            {
                let gap = sheet.spacing.gap;
                for k in 0..2 {
                    let start = placed.starts[k].unwrap_or(gap);
                    let end = linear.from[k].distance(linear.line[k]);
                    let at = linear.from[k] + linear.ways[k] * start.min(end);
                    grips.push((Grip::Start { index: *index, k }, at));
                }
            }
        }
        Some(Selected::Block) | None => {}
    }
    grips
}

/// What is drawn over the sheet, sized in pixels of `view`.
pub(crate) fn overlay(bench: &Bench, view: &CanvasView) -> Vec<CanvasShape> {
    let (sheet, laid, state) = (&bench.sheet, &bench.laid, &bench.state);
    let px = view.pixel;
    let mut out = Vec::new();
    // What is selected, outlined.
    match &state.selected {
        Some(Selected::View(id)) => {
            if let Some(v) = laid_view(laid, id) {
                let (lo, hi) = (v.centre - v.half, v.centre + v.half);
                out.push(boxed(lo, hi, 3.0 * px, Tone::Selected, 1.5));
            }
        }
        Some(Selected::Note { index, kind }) => {
            if let Some(n) = laid
                .notes
                .iter()
                .find(|n| n.preview.is_none() && n.index == *index && n.kind == *kind)
            {
                if n.path.is_empty() {
                    out.push(boxed(n.rect[0], n.rect[1], 3.0 * px, Tone::Selected, 1.5));
                } else {
                    // (A line: itself, marked.)
                    for (a, b) in &n.path {
                        out.push(line(*a, *b, Tone::Selected, 2.5));
                    }
                }
            }
        }
        Some(Selected::Block) => {
            // (All of its cells.)
            let corners = laid.cells.iter().flat_map(|c| c.rect);
            let (lo, hi) = corners.fold(
                (
                    Point2::new(f64::MAX, f64::MAX),
                    Point2::new(f64::MIN, f64::MIN),
                ),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            );
            if lo.x <= hi.x {
                out.push(boxed(lo, hi, 3.0 * px, Tone::Selected, 1.5));
            }
        }
        None => {}
    }
    for (_, at) in grips(bench) {
        out.push(CanvasShape::Dot {
            at,
            tone: Tone::Selected,
            size: 9.0,
        });
    }
    // The candidate under the pointer, marked.
    if state.drag.is_none()
        && let Some(pick) = state.hovering.current()
    {
        let of = Sheeted { sheet, laid };
        for mark in marks(&of, pick) {
            match mark {
                Mark::Box([lo, hi]) => out.push(boxed(lo, hi, 2.0 * px, Tone::Hover, 2.0)),
                Mark::Lines(lines) => {
                    out.extend(lines.iter().map(|(a, b)| line(*a, *b, Tone::Hover, 2.0)));
                }
                Mark::Handle(at) => out.push(CanvasShape::Dot {
                    at,
                    tone: Tone::Hover,
                    size: 11.0,
                }),
                Mark::Ring(at, r) => out.push(ring(at, r.max(5.0 * px), Tone::Hover, 2.0)),
            }
        }
    }
    // The dimension tool: what is picked shows, and where it would
    // stand.
    if let Tool::Dimension(Some(picked)) = &state.tool
        && let Some(v) = laid_view(laid, &picked.view)
    {
        let on_sheet: Vec<Point2> = picked.points.iter().map(|p| sheet_of(v, *p)).collect();
        if picked.round && on_sheet.len() == 2 {
            let radius = on_sheet[0].distance(on_sheet[1]);
            out.push(ring(on_sheet[0], radius, Tone::Selected, 1.5));
        } else {
            out.extend(on_sheet.iter().map(|p| CanvasShape::Dot {
                at: *p,
                tone: Tone::Selected,
                size: 7.0,
            }));
        }
        if picked.ready()
            && let Some(p) = state.pointer
        {
            let middle = on_sheet.iter().sum::<Point2>() / on_sheet.len().max(1) as f64;
            out.push(CanvasShape::Polyline {
                points: vec![middle, p],
                tone: Tone::Selected,
                width: 1.0,
                dashed: true,
            });
        }
    }
    out.extend(state.cues.iter().cloned());
    out
}

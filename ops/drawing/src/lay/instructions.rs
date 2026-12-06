//! Assembly instructions laid out: the assembly as it is after each of
//! its steps, one picture a step, one, four or nine a page, each with
//! what the step puts in.

use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::World;

use super::views::{see, world_middle};
use super::{Fill, Laid, Pen, Stroke, Text};

/// How a step's picture is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    /// Its faces shaded, and the edges in view.
    #[default]
    Shaded,
    /// The edges in view only.
    Lines,
    /// Every edge: those hidden dashed.
    Wireframe,
}

/// One step's picture: the assembly as the step leaves it, from where.
pub struct StepPicture<'a> {
    /// What it says over the picture: `3  Seal carrier assembly, 12 × screw M4 × 40`.
    pub caption: String,
    /// The assembly as the step leaves it.
    pub world: &'a World,
    /// Looked at along this (right, up, towards the eye).
    pub basis: [Point3; 3],
    /// A name for what the picture is of, to keep what it sees by
    /// (with the world's stamp); `None` keeps nothing.
    pub key: Option<String>,
    /// The bodies the step puts in, drawn in a colour of their own: as
    /// ranges of the how manyth solid the picture meets (see
    /// [`Seen::face_owners`](super::Seen::face_owners)).
    pub new: Vec<std::ops::Range<usize>>,
}

/// A page of the instructions, laid out.
pub type Page = Laid;

/// The pages: `per_page` pictures to a page of `size` (mm), titled
/// `title`, in a grid (1, 2 × 2, 3 × 3).
pub fn pages(
    title: &str,
    steps: &[StepPicture<'_>],
    per_page: usize,
    style: Style,
    size: [f64; 2],
) -> Vec<Page> {
    let side = (per_page.max(1) as f64).sqrt().ceil() as usize;
    let per_page = side * side;
    let count = steps.len().div_ceil(per_page).max(1);
    let kept = super::kept();
    let margin = 10.0;
    let header = 12.0;
    let mut out = Vec::new();
    for page in 0..count {
        let mut laid = Laid {
            size,
            wide: 0.5,
            ..Laid::default()
        };
        // The frame, the title over it, the page's number.
        let (lo, hi) = (
            Point2::new(margin, margin),
            Point2::new(size[0] - margin, size[1] - margin),
        );
        frame(&mut laid, lo, hi, Pen::Frame);
        laid.texts.push(text(
            Point2::new(lo.x + 2.0, hi.y + 3.0),
            format!("{title} – assembly instructions"),
            3.5,
            [0.0, 0.0],
        ));
        laid.texts.push(text(
            Point2::new(hi.x - 2.0, hi.y + 3.0),
            format!("{} / {count}", page + 1),
            3.5,
            [1.0, 0.0],
        ));
        // The grid of cells under the title.
        let top = hi.y - header + 8.0;
        let (w, h) = ((hi.x - lo.x) / side as f64, (top - lo.y) / side as f64);
        for (k, step) in steps
            .iter()
            .skip(page * per_page)
            .take(per_page)
            .enumerate()
        {
            let (col, row) = (k % side, k / side);
            let cell_lo = Point2::new(lo.x + w * col as f64, top - h * (row + 1) as f64);
            let cell_hi = cell_lo + Point2::new(w, h);
            frame(&mut laid, cell_lo, cell_hi, Pen::Narrow);
            let letters = if side >= 3 { 2.5 } else { 3.5 };
            laid.texts.push(text(
                Point2::new(cell_lo.x + 3.0, cell_hi.y - 3.0 - letters),
                step.caption.clone(),
                letters,
                [0.0, 0.0],
            ));
            let room = (
                cell_lo + Point2::new(4.0, 4.0),
                cell_hi - Point2::new(4.0, 6.0 + letters * 1.5),
            );
            picture(&mut laid, step, style, room, &kept);
        }
        out.push(laid);
    }
    out
}

fn text(at: Point2, text: String, height: f64, anchor: [f64; 2]) -> Text {
    Text {
        at,
        text,
        height,
        anchor,
        angle: 0.0,
        preview: false,
    }
}

fn frame(laid: &mut Laid, lo: Point2, hi: Point2, pen: Pen) {
    let corners = [lo, Point2::new(hi.x, lo.y), hi, Point2::new(lo.x, hi.y)];
    for k in 0..4 {
        laid.strokes.push(Stroke {
            a: corners[k],
            b: corners[(k + 1) % 4],
            pen,
            preview: false,
        });
    }
}

/// The step's picture, as large as fits in `room` (its lower left and
/// upper right corners), in the middle of it.
fn picture(
    laid: &mut Laid,
    step: &StepPicture<'_>,
    style: Style,
    room: (Point2, Point2),
    kept: &super::Kept,
) {
    let shaded = style == Style::Shaded;
    let make = || {
        see(
            step.world,
            step.basis,
            world_middle(step.world),
            None,
            shaded,
        )
    };
    let seen = match (&step.key, step.world.stamp) {
        (Some(key), stamp) if stamp != 0 => kept.seen(
            format!("{stamp}/instructions/{key}/{:?}/{shaded}", step.basis),
            make,
        ),
        _ => std::sync::Arc::new(make()),
    };
    let (lo, hi) = (seen.lo, seen.hi);
    let span = hi - lo;
    if !(span.x > 1e-9 && span.y > 1e-9) {
        return;
    }
    let size = room.1 - room.0;
    let scale = (size.x / span.x).min(size.y / span.y);
    let middle = (room.0 + room.1) / 2.0;
    let at = |p: Point2| middle + (p - (lo + hi) / 2.0) * scale;
    if shaded {
        for (k, (corners, light)) in seen.faces.iter().enumerate() {
            // (Grey by how brightly each face is lit; what the step puts in, blue.)
            let light = light.clamp(0.0, 1.0);
            let owner = seen.face_owners.get(k).copied().unwrap_or(usize::MAX);
            let colour = if step.new.iter().any(|r| r.contains(&owner)) {
                [
                    (40.0 + 80.0 * light) as u8,
                    (90.0 + 100.0 * light) as u8,
                    (170.0 + 80.0 * light) as u8,
                ]
            } else {
                let g = (110.0 + 130.0 * light) as u8;
                [g, g, g.saturating_add(6)]
            };
            laid.fills.push(Fill {
                corners: corners.map(at),
                colour,
            });
        }
    }
    for &(a, b, hidden, smooth) in &seen.lines {
        let pen = match (hidden, smooth) {
            (true, _) if style == Style::Wireframe => Pen::Dashed,
            (true, _) => continue,
            (false, true) => Pen::Narrow,
            (false, false) => Pen::Wide,
        };
        laid.strokes.push(Stroke {
            a: at(a),
            b: at(b),
            pen,
            preview: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_nine_steps_four_a_page_are_three_and_one_pdf_has_them_all() {
        let world = World::new();
        let steps: Vec<StepPicture<'_>> = (0..9)
            .map(|k| StepPicture {
                caption: format!("{}   part", k + 1),
                world: &world,
                basis: crate::sheet::Side::IsometricFrontLeft.basis(),
                key: None,
                new: Vec::new(),
            })
            .collect();
        let pages = pages("Test", &steps, 4, Style::Shaded, [297.0, 210.0]);
        assert_eq!(pages.len(), 3);
        // Each page: its frame, title and number; four cells (one on the last), each captioned.
        let captions = |p: &Page| p.texts.iter().filter(|t| t.text.ends_with("part")).count();
        assert_eq!(pages.iter().map(captions).collect::<Vec<_>>(), [4, 4, 1]);
        let sheets: Vec<&Page> = pages.iter().collect();
        let pdf = String::from_utf8_lossy(&super::super::pdf_pages(&sheets)).into_owned();
        assert!(pdf.contains("/Count 3"), "{}", &pdf[..200]);
        assert_eq!(pdf.matches("/Type /Page ").count(), 3);
    }
}

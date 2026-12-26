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
    /// What it says under the caption of how the step is done: each a
    /// paragraph of its own.
    pub notes: Vec<String>,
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
    /// The same, cut open, shown beside it: where it is in the whole.
    pub section: Option<StepSection<'a>>,
}

/// A step's section: the assembly as the step leaves it, cut open
/// already, looked at square to the cut.
pub struct StepSection<'a> {
    /// The assembly as the step leaves it, cut open.
    pub world: &'a World,
    /// Looked at along this (right, up, towards the eye).
    pub basis: [Point3; 3],
    /// The bodies the step puts in, as ranges of the how manyth solid
    /// the cut world's picture meets.
    pub new: Vec<std::ops::Range<usize>>,
}

/// A page of the instructions, laid out.
pub type Page = Laid;

/// The pages: `per_page` pictures to a page of `size` (mm), titled
/// `title`, in a grid (1, 2 × 2, 3 × 3). With `per_mm` pixels a
/// millimetre, a PDF of them writes each picture as an image; with
/// none, as its triangles and lines.
pub fn pages(
    title: &str,
    steps: &[StepPicture<'_>],
    per_page: usize,
    style: Style,
    size: [f64; 2],
    per_mm: Option<f64>,
    pictured: bool,
) -> Vec<Page> {
    let side = (per_page.max(1) as f64).sqrt().ceil() as usize;
    let per_page = side * side;
    let count = steps.len().div_ceil(per_page).max(1);
    let kept = super::kept();
    // What each picture sees, worked out first: the step's, then its
    // section's, each step in turn.
    let shots: Vec<(Shot<'_>, Option<&str>)> = steps
        .iter()
        .flat_map(|step| {
            let key = step.key.as_deref();
            let own = Shot {
                world: step.world,
                basis: step.basis,
                new: &step.new[..],
                cut: false,
            };
            std::iter::once((own, key)).chain(step.section.as_ref().map(|section| {
                let cut = Shot {
                    world: section.world,
                    basis: section.basis,
                    new: &section.new[..],
                    cut: true,
                };
                (cut, key)
            }))
        })
        .collect();
    // (Which of them each step's are: a step's picture, and its section's.)
    let mut first = Vec::with_capacity(steps.len() + 1);
    first.push(0usize);
    for step in steps {
        first.push(first.last().copied().unwrap_or(0) + 1 + usize::from(step.section.is_some()));
    }
    let margin = 10.0;
    let header = 12.0;
    let mut out = Vec::new();
    for page in 0..count {
        // What this page's pictures see, worked out for the page (and let
        // go of with it: of a big model, all of them at once fill memory).
        let from = first[(page * per_page).min(steps.len())];
        let to = first[((page + 1) * per_page).min(steps.len())];
        let page_shots = &shots[from..to];
        let seen = all_seen(page_shots, &kept, style == Style::Shaded);
        let mut seen = page_shots.iter().zip(seen);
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
            let mut y = cell_hi.y - 3.0 - letters;
            for line in wrap(&step.caption, w - 6.0, letters) {
                laid.texts.push(text(
                    Point2::new(cell_lo.x + 3.0, y),
                    line,
                    letters,
                    [0.0, 0.0],
                ));
                y -= letters * 1.5;
            }
            // Its notes under it, smaller.
            let small = letters * 0.75;
            for note in &step.notes {
                for line in wrap(note, w - 6.0, small) {
                    laid.texts.push(text(
                        Point2::new(cell_lo.x + 3.0, y),
                        line,
                        small,
                        [0.0, 0.0],
                    ));
                    y -= small * 1.5;
                }
            }
            let room = (
                cell_lo + Point2::new(4.0, 4.0),
                Point2::new(cell_hi.x - 4.0, y),
            );
            if room.1.y - room.0.y < 5.0 {
                // (No room for its pictures: what they see is passed by.)
                seen.next();
                if step.section.is_some() {
                    seen.next();
                }
                continue;
            }
            match &step.section {
                // The picture on the left, the section on the right.
                Some(_) => {
                    let middle = (room.0.x + room.1.x) / 2.0;
                    if let Some(((shot, _), seen)) = seen.next() {
                        let left = (room.0, Point2::new(middle - 2.0, room.1.y));
                        picture(&mut laid, &seen, shot.new, style, left, per_mm);
                    }
                    if let Some(((shot, _), seen)) = seen.next() {
                        let right = (Point2::new(middle + 2.0, room.0.y), room.1);
                        picture(&mut laid, &seen, shot.new, style, right, per_mm);
                    }
                }
                None => {
                    if let Some(((shot, _), seen)) = seen.next() {
                        picture(&mut laid, &seen, shot.new, style, room, per_mm);
                    }
                }
            }
        }
        // (To be written as a PDF: its pictures made into images now, and
        // what they are made of let go of, page by page.)
        if pictured {
            laid.pictured();
        }
        out.push(laid);
    }
    out
}

/// `text` in lines no wider than `width` (mm) at letters `height` high:
/// broken between words.
fn wrap(text: &str, width: f64, height: f64) -> Vec<String> {
    // (Helvetica's capitals are 0.718 of its size high.)
    let size = height / 0.718;
    let wide = |s: &str| s.chars().map(super::pdf::advance).sum::<f64>() / 1000.0 * size;
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let longer = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if wide(&longer) > width && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            line = word.to_owned();
        } else {
            line = longer;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// What a picture is of: a world from where, what of it is new, and
/// whether it is cut open already.
struct Shot<'a> {
    world: &'a World,
    basis: [Point3; 3],
    new: &'a [std::ops::Range<usize>],
    cut: bool,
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

/// What `shots` see (each with the key to keep it by), worked out as
/// many at a time as there are cores, up to four: in their order.
fn all_seen(
    shots: &[(Shot<'_>, Option<&str>)],
    kept: &super::Kept,
    shaded: bool,
) -> Vec<std::sync::Arc<super::Seen>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let one = |(shot, key): &(Shot<'_>, Option<&str>)| {
        let make = || {
            see(
                shot.world,
                shot.basis,
                world_middle(shot.world),
                None,
                shaded,
                true,
            )
        };
        match (key, shot.world.stamp) {
            (Some(key), stamp) if stamp != 0 => kept.seen(
                format!(
                    "{stamp}/instructions/{key}/{:?}/{shaded}/{}",
                    shot.basis, shot.cut
                ),
                make,
            ),
            _ => std::sync::Arc::new(make()),
        }
    };
    // (Without threads — in the browser — one after the other.)
    if !workpiece_core::HAS_THREADS {
        return shots.iter().map(one).collect();
    }
    let threads = workpiece_core::threads()
        .clamp(1, 4)
        .min(shots.len().max(1));
    let next = AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<std::sync::Arc<super::Seen>>>> =
        shots.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(shot) = shots.get(k) else {
                        break;
                    };
                    let seen = one(shot);
                    *out[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(seen);
                }
            });
        }
    });
    out.into_iter()
        .map(|m| {
            m.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_default()
        })
        .collect()
}

/// What `seen` sees, as large as fits in `room` (its lower left and
/// upper right corners), in the middle of it, the bodies `new` blue;
/// with `per_mm`, an image of so many pixels a millimetre in a PDF.
fn picture(
    laid: &mut Laid,
    seen: &super::Seen,
    new: &[std::ops::Range<usize>],
    style: Style,
    room: (Point2, Point2),
    per_mm: Option<f64>,
) {
    let shaded = style == Style::Shaded;
    let (lo, hi) = (seen.lo, seen.hi);
    let span = hi - lo;
    if !(span.x > 1e-9 && span.y > 1e-9) {
        return;
    }
    let size = room.1 - room.0;
    let scale = (size.x / span.x).min(size.y / span.y);
    let middle = (room.0 + room.1) / 2.0;
    let at = |p: Point2| middle + (p - (lo + hi) / 2.0) * scale;
    let (fills, strokes) = (laid.fills.len(), laid.strokes.len());
    if shaded {
        for (k, (corners, light)) in seen.faces.iter().enumerate() {
            // (Grey by how brightly each face is lit; what the step puts in, blue.)
            let light = light.clamp(0.0, 1.0);
            let owner = seen.face_owners.get(k).copied().unwrap_or(usize::MAX);
            let colour = if new.iter().any(|r| r.contains(&owner)) {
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
                depth: seen.face_depths.get(k).copied(),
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
    if let Some(per_mm) = per_mm {
        // (Just round what is drawn, a little more for the lines' width.)
        let drawn = (span * scale) / 2.0 + Point2::new(1.0, 1.0);
        laid.pictures.push(super::raster::LaidPicture {
            made: None,
            lo: middle - drawn,
            hi: middle + drawn,
            fills: fills..laid.fills.len(),
            strokes: strokes..laid.strokes.len(),
            per_mm,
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
                notes: vec!["Loctite 243".into()],
                world: &world,
                basis: crate::sheet::Side::IsometricFrontLeft.basis(),
                key: None,
                new: Vec::new(),
                section: None,
            })
            .collect();
        let pages = pages(
            "Test",
            &steps,
            4,
            Style::Shaded,
            [297.0, 210.0],
            Some(8.0),
            false,
        );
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

//! Pictures turned into images: what a page lays out as many shaded
//! triangles and short lines (a picture of an assembly of thousands of
//! faces) written into a PDF as one image of it instead, a few hundred
//! kilobytes where the triangles were tens of megabytes.

use workpiece_core::math::Point2;

use super::{Laid, PREVIEW, Pen, Stroke};

/// A part of a page that is written as an image: its corners on the
/// page, what of the page's fills and lines it is made of (as ranges of
/// [`Laid::fills`] and [`Laid::strokes`]), and how finely.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidPicture {
    /// Its lower left corner on the page, in millimetres.
    pub lo: Point2,
    /// Its upper right corner.
    pub hi: Point2,
    /// The fills it is made of.
    pub fills: std::ops::Range<usize>,
    /// The lines it is made of.
    pub strokes: std::ops::Range<usize>,
    /// Its pixels a millimetre of the page.
    pub per_mm: f64,
    /// Its image as a PDF writes it (see [`pdf_stream`]), when it is
    /// made already and what it is made of let go of ([`Laid::pictured`]).
    pub made: Option<(String, Vec<u8>)>,
}

/// An image: its width and height in pixels, and its pixels, red, green
/// and blue, row by row from the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Pixels across.
    pub width: usize,
    /// Pixels down.
    pub height: usize,
    /// Three bytes a pixel, rows from the top.
    pub rgb: Vec<u8>,
}

/// How many samples across (and down) a pixel is made of: its edges
/// smoothed by their average.
const SAMPLES: usize = 3;

/// The picture `picture` of `laid` as an image: white where nothing is,
/// its fills in the order they are drawn, its lines over them.
pub fn image(laid: &Laid, picture: &LaidPicture) -> Image {
    let span = picture.hi - picture.lo;
    let per_mm = picture.per_mm.max(1.0);
    let (width, height) = (
        ((span.x * per_mm).ceil() as usize).max(1),
        ((span.y * per_mm).ceil() as usize).max(1),
    );
    let fine = per_mm * SAMPLES as f64;
    let (w, h) = (width * SAMPLES, height * SAMPLES);
    let mut canvas = vec![255u8; w * h * 3];
    // (Millimetres of the page to samples, rows from the top.)
    let to = |p: Point2| ((p.x - picture.lo.x) * fine, (picture.hi.y - p.y) * fine);
    let fills = laid.fills.get(picture.fills.clone()).unwrap_or_default();
    // (Faces that say how near they are: at each sample the nearest
    // shows, wherever they were put in the list — a long face reaching
    // over another is in front of it only where it is.)
    let mut nearest = vec![f64::NEG_INFINITY; w * h];
    for fill in fills.iter().filter(|f| f.colour != PREVIEW) {
        let corners = fill.corners.map(to);
        match fill.depth {
            Some(depth) => {
                deep_triangle(&mut canvas, &mut nearest, w, h, corners, depth, fill.colour)
            }
            None => triangle(&mut canvas, w, h, corners, fill.colour),
        }
    }
    let strokes = laid
        .strokes
        .get(picture.strokes.clone())
        .unwrap_or_default();
    for stroke in strokes.iter().filter(|s| !s.preview) {
        line(&mut canvas, w, h, stroke, laid.wide, fine, &to);
    }
    // Each pixel the average of its samples.
    let mut rgb = vec![0u8; width * height * 3];
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 3];
            for sy in 0..SAMPLES {
                let row = (y * SAMPLES + sy) * w;
                for sx in 0..SAMPLES {
                    let at = (row + x * SAMPLES + sx) * 3;
                    for c in 0..3 {
                        sum[c] += u32::from(canvas[at + c]);
                    }
                }
            }
            let n = (SAMPLES * SAMPLES) as u32;
            let at = (y * width + x) * 3;
            for c in 0..3 {
                rgb[at + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    Image { width, height, rgb }
}

/// Fills the triangle `corners` (in samples) with `colour`: each sample
/// whose middle is in it.
/// A triangle filled on `canvas` (`w` × `h` samples, rows from the top)
/// where it is nearer than what is there (`nearest`, how near what each
/// sample shows is): `depth` how near each corner is, in between as on a
/// plane.
fn deep_triangle(
    canvas: &mut [u8],
    nearest: &mut [f64],
    w: usize,
    h: usize,
    corners: [(f64, f64); 3],
    depth: [f64; 3],
    colour: [u8; 3],
) {
    let [a, b, c] = corners;
    let edge = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let area = edge(a, b, c);
    if area.abs() < 1e-12 {
        return;
    }
    let (x0, x1) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
    let (y0, y1) = (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1));
    let clamp = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
    let (x0, x1) = (clamp(x0.floor(), w), clamp(x1.ceil(), w));
    let (y0, y1) = (clamp(y0.floor(), h), clamp(y1.ceil(), h));
    for y in y0..y1 {
        let py = y as f64 + 0.5;
        for x in x0..x1 {
            let p = (x as f64 + 0.5, py);
            let (u, v, t) = (
                edge(b, c, p) / area,
                edge(c, a, p) / area,
                edge(a, b, p) / area,
            );
            if u < 0.0 || v < 0.0 || t < 0.0 {
                continue;
            }
            let d = u * depth[0] + v * depth[1] + t * depth[2];
            let at = y * w + x;
            // (Ties to what is drawn later: of faces in one plane, the
            // last, as before.)
            if d >= nearest[at] {
                nearest[at] = d;
                canvas[at * 3..at * 3 + 3].copy_from_slice(&colour);
            }
        }
    }
}

fn triangle(canvas: &mut [u8], w: usize, h: usize, corners: [(f64, f64); 3], colour: [u8; 3]) {
    let [a, b, c] = corners;
    let edge = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let area = edge(a, b, c);
    if area.abs() < 1e-12 {
        return;
    }
    let (x0, x1) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
    let (y0, y1) = (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1));
    let clamp = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
    let (x0, x1) = (clamp(x0.floor(), w), clamp(x1.ceil(), w));
    let (y0, y1) = (clamp(y0.floor(), h), clamp(y1.ceil(), h));
    for y in y0..y1 {
        let py = y as f64 + 0.5;
        for x in x0..x1 {
            let p = (x as f64 + 0.5, py);
            let (u, v, t) = (edge(b, c, p), edge(c, a, p), edge(a, b, p));
            // (In it, whichever way round its corners go.)
            let inside = if area > 0.0 {
                u >= 0.0 && v >= 0.0 && t >= 0.0
            } else {
                u <= 0.0 && v <= 0.0 && t <= 0.0
            };
            if inside {
                let at = (y * w + x) * 3;
                canvas[at..at + 3].copy_from_slice(&colour);
            }
        }
    }
}

/// Draws `stroke` black, as wide as its pen, broken as its pen breaks
/// it (each line's dashes from its start).
fn line(
    canvas: &mut [u8],
    w: usize,
    h: usize,
    stroke: &Stroke,
    wide: f64,
    fine: f64,
    to: &dyn Fn(Point2) -> (f64, f64),
) {
    let half = (stroke.pen.width(wide) * fine / 2.0).max(0.5);
    let dashes = match stroke.pen {
        Pen::Wide | Pen::Narrow | Pen::Frame => Vec::new(),
        pen => pen.round_dashes(wide),
    };
    let (a, b) = (stroke.a, stroke.b);
    let length = a.distance(b);
    // The pieces drawn: all of it, or its dashes.
    let mut pieces = Vec::new();
    if dashes.is_empty() || dashes.iter().all(|d| *d <= 0.0) {
        pieces.push((0.0, length));
    } else {
        let (mut at, mut k) = (0.0, 0);
        while at < length {
            let d = dashes[k % dashes.len()].max(0.0);
            if k % 2 == 0 {
                pieces.push((at, (at + d.max(1e-3)).min(length)));
            }
            at += d.max(1e-3);
            k += 1;
        }
    }
    let way = if length > 0.0 {
        (b - a) / length
    } else {
        Point2::new(1.0, 0.0)
    };
    for (from, till) in pieces {
        let (p, q) = (to(a + way * from), to(a + way * till));
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let n = (dx * dx + dy * dy).sqrt();
        // (Its ends round: a dot, or a band with half a width more at each end.)
        let (ux, uy) = if n > 1e-9 {
            (dx / n, dy / n)
        } else {
            (1.0, 0.0)
        };
        let (nx, ny) = (-uy * half, ux * half);
        let (p, q) = (
            (p.0 - ux * half, p.1 - uy * half),
            (q.0 + ux * half, q.1 + uy * half),
        );
        let corners = [
            (p.0 + nx, p.1 + ny),
            (q.0 + nx, q.1 + ny),
            (q.0 - nx, q.1 - ny),
            (p.0 - nx, p.1 - ny),
        ];
        triangle(
            canvas,
            w,
            h,
            [corners[0], corners[1], corners[2]],
            [0, 0, 0],
        );
        triangle(
            canvas,
            w,
            h,
            [corners[0], corners[2], corners[3]],
            [0, 0, 0],
        );
    }
}

/// `image` as a PDF image's stream: each row after a PNG filter byte
/// (Paeth), all of it deflated; with the dictionary entries that say so.
pub fn pdf_stream(image: &Image) -> (String, Vec<u8>) {
    let stride = image.width * 3;
    let mut rows = Vec::with_capacity((stride + 1) * image.height);
    let blank = vec![0u8; stride];
    for y in 0..image.height {
        let row = &image.rgb[y * stride..(y + 1) * stride];
        let above = if y == 0 {
            &blank[..]
        } else {
            &image.rgb[(y - 1) * stride..y * stride]
        };
        rows.push(4u8);
        for x in 0..stride {
            let left = if x >= 3 { row[x - 3] } else { 0 };
            let up = above[x];
            let corner = if x >= 3 { above[x - 3] } else { 0 };
            rows.push(row[x].wrapping_sub(paeth(left, up, corner)));
        }
    }
    let data = miniz_oxide::deflate::compress_to_vec_zlib(&rows, 6);
    let dictionary = format!(
        "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
         /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {} >> /Length {}",
        image.width,
        image.height,
        image.width,
        data.len()
    );
    (dictionary, data)
}

/// PNG's Paeth predictor: of the bytes to the left, above and above to
/// the left, the one nearest their sum less the corner.
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

impl Laid {
    /// Its pictures made into images now, and the fills and lines they
    /// are made of let go of: of a big assembly's instructions, many
    /// pages of shaded pictures would otherwise fill memory before the
    /// PDF is written. (The page then draws only in a PDF.)
    pub fn pictured(&mut self) {
        if self.pictures.is_empty() {
            return;
        }
        for k in 0..self.pictures.len() {
            if self.pictures[k].made.is_none() {
                let made = pdf_stream(&image(self, &self.pictures[k]));
                self.pictures[k].made = Some(made);
            }
        }
        let fills = |k: usize| self.pictures.iter().any(|p| p.fills.contains(&k));
        let strokes = |k: usize| self.pictures.iter().any(|p| p.strokes.contains(&k));
        let kept_fills: Vec<bool> = (0..self.fills.len()).map(|k| !fills(k)).collect();
        let kept_strokes: Vec<bool> = (0..self.strokes.len()).map(|k| !strokes(k)).collect();
        let mut k = 0;
        self.fills.retain(|_| {
            k += 1;
            kept_fills[k - 1]
        });
        let mut k = 0;
        self.strokes.retain(|_| {
            k += 1;
            kept_strokes[k - 1]
        });
        for picture in &mut self.pictures {
            picture.fills = 0..0;
            picture.strokes = 0..0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Fill;
    use super::*;

    #[test]
    fn of_faces_that_say_how_near_they_are_the_nearest_shows_whatever_their_order() {
        let mut laid = Laid {
            size: [100.0, 100.0],
            wide: 0.5,
            ..Laid::default()
        };
        // A near face, then a far one over it: the near one still shows
        // where they overlap; the far one where it alone is.
        let square = |colour: [u8; 3], x: f64, depth: f64| Fill {
            corners: [
                Point2::new(x, 0.0),
                Point2::new(x + 20.0, 0.0),
                Point2::new(x, 20.0),
            ],
            colour,
            depth: Some([depth; 3]),
        };
        laid.fills.push(square([0, 0, 200], 0.0, 1.0));
        laid.fills.push(square([200, 0, 0], 5.0, -1.0));
        let picture = LaidPicture {
            made: None,
            lo: Point2::new(0.0, 0.0),
            hi: Point2::new(30.0, 30.0),
            fills: 0..2,
            strokes: 0..0,
            per_mm: 4.0,
        };
        let image = image(&laid, &picture);
        let at = |x: f64, y: f64| {
            let (px, py) = ((x * 4.0) as usize, ((30.0 - y) * 4.0) as usize);
            let k = (py * image.width + px) * 3;
            [image.rgb[k], image.rgb[k + 1], image.rgb[k + 2]]
        };
        assert_eq!(at(7.0, 2.0), [0, 0, 200], "the near face, over the far");
        assert_eq!(
            at(22.0, 1.0),
            [200, 0, 0],
            "the far face, where it alone is"
        );
    }

    #[test]
    fn a_picture_is_its_triangles_on_white_and_deflates_small() {
        let mut laid = Laid {
            size: [100.0, 100.0],
            wide: 0.5,
            ..Laid::default()
        };
        laid.fills.push(Fill {
            corners: [
                Point2::new(10.0, 10.0),
                Point2::new(30.0, 10.0),
                Point2::new(10.0, 30.0),
            ],
            colour: [200, 0, 0],
            depth: None,
        });
        laid.strokes.push(Stroke {
            a: Point2::new(0.0, 40.0),
            b: Point2::new(40.0, 40.0),
            pen: Pen::Wide,
            preview: false,
        });
        let picture = LaidPicture {
            made: None,
            lo: Point2::new(0.0, 0.0),
            hi: Point2::new(40.0, 50.0),
            fills: 0..1,
            strokes: 0..1,
            per_mm: 4.0,
        };
        let image = image(&laid, &picture);
        assert_eq!((image.width, image.height), (160, 200));
        let at = |x: f64, y: f64| {
            let (px, py) = ((x * 4.0) as usize, ((50.0 - y) * 4.0) as usize);
            let k = (py * image.width + px) * 3;
            [image.rgb[k], image.rgb[k + 1], image.rgb[k + 2]]
        };
        assert_eq!(at(15.0, 15.0), [200, 0, 0], "in the triangle");
        assert_eq!(at(35.0, 25.0), [255, 255, 255], "beside it");
        assert_eq!(at(20.0, 40.0), [0, 0, 0], "on the line");
        let (dictionary, data) = pdf_stream(&image);
        assert!(dictionary.contains("/Width 160 /Height 200"));
        assert!(data.len() < image.rgb.len() / 20, "{} bytes", data.len());
    }
}

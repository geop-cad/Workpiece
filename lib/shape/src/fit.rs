//! Fitting splines to what is known only as a function: the one place
//! that is done for the shapes of this crate.
//!
//! All of it is one method. A spline of a given degree over given knots
//! is put *through* what it is to be at as many places as it has
//! control points — where each of those weighs most ([`sites`]) — by
//! solving for the control points ([`through`]). It is then looked at
//! between those places, in every span of its knots; where it strays
//! farther than asked, the span is halved, and it is put through again.
//!
//! * [`sections`] does that along one parameter, for any number of
//!   points at once (a *section*: one point of a curve, the two of a
//!   pair of curves over the same knots, the ring of control points of a
//!   sweep), and says how far what it made still strays.
//! * [`surface`] does it over two parameters, on the same primitives.
//!
//! Points are homogeneous, `(w·x, w·y, w·z, w)`: what is rational is
//! fitted in its weighted coordinates.

use workpiece_core::math::Point3;
use workpiece_core::world::topo::NurbsSurface;

/// A homogeneous point `(w·x, w·y, w·z, w)`.
pub type H = [f64; 4];

/// The basis functions of a spline of `degree` over `knots` that are
/// not zero at `t`: the first one's index, and their values.
pub fn basis(degree: usize, knots: &[f64], t: f64) -> (usize, Vec<f64>) {
    let n = knots.len() - degree - 1;
    let mut span = degree;
    while span + 1 < n && knots[span + 1] <= t {
        span += 1;
    }
    let mut values = vec![0.0; degree + 1];
    values[0] = 1.0;
    let (mut left, mut right) = (vec![0.0; degree + 1], vec![0.0; degree + 1]);
    for j in 1..=degree {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let part = values[r] / (right[r + 1] + left[j - r]);
            values[r] = saved + right[r + 1] * part;
            saved = left[j - r] * part;
        }
        values[j] = saved;
    }
    (span - degree, values)
}

/// The control sections of the sweep that is `wanted[k]` where its
/// basis functions have the values `matrix[k]`. `None` if those do not
/// say.
pub fn through(
    mut matrix: Vec<Vec<f64>>,
    mut wanted: Vec<Vec<[f64; 4]>>,
) -> Option<Vec<Vec<[f64; 4]>>> {
    let n = matrix.len();
    for c in 0..n {
        let pivot = (c..n).max_by(|a, b| matrix[*a][c].abs().total_cmp(&matrix[*b][c].abs()))?;
        if matrix[pivot][c].abs() < 1e-12 {
            return None;
        }
        matrix.swap(c, pivot);
        wanted.swap(c, pivot);
        let top = matrix[c].clone();
        let (above, below) = wanted.split_at_mut(c + 1);
        for (row, section) in matrix[c + 1..].iter_mut().zip(below) {
            let m = row[c] / top[c];
            if m == 0.0 {
                continue;
            }
            for (under, over) in row.iter_mut().zip(&top).skip(c) {
                *under -= m * over;
            }
            for (x, y) in section.iter_mut().zip(&above[c]) {
                for i in 0..4 {
                    x[i] -= m * y[i];
                }
            }
        }
    }
    for c in (0..n).rev() {
        let (upper, lower) = wanted.split_at_mut(c + 1);
        let row = &mut upper[c];
        for (k, known) in lower.iter().enumerate() {
            let m = matrix[c][c + 1 + k];
            if m == 0.0 {
                continue;
            }
            for (x, y) in row.iter_mut().zip(known) {
                for i in 0..4 {
                    x[i] -= m * y[i];
                }
            }
        }
        for x in row.iter_mut() {
            for v in x.iter_mut() {
                *v /= matrix[c][c];
            }
        }
    }
    Some(wanted)
}

/// Where the control points of a spline of `degree` over `knots` weigh
/// most: as many places as it has control points.
pub(crate) fn sites(degree: usize, knots: &[f64]) -> Vec<f64> {
    let n = knots.len() - degree - 1;
    (0..n)
        .map(|j| knots[j + 1..=j + degree].iter().sum::<f64>() / degree as f64)
        .collect()
}

/// The matrix of a spline's basis functions at its [`sites`].
pub(crate) fn at_sites(degree: usize, knots: &[f64]) -> Vec<Vec<f64>> {
    let n = knots.len() - degree - 1;
    sites(degree, knots)
        .into_iter()
        .map(|t| {
            let mut row = vec![0.0; n];
            let (first, values) = basis(degree, knots, t);
            row[first..first + values.len()].copy_from_slice(&values);
            row
        })
        .collect()
}

/// The spans of `knots` that are not empty, each with the places in it
/// a fit is checked at.
pub(crate) fn checks(degree: usize, knots: &[f64]) -> Vec<(f64, f64, [f64; 2])> {
    let n = knots.len() - degree - 1;
    (degree..n)
        .filter(|&k| knots[k + 1] > knots[k])
        .map(|k| {
            let (a, b) = (knots[k], knots[k + 1]);
            (a, b, [a + (b - a) * 0.29, a + (b - a) * 0.71])
        })
        .collect()
}

/// How far a fitted section is from what it is to be: the parameter,
/// what it is to be, and what was fitted.
pub type Apart<'a> = dyn Fn(f64, &[H], &[H]) -> f64 + 'a;

/// How [`sections`] fits.
pub struct How<'a> {
    /// The degree of the splines.
    pub degree: usize,
    /// The stretch of the parameter it is fitted over: no section is
    /// asked for outside it.
    pub range: (f64, f64),
    /// Where in each span of the knots the fit is looked at, as shares
    /// of the span.
    pub looked: &'a [f64],
    /// How far a fitted section is from what it is to be, at a
    /// parameter: the parameter, what it is to be, and what was fitted
    /// (both as sections are given).
    pub apart: &'a Apart<'a>,
    /// How far it may stray.
    pub within: f64,
    /// How many times it is put through at most.
    pub passes: usize,
    /// No knots are added once there are more than this many.
    pub most: usize,
    /// Whether a knot beside two spans that both stray is made a kink
    /// (as many times a knot as the degree): what is fitted may have one
    /// there, where no number of knots about it would bring a smooth
    /// spline close.
    pub kinks: bool,
    /// Whether to stop once more knots have stopped bringing it nearer
    /// and it strays no more than sixteen times what was asked: what it
    /// is fitted to is itself known only so closely.
    pub settles: bool,
}

/// What [`sections`] made.
pub struct Sections {
    /// The knots: those it started with, and those it added.
    pub knots: Vec<f64>,
    /// The control sections, one for each control point along the
    /// parameter.
    pub control: Vec<Vec<H>>,
    /// How far it still strays, at most, where it was looked at.
    pub off: f64,
    /// Why it was left at that.
    pub stopped: Stopped,
}

/// Why a fit was left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// It strays no farther than asked.
    Within,
    /// It has as many knots as it may have.
    Most,
    /// More knots have stopped bringing it nearer (see
    /// [`How::settles`]).
    Settled,
    /// It was put through as many times as it may be.
    Passes,
}

impl Sections {
    /// Whether it strays no farther than was asked.
    pub fn within(&self) -> bool {
        self.stopped == Stopped::Within
    }
}

/// The splines over `knots` (and more, where it takes them) through the
/// sections `section` gives along its parameter, as `how` says. What is
/// made is handed back whether or not it came as close as asked:
/// [`Sections::off`] says how close it came, and the caller what to do
/// with one that did not.
pub fn sections(
    how: &How<'_>,
    mut knots: Vec<f64>,
    section: &mut dyn FnMut(f64) -> anyhow::Result<Vec<H>>,
) -> anyhow::Result<Sections> {
    use anyhow::Context;
    let degree = how.degree;
    let (from, to) = how.range;
    let mut before = f64::INFINITY;
    let mut pass = 0;
    loop {
        pass += 1;
        let n = knots.len() - degree - 1;
        // Through the sections at as many places as it has control
        // points: where each of those weighs most. (Never past the
        // ends, as the mean of knots all at an end can come to by a
        // hair.)
        let mut matrix = vec![vec![0.0; n]; n];
        let mut wanted: Vec<Vec<H>> = Vec::with_capacity(n);
        for (row, t) in matrix.iter_mut().zip(sites(degree, &knots)) {
            let t = t.clamp(from, to);
            let (first, values) = basis(degree, &knots, t);
            row[first..first + values.len()].copy_from_slice(&values);
            wanted.push(section(t)?);
        }
        let control = through(matrix, wanted).context("no spline runs through the places")?;
        // Is it that between those places too?
        let mut off = 0.0_f64;
        let mut strays: Vec<(f64, f64)> = Vec::new();
        for span in degree..n {
            let (a, b) = (knots[span], knots[span + 1]);
            if b <= a {
                continue;
            }
            let mut worst = 0.0_f64;
            for share in how.looked {
                let t = a + (b - a) * share;
                let truth = section(t)?;
                let (first, values) = basis(degree, &knots, t);
                let fitted: Vec<H> = (0..truth.len())
                    .map(|i| {
                        let mut at = [0.0; 4];
                        for (value, ring) in values.iter().zip(&control[first..]) {
                            for c in 0..4 {
                                at[c] += value * ring[i][c];
                            }
                        }
                        at
                    })
                    .collect();
                worst = worst.max((how.apart)(t, &truth, &fitted));
            }
            off = off.max(worst);
            if worst > how.within {
                strays.push((a, b));
            }
        }
        let stopped = if strays.is_empty() {
            Some(Stopped::Within)
        } else if knots.len() > how.most {
            Some(Stopped::Most)
        } else if how.settles && off <= how.within * 16.0 && off >= before * 0.5 {
            Some(Stopped::Settled)
        } else if pass >= how.passes {
            Some(Stopped::Passes)
        } else {
            None
        };
        if let Some(stopped) = stopped {
            return Ok(Sections {
                knots,
                control,
                off,
                stopped,
            });
        }
        before = off;
        let mut more: Vec<f64> = strays.iter().map(|(a, b)| (a + b) / 2.0).collect();
        if how.kinks {
            for pair in strays.windows(2) {
                let at = pair[0].1;
                let has = knots.iter().filter(|k| **k == at).count();
                if pair[1].0 == at && has < degree {
                    more.extend(std::iter::repeat_n(at, degree - has));
                }
            }
        }
        knots.extend(more);
        knots.sort_by(f64::total_cmp);
    }
}

/// The point of `h` in space.
pub fn point(h: &H) -> Point3 {
    Point3::new(h[0], h[1], h[2]) / h[3]
}

/// What [`surface`] made.
pub(crate) struct Surfaced {
    /// The surface.
    pub surface: NurbsSurface,
    /// How far it still strays, at most, where it was looked at.
    pub off: f64,
    /// Why it was left at that.
    pub stopped: Stopped,
}

/// The surface that is at `moved(u, v)`, fitted in the splines of
/// `degrees` over `knots` (and more where it takes them, up to `most`
/// in all), weighted by `weight`. As [`sections`], what is made is
/// handed back whether or not it came within `within`, with how close
/// it came and why it was left at that.
///
/// It is [`sections`] twice: along u, of the surface's lines at the
/// places the v splines are put through and looked at, which finds the
/// u knots; then along v, of its points at the places the u splines are
/// put through, which finds the v knots — and again, a little closer,
/// while what the two make is still off between those lines.
pub(crate) fn surface(
    (p, q): (usize, usize),
    (mut ku, mut kv): (Vec<f64>, Vec<f64>),
    weight: &dyn Fn(f64, f64) -> f64,
    moved: &dyn Fn(f64, f64) -> Point3,
    within: f64,
    most: usize,
) -> anyhow::Result<Surfaced> {
    use anyhow::Context;
    let at = |u: f64, v: f64| -> H {
        let (x, w) = (moved(u, v), weight(u, v));
        [x.x * w, x.y * w, x.z * w, w]
    };
    let apart = |_: f64, truth: &[H], fitted: &[H]| {
        truth
            .iter()
            .zip(fitted)
            .map(|(a, b)| point(a).distance(point(b)))
            .fold(0.0, f64::max)
    };
    let how = |degree: usize, knots: &[f64], within: f64, most: usize| How {
        degree,
        range: (knots[0], knots[knots.len() - 1]),
        looked: &[0.29, 0.71],
        apart: &apart,
        within,
        passes: 12,
        most,
        kinks: false,
        settles: false,
    };
    const ROUNDS: usize = 6;
    let mut close = within;
    for round in 1..=ROUNDS {
        // Along u: the lines at every v the fit is put through or
        // looked at.
        let lines: Vec<f64> = sites(q, &kv)
            .into_iter()
            .chain(checks(q, &kv).into_iter().flat_map(|c| c.2))
            .collect();
        let mut along_u = |u: f64| Ok(lines.iter().map(|&v| at(u, v)).collect());
        let room = most.saturating_sub(kv.len());
        ku = sections(&how(p, &ku, close, room), ku.clone(), &mut along_u)
            .context("a surface could not be moved")?
            .knots;
        // Along v: the points at every u the fit is put through.
        let su = sites(p, &ku);
        let mut along_v = |v: f64| Ok(su.iter().map(|&u| at(u, v)).collect());
        let room = most.saturating_sub(ku.len());
        let made = sections(&how(q, &kv, close, room), kv.clone(), &mut along_v)
            .context("a surface could not be moved")?;
        kv = made.knots;
        // (A row of what was made is a v control point at every u
        // site: through those, the u control points.)
        let columns: Vec<Vec<H>> = (0..su.len())
            .map(|i| made.control.iter().map(|row| row[i]).collect())
            .collect();
        let solved = through(at_sites(p, &ku), columns).context("a surface could not be moved")?;
        let (mut points, mut weights) = (Vec::new(), Vec::new());
        for h in solved.iter().flatten() {
            points.push(point(h));
            weights.push(h[3]);
        }
        let fitted = NurbsSurface::new(
            p,
            q,
            ku.clone(),
            kv.clone(),
            su.len(),
            made.control.len(),
            points,
            Some(weights),
        )?;
        // Is it the surface between all those lines too?
        let (cu, cv) = (checks(p, &ku), checks(q, &kv));
        let off = cu
            .iter()
            .flat_map(|(_, _, us)| us)
            .flat_map(|&u| cv.iter().flat_map(|c| c.2).map(move |v| (u, v)))
            .map(|(u, v)| fitted.point_at(u, v).distance(moved(u, v)))
            .fold(0.0, f64::max);
        let stopped = if off <= within {
            Some(Stopped::Within)
        } else if ku.len() + kv.len() > most {
            Some(Stopped::Most)
        } else if round == ROUNDS {
            Some(Stopped::Passes)
        } else {
            None
        };
        if let Some(stopped) = stopped {
            return Ok(Surfaced {
                surface: fitted,
                off,
                stopped,
            });
        }
        close /= 2.0;
    }
    unreachable!("the last round hands back what it made")
}

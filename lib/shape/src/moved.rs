//! What a solid passes through as it moves: the sweep of a solid under
//! a rigid motion.
//!
//! A [`Motion`] places the solid at every instant `s` from 0 to 1: slid
//! along a line, turned about an axis, screwed along one (turned and
//! risen at once), or one motion seen from a frame that another moves.
//!
//! A solid moved by one motion after another — a machine tool's program
//! — passes through what it does over each ([`program`]).
//!
//! What the solid passes through is bounded by three things: the part
//! of its surface that trails where it starts, the part that leads
//! where it stops, and between them the sheet its *contour* sweeps. At
//! a point of a face, the face leads where the point moves out of the
//! solid (`n · v > 0`, `n` the outward normal and `v` the point's
//! velocity) and trails where it moves in. The contour is where the
//! leading part of the surface ends: curves across faces where
//! `n · v = 0` (where the motion moves the face along itself, its
//! characteristic curves) and pieces of edges with a leading face on
//! one side and a trailing one on the other.
//!
//! Under a slide, a turn or a screw every point of the solid moves the
//! same way all along, as seen from the solid: the contour stays where
//! it is on it, and the sheet is the contour carried by the motion.
//! That sheet is made exactly where it can be (along a slide each
//! control point of the contour slid; about a turn each turned on an
//! arc, as a revolve is) and fitted as splines along the motion where
//! it cannot (a screw's helices), to a billionth of the size of all of
//! it. The contour's curves across faces are found on the faces
//! themselves — followed from where they cross the faces' edges, each
//! point put on `n · v = 0` by Newton's method — and fitted to the
//! same; a contour that is straight is a line. Where a face is creased
//! the contour turns there, or runs along the crease ([`creases`]).
//!
//! The solid is then made one of two ways.
//!
//! * A solid of flat faces is the solid where it starts and, joined to
//!   it by booleans, what the leading part of each face sweeps: a solid
//!   between that part where it starts and where it stops, its sides
//!   what the curves around it sweep. (Every point the solid passes
//!   through it reaches first through a face that leads there.) That
//!   the pieces overlap is what booleans of flat faces are good at: a
//!   face that moves along itself, square to a turn's axis, sweeps a
//!   flat region its neighbours' sweeps share.
//! * Any other solid is sewn whole, with no boolean: its faces cut
//!   along the contour into pieces (each trailing or leading all over),
//!   the pieces that trail where it starts, the sheet the contour
//!   sweeps, and the pieces that lead where it stops — or the sheet
//!   alone, for a turn all the way round. The sheet leaves the solid
//!   tangent to it along the contour, which is why it is not joined to
//!   it by a boolean (which cannot tell where two faces that touch
//!   along a curve cross). Where the contour runs along an edge (a
//!   seam, where a face moves along itself), which way a face leads is
//!   told just beside it; where it runs through a pole (a cone's point,
//!   a ball's), from which way it comes.
//!
//! Under any other motion — a tumble (two turns about skew axes at
//! once), a roll (a turn and a slide square to it), a turn seen from a
//! frame that turns too, any of them at rates that change ([`Law`]) —
//! the contour moves across the solid as it goes. The solid's points
//! move at each instant by the twist [`Motion::twist_at`] gives, and a
//! solid of flat faces is swept as the `general` module says; one with
//! curved faces is refused, its moving contour not yet followed.
//!
//! What is not made, and refused: a contour that cannot be followed
//! across a face, or does not close;
//! a flat face that leads in more than one part; for a solid sewn
//! whole, a contour along a hollow edge, whose sheet is inside what the
//! solid passes through; curves of the contour that cross (a ring slid
//! square to its axis: its top and bottom circles and two of its
//! meridians), or a contour that runs through a turn's axis, where
//! nothing moves — what they sweep runs back into itself. Nor is it
//! checked that the sheet does not run into itself or the solid — a
//! motion that comes back over where the solid has been, a sheet that
//! folds where the solid turns tighter than it is wide (which
//! [`folded`] tells), a solid hollow enough that
//! what one part of it sweeps passes through another — which the
//! motion has to be short enough for, and the solid round enough.
//!
//! [`passed_trimmed`] makes those too, for a solid sewn whole: the
//! sheet, and the pieces where the solid starts and stops, are cut
//! where they cross one another and kept where they bound what the
//! solid passes through ([`trim`]'s doc says how). It is slower, by as
//! much as the sheet comes back over itself. Curves of the contour that
//! cross inside a face (where the two roots of `n · v = 0` cross: a rod
//! turned about a line through it, its side moving along itself all
//! round where the line crosses it; a ring turned about a line beside
//! it, its top and bottom circles crossed by two of its meridians) are
//! each followed straight across where the other crosses it, cut there,
//! and the face into the pieces around that point; two pieces of the contour
//! that sweep one sheet (a solid the same either side of a plane
//! through a turn's axis) sweep it once ([`shared`]'s doc says how).

pub mod program;
pub use program::{cut_in_turn, passed_in_turn};

use std::collections::BTreeMap;
use std::sync::Arc;

mod creases;
mod folds;
mod shared;
mod trim;
pub use folds::folded;

use anyhow::{Context, bail, ensure};
use workpiece_boolean::model::{Face, Walk};
use workpiece_boolean::{Op, Solid, combine};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};

mod envelope;
mod general;
mod halved;

/// A rigid placement: a turn, given by where it takes the three axes,
/// and then a shift.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// Where the turn takes x, y and z.
    pub axes: [Point3; 3],
    /// The shift after the turn.
    pub shift: Point3,
}

impl Place {
    /// Leaving everything where it is.
    pub const STILL: Place = Place {
        axes: [Point3::X, Point3::Y, Point3::Z],
        shift: Point3::ZERO,
    };

    /// Where it takes the point `p`.
    pub fn of(&self, p: Point3) -> Point3 {
        self.turned(p) + self.shift
    }

    /// Where its turn takes the direction `v`.
    pub fn turned(&self, v: Point3) -> Point3 {
        self.axes[0] * v.x + self.axes[1] * v.y + self.axes[2] * v.z
    }

    /// This placement and then `after`.
    pub fn then(&self, after: &Place) -> Place {
        Place {
            axes: self.axes.map(|a| after.turned(a)),
            shift: after.of(self.shift),
        }
    }

    /// What undoes it.
    pub fn inverse(&self) -> Place {
        let [a, b, c] = self.axes;
        // The turn's inverse is its transpose.
        let axes = [
            Point3::new(a.x, b.x, c.x),
            Point3::new(a.y, b.y, c.y),
            Point3::new(a.z, b.z, c.z),
        ];
        let turn = Place {
            axes,
            shift: Point3::ZERO,
        };
        Place {
            axes,
            shift: -turn.turned(self.shift),
        }
    }

    /// A shift by `by`.
    pub fn shifting(by: Point3) -> Place {
        Place {
            shift: by,
            ..Place::STILL
        }
    }

    /// A turn by `angle` (radians, right-handed) about the axis through
    /// `origin` along the unit `axis`.
    pub fn turning(origin: Point3, axis: Point3, angle: f64) -> Place {
        let (sin, cos) = (libm::sin(angle), libm::cos(angle));
        let turn = |v: Point3| v * cos + axis.cross(v) * sin + axis * (axis.dot(v) * (1.0 - cos));
        let axes = [turn(Point3::X), turn(Point3::Y), turn(Point3::Z)];
        Place {
            axes,
            shift: origin - turn(origin),
        }
    }
}

/// How a solid is moved: where it is placed at every instant `s` from
/// 0 to 1, from where it is as given.
#[derive(Debug, Clone)]
pub enum Motion {
    /// Slid along a line, from where it is to `by` farther on.
    Slide {
        /// How far it goes, and which way.
        by: Point3,
    },
    /// Screwed along the axis through `origin` along `axis`: turned
    /// about it, right-handed, from the angle `from` to the angle `to`
    /// (radians, from where it is as given), and risen along it by
    /// `rise` for every radian turned. With no rise, a turn.
    Screw {
        /// A point of the axis.
        origin: Point3,
        /// The axis's way.
        axis: Point3,
        /// The angle it starts at.
        from: f64,
        /// The angle it ends at.
        to: f64,
        /// How far along the axis it rises for every radian.
        rise: f64,
    },
    /// The first motion, and the whole of it moved at every instant by
    /// the second: the solid placed by the first and then by the
    /// second, both at the same instant (a tumble: turned about an axis
    /// that itself turns about another).
    Both(Box<Motion>, Box<Motion>),
    /// Turned about the axis through `origin` along `axis`, right-handed,
    /// by the angle `angle` gives at each instant (radians, from where
    /// it is as given): a turn that need not go at a steady rate.
    Turning {
        /// A point of the axis.
        origin: Point3,
        /// The axis's way.
        axis: Point3,
        /// The angle at each instant.
        angle: Law,
    },
    /// Slid along `way`, by `way` times what `distance` gives at each
    /// instant: a slide that need not go at a steady rate.
    Sliding {
        /// The way it goes (its length a unit of `distance`).
        way: Point3,
        /// How far, at each instant.
        distance: Law,
    },
}

/// How far a motion has gone at each instant `s` from 0 to 1 (an angle,
/// or a distance), and how fast it is going then: a smooth function of
/// `s` and its rate.
#[derive(Clone)]
pub struct Law(Arc<dyn Fn(f64) -> (f64, f64) + Send + Sync>);

impl Law {
    /// From `from` to `to` at a steady rate.
    pub fn steady(from: f64, to: f64) -> Law {
        Law(Arc::new(move |s| (from + (to - from) * s, to - from)))
    }

    /// What `f` gives at each instant: how far, and how fast.
    pub fn new(f: impl Fn(f64) -> (f64, f64) + Send + Sync + 'static) -> Law {
        Law(Arc::new(f))
    }

    /// How far it has gone at `s`.
    pub fn at(&self, s: f64) -> f64 {
        (self.0)(s).0
    }

    /// How fast it is going at `s`.
    pub fn rate(&self, s: f64) -> f64 {
        (self.0)(s).1
    }
}

impl std::fmt::Debug for Law {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Law({} to {})", self.at(0.0), self.at(1.0))
    }
}

/// How the points of a solid move, all at once, under a motion that
/// keeps doing the same: turned about the axis through `origin` at
/// the rate `spin` (its length; about its way, right-handed) and moved
/// along by `shift` — a point `p` going at `spin × (p − origin) +
/// shift`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Twist {
    /// A point of the axis turned about.
    pub origin: Point3,
    /// The turn's rate and axis.
    pub spin: Point3,
    /// The shift's rate.
    pub shift: Point3,
}

impl Twist {
    /// How fast the point `p` moves, and which way.
    pub fn velocity(&self, p: Point3) -> Point3 {
        self.spin.cross(p - self.origin) + self.shift
    }

    /// Both at once: each point moving as the two add up.
    pub fn plus(&self, other: &Twist) -> Twist {
        Twist {
            origin: Point3::ZERO,
            spin: self.spin + other.spin,
            shift: self.shift + other.shift
                - self.spin.cross(self.origin)
                - other.spin.cross(other.origin),
        }
    }

    /// As it is seen once `place` has placed everything it moves.
    pub fn placed(&self, place: &Place) -> Twist {
        Twist {
            origin: place.of(self.origin),
            spin: place.turned(self.spin),
            shift: place.turned(self.shift),
        }
    }
}

impl Motion {
    /// A turn about the axis through `origin` along `axis`, from the
    /// angle `from` to the angle `to` (radians).
    pub fn turn(origin: Point3, axis: Point3, from: f64, to: f64) -> Motion {
        Motion::Screw {
            origin,
            axis,
            from,
            to,
            rise: 0.0,
        }
    }

    /// Where it places the solid at the instant `s`.
    pub fn place(&self, s: f64) -> Place {
        match self {
            Motion::Slide { by } => Place::shifting(*by * s),
            Motion::Screw {
                origin,
                axis,
                from,
                to,
                rise,
            } => {
                let axis = axis.normalize();
                let angle = from + (to - from) * s;
                Place::turning(*origin, axis, angle).then(&Place::shifting(axis * (rise * angle)))
            }
            Motion::Both(first, second) => first.place(s).then(&second.place(s)),
            Motion::Turning {
                origin,
                axis,
                angle,
            } => Place::turning(*origin, axis.normalize(), angle.at(s)),
            Motion::Sliding { way, distance } => Place::shifting(*way * distance.at(s)),
        }
    }

    /// Where it places the solid at the instant `s`, and how the points
    /// of the solid so placed move then (per unit of `s`).
    pub fn moving(&self, s: f64) -> (Place, Twist) {
        let still = Twist {
            origin: Point3::ZERO,
            spin: Point3::ZERO,
            shift: Point3::ZERO,
        };
        match self {
            Motion::Slide { by } => (
                Place::shifting(*by * s),
                Twist {
                    shift: *by,
                    ..still
                },
            ),
            Motion::Screw {
                origin,
                axis,
                from,
                to,
                rise,
            } => {
                // (The axis is where it was: the rise is along it.)
                let axis = axis.normalize();
                let rate = to - from;
                let twist = Twist {
                    origin: *origin,
                    spin: axis * rate,
                    shift: axis * (rise * rate),
                };
                (self.place(s), twist)
            }
            Motion::Turning {
                origin,
                axis,
                angle,
            } => {
                let twist = Twist {
                    origin: *origin,
                    spin: axis.normalize() * angle.rate(s),
                    shift: Point3::ZERO,
                };
                (self.place(s), twist)
            }
            Motion::Sliding { way, distance } => (
                self.place(s),
                Twist {
                    shift: *way * distance.rate(s),
                    ..still
                },
            ),
            Motion::Both(first, second) => {
                // What the first does, carried by the second, and what
                // the second does to where the first has put it.
                let (a, inner) = first.moving(s);
                let (b, outer) = second.moving(s);
                (a.then(&b), inner.placed(&b).plus(&outer))
            }
        }
    }

    /// How the points of the solid move at the instant `s` (per unit of
    /// `s`), as they are where it starts: what [`Motion::moving`] says,
    /// taken back by [`Motion::from_start`]. Where the motion keeps
    /// doing the same this is [`Motion::steady`] at every instant;
    /// where it does not, the solid's contour moves across it.
    pub fn twist_at(&self, s: f64) -> Twist {
        let (_, twist) = self.moving(s);
        twist.placed(&self.from_start(s).inverse())
    }

    /// How far from where it starts it places the solid at `s`: its
    /// placement at `s` after undoing the one at the start.
    pub fn from_start(&self, s: f64) -> Place {
        self.place(0.0).inverse().then(&self.place(s))
    }

    /// How the solid's points move, if the motion keeps doing the same
    /// all along (a slide, a turn, a screw: then the solid moves the
    /// same way at every instant, as seen from itself), as they are
    /// where it starts.
    pub fn steady(&self) -> Option<Twist> {
        match self {
            Motion::Slide { by } => Some(Twist {
                origin: Point3::ZERO,
                spin: Point3::ZERO,
                shift: *by,
            }),
            Motion::Screw {
                origin,
                axis,
                from,
                to,
                rise,
            } => {
                let axis = axis.try_normalize()?;
                Some(Twist {
                    origin: *origin,
                    spin: axis * (to - from),
                    shift: axis * (rise * (to - from)),
                })
            }
            Motion::Both(..) | Motion::Turning { .. } | Motion::Sliding { .. } => None,
        }
    }

    /// Whether it ends where it starts, having turned once all the way
    /// round: then what is swept closes on itself.
    fn closes(&self) -> bool {
        match self {
            Motion::Screw { from, to, rise, .. } => {
                *rise == 0.0 && (to - from).abs() >= std::f64::consts::TAU * (1.0 - 1e-12)
            }
            _ => false,
        }
    }
}

/// Everything `tool` passes through as `motion` moves it, named `id`:
/// see the module's doc for how it is made, and what is refused.
pub fn passed(tool: &Solid, motion: &Motion, id: &str) -> anyhow::Result<Solid> {
    passed_as(tool, motion, id, false)
}

/// Everything `tool` passes through as `motion` moves it, named `id`,
/// as [`passed`] makes it — and also where the sheet its contour
/// sweeps folds back inside it, runs along a hollow edge, or comes back
/// over itself or over where the solid starts or stops: the sheet
/// trimmed to where it bounds what is passed. Refused, saying why,
/// where that cannot be made.
pub fn passed_trimmed(tool: &Solid, motion: &Motion, id: &str) -> anyhow::Result<Solid> {
    passed_as(tool, motion, id, true)
}

/// [`passed`], or with `trim` [`passed_trimmed`].
fn passed_as(tool: &Solid, motion: &Motion, id: &str, trim: bool) -> anyhow::Result<Solid> {
    ensure!(!tool.is_empty(), "there is no solid to move");
    if let Motion::Screw { from, to, rise, .. } = motion {
        ensure!(
            *rise != 0.0 || (to - from).abs() <= std::f64::consts::TAU * (1.0 + 1e-12),
            "a turn goes round once at most: past that it passes through nothing more"
        );
    }
    let first = motion.place(0.0);
    let start = tool.moved(&|p| first.of(p))?;
    let Some(twist) = motion.steady() else {
        // (Its contour moves across it.)
        return general::passed(&start, motion, id);
    };
    let size = reach(&start, motion);
    let contour = contour(&start, &twist, size)?;
    if trim && let Some(plane) = halved::plane(&start, &contour, &twist, size) {
        return halved::passed(&start, motion, plane, id);
    }
    if let Some(p) = contour.across_axis
        && !trim
    {
        bail!(
            "the contour runs across the axis the solid is turned about (at {p}): what it sweeps \
             folds back through itself there, and is trimmed only by `passed_trimmed`"
        );
    }
    if let Some(p) = contour.ends.iter().find(|e| e.inside).map(|e| e.point)
        && !trim
    {
        bail!(
            "curves of the contour cross (at {p}): what they sweep runs into itself, and is \
             trimmed only by `passed_trimmed`"
        );
    }
    if contour.all.is_empty() {
        // It moves along itself everywhere: a solid turned about an
        // axis it is round about.
        return Ok(start);
    }
    if start.faces.iter().all(|f| flat(&f.surface, size * 1e-9)) {
        by_faces(&start, &contour, motion, size, id)
    } else {
        by_contour(&start, &contour, &twist, motion, size, id, trim)
    }
}

/// Whether `surface` is flat: all its control points in one plane, to
/// within `within`.
fn flat(surface: &NurbsSurface, within: f64) -> bool {
    // (Its plane through the first point, the one farthest from it and
    // the one farthest from the line through those two.)
    let points = surface.control_points();
    let origin = points[0];
    let longest = |by: &dyn Fn(Point3) -> f64| {
        points
            .iter()
            .copied()
            .max_by(|a, b| by(*a).total_cmp(&by(*b)))
            .unwrap_or(origin)
    };
    let far = longest(&|p| p.distance_squared(origin)) - origin;
    let wide = longest(&|p| far.cross(p - origin).length_squared()) - origin;
    let normal = far.cross(wide).try_normalize();
    normal.is_some_and(|n| points.iter().all(|p| (*p - origin).dot(n).abs() <= within))
}

/// What a solid of flat faces passes through: the solid where it
/// starts, and with it what the leading part of each face sweeps — a
/// solid between that part where it starts and where it stops, its
/// sides what the curves around it sweep.
fn by_faces(
    start: &Solid,
    contour: &Contour,
    motion: &Motion,
    size: f64,
    id: &str,
) -> anyhow::Result<Solid> {
    let last = motion.from_start(1.0);
    let mut all = start.clone();
    for (f, around) in contour.of_face.iter().enumerate() {
        if around.is_empty() {
            continue;
        }
        let name = format!("{id}/f{f}");
        let mut sheets = Vec::new();
        if motion.closes() {
            // (All the way round, the part closes on itself.)
        } else if contour.whole[f] {
            let face = crate::surface::faces_of(start, &[f]);
            sheets.push(face.moved(&|p| last.of(p))?);
            sheets.push(face);
        } else {
            let rings = loops(around, size)?;
            ensure!(
                rings.len() == 1,
                "a face leads in more than one part, or around a hole: it is not swept"
            );
            let sides: Vec<crate::fill::Side> = around
                .iter()
                .map(|c| crate::fill::Side {
                    curve: Arc::new(c.clone()),
                    range: c.domain(),
                    across: None,
                    name: None,
                })
                .collect();
            let cap = crate::fill::flat_over(&sides, &name)?
                .context("the part of a flat face that leads is not flat")?;
            sheets.push(cap.moved(&|p| last.of(p))?);
            sheets.push(cap);
        }
        for (k, surface) in carried(around, motion, size)?.into_iter().enumerate() {
            sheets.push(crate::surface::whole(
                &Arc::new(surface),
                &format!("{name}/s{k}"),
            )?);
        }
        let swept = crate::surface::knitted(&sheets, &name)?;
        all = combine(Op::Union, &all, &swept)?.solid;
    }
    Ok(all)
}

/// What a solid passes through, made whole: the pieces of its faces
/// that trail where it starts, those that lead where it stops, and
/// between them the sheet its contour sweeps, sewn into one solid.
fn by_contour(
    start: &Solid,
    contour: &Contour,
    twist: &Twist,
    motion: &Motion,
    size: f64,
    id: &str,
    trim: bool,
) -> anyhow::Result<Solid> {
    // Trimmed, where asked: where the sheet folds or runs along a
    // hollow edge, it and the pieces either end are cut where they
    // cross one another and kept where they bound what is passed.
    let crossed = contour.ends.iter().any(|e| e.inside);
    if trim && (contour.across_axis.is_some() || crossed || folds::any(start, contour, twist, size))
    {
        let pieces = split(start, contour, twist, size)?;
        return trim::trimmed_steady(start, contour, twist, motion, pieces, size, id);
    }
    folds::hollows(start, twist)?;
    // A flat face that turns in its own plane about a point of it sweeps
    // over itself there: what its edges sweep overlaps, and is not one
    // sheet.
    if twist.spin.length() > 0.0 {
        let axis = twist.spin.normalize();
        for (f, face) in start.faces.iter().enumerate() {
            if !contour.along[f] || !flat(&face.surface, size * 1e-9) {
                continue;
            }
            let ((u0, u1), (v0, v1)) = face.surface.domain();
            let (on, du, dv) = face
                .surface
                .derivatives_at((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            let normal = du.cross(dv).normalize();
            let across = normal.dot(axis);
            if across.abs() < 1e-9 {
                continue;
            }
            let meets = twist.origin + axis * (normal.dot(on - twist.origin) / across);
            ensure!(
                !workpiece_boolean::lies_on(start, f, meets, size * 1e-9),
                "a face that moves along itself turns about a point of it: what it sweeps over \
                 itself is not made"
            );
        }
    }
    let mut sheets = Vec::new();
    for (k, surface) in carried(&contour.all, motion, size)?.into_iter().enumerate() {
        let name = format!("{id}/e{k}");
        // (What sweeps in its own plane is a flat face over the curves
        // around it: a surface there would have no normal where the
        // curve runs the way it is swept.)
        let flat_one = if flat(&surface, size * 1e-9) && !motion.closes() && pinched(&surface) {
            let sides: Vec<crate::fill::Side> = sides_of(&surface)?
                .into_iter()
                .filter(|c| {
                    let (a, b) = c.domain();
                    c.point_at(a).distance(c.point_at(b)) > size * 1e-9
                        || c.point_at((a + b) / 2.0).distance(c.point_at(a)) > size * 1e-9
                })
                .map(|c| crate::fill::Side {
                    range: c.domain(),
                    curve: Arc::new(c),
                    across: None,
                    name: None,
                })
                .collect();
            crate::fill::flat_over(&sides, &name).ok().flatten()
        } else {
            None
        };
        match flat_one {
            Some(sheet) => sheets.push(sheet),
            None => sheets.push(crate::surface::whole(&Arc::new(surface), &name)?),
        }
    }
    if !motion.closes() {
        let last = motion.from_start(1.0);
        for (leads, sheet) in split(start, contour, twist, size)? {
            sheets.push(if leads {
                sheet.moved(&|p| last.of(p))?
            } else {
                sheet
            });
        }
    }
    crate::surface::knitted(&sheets, id)
}

/// How big the solid is with all of where it goes: across the box
/// around it, and as far as any corner of that box moves.
fn reach(solid: &Solid, motion: &Motion) -> f64 {
    let (lo, hi) = solid.extent();
    let mut far = 0.0_f64;
    for k in 0..8 {
        let corner = Point3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        );
        for i in 1..=16 {
            let at = motion.from_start(f64::from(i) / 16.0);
            far = far.max(at.of(corner).distance(corner));
        }
    }
    (hi - lo).length() + far
}

/// The control points of all the pieces of a contour at one place
/// along a motion, with their weights.
type Ring = Vec<(Point3, f64)>;

/// The surfaces the pieces of `contour` sweep as `motion` carries them
/// from where they start: u along each piece, v along the motion. All
/// are made along the motion alike, so that two pieces that meet sweep
/// the same curve where they do.
fn carried(contour: &[Curve3], motion: &Motion, size: f64) -> anyhow::Result<Vec<NurbsSurface>> {
    // The control points of all the pieces, one after the other, with
    // their weights.
    let all: Vec<(Point3, f64)> = contour
        .iter()
        .flat_map(|c| {
            c.control_points()
                .iter()
                .copied()
                .zip(c.weights().iter().copied())
        })
        .collect();
    // Along the motion: its degree, knots and the control points of all
    // pieces at each of its control places, with their weights.
    let (degree, knots, rings): (usize, Vec<f64>, Vec<Ring>) = match motion {
        Motion::Slide { by } => (
            1,
            vec![0.0, 0.0, 1.0, 1.0],
            vec![
                all.clone(),
                all.iter().map(|(p, w)| (*p + *by, *w)).collect(),
            ],
        ),
        Motion::Screw {
            origin,
            axis,
            from,
            to,
            rise,
        } if *rise == 0.0 => {
            // Exactly, as a revolve is: arcs of at most a quarter turn,
            // their middle control points out from the axis by the
            // secant of half of one, weighed by its cosine.
            let axis = axis.normalize();
            let angle = to - from;
            let pieces = (angle.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
                .ceil()
                .max(1.0) as usize;
            let step = angle / pieces as f64;
            let half = libm::cos(step / 2.0);
            let mut rings = vec![all.clone()];
            for k in 0..pieces {
                let at = step * k as f64;
                let middle = Place::turning(*origin, axis, at + step / 2.0);
                let end = Place::turning(*origin, axis, at + step);
                rings.push(
                    all.iter()
                        .map(|(p, w)| {
                            let foot = *origin + axis * axis.dot(*p - *origin);
                            let out = middle.of(*p) - foot;
                            (foot + out / half, *w * half)
                        })
                        .collect(),
                );
                rings.push(all.iter().map(|(p, w)| (end.of(*p), *w)).collect());
            }
            (2, arc_knots(pieces), rings)
        }
        Motion::Screw {
            origin,
            axis,
            from,
            to,
            rise,
        } => {
            // Each control point along its helix, as [`crate::swept::helix`]
            // makes one: cubics with the helix's own points and ways at
            // their ends, the circle's handles as long as keep them on
            // it to the sixth order of their angle. A thirty-second of a
            // turn each is within a billionth of the radius; within a
            // billionth of the size of it all, they may be as much
            // longer as the sixth root of how much more that is.
            let axis = axis.normalize();
            let angle = to - from;
            let far = all
                .iter()
                .map(|(p, _)| (*p - *origin).reject_from_normalized(axis).length())
                .fold(0.0, f64::max);
            let longer = libm::pow(size / far.max(size * 1e-9), 1.0 / 6.0);
            let longest = std::f64::consts::TAU / 32.0 * longer;
            let pieces = (angle.abs() / longest).ceil().max(1.0) as usize;
            let step = angle / pieces as f64;
            let handle = 4.0 / 3.0 * libm::tan(step / 4.0);
            let at = |p: Point3, a: f64| Place::turning(*origin, axis, a).of(p) + axis * (rise * a);
            let way = |p: Point3, a: f64| {
                let q = Place::turning(*origin, axis, a).of(p);
                axis.cross(q - *origin) + axis * *rise
            };
            let mut rings = vec![all.clone()];
            let mut knots = vec![0.0; 4];
            for k in 0..pieces {
                let (a, b) = (step * k as f64, step * (k + 1) as f64);
                rings.push(
                    all.iter()
                        .map(|(p, w)| (at(*p, a) + way(*p, a) * handle, *w))
                        .collect(),
                );
                rings.push(
                    all.iter()
                        .map(|(p, w)| (at(*p, b) - way(*p, b) * handle, *w))
                        .collect(),
                );
                rings.push(all.iter().map(|(p, w)| (at(*p, b), *w)).collect());
                knots.extend([(k + 1) as f64; 3]);
            }
            knots.push(pieces as f64);
            (3, knots, rings)
        }
        Motion::Both(..) | Motion::Turning { .. } | Motion::Sliding { .. } => {
            // Fitted: a spline along the motion through where its
            // control places take the control points, with knots added
            // until it is within a billionth of the size between them.
            let carrier = spans(16)?;
            let (from, to) = carrier.domain();
            let mut flat = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
                let s = (t - from) / (to - from);
                let at = motion.from_start(s);
                Ok(all
                    .iter()
                    .map(|(p, w)| {
                        let q = at.of(*p);
                        [q.x, q.y, q.z, *w]
                    })
                    .collect())
            };
            let (degree, knots, weighted) =
                crate::sweep::along(&carrier, (from, to), size * 1e-9, size, &mut flat)?;
            let rings = weighted
                .into_iter()
                .map(|ring| {
                    ring.into_iter()
                        .map(|h| (Point3::new(h[0], h[1], h[2]) / h[3], h[3]))
                        .collect()
                })
                .collect();
            (degree, knots, rings)
        }
    };
    let mut out = Vec::new();
    let mut first = 0;
    for piece in contour {
        let nu = piece.control_points().len();
        let nv = rings.len();
        let (mut points, mut weights) = (Vec::new(), Vec::new());
        for i in 0..nu {
            for ring in &rings {
                let (p, w) = ring[first + i];
                points.push(p);
                weights.push(w);
            }
        }
        out.push(NurbsSurface::new(
            piece.degree(),
            degree,
            piece.knots().to_vec(),
            knots.clone(),
            nu,
            nv,
            points,
            Some(weights),
        )?);
        first += nu;
    }
    Ok(out)
}

/// The knots of `pieces` quadratic arcs one after the other: 0 three
/// times, every one between twice, the last three times.
fn arc_knots(pieces: usize) -> Vec<f64> {
    let mut knots = vec![0.0; 3];
    for k in 1..pieces {
        knots.extend([k as f64; 2]);
    }
    knots.extend([pieces as f64; 3]);
    knots
}

/// In how many steps, of the solid's size, the contour is followed
/// across a face.
const STEPS: f64 = 1024.0;

/// How much `n · v` (scaled to the fastest the solid moves) has to be
/// for a face to lead: less is moving along it.
const LEADS: f64 = 1e-10;

/// A face made ready to be asked how it leads.
struct Leading<'a> {
    face: &'a Face,
    twist: &'a Twist,
    /// What `n · v` is scaled by.
    scale: f64,
}

impl Leading<'_> {
    /// `n · v` at (u, v) of the face, scaled: more than nothing where
    /// it leads.
    fn at(&self, uv: Point2) -> f64 {
        let s = &self.face.surface;
        let (p, du, dv) = s.derivatives_at(uv.x, uv.y);
        let normal = du.cross(dv).try_normalize().unwrap_or(Point3::ZERO);
        let normal = if self.face.outward { normal } else { -normal };
        normal.dot(self.twist.velocity(p)) / self.scale
    }

    /// `n · v` just inside the face from the place at `t` of the
    /// step `step` of a loop of it: what tells which way it leads by
    /// an edge along which it moves along itself.
    /// (Where it is nothing on the edge itself — the face moves along
    /// itself there — it grows from nothing away from the edge, and the
    /// slower the nearer another curve of the contour or a pole is: it
    /// is asked a ten-thousandth of the face's size in, scaled back.)
    fn beside(&self, step: &workpiece_boolean::model::Use, t: f64) -> f64 {
        if self.at(step.pcurve.point_at(t)).abs() <= LEADS * 1e-3 {
            self.beside_by(step, t, 1e-4) * 1e3
        } else {
            self.beside_by(step, t, 1e-7)
        }
    }

    /// As [`Leading::beside`], `by` (a share of the face's (u, v)) in
    /// from the step.
    fn beside_by(&self, step: &workpiece_boolean::model::Use, t: f64, by: f64) -> f64 {
        let ((u0, u1), (v0, v1)) = self.face.surface.domain();
        let reach = (u1 - u0).max(v1 - v0) * by;
        let uv = step.pcurve.point_at(t);
        let beside = uv + self.inward(step, t) * reach;
        // (Where the step ends at a pole, just beside its end is the
        // pole, where the face has no normal: a hair along the step.)
        let (_, du, dv) = self.face.surface.derivatives_at(beside.x, beside.y);
        if du.cross(dv).length() > 1e-9 * du.length_squared().max(dv.length_squared()) {
            return self.at(beside);
        }
        let (a, b) = step.pcurve.domain();
        let t = t + ((a + b) / 2.0 - t) * 1e-6;
        self.at(step.pcurve.point_at(t) + self.inward(step, t) * reach)
    }

    /// The way into the face, in (u, v), from the place at `t` of the
    /// step `step` of a loop of it: to the left of the way it is
    /// walked.
    fn inward(&self, step: &workpiece_boolean::model::Use, t: f64) -> Point2 {
        let (_, d) = step.pcurve.derivative_at(t);
        let d = match step.walk {
            Walk::Edge { reversed: true, .. } => -d,
            _ => d,
        };
        Point2::new(-d.y, d.x)
            .try_normalize()
            .unwrap_or(Point2::ZERO)
    }

    /// Its gradient in (u, v), by central differences.
    fn gradient(&self, uv: Point2) -> Point2 {
        let ((u0, u1), (v0, v1)) = self.face.surface.domain();
        let (hu, hv) = ((u1 - u0) * 1e-7, (v1 - v0) * 1e-7);
        Point2::new(
            (self.at(uv + Point2::new(hu, 0.0)) - self.at(uv - Point2::new(hu, 0.0))) / (2.0 * hu),
            (self.at(uv + Point2::new(0.0, hv)) - self.at(uv - Point2::new(0.0, hv))) / (2.0 * hv),
        )
    }

    /// `uv` moved onto where `n · v` is nothing, across that line.
    fn settled(&self, mut uv: Point2) -> Point2 {
        for _ in 0..12 {
            let g = self.at(uv);
            if g.abs() < 1e-15 {
                break;
            }
            let grad = self.gradient(uv);
            let len = grad.length_squared();
            if len == 0.0 {
                break;
            }
            uv -= grad * (g / len);
        }
        uv
    }
}

/// A place on a face's boundary where the face starts or stops leading
/// across it: where a curve of its contour across it ends.
#[derive(Debug, Clone, Copy)]
struct End {
    /// The face, and the loop of it.
    face: usize,
    lp: usize,
    /// The step of the loop, and the parameter along it.
    step: usize,
    t: f64,
    /// Where it is in the face's (u, v), and in space.
    uv: Point2,
    point: Point3,
    /// The way into the face from it, in (u, v).
    inward: Point2,
    /// Whether it is at a pole.
    pole: bool,
    /// Whether it is inside the face, not on its boundary: where two
    /// curves of the contour across it cross (its loop, step and
    /// parameter then say nothing).
    inside: bool,
}

/// A curve of the contour across a face: in space, in the face's
/// (u, v) (over the same parameters; none across a flat face, whose
/// pieces are laid flat again), and the ends it runs between.
struct Crossing {
    face: usize,
    curve: Arc<Curve3>,
    pcurve: Option<Arc<Curve2>>,
    ends: [usize; 2],
    /// Where it has corners, crossing or running along a crease of the
    /// face ([`creases`]).
    bends: creases::Bends,
}

/// Where the leading part of a solid's surface ends.
struct Contour {
    /// The contour of the whole solid: pieces of edges with a leading
    /// face on one side and none on the other, and the curves across
    /// faces where they stop leading. They join end to end into closed
    /// loops.
    all: Vec<Curve3>,
    /// Of each face, the curves around the part of it that leads: the
    /// pieces of its edges where it leads, and its curves across.
    of_face: Vec<Vec<Curve3>>,
    /// Of each face, whether all of it leads.
    whole: Vec<bool>,
    /// Of each face, whether it moves along itself everywhere: leads
    /// nowhere and trails nowhere.
    along: Vec<bool>,
    /// Where faces start or stop leading around them.
    ends: Vec<End>,
    /// The curves across faces between those.
    crossings: Vec<Crossing>,
    /// Of each edge, where either face along it starts or stops
    /// leading (and its ends): what the pieces of faces are cut at,
    /// so that their edges are the same as those of what is swept.
    cuts: BTreeMap<usize, Vec<f64>>,
    /// Where the contour runs across a turn's axis, if it does: there
    /// what it sweeps folds back through itself (see [`contour`]).
    across_axis: Option<Point3>,
}

/// The contour of `solid` under `twist` (see [`Contour`]); `size` is
/// about how big all of the sweep is.
fn contour(solid: &Solid, twist: &Twist, size: f64) -> anyhow::Result<Contour> {
    // The fastest any point of the solid moves.
    let (lo, hi) = solid.extent();
    let mut scale = 0.0_f64;
    for k in 0..8 {
        let corner = Point3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        );
        scale = scale.max(twist.velocity(corner).length());
    }
    ensure!(scale > 0.0, "the motion does not move the solid");
    let leading: Vec<Leading> = solid
        .faces
        .iter()
        .map(|face| Leading { face, twist, scale })
        .collect();
    let faces = solid.faces.len();
    let mut out = Contour {
        all: Vec::new(),
        of_face: vec![Vec::new(); faces],
        whole: vec![true; faces],
        along: vec![true; faces],
        ends: Vec::new(),
        crossings: Vec::new(),
        cuts: BTreeMap::new(),
        across_axis: None,
    };
    // How each face leads, over a grid of its (u, v) inside it.
    for (f, face) in solid.faces.iter().enumerate() {
        let loops = outline(solid, face);
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        for i in 0..=16 {
            for j in 0..=16 {
                let uv = Point2::new(
                    u0 + (u1 - u0) * f64::from(i) / 16.0,
                    v0 + (v1 - v0) * f64::from(j) / 16.0,
                );
                // (Not where the face has no normal: at a pole.)
                let (_, du, dv) = face.surface.derivatives_at(uv.x, uv.y);
                if !within(&loops, uv)
                    || du.cross(dv).length() <= 1e-12 * du.length().max(dv.length())
                {
                    continue;
                }
                let g = leading[f].at(uv);
                out.whole[f] &= g >= -LEADS;
                out.along[f] &= g.abs() <= LEADS;
            }
        }
        // (It leads all over if it trails nowhere and does not move
        // along itself everywhere: where it is nothing, as at a point
        // of it on the axis of a turn, it leads all about.)
        out.whole[f] &= !out.along[f];
    }
    // The uses of each edge: the face and its curve there.
    let mut uses: BTreeMap<usize, Vec<(usize, &workpiece_boolean::model::Use)>> = BTreeMap::new();
    for (f, face) in solid.faces.iter().enumerate() {
        for step in face.loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk {
                uses.entry(edge).or_default().push((f, step));
            }
        }
    }
    for (&e, by) in &uses {
        let edge = &solid.edges[e];
        let (a, b) = edge.range;
        // Where each use starts or stops leading along the edge.
        let mut cuts = vec![a, b];
        for (f, step) in by {
            // (A face that moves along itself all over starts and stops
            // leading nowhere along it.)
            if out.along[*f] {
                continue;
            }
            let on = |t: f64| leading[*f].at(step.pcurve.point_at(t));
            let side = |t: f64| leading[*f].beside(step, t);
            let mut found = changes(&side, &on, edge.curve.knots(), (a, b));
            unhaired(&mut found, &on, (a, b), false);
            cuts.extend(found);
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() <= (b - a) * 1e-9);
        // (A seam is one face on both sides, and is around no part of
        // it; it is on the contour only where the face moves along it,
        // leading to one side and trailing to the other.)
        let seam = by.len() == 2 && by[0].0 == by[1].0;
        // The stretches where something leads, joined: by each use,
        // where its face leads; across the edge, where one side does
        // and the other not.
        // (A face that moves along itself all over leads nowhere.)
        let leads_at =
            |k: usize, t: f64| !out.along[by[k].0] && leading[by[k].0].beside(by[k].1, t) > LEADS;
        let stretches = |on: &dyn Fn(f64) -> bool| -> Vec<(f64, f64)> {
            let mut runs: Vec<(f64, f64)> = Vec::new();
            let mut open = false;
            for w in cuts.windows(2) {
                let now = on((w[0] + w[1]) / 2.0);
                match runs.last_mut() {
                    Some(last) if open && now => last.1 = w[1],
                    _ if now => runs.push((w[0], w[1])),
                    _ => {}
                }
                open = now;
            }
            runs
        };
        if !seam {
            for (k, (f, _)) in by.iter().enumerate() {
                for (s, t) in stretches(&|t| leads_at(k, t)) {
                    out.of_face[*f].push(edge.curve.trimmed(s, t)?);
                }
            }
        }
        if by.len() == 2 {
            for w in cuts.windows(2) {
                if leads_at(0, (w[0] + w[1]) / 2.0) != leads_at(1, (w[0] + w[1]) / 2.0) {
                    out.all.push(edge.curve.trimmed(w[0], w[1])?);
                }
            }
        }
        out.cuts.insert(e, cuts);
    }
    // Where each face starts or stops leading, walking around it.
    let mut ends: Vec<End> = Vec::new();
    for (f, face) in solid.faces.iter().enumerate() {
        // (One that moves along itself all over starts and stops
        // leading nowhere.)
        if out.along[f] {
            continue;
        }
        for (lp, walk) in face.loops.iter().enumerate() {
            // Its stretches one after another: whether it leads along
            // each, and where each starts.
            let mut stretches: Vec<(bool, End)> = Vec::new();
            for (k, step) in walk.iter().enumerate() {
                // (At a pole, as it is just beside it: where a cone's
                // point leads depends on which way from it.)
                let (place, knots): (Box<dyn Fn(f64) -> Point3>, &[f64]) = match step.walk {
                    Walk::Edge { edge, .. } => {
                        let curve = &solid.edges[edge].curve;
                        (Box::new(|t| curve.point_at(t)), curve.knots())
                    }
                    Walk::Pole { vertex, .. } => {
                        let at = solid.vertices[vertex].point;
                        (Box::new(move |_| at), step.pcurve.knots())
                    }
                };
                let (a, b) = solid.span(step);
                // (Beside a pole, as far off it as tells which way the
                // face leads there, scaled back.)
                let pole = matches!(step.walk, Walk::Pole { .. });
                let on = |t: f64| {
                    if pole {
                        leading[f].beside_by(step, t, 1e-4) * 1e3
                    } else {
                        leading[f].at(step.pcurve.point_at(t))
                    }
                };
                let g = |t: f64| {
                    if pole {
                        on(t)
                    } else {
                        leading[f].beside(step, t)
                    }
                };
                let (lo, hi) = (a.min(b), a.max(b));
                let mut cuts = changes(&g, &on, knots, (lo, hi));
                unhaired(&mut cuts, &on, (lo, hi), pole);
                if a > b {
                    cuts.reverse();
                }
                let mut from = a;
                for t in cuts.into_iter().chain([b]) {
                    if t == from {
                        continue;
                    }
                    let middle = (from + t) / 2.0;
                    stretches.push((
                        g(middle) > LEADS,
                        End {
                            face: f,
                            lp,
                            step: k,
                            t: from,
                            uv: step.pcurve.point_at(from),
                            point: place(from),
                            inward: leading[f].inward(step, from),
                            pole,
                            inside: false,
                        },
                    ));
                    from = t;
                }
            }
            let n = stretches.len();
            for k in 0..n {
                let (was, _) = stretches[(k + n - 1) % n];
                let (now, end) = stretches[k];
                if was != now {
                    ends.push(end);
                }
            }
        }
    }
    // (Each end where its edge is cut: two faces' changes found apart
    // at one place are one.)
    for end in &mut ends {
        let step = &solid.faces[end.face].loops[end.lp][end.step];
        if let Walk::Edge { edge, .. } = step.walk {
            let (a, b) = solid.edges[edge].range;
            let nearest = out.cuts[&edge]
                .iter()
                .copied()
                .min_by(|x, y| (x - end.t).abs().total_cmp(&(y - end.t).abs()));
            if let Some(c) = nearest.filter(|c| (c - end.t).abs() <= (b - a) * 1e-9) {
                end.t = c;
            }
        }
    }
    // The curves across faces: straight across a flat one, between
    // its ends taken in pairs along the line it leads on one side of;
    // followed from one end to another across any other.
    // (Followed in steps of a thousandth of the solid's size, so that a
    // cubic between two of them is as close to it as a fitted curve is.)
    let step = (hi - lo).length() / STEPS;
    let mut used = vec![false; ends.len()];
    #[allow(clippy::needless_range_loop)]
    for f in 0..faces {
        let mine: Vec<usize> = (0..ends.len()).filter(|&k| ends[k].face == f).collect();
        if mine.is_empty() || !flat(&solid.faces[f].surface, size * 1e-9) {
            continue;
        }
        ensure!(
            mine.len().is_multiple_of(2),
            "a flat face starts and stops leading an odd number of times around it"
        );
        let a = ends[mine[0]].point;
        let way = mine
            .iter()
            .map(|&k| ends[k].point - a)
            .max_by(|x, y| x.length_squared().total_cmp(&y.length_squared()))
            .unwrap_or(Point3::ZERO);
        let mut along = mine.clone();
        along.sort_by(|x, y| {
            (ends[*x].point - a)
                .dot(way)
                .total_cmp(&(ends[*y].point - a).dot(way))
        });
        // (Ends at one place — the line runs through a pole, a disc's
        // middle, where the face's loop passes by it once for each way
        // out of it — are taken in the order of the way each heads into
        // the face, where each heads along the line: the one that heads
        // back along it is paired with the end behind it.)
        let heading = |k: usize| {
            let (end, surface) = (&ends[k], &solid.faces[f].surface);
            let ((u0, u1), (v0, v1)) = surface.domain();
            let q = end.uv + end.inward * ((u1 - u0).max(v1 - v0) * 1e-4);
            let into = (surface.point_at(q.x, q.y) - end.point).normalize_or_zero();
            into.dot(way.normalize_or_zero())
        };
        let mut from = 0;
        while from < along.len() {
            let at = ends[along[from]].point;
            let to = from
                + along[from..]
                    .iter()
                    .take_while(|&&k| ends[k].point.distance(at) <= size * 1e-9)
                    .count();
            if along[from..to].iter().all(|&k| heading(k).abs() >= 0.5) {
                along[from..to].sort_by(|x, y| heading(*x).total_cmp(&heading(*y)));
            }
            from = to;
        }
        for pair in along.chunks(2) {
            let (p, q) = (ends[pair[0]].point, ends[pair[1]].point);
            used[pair[0]] = true;
            used[pair[1]] = true;
            if p.distance(q) <= size * 1e-9 {
                continue;
            }
            let line = Curve3::line(p, q)?;
            out.crossings.push(Crossing {
                face: f,
                curve: Arc::new(line),
                pcurve: None,
                ends: [pair[0], pair[1]],
                bends: creases::Bends::default(),
            });
        }
    }
    for k in 0..ends.len() {
        if used[k] {
            continue;
        }
        let f = ends[k].face;
        let face = &solid.faces[f];
        let outline = outline(solid, face);
        let others: Vec<usize> = (0..ends.len())
            .filter(|&m| m != k && !used[m] && ends[m].face == f)
            .collect();
        let (track, last) = follow(&leading[f], &outline, &ends, k, &others, step)
            .with_context(|| format!("the contour across face {f} could not be followed"))?;
        used[k] = true;
        used[last] = true;
        let (curve, pcurve, bends) =
            creases::fitted_across(&leading[f], &track, ends[k].point, ends[last].point, size)?;
        out.crossings.push(Crossing {
            face: f,
            curve: Arc::new(curve),
            pcurve: Some(Arc::new(pcurve)),
            ends: [k, last],
            bends,
        });
    }
    // (Curves across one face that cross each other end where they
    // cross, both: the face is cut into pieces around that point.)
    out.crossings = cut_where_crossed(std::mem::take(&mut out.crossings), &mut ends, solid)?;
    for c in &out.crossings {
        for piece in c.bends.pieces(&c.curve)? {
            out.of_face[c.face].push(piece.clone());
            out.all.push(piece);
        }
    }
    // (Where the contour runs across a point the motion leaves where
    // it is — across a turn's axis — what it sweeps pinches to that
    // point, and the part of it beyond sweeps back the other way,
    // through what the rest sweeps. Where it only touches the axis and
    // turns back, the points beside move the same way, and nothing
    // folds.)
    for c in &out.all {
        let (a, b) = c.domain();
        let speed = |t: f64| twist.velocity(c.point_at(t)).length();
        let at = |k: usize| a + (b - a) * k as f64 / 256.0;
        let slowest = (0..=256)
            .min_by(|x, y| speed(at(*x)).total_cmp(&speed(at(*y))))
            .unwrap_or(0);
        let (mut lo, mut hi) = (at(slowest.saturating_sub(1)), at((slowest + 1).min(256)));
        for _ in 0..100 {
            let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if speed(x) < speed(y) {
                hi = y;
            } else {
                lo = x;
            }
        }
        // (Through it, not to it: a contour that ends on the axis — a
        // corner of the solid there — sweeps to that point and back no
        // further.)
        let t = (lo + hi) / 2.0;
        let p = c.point_at(t);
        let inside = t - a > (b - a) * 1e-6 && b - t > (b - a) * 1e-6;
        if !inside || twist.velocity(p).length() > scale * 1e-9 {
            continue;
        }
        let beside = (b - a) * 1e-3;
        let (before, after) = (
            twist.velocity(c.point_at((t - beside).max(a))),
            twist.velocity(c.point_at((t + beside).min(b))),
        );
        if before.dot(after) < 0.0 {
            out.across_axis.get_or_insert(p);
        }
    }
    loops(&out.all, size)?;
    out.ends = ends;
    Ok(out)
}

/// The curves across faces `crossings`, each cut where another across
/// the same face crosses it, inside the face: there the two roots of
/// `n · v = 0` cross (a solid turned about an axis through it, whose
/// side moves along itself all round where the axis crosses it; a ring
/// slid square to its axis, its top and bottom circles crossed by two
/// of its meridians), and each of the four pieces ends at that point,
/// a new end inside the face.
fn cut_where_crossed(
    crossings: Vec<Crossing>,
    ends: &mut Vec<End>,
    solid: &Solid,
) -> anyhow::Result<Vec<Crossing>> {
    // Where each is cut: its parameter, and the end there.
    let mut cuts: Vec<Vec<(f64, usize)>> = vec![Vec::new(); crossings.len()];
    for i in 0..crossings.len() {
        for j in i + 1..crossings.len() {
            let (x, y) = (&crossings[i], &crossings[j]);
            let (Some(px), Some(py)) = (&x.pcurve, &y.pcurve) else {
                continue;
            };
            if x.face != y.face {
                continue;
            }
            for (s, t) in pcurves_crossing(px, py) {
                let face = &solid.faces[x.face];
                let uv = (px.point_at(s) + py.point_at(t)) * 0.5;
                ends.push(End {
                    face: x.face,
                    lp: 0,
                    step: 0,
                    t: 0.0,
                    uv,
                    point: face.surface.point_at(uv.x, uv.y),
                    inward: Point2::ZERO,
                    pole: false,
                    inside: true,
                });
                cuts[i].push((s, ends.len() - 1));
                cuts[j].push((t, ends.len() - 1));
            }
        }
    }
    let mut out = Vec::new();
    for (c, mut at) in crossings.into_iter().zip(cuts) {
        if at.is_empty() {
            out.push(c);
            continue;
        }
        let pcurve = c.pcurve.as_ref().context("a curve in (u, v)")?;
        at.sort_by(|p, q| p.0.total_cmp(&q.0));
        let (a, b) = c.curve.domain();
        let mut from = (a, c.ends[0]);
        for to in at.into_iter().chain([(b, c.ends[1])]) {
            out.push(Crossing {
                face: c.face,
                curve: Arc::new(c.curve.trimmed(from.0, to.0)?),
                pcurve: Some(Arc::new(pcurve.trimmed(from.0, to.0)?)),
                ends: [from.1, to.1],
                bends: c.bends.clone(),
            });
            from = to;
        }
    }
    Ok(out)
}

/// Where the curves `x` and `y` (in one face's (u, v)) cross, away
/// from their ends: the parameters along each. Found between their
/// polylines and settled by Newton's method.
fn pcurves_crossing(x: &Curve2, y: &Curve2) -> Vec<(f64, f64)> {
    const N: usize = 256;
    let ((xa, xb), (ya, yb)) = (x.domain(), y.domain());
    let at = |(a, b): (f64, f64), k: usize| a + (b - a) * k as f64 / N as f64;
    let xs: Vec<Point2> = (0..=N).map(|k| x.point_at(at((xa, xb), k))).collect();
    let ys: Vec<Point2> = (0..=N).map(|k| y.point_at(at((ya, yb), k))).collect();
    let cross = |p: Point2, q: Point2| p.x * q.y - p.y * q.x;
    let mut found: Vec<(f64, f64)> = Vec::new();
    for i in 0..N {
        for j in 0..N {
            let (p, r) = (xs[i], xs[i + 1] - xs[i]);
            let (q, w) = (ys[j], ys[j + 1] - ys[j]);
            let d = cross(r, w);
            if d == 0.0 {
                continue;
            }
            let (f, g) = (cross(q - p, w) / d, cross(q - p, r) / d);
            if !(0.0..=1.0).contains(&f) || !(0.0..=1.0).contains(&g) {
                continue;
            }
            let (mut s, mut t) = (
                xa + (xb - xa) * (i as f64 + f) / N as f64,
                ya + (yb - ya) * (j as f64 + g) / N as f64,
            );
            for _ in 0..30 {
                let ((p, dp), (q, dq)) = (x.derivative_at(s), y.derivative_at(t));
                let d = cross(dp, -dq);
                if d.abs() <= 1e-300 {
                    break;
                }
                let e = q - p;
                s = (s + cross(e, -dq) / d).clamp(xa, xb);
                t = (t + cross(dp, e) / d).clamp(ya, yb);
            }
            let inner =
                |v: f64, (a, b): (f64, f64)| v - a > (b - a) * 1e-6 && b - v > (b - a) * 1e-6;
            let near = x.point_at(s).distance(y.point_at(t));
            let reach = (xs[i + 1] - xs[i]).length() + (ys[j + 1] - ys[j]).length();
            if inner(s, (xa, xb))
                && inner(t, (ya, yb))
                && near <= reach * 1e-6
                && !found.iter().any(|f| (f.0 - s).abs() <= (xb - xa) * 1e-6)
            {
                found.push((s, t));
            }
        }
    }
    found
}

/// The parameters in `range` where `g` starts or stops being more than
/// [`LEADS`], found between samples and bisected; where `on` (what `g`
/// is on the edge itself) changes sign across one, at its zero.
fn changes(
    g: &dyn Fn(f64) -> f64,
    on: &dyn Fn(f64) -> f64,
    knots: &[f64],
    (a, b): (f64, f64),
) -> Vec<f64> {
    let mut at: Vec<f64> = (0..=64)
        .map(|k| a + (b - a) * f64::from(k) / 64.0)
        .collect();
    at.extend(knots.iter().copied().filter(|k| *k > a && *k < b));
    at.sort_by(f64::total_cmp);
    let mut out = Vec::new();
    for w in at.windows(2) {
        let (mut x, mut y) = (w[0], w[1]);
        if x >= y {
            continue;
        }
        let (gx, gy) = (g(x), g(y));
        if (gx > LEADS) == (gy > LEADS) {
            continue;
        }
        // (Where it is nothing at a sample, that is where it changes.)
        // (At an end of the range it changes from one edge to the next,
        // which is told by the two.)
        // (Where it is nothing at both, the face moves along itself all
        // along the edge there, and the change is found beside it.)
        let (ox, oy) = (on(x), on(y));
        let (zx, zy) = (ox.abs() <= LEADS * 1e-3, oy.abs() <= LEADS * 1e-3);
        if zx && !zy {
            if x > a {
                out.push(x);
            }
            continue;
        }
        if zy && !zx {
            if y < b {
                out.push(y);
            }
            continue;
        }
        let sign = !zx && !zy && ox * oy < 0.0;
        for _ in 0..200 {
            let m = (x + y) / 2.0;
            if m <= x || m >= y {
                break;
            }
            let same = if sign {
                (on(m) < 0.0) == (ox < 0.0)
            } else {
                (g(m) > LEADS) == (gx > LEADS)
            };
            if same { x = m } else { y = m }
        }
        out.push((x + y) / 2.0);
    }
    // (Not at either end, where the next piece of the boundary tells
    // whether it changes; within a hair of a pole there, where the face
    // has no normal, what it is says nothing.)
    let hair = (b - a).abs() * 1e-9;
    out.retain(|t| (t - a).abs() > hair && (b - t).abs() > hair);
    out
}

/// `cuts` (along a step from `lo` to `hi`, `on` what `n · v` is on it)
/// with none a hair from its ends: by a pole, and along a seam the
/// contour runs on, the face moves along itself there, and seems to
/// change — the more slowly the nearer the pole, so that along an edge
/// the face moves along itself all along the hair is a thousandth of
/// it.
fn unhaired(cuts: &mut Vec<f64>, on: &dyn Fn(f64) -> f64, (lo, hi): (f64, f64), pole: bool) {
    let along = !pole
        && [0.25, 0.5, 0.75]
            .iter()
            .all(|k| on(lo + (hi - lo) * k).abs() <= LEADS * 1e-3);
    let hair = (hi - lo) * if along { 1e-3 } else { 1e-6 };
    cuts.retain(|t| *t - lo > hair && hi - *t > hair);
}

/// A face's loops in (u, v), as polygons: for telling what is in it.
fn outline(solid: &Solid, face: &Face) -> Vec<Vec<Point2>> {
    face.loops
        .iter()
        .map(|walk| {
            let mut ring = Vec::new();
            for step in walk {
                let (a, b) = solid.span(step);
                for k in 0..64 {
                    ring.push(step.pcurve.point_at(a + (b - a) * f64::from(k) / 64.0));
                }
            }
            ring
        })
        .collect()
}

/// Whether `p` is inside the loops `outline` (even-odd).
fn within(outline: &[Vec<Point2>], p: Point2) -> bool {
    let mut inside = false;
    for ring in outline {
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
    }
    inside
}

/// The way along the contour at `uv`, in (u, v), as long as takes it
/// `step` in space; `None` where the face has no way there.
fn way(leading: &Leading, uv: Point2, step: f64) -> Option<Point2> {
    let grad = leading.gradient(uv);
    let along = Point2::new(-grad.y, grad.x);
    let (_, du, dv) = leading.face.surface.derivatives_at(uv.x, uv.y);
    let speed = (du * along.x + dv * along.y).length();
    (speed > 0.0).then(|| along * (step / speed))
}

/// The contour across a face followed from the end `from` until it
/// leaves the face, at one of the ends `others`: the places it goes
/// through in (u, v), and which end it reaches.
fn follow(
    leading: &Leading,
    outline: &[Vec<Point2>],
    ends: &[End],
    from: usize,
    others: &[usize],
    step: f64,
) -> anyhow::Result<(Vec<Point2>, usize)> {
    let start = ends[from].uv;
    // (Its way from a hair inside the face: at a pole the face has
    // none, and a pole where the face moves along itself is all of
    // `n · v = 0` in its (u, v), the contour one way out of it.)
    let ((u0, u1), (v0, v1)) = leading.face.surface.domain();
    let nudge = (u1 - u0).max(v1 - v0) * 1e-6;
    let first = if ends[from].pole {
        // (Out of a pole any curve goes straight in from it, in (u, v).)
        let at = start + ends[from].inward * nudge;
        let (_, du, dv) = leading.face.surface.derivatives_at(at.x, at.y);
        let inward = ends[from].inward;
        let speed = (du * inward.x + dv * inward.y).length();
        ensure!(speed > 0.0, "the face has no way at the contour's end");
        inward * (step / speed)
    } else {
        way(leading, start + ends[from].inward * nudge, step)
            .context("the face has no way at the contour's end")?
    };
    // Into the face.
    let mut d = if first.dot(ends[from].inward) >= 0.0 {
        first
    } else {
        -first
    };
    ensure!(
        within(outline, start + d * 0.05) || first.dot(ends[from].inward).abs() > 0.0,
        "the contour does not go into the face from where it meets its edge"
    );
    let mut track = vec![start];
    let mut here = start;
    let mut far = 0.0_f64;
    let mut steepest = 0.0_f64;
    let surface = &leading.face.surface;
    let point = |uv: Point2| surface.point_at(uv.x, uv.y);
    for _ in 0..200_000 {
        // A step along, the way taken at the middle of it; shorter where
        // a whole one would leave the face with no end near (beside a
        // pole, where a step in space is a long one in (u, v)).
        let mut short = 1.0;
        let (middle, next, p, reached) = loop {
            let Some(middle) = way(leading, here + d * (0.5 * short), step * short) else {
                ensure!(short >= 1e-6, "the contour runs into a point");
                short /= 2.0;
                continue;
            };
            let middle = if middle.dot(d) < 0.0 { -middle } else { middle };
            let next = leading.settled(here + middle);
            // An end within reach of it: the contour ends there.
            let p = point(next);
            // (Of ends at one place — where seams cross, or either side
            // of a seam, found a hair apart from each side: nearer each
            // other than following tells apart — the one it comes to in
            // (u, v).)
            // (An end where it started — on a seam's other side — only
            // once it has gone away from there; one just beside it, a
            // short way across a corner of the face, at once.)
            let far = far.max(p.distance(ends[from].point));
            let reached = others
                .iter()
                .copied()
                .filter(|&m| ends[m].point.distance(p) <= step * 1.5)
                .filter(|&m| {
                    far > step * 4.0 || ends[m].point.distance(ends[from].point) > step * 1e-2
                })
                .min_by(|a, b| {
                    let off = |m: usize| (ends[m].point.distance(p), ends[m].uv.distance(next));
                    let (x, y) = (off(*a), off(*b));
                    let one = ends[*a].point.distance(ends[*b].point) <= step * 1e-2;
                    if one || (x.0 - y.0).abs() <= step * 1e-6 {
                        x.1.total_cmp(&y.1)
                    } else {
                        x.0.total_cmp(&y.0)
                    }
                });
            if within(outline, next) || reached.is_some() || short < 1e-6 {
                break (middle, next, p, reached);
            }
            short /= 2.0;
        };
        far = far.max(p.distance(ends[from].point));
        let gone = !within(outline, next);
        if let Some(m) = reached.filter(|_| gone || track.len() > 1) {
            track.push(ends[m].uv);
            return Ok((track, m));
        }
        ensure!(
            !gone,
            "the contour leaves the face where no edge says it does"
        );
        // (Where another curve of the contour crosses this one, `n · v`
        // is flat across both: its slope in space falls to nothing.)
        let slope = {
            let (_, du, dv) = surface.derivatives_at(next.x, next.y);
            let grad = leading.gradient(next);
            let reach = du.length().max(dv.length());
            if reach > 0.0 {
                grad.length() / reach
            } else {
                0.0
            }
        };
        // (Not near a turn's axis, where it is small all round.)
        let fast = leading.twist.velocity(p).length() >= leading.scale * 0.25;
        steepest = steepest.max(slope);
        let clear = fast
            && p.distance(ends[from].point) > step * 8.0
            && others
                .iter()
                .all(|&m| ends[m].point.distance(p) > step * 8.0);
        if clear && slope < steepest * 1e-2 {
            // There which way it goes on is not told: it goes on
            // straight across, as it came — from as far beyond as a
            // step or two, settled back onto `n · v = 0`, on the same
            // curve, the other running across it there. (Where the two
            // cross is found once both are followed, and each is cut
            // there.)
            let beyond = leading.settled(next + middle * 2.0);
            let on = beyond - next;
            ensure!(
                within(outline, beyond) && on.dot(middle) >= on.length() * middle.length() * 0.9,
                "curves of the contour cross (at {p}), and it is not followed across"
            );
            track.push(next);
            here = beyond;
            track.push(here);
            d = middle;
            continue;
        }
        let ahead = way(leading, next, step).context("the contour runs into a point")?;
        d = if ahead.dot(middle) < 0.0 {
            -ahead
        } else {
            ahead
        };
        track.push(next);
        here = next;
    }
    bail!("the contour across a face does not end")
}

/// The contour across a face through the places `track` (in its
/// (u, v)) as a curve from `first` to `last`: a line if it is straight,
/// else a cubic spline through the contour itself, its knots added to
/// until it is within a billionth of `size` of it.
fn fitted(
    leading: &Leading,
    track: &[Point2],
    first: Point3,
    last: Point3,
    size: f64,
) -> anyhow::Result<(Curve3, Curve2)> {
    let surface = &leading.face.surface;
    let point = |uv: Point2| surface.point_at(uv.x, uv.y);
    let places: Vec<Point3> = track.iter().map(|uv| point(*uv)).collect();
    let chord = last - first;
    let tolerance = size * 1e-9;
    let straight = chord.length() > 0.0
        && places.iter().all(|p| {
            let d = *p - first;
            d.reject_from(chord).length() <= tolerance
        });
    let (start, end) = (track[0], track[track.len() - 1]);
    if straight && flat(surface, tolerance) {
        return Ok((Curve3::line(first, last)?, Curve2::line(start, end)?));
    }
    // The places by how far along the track they are, from 0 to 1.
    let mut lengths = vec![0.0];
    for w in places.windows(2) {
        lengths.push(lengths.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
    }
    let whole = lengths.last().copied().unwrap_or(0.0);
    ensure!(whole > 0.0, "a contour of no length");
    let shares: Vec<f64> = lengths.iter().map(|l| l / whole).collect();
    // Between places, in (u, v): a cubic with the contour's way at its
    // ends, then put on the contour.
    let n = track.len();
    let tangents: Vec<Point2> = (0..n)
        .map(|k| {
            let (a, b) = (k.saturating_sub(1), (k + 1).min(n - 1));
            (track[b] - track[a]) / (shares[b] - shares[a])
        })
        .collect();
    let on = |s: f64| -> (Point3, Point2) {
        if s <= 0.0 {
            return (first, start);
        }
        if s >= 1.0 {
            return (last, end);
        }
        let k = shares.partition_point(|x| *x <= s).clamp(1, n - 1) - 1;
        let h = shares[k + 1] - shares[k];
        let x = (s - shares[k]) / h;
        let (x2, x3) = (x * x, x * x * x);
        let uv = track[k] * (2.0 * x3 - 3.0 * x2 + 1.0)
            + tangents[k] * (h * (x3 - 2.0 * x2 + x))
            + track[k + 1] * (-2.0 * x3 + 3.0 * x2)
            + tangents[k + 1] * (h * (x3 - x2));
        let uv = leading.settled(uv);
        (point(uv), uv)
    };
    let carrier = Curve3::line(Point3::ZERO, Point3::X)?;
    let (from, to) = carrier.domain();
    // (Both at once, on the same knots: the curve in (u, v) is where
    // the one in space is on the surface, at every parameter. Its
    // (u, v) are scaled to the surface's size, to be fitted as closely.)
    let ((u0, u1), (v0, v1)) = surface.domain();
    let scale = Point2::new(size / (u1 - u0), size / (v1 - v0));
    let mut sections = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
        let (p, uv) = on((t - from) / (to - from));
        Ok(vec![
            [p.x, p.y, p.z, 1.0],
            [uv.x * scale.x, uv.y * scale.y, 0.0, 1.0],
        ])
    };
    let (degree, knots, rings) =
        crate::sweep::along(&carrier, (from, to), tolerance, size, &mut sections)?;
    let points = rings
        .iter()
        .map(|r| Point3::new(r[0][0], r[0][1], r[0][2]) / r[0][3])
        .collect();
    let flat_points = rings
        .iter()
        .map(|r| Point2::new(r[1][0] / r[1][3] / scale.x, r[1][1] / r[1][3] / scale.y))
        .collect();
    Ok((
        Curve3::new(degree, knots.clone(), points, None)?,
        Curve2::new(degree, knots, flat_points, None)?,
    ))
}

/// The pieces of a contour joined end to end into closed loops: of
/// each loop, its pieces (by index) in order. Refused where they do not
/// close.
fn loops(pieces: &[Curve3], size: f64) -> anyhow::Result<Vec<Vec<usize>>> {
    let near = size * 1e-7;
    let ends: Vec<[Point3; 2]> = pieces
        .iter()
        .map(|c| {
            let (a, b) = c.domain();
            [c.point_at(a), c.point_at(b)]
        })
        .collect();
    let mut taken = vec![false; pieces.len()];
    let mut all = Vec::new();
    for first in 0..pieces.len() {
        if taken[first] {
            continue;
        }
        taken[first] = true;
        let mut chain = vec![first];
        let start = ends[first][0];
        let mut at = ends[first][1];
        while at.distance(start) > near {
            let next = (0..pieces.len()).find(|&k| {
                !taken[k] && (ends[k][0].distance(at) <= near || ends[k][1].distance(at) <= near)
            });
            let Some(next) = next else {
                bail!(
                    "where the solid stops leading does not close up (at {at}): the contour is \
                     not found"
                );
            };
            taken[next] = true;
            chain.push(next);
            at = if ends[next][0].distance(at) <= near {
                ends[next][1]
            } else {
                ends[next][0]
            };
        }
        all.push(chain);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU};
    use workpiece_boolean::{block, measure};

    /// The box from 2 to 3 out along x, −0.5 to 0.5 across, 0 to 1 up.
    fn bar() -> Solid {
        block(
            "box",
            Point3::new(2.0, -0.5, 0.0),
            [Point3::X, Point3::Y, Point3::Z],
            [1.0, 1.0, 1.0],
        )
        .expect("a box")
    }

    /// The ball of radius 1 about (5, 0, 0): the whole of the
    /// biquadratic NURBS sphere, its poles along z, its seam turned a
    /// radian about them (off the plane y = 0, where a turn about the z
    /// axis has its contour).
    fn ball() -> Solid {
        ball_at(1.0)
    }

    pub(super) fn ball_at(seam: f64) -> Solid {
        let w = FRAC_1_SQRT_2;
        let circle = [
            (1.0, 0.0, 1.0),
            (1.0, 1.0, w),
            (0.0, 1.0, 1.0),
            (-1.0, 1.0, w),
            (-1.0, 0.0, 1.0),
            (-1.0, -1.0, w),
            (0.0, -1.0, 1.0),
            (1.0, -1.0, w),
            (1.0, 0.0, 1.0),
        ];
        let meridian = [
            (0.0, -1.0, 1.0),
            (1.0, -1.0, w),
            (1.0, 0.0, 1.0),
            (1.0, 1.0, w),
            (0.0, 1.0, 1.0),
        ];
        let (mut points, mut weights) = (Vec::new(), Vec::new());
        for (cx, cy, wc) in circle {
            for (rho, z, wm) in meridian {
                points.push(Point3::new(5.0 + rho * cx, rho * cy, z));
                weights.push(wc * wm);
            }
        }
        let surface = NurbsSurface::new(
            2,
            2,
            vec![
                0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
            ],
            vec![0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0],
            9,
            5,
            points,
            Some(weights),
        )
        .expect("a sphere");
        let face = crate::surface::whole(&Arc::new(surface), "ball").expect("its face");
        let ball = crate::surface::knitted(&[face], "ball").expect("the ball");
        let seam = Place::turning(Point3::new(5.0, 0.0, 0.0), Point3::Z, seam);
        ball.moved(&|p| seam.of(p)).expect("the ball turned")
    }

    #[test]
    fn the_contour_of_a_coil_slid_aslant_is_followed_from_seam_to_seam() -> anyhow::Result<()> {
        // A coil: the ball about (5, 0, 0) screwed three turns about the
        // z axis, rising 3.75 a turn; then slid aslant (brep-bench's
        // swept/coil-spring-pushed-aslant-through-plate, 2.5 times as
        // large). Its contour winds
        // along the tube, across its seam; from each side of it the
        // seam is found to be crossed a hair apart, and the curve that
        // comes to it ends on its own side. Across a half ball at the
        // coil's end it runs from the seam to the rim a short way off.
        let screw = Motion::Screw {
            origin: Point3::ZERO,
            axis: Point3::Z,
            from: 0.0,
            to: 3.0 * TAU,
            rise: 3.75 / TAU,
        };
        let coil = passed(&ball_at(0.0), &screw, "coil")?;
        let slide = Motion::Slide {
            by: Point3::new(3.0, 1.0, 18.0) * 2.5,
        };
        let twist = slide.steady().context("steady")?;
        let made = contour(&coil, &twist, reach(&coil, &slide))?;
        assert!(!made.all.is_empty());
        Ok(())
    }

    /// Whether `made` has the volume `volume`, to `within` of it.
    fn close(made: &Solid, volume: f64, within: f64) {
        let m = measure(made);
        assert!(
            (m.volume / volume - 1.0).abs() < within,
            "{} against {volume}",
            m.volume
        );
    }

    #[test]
    fn a_box_slid_aslant_fills_itself_and_what_its_faces_sweep() -> anyhow::Result<()> {
        let by = Point3::new(2.0, 1.0, 0.5);
        let made = passed(&bar(), &Motion::Slide { by }, "slid")?;
        // The box and, across each pair of faces, the slab its section
        // sweeps.
        close(&made, 1.0 + 2.0 + 1.0 + 0.5, 1e-12);
        Ok(())
    }

    #[test]
    fn a_box_turned_about_a_far_axis_sweeps_part_of_a_ring() -> anyhow::Result<()> {
        // At each distance r from the axis the box covers an arc (two,
        // beyond 3), and the turn adds its angle to it: the box, the
        // quarter of the ring from its nearest point (2 out) to its
        // farthest (√9.25), and beyond 3 the gap between its two arcs,
        // 2 acos(3 / r), which the turn closes.
        let quarter = Motion::turn(Point3::ZERO, Point3::Z, 0.0, FRAC_PI_2);
        let gap = 9.25 * libm::atan(1.0 / 6.0) - 1.5;
        close(
            &passed(&bar(), &quarter, "turned")?,
            1.0 + 5.25 * PI / 4.0 + gap,
            1e-12,
        );
        // All the way round, the whole of that ring.
        let whole = Motion::turn(Point3::ZERO, Point3::Z, 0.0, TAU);
        close(&passed(&bar(), &whole, "round")?, 5.25 * PI, 1e-12);
        Ok(())
    }

    #[test]
    fn a_ball_sweeps_a_tube_about_the_path_of_its_centre() -> anyhow::Result<()> {
        // Its contour, a great circle, runs through its poles when it is
        // turned about an axis along them; the tube is the circle's
        // area along the path (Pappus), with half the ball at each end.
        let quarter = Motion::turn(Point3::ZERO, Point3::Z, 0.0, FRAC_PI_2);
        let ball = ball();
        close(
            &passed(&ball, &quarter, "turned")?,
            4.0 / 3.0 * PI + PI * 5.0 * FRAC_PI_2,
            1e-9,
        );
        // Screwed, rising 6 a turn, through three quarters of a turn.
        let rise = 6.0 / TAU;
        let screw = Motion::Screw {
            origin: Point3::ZERO,
            axis: Point3::Z,
            from: 0.0,
            to: 1.5 * PI,
            rise,
        };
        let path = 1.5 * PI * (25.0 + rise * rise).sqrt();
        close(
            &passed(&ball, &screw, "screwed")?,
            4.0 / 3.0 * PI + PI * path,
            1e-6,
        );
        Ok(())
    }

    #[test]
    fn how_a_tumble_moves_the_solid_is_how_its_placements_change() {
        // Turned about z while seen from a frame turned about a skew
        // line, and slid at a rate that is not steady.
        let tumble = Motion::Both(
            Box::new(Motion::Both(
                Box::new(Motion::turn(
                    Point3::new(2.0, 0.0, 0.0),
                    Point3::Z,
                    -0.3,
                    0.4,
                )),
                Box::new(Motion::Turning {
                    origin: Point3::new(0.0, 0.5, 0.5),
                    axis: Point3::new(1.0, 0.2, 0.1),
                    angle: Law::new(|s| (1.5 * s * s, 3.0 * s)),
                }),
            )),
            Box::new(Motion::Sliding {
                way: Point3::new(0.0, 1.0, 1.0),
                distance: Law::steady(0.0, 2.0),
            }),
        );
        let p = Point3::new(3.0, -0.4, 1.7);
        for s in [0.1, 0.45, 0.9] {
            let h = 1e-6;
            let at = tumble.from_start(s);
            let moved =
                (tumble.from_start(s + h).of(p) - tumble.from_start(s - h).of(p)) / (2.0 * h);
            let back = at.inverse().turned(moved);
            let twist = tumble.twist_at(s).velocity(p);
            assert!(back.distance(twist) < 1e-7, "{back} against {twist}");
        }
    }

    #[test]
    fn a_box_slid_two_ways_at_once_is_swept_as_by_its_contour_moving() -> anyhow::Result<()> {
        // Two slides at once are one, but not one the sweep knows for
        // steady: it is swept as under any motion, and comes to the
        // same as the slide.
        let by = Point3::new(2.0, 1.0, 0.5);
        let two = Motion::Both(
            Box::new(Motion::Slide {
                by: Point3::new(2.0, 0.0, 0.5),
            }),
            Box::new(Motion::Sliding {
                way: Point3::Y,
                distance: Law::steady(0.0, 1.0),
            }),
        );
        assert!(two.steady().is_none());
        let made = passed(&bar(), &two, "slid")?;
        close(&made, 1.0 + by.x + by.y + by.z, 1e-12);
        Ok(())
    }

    #[test]
    fn a_square_carried_round_on_a_planet_sweeps_a_ring_with_trochoids() -> anyhow::Result<()> {
        // The square of side 2 about (5, 0), from z = 0 to 2, turned by
        // -3t about its centre and carried by t about the z axis, t all
        // the way round: it ends where it started, and the motion is
        // taken round. Three kernels of brep-bench agree on its volume
        // to 5e-9.
        let square = block(
            "square",
            Point3::new(4.0, -1.0, 0.0),
            [Point3::X, Point3::Y, Point3::Z],
            [2.0, 2.0, 2.0],
        )?;
        let planet = Motion::Both(
            Box::new(Motion::turn(
                Point3::new(5.0, 0.0, 0.0),
                Point3::Z,
                0.0,
                -3.0 * TAU,
            )),
            Box::new(Motion::turn(Point3::ZERO, Point3::Z, 0.0, TAU)),
        );
        close(
            &passed(&square, &planet, "carried")?,
            155.336_677_534_3,
            1e-8,
        );
        Ok(())
    }

    #[test]
    fn a_ball_slid_with_its_contour_passing_by_a_pole_is_a_capsule() -> anyhow::Result<()> {
        // Its poles tipped so that the contour, the great circle square
        // to the slide, passes a hair from one: followed past it.
        let tip = Place::turning(
            Point3::new(5.0, 0.0, 0.0),
            Point3::new(1.0, 2.0, 3.0).normalize(),
            1.0,
        );
        let ball = ball().moved(&|p| tip.of(p))?;
        let by = Point3::new(25.0, 15.7, 0.0);
        close(
            &passed(&ball, &Motion::Slide { by }, "slid")?,
            4.0 / 3.0 * PI + PI * by.length(),
            1e-8,
        );
        Ok(())
    }
}

/// A stretch of the walk around a piece of a face: part of a step of
/// one of its loops (from one parameter to another, the way the loop
/// goes), or a curve across it (walked against its way, or along).
#[derive(Debug, Clone, Copy)]
enum Bit {
    Step {
        lp: usize,
        step: usize,
        from: f64,
        to: f64,
    },
    Across {
        crossing: usize,
        reversed: bool,
    },
}

/// The faces of `solid` cut along the curves of `contour` across them,
/// each piece as a sheet of its own, with whether it leads.
fn split(
    solid: &Solid,
    contour: &Contour,
    twist: &Twist,
    size: f64,
) -> anyhow::Result<Vec<(bool, Solid)>> {
    let mut out = Vec::new();
    for (f, face) in solid.faces.iter().enumerate() {
        let mine: Vec<usize> = (0..contour.crossings.len())
            .filter(|&c| contour.crossings[c].face == f)
            .collect();
        if mine.is_empty() {
            let loops: Vec<Vec<Bit>> = (0..face.loops.len())
                .map(|lp| whole_loop(solid, face, lp, contour))
                .collect();
            out.push((contour.whole[f], piece(solid, face, &loops, contour, size)?));
            continue;
        }
        let leading = Leading {
            face,
            twist,
            scale: 1.0,
        };
        // The ends on each loop, in the order it is walked, and the
        // curve across from each.
        // (Of the ends inside it, where curves across cross, the curves
        // that leave each, and whether against their way.)
        let ends = &contour.ends;
        let mut at: BTreeMap<usize, (usize, bool)> = BTreeMap::new();
        let mut meet: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
        for &c in &mine {
            let [a, b] = contour.crossings[c].ends;
            for (e, reversed) in [(a, false), (b, true)] {
                if ends[e].inside {
                    meet.entry(e).or_default().push((c, reversed));
                } else {
                    at.insert(e, (c, reversed));
                }
            }
        }
        let along = |e: usize| {
            let end = &ends[e];
            let step = &face.loops[end.lp][end.step];
            let (a, b) = solid.span(step);
            (end.step, if a == b { 0.0 } else { (end.t - a) / (b - a) })
        };
        let mut arcs: Vec<(usize, usize, Vec<Bit>)> = Vec::new();
        let mut whole_loops = Vec::new();
        for (lp, walk) in face.loops.iter().enumerate() {
            let mut on: Vec<usize> = at.keys().copied().filter(|&e| ends[e].lp == lp).collect();
            if on.is_empty() {
                whole_loops.push(lp);
                continue;
            }
            on.sort_by(|x, y| {
                along(*x)
                    .partial_cmp(&along(*y))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for k in 0..on.len() {
                let (from, to) = (on[k], on[(k + 1) % on.len()]);
                let (a, b) = (&ends[from], &ends[to]);
                let mut bits = Vec::new();
                let (mut step, mut t) = (a.step, a.t);
                // Around the loop from one end to the next (all the way
                // round, if it is the only one).
                let mut round = false;
                loop {
                    let span = solid.span(&walk[step]);
                    let share = |x: f64| {
                        if span.1 == span.0 {
                            0.0
                        } else {
                            (x - span.0) / (span.1 - span.0)
                        }
                    };
                    let here = step == b.step && (share(b.t) > share(t) || round);
                    let stop = if here { b.t } else { span.1 };
                    match walk[step].walk {
                        Walk::Pole { .. } => bits.push(Bit::Step {
                            lp,
                            step,
                            from: t,
                            to: stop,
                        }),
                        Walk::Edge { edge, .. } if stop != t => {
                            // (Cut where the edge's pieces are.)
                            let mut at: Vec<f64> = contour
                                .cuts
                                .get(&edge)
                                .into_iter()
                                .flatten()
                                .copied()
                                .filter(|c| (c - t) * (stop - c) > 0.0)
                                .collect();
                            at.sort_by(|x, y| ((x - t).abs()).total_cmp(&(y - t).abs()));
                            let mut from = t;
                            for c in at.into_iter().chain([stop]) {
                                bits.push(Bit::Step {
                                    lp,
                                    step,
                                    from,
                                    to: c,
                                });
                                from = c;
                            }
                        }
                        Walk::Edge { .. } => {}
                    }
                    if here {
                        break;
                    }
                    step = (step + 1) % walk.len();
                    t = solid.span(&walk[step]).0;
                    round = true;
                }
                arcs.push((from, to, bits));
            }
        }
        // The way a curve across goes in (u, v) where it leaves an end
        // (where it comes to it, `reversed`), the way it is walked.
        let leaving = |c: usize, reversed: bool| -> Point2 {
            let crossing = &contour.crossings[c];
            let (a, b) = crossing.curve.domain();
            match &crossing.pcurve {
                Some(pcurve) if reversed => -pcurve.derivative_at(b).1,
                Some(pcurve) => pcurve.derivative_at(a).1,
                None => Point2::ZERO,
            }
        };
        // Which way the walk turns into the face from its edge: to the
        // left, or the right, in (u, v). Where curves across cross, it
        // turns the same way: onto the first that leaves on that side of
        // the way it came (the piece's side).
        let left = at.iter().next().is_some_and(|(&e, &(c, reversed))| {
            let end = &ends[e];
            let step = &face.loops[end.lp][end.step];
            let (a, b) = solid.span(step);
            let along = step.pcurve.derivative_at(end.t).1 * if b < a { -1.0 } else { 1.0 };
            let into = leaving(c, reversed);
            along.x * into.y - along.y * into.x > 0.0
        });
        let turned = |node: usize, came: (usize, bool)| -> anyhow::Result<(usize, bool)> {
            let back = leaving(came.0, !came.1);
            let angle = |p: Point2| libm::atan2(p.y, p.x);
            let from = angle(back);
            meet.get(&node)
                .into_iter()
                .flatten()
                .filter(|&&(c, _)| c != came.0)
                .map(|&(c, reversed)| {
                    let mut turn = from - angle(leaving(c, reversed));
                    if !left {
                        turn = -turn;
                    }
                    (turn.rem_euclid(std::f64::consts::TAU), (c, reversed))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .map(|x| x.1)
                .context("curves of the contour across a face meet inside it and go no further")
        };
        // The pieces: along an arc to its end, across to the end the
        // curve there runs to (turning, where curves across cross, onto
        // the next), and on along the arc from that.
        let mut taken = vec![false; arcs.len()];
        let mut pieces: Vec<Vec<Bit>> = Vec::new();
        for first in 0..arcs.len() {
            if taken[first] {
                continue;
            }
            let mut walk = Vec::new();
            let mut arc = first;
            loop {
                taken[arc] = true;
                let (_, to, bits) = &arcs[arc];
                walk.extend(bits.iter().copied());
                let (mut crossing, mut reversed) = at[to];
                let other = loop {
                    walk.push(Bit::Across { crossing, reversed });
                    let other = contour.crossings[crossing].ends[usize::from(!reversed)];
                    if !ends[other].inside {
                        break other;
                    }
                    ensure!(
                        walk.len() <= 4 * (arcs.len() + contour.crossings.len()),
                        "the contour cuts a face into pieces that do not close"
                    );
                    (crossing, reversed) = turned(other, (crossing, reversed))?;
                };
                arc = arcs.iter().position(|(from, ..)| *from == other).context(
                    "the contour across a face ends where no stretch of its edge starts",
                )?;
                if arc == first {
                    break;
                }
                ensure!(
                    !taken[arc],
                    "the contour cuts a face into pieces that do not close"
                );
            }
            pieces.push(walk);
        }
        // A piece bounded by curves across alone, which meet only one
        // another inside the face (the inner half of a ring between two
        // of its meridians and its top and bottom circles), has no
        // stretch of edge to start from. Each curve across bounds a
        // piece either side, walked along it one way and the other: one
        // walked so far only the other way, between two ends inside the
        // face, starts such a piece.
        let mut walked: Vec<(usize, bool)> = pieces
            .iter()
            .flatten()
            .filter_map(|bit| match *bit {
                Bit::Across { crossing, reversed } => Some((crossing, reversed)),
                Bit::Step { .. } => None,
            })
            .collect();
        for &c in &mine {
            let [a, b] = contour.crossings[c].ends;
            if !ends[a].inside || !ends[b].inside {
                continue;
            }
            for reversed in [false, true] {
                if walked.contains(&(c, reversed)) || !walked.contains(&(c, !reversed)) {
                    continue;
                }
                let mut walk = Vec::new();
                let (mut crossing, mut way) = (c, reversed);
                loop {
                    walk.push(Bit::Across {
                        crossing,
                        reversed: way,
                    });
                    walked.push((crossing, way));
                    let other = contour.crossings[crossing].ends[usize::from(!way)];
                    ensure!(
                        ends[other].inside && walk.len() <= 4 * contour.crossings.len(),
                        "the contour cuts a face into pieces that do not close"
                    );
                    (crossing, way) = turned(other, (crossing, way))?;
                    if (crossing, way) == (c, reversed) {
                        break;
                    }
                    ensure!(
                        !walked.contains(&(crossing, way)),
                        "the contour cuts a face into pieces that do not close"
                    );
                }
                pieces.push(walk);
            }
        }
        let is_flat = flat(&face.surface, size * 1e-9);
        ensure!(
            whole_loops.is_empty() || pieces.len() == 1 || !is_flat,
            "a flat face with a hole is cut by the contour: that is not made"
        );
        for walk in pieces {
            // Whether it leads: as its stretches of edge do, where they
            // lead or trail most.
            let mut most = 0.0_f64;
            for bit in &walk {
                let Bit::Step { lp, step, from, to } = *bit else {
                    continue;
                };
                let original = &face.loops[lp][step];
                if !matches!(original.walk, Walk::Edge { .. }) {
                    continue;
                }
                // (Also a little inside it: along a seam the contour
                // runs on, the face moves along itself on the edge.)
                for x in [0.25, 0.5, 0.75] {
                    let t = from + (to - from) * x;
                    let on = leading.at(original.pcurve.point_at(t));
                    let inside = leading.beside_by(original, t, 1e-4);
                    for g in [on, inside] {
                        if g.abs() > most.abs() {
                            most = g;
                        }
                    }
                }
            }
            // (A piece with no stretch of edge — between curves of the
            // contour and a pole, as by a cone's point — leads as it
            // does a little inside from those curves: to the left of
            // the way it is walked, as the face is of its loops.)
            if most.abs() <= LEADS {
                let ((u0, u1), (v0, v1)) = face.surface.domain();
                let reach = (u1 - u0).max(v1 - v0) * 1e-4;
                for bit in &walk {
                    let Bit::Across { crossing, reversed } = *bit else {
                        continue;
                    };
                    let Some(pcurve) = &contour.crossings[crossing].pcurve else {
                        continue;
                    };
                    let (a, b) = pcurve.domain();
                    for x in [0.25, 0.5, 0.75] {
                        let (uv, d) = pcurve.derivative_at(a + (b - a) * x);
                        let d = if reversed { -d } else { d };
                        let Some(left) = Point2::new(-d.y, d.x).try_normalize() else {
                            continue;
                        };
                        let g = leading.at(uv + left * reach);
                        if g.abs() > most.abs() {
                            most = g;
                        }
                    }
                }
            }
            let leads = most > 0.0;
            let sheet = if is_flat {
                // (Laid flat again: its seams, edges it is on both sides
                // of, and its poles are no edges of a flat face.)
                // (A seam's stretch walked on both sides in this piece:
                // where the contour runs along it, it is walked once.)
                let lips = |e: usize, from: f64, to: f64| {
                    walk.iter()
                        .filter(|bit| match **bit {
                            Bit::Step { lp, step, from: a, to: b } => {
                                matches!(face.loops[lp][step].walk, Walk::Edge { edge, .. } if edge == e)
                                    && a.min(b) == from.min(to)
                                    && a.max(b) == from.max(to)
                            }
                            Bit::Across { .. } => false,
                        })
                        .count()
                };
                let sides: Vec<crate::fill::Side> = walk
                    .iter()
                    .filter_map(|bit| match *bit {
                        Bit::Step { lp, step, from, to } => match face.loops[lp][step].walk {
                            Walk::Edge { edge, .. } if lips(edge, from, to) > 1 => None,
                            Walk::Edge { edge, .. } => Some(crate::fill::Side {
                                curve: solid.edges[edge].curve.clone(),
                                range: (from.min(to), from.max(to)),
                                across: None,
                                name: None,
                            }),
                            Walk::Pole { .. } => None,
                        },
                        Bit::Across { crossing, .. } => {
                            let c = &contour.crossings[crossing].curve;
                            Some(crate::fill::Side {
                                curve: c.clone(),
                                range: c.domain(),
                                across: None,
                                name: None,
                            })
                        }
                    })
                    .filter(|side| side.range.1 > side.range.0)
                    .collect();
                crate::fill::flat_over(&sides, &format!("piece{f}"))?
                    .context("a piece of a flat face is not flat")?
            } else {
                // With the holes inside it: where a point of each is
                // inside the walk around it, in (u, v).
                let around: Vec<Point2> = walk
                    .iter()
                    .flat_map(|bit| {
                        let (pcurve, (a, b)) = match *bit {
                            Bit::Step { lp, step, from, to } => {
                                (face.loops[lp][step].pcurve.clone(), (from, to))
                            }
                            Bit::Across { crossing, reversed } => {
                                let c = &contour.crossings[crossing];
                                let (a, b) = c.curve.domain();
                                let pcurve = c.pcurve.clone().unwrap_or_else(|| {
                                    Arc::new(
                                        Curve2::line(Point2::ZERO, Point2::ZERO).expect("a point"),
                                    )
                                });
                                (pcurve, if reversed { (b, a) } else { (a, b) })
                            }
                        };
                        (0..32).map(move |k| pcurve.point_at(a + (b - a) * f64::from(k) / 32.0))
                    })
                    .collect();
                let mut loops = vec![walk.clone()];
                for &h in &whole_loops {
                    let first = &face.loops[h][0];
                    let p = first.pcurve.point_at(solid.span(first).0);
                    if within(std::slice::from_ref(&around), p) {
                        loops.push(whole_loop(solid, face, h, contour));
                    }
                }
                piece(solid, face, &loops, contour, size)?
            };
            out.push((leads, sheet));
        }
    }
    Ok(out)
}

/// The piece of `face` (of `solid`) walked around by `loops` (the
/// first around it, the others its holes), as a sheet of one face.
fn piece(
    solid: &Solid,
    face: &Face,
    loops: &[Vec<Bit>],
    contour: &Contour,
    size: f64,
) -> anyhow::Result<Solid> {
    use workpiece_boolean::model::{Edge, Use, Vertex};
    let mut out = Solid::default();
    let near = size * 1e-9;
    let vertex = |out: &mut Solid, point: Point3| -> usize {
        if let Some(k) = out
            .vertices
            .iter()
            .position(|v| v.point.distance(point) <= near)
        {
            return k;
        }
        out.vertices.push(Vertex {
            point,
            tolerance: near,
            name: None,
        });
        out.vertices.len() - 1
    };
    let steps = |out: &mut Solid, bits: &[Bit]| -> anyhow::Result<Vec<Use>> {
        let mut uses = Vec::new();
        for bit in bits {
            match *bit {
                Bit::Step { lp, step, from, to } => {
                    let original = &face.loops[lp][step];
                    match original.walk {
                        Walk::Edge { edge, reversed } => {
                            let e = &solid.edges[edge];
                            let range = (from.min(to), from.max(to));
                            let ends =
                                [vertex(out, e.point(range.0)), vertex(out, e.point(range.1))];
                            out.edges.push(Edge {
                                curve: e.curve.clone(),
                                range,
                                ends,
                                tolerance: e.tolerance,
                                name: e.name.clone(),
                                also: Vec::new(),
                                smooth: false,
                            });
                            uses.push(Use {
                                walk: Walk::Edge {
                                    edge: out.edges.len() - 1,
                                    reversed,
                                },
                                pcurve: original.pcurve.clone(),
                            });
                        }
                        Walk::Pole { vertex: v, .. } => {
                            let v = vertex(out, solid.vertices[v].point);
                            uses.push(Use {
                                walk: Walk::Pole {
                                    vertex: v,
                                    range: (from, to),
                                },
                                pcurve: original.pcurve.clone(),
                            });
                        }
                    }
                }
                Bit::Across { crossing, reversed } => {
                    let c = &contour.crossings[crossing];
                    // (An edge for each piece between its corners.)
                    let mut ranges = c.bends.ranges(c.curve.domain());
                    if reversed {
                        ranges.reverse();
                    }
                    for range in ranges {
                        let ends = [
                            vertex(out, c.curve.point_at(range.0)),
                            vertex(out, c.curve.point_at(range.1)),
                        ];
                        out.edges.push(Edge {
                            curve: c.curve.clone(),
                            range,
                            ends,
                            tolerance: near,
                            name: None,
                            also: Vec::new(),
                            smooth: false,
                        });
                        uses.push(Use {
                            walk: Walk::Edge {
                                edge: out.edges.len() - 1,
                                reversed,
                            },
                            pcurve: c
                                .pcurve
                                .clone()
                                .context("a curve across has no curve in (u, v)")?,
                        });
                    }
                }
            }
        }
        Ok(uses)
    };
    let loops = loops
        .iter()
        .map(|bits| steps(&mut out, bits))
        .collect::<anyhow::Result<Vec<_>>>()?;
    out.faces.push(Face {
        surface: face.surface.clone(),
        outward: face.outward,
        loops,
        tolerance: face.tolerance,
        name: face.name.clone(),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    out.settle();
    Ok(out)
}

/// The whole of loop `lp` of `face`, cut where the contour cuts its
/// edges.
fn whole_loop(solid: &Solid, face: &Face, lp: usize, contour: &Contour) -> Vec<Bit> {
    let mut bits = Vec::new();
    for (step, u) in face.loops[lp].iter().enumerate() {
        let (from, to) = solid.span(u);
        let mut at: Vec<f64> = match u.walk {
            Walk::Edge { edge, .. } => contour
                .cuts
                .get(&edge)
                .into_iter()
                .flatten()
                .copied()
                .filter(|c| (c - from) * (to - c) > 0.0)
                .collect(),
            Walk::Pole { .. } => Vec::new(),
        };
        at.sort_by(|x, y| ((x - from).abs()).total_cmp(&(y - from).abs()));
        let mut start = from;
        for c in at.into_iter().chain([to]) {
            bits.push(Bit::Step {
                lp,
                step,
                from: start,
                to: c,
            });
            start = c;
        }
    }
    bits
}

/// A cubic over `pieces` even spans of [0, 1], straight: what is
/// swept along it takes its knots.
fn spans(pieces: usize) -> anyhow::Result<Curve3> {
    let mut knots = vec![0.0; 4];
    knots.extend((1..pieces).map(|k| k as f64 / pieces as f64));
    knots.extend([1.0; 4]);
    let n = pieces + 3;
    let points = (0..n)
        .map(|k| Point3::X * (k as f64 / (n - 1) as f64))
        .collect();
    Ok(Curve3::new(3, knots, points, None)?)
}

/// Whether `surface` has no normal somewhere along its sides (where
/// the curve it sweeps runs the way it is swept).
fn pinched(surface: &NurbsSurface) -> bool {
    let ((u0, u1), (v0, v1)) = surface.domain();
    (0..=16).any(|k| {
        let f = f64::from(k) / 16.0;
        [
            (u0 + (u1 - u0) * f, v0),
            (u0 + (u1 - u0) * f, v1),
            (u0, v0 + (v1 - v0) * f),
            (u1, v0 + (v1 - v0) * f),
        ]
        .into_iter()
        .any(|(u, v)| {
            let (_, du, dv) = surface.derivatives_at(u, v);
            du.cross(dv).length() <= 1e-9 * du.length() * dv.length()
        })
    })
}

/// The four curves around all of `surface`: along u where v is least
/// and most, along v where u is least and most.
fn sides_of(surface: &NurbsSurface) -> anyhow::Result<Vec<Curve3>> {
    let (p, q) = surface.degrees();
    let (nu, nv) = surface.counts();
    let (ku, kv) = surface.knots();
    let at = |i: usize, j: usize| {
        (
            surface.control_points()[i * nv + j],
            surface.weights()[i * nv + j],
        )
    };
    let along_u = |j: usize| -> anyhow::Result<Curve3> {
        let (points, weights): (Vec<_>, Vec<_>) = (0..nu).map(|i| at(i, j)).unzip();
        Ok(Curve3::new(p, ku.to_vec(), points, Some(weights))?)
    };
    let along_v = |i: usize| -> anyhow::Result<Curve3> {
        let (points, weights): (Vec<_>, Vec<_>) = (0..nv).map(|j| at(i, j)).unzip();
        Ok(Curve3::new(q, kv.to_vec(), points, Some(weights))?)
    };
    Ok(vec![
        along_u(0)?,
        along_u(nv - 1)?,
        along_v(0)?,
        along_v(nu - 1)?,
    ])
}

#[cfg(test)]
mod seams {
    use super::*;
    use std::f64::consts::PI;
    use workpiece_boolean::measure;

    #[test]
    fn a_ball_whose_seam_is_on_its_contour_sweeps_the_same_tube() -> anyhow::Result<()> {
        // Turned about the z axis, its contour is the great circle in
        // the plane y = 0, and its seam turned by nothing runs along it.
        let turn = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 1.0);
        for seam in [0.0, PI] {
            let made = passed(&super::tests::ball_at(seam), &turn, "turned")?;
            let volume = measure(&made).volume;
            let tube = 4.0 / 3.0 * PI + PI * 5.0;
            assert!(
                (volume / tube - 1.0).abs() < 1e-9,
                "{volume} against {tube}"
            );
        }
        // Its own ball, made by turning a half disc about the z axis,
        // its seam where the turn's contour is too.
        let ball = crate::blend::ball("b", Point3::new(4.0, 0.0, 0.0), 2.0)?;
        let made = passed(&ball, &turn, "turned")?;
        let tube = 32.0 / 3.0 * PI + 4.0 * PI * 4.0;
        let volume = measure(&made).volume;
        assert!(
            (volume / tube - 1.0).abs() < 1e-9,
            "{volume} against {tube}"
        );
        Ok(())
    }

    #[test]
    fn a_ball_turned_about_an_axis_through_it_is_refused() -> anyhow::Result<()> {
        // Its contour crosses the axis, where nothing moves: what lies
        // beyond sweeps back through the rest.
        let ball = crate::blend::ball("b", Point3::X, 2.0)?;
        let third = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 2.0);
        let refused = passed(&ball, &third, "turned").expect_err("refused");
        assert!(format!("{refused:#}").contains("axis"), "{refused:#}");
        Ok(())
    }
}

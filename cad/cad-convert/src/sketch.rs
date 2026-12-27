//! A sketch of the source as a Workpiece sketch: its curves through
//! shared points, and those of its constraints that hold as it is drawn.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use anyhow::{Context, bail};
use workpiece_core::Source;
use workpiece_core::math::Point2;
use workpiece_ops_sketch::{Entity, Id, Kind, Shape as Drawn, SketchArgs, SketchAxis};

use crate::history::{Constraint, Locus, Says, Shape, Sketch, V2};

/// How far apart two points said to be one may be, and how far a
/// constraint may move what is drawn (mm).
const SAME: f64 = 1e-6;
/// More constraints than this are not tried one by one.
const MOST: usize = 600;

/// A sketch made, and what is called what in it.
pub struct Made {
    /// The sketch, but for its plane.
    pub args: SketchArgs,
    /// The entity each curve of the source became.
    pub curves: BTreeMap<String, Id>,
    /// What was left out of it, in words.
    pub notes: Vec<String>,
    /// Whether what it is made of could not all be read: only the
    /// finished shape can tell whether that matters.
    pub doubtful: bool,
}

/// The origin and the two axes every Workpiece sketch has, by the ids
/// it gives them.
const FRAME: &str = r#"{"plane":null,"constraints":{},"next":6,
"points":{"1":{"at":[0,0],"fixed":true},"3":{"at":[1,0],"fixed":true},"5":{"at":[0,1],"fixed":true}},
"entities":{"2":{"shape":{"Point":1},"construction":true},
"4":{"shape":{"Line":[1,3]},"construction":true,"axis":"U"},
"6":{"shape":{"Line":[1,5]},"construction":true,"axis":"V"}}}"#;
const ORIGIN: Id = 1;

fn p2(v: V2) -> Point2 {
    Point2::new(v[0], v[1])
}

/// Which places of the source are one point.
#[derive(Default)]
struct Places {
    at: Vec<(Point2, usize)>,
    index: BTreeMap<Locus, usize>,
}

impl Places {
    fn add(&mut self, locus: Locus, at: Point2) {
        let k = self.at.len();
        self.at.push((at, k));
        self.index.insert(locus, k);
    }

    fn root(&self, mut k: usize) -> usize {
        while self.at[k].1 != k {
            k = self.at[k].1;
        }
        k
    }

    fn of(&self, locus: &Locus) -> Option<usize> {
        self.index.get(locus).map(|&k| self.root(k))
    }

    /// Makes two places one, if they are where they are drawn. The
    /// earlier one stays (the origin, before all others).
    fn join(&mut self, a: &Locus, b: &Locus) -> bool {
        let (Some(a), Some(b)) = (self.of(a), self.of(b)) else {
            return false;
        };
        if self.at[a].0.distance(self.at[b].0) > SAME {
            return false;
        }
        self.at[a.max(b)].1 = a.min(b);
        true
    }
}

/// Draws `sketch`.
pub fn draw(sketch: &Sketch) -> anyhow::Result<Made> {
    let mut args: SketchArgs = serde_json::from_str(FRAME).context("the empty sketch")?;
    let mut places = Places::default();
    places.add(Locus::Origin, Point2::ZERO);
    for e in &sketch.entities {
        let id = || e.id.clone();
        let mut ends = |a: Point2, b: Point2| {
            places.add(Locus::Start(id()), a);
            places.add(Locus::End(id()), b);
        };
        match &e.shape {
            Shape::Point(p) => places.add(Locus::Whole(id()), p2(*p)),
            Shape::Line(a, b) => ends(p2(*a), p2(*b)),
            Shape::Circle(c, _) => places.add(Locus::Centre(id()), p2(*c)),
            Shape::Arc(c, r, from, to) => {
                let on = |t: f64| p2(*c) + Point2::new(libm::cos(t), libm::sin(t)) * *r;
                ends(on(*from), on(*to));
                places.add(Locus::Centre(id()), p2(*c));
            }
            Shape::Spline { poles, .. } => {
                if let (Some(a), Some(b)) = (poles.first(), poles.last()) {
                    ends(p2(*a), p2(*b));
                }
            }
            Shape::Other(what) => anyhow::ensure!(e.construction, "it has a {what}"),
            Shape::Unread => {}
        }
    }
    for e in &sketch.entities {
        // (An arc's ends may be named the other way around: which is
        // which shows by where they are.)
        for end in &e.ends {
            let point = Locus::Whole(end.clone());
            let _ = places.join(&point, &Locus::Start(e.id.clone()))
                || places.join(&point, &Locus::End(e.id.clone()));
        }
    }
    let mut loose = Vec::new();
    for c in &sketch.constraints {
        match &c.says {
            Ok(Says::Coincident(loci)) => {
                for pair in loci.windows(2) {
                    if !places.join(&pair[0], &pair[1]) {
                        loose.push(pair.to_vec());
                    }
                }
            }
            Ok(Says::Concentric(a, b)) => {
                places.join(&Locus::Centre(a.clone()), &Locus::Centre(b.clone()));
            }
            _ => {}
        }
    }

    let mut points: BTreeMap<usize, Id> = BTreeMap::from([(0, ORIGIN)]);
    let mut point = |args: &mut SketchArgs, locus: Locus| -> anyhow::Result<Id> {
        let k = places.of(&locus).context("a curve without its points")?;
        let at = places.at[k].0;
        Ok(*points.entry(k).or_insert_with(|| args.add_point(at)))
    };
    let mut curves = BTreeMap::new();
    for e in &sketch.entities {
        let shape = match &e.shape {
            Shape::Point(_) | Shape::Other(_) | Shape::Unread => continue,
            Shape::Line(..) => Drawn::Line(
                point(&mut args, Locus::Start(e.id.clone()))?,
                point(&mut args, Locus::End(e.id.clone()))?,
            ),
            Shape::Circle(_, radius) => Drawn::Circle {
                center: point(&mut args, Locus::Centre(e.id.clone()))?,
                radius: *radius,
            },
            Shape::Arc(..) => Drawn::Arc {
                center: point(&mut args, Locus::Centre(e.id.clone()))?,
                start: point(&mut args, Locus::Start(e.id.clone()))?,
                end: point(&mut args, Locus::End(e.id.clone()))?,
            },
            Shape::Spline {
                degree,
                poles,
                knots,
                weights,
            } => {
                anyhow::ensure!(poles.len() > *degree, "a spline of too few poles");
                let mut control = vec![point(&mut args, Locus::Start(e.id.clone()))?];
                let inner = poles.iter().take(poles.len() - 1).skip(1);
                control.extend(inner.map(|p| args.add_point(p2(*p))));
                control.push(point(&mut args, Locus::End(e.id.clone()))?);
                Drawn::Spline {
                    control,
                    degree: *degree,
                    knots: knots.clone(),
                    weights: weights.clone(),
                }
            }
        };
        let id = args.add(shape);
        if let Some(entity) = args.entities.get_mut(&id) {
            let entity: &mut Entity = entity;
            entity.construction = e.construction;
        }
        curves.insert(e.id.clone(), id);
    }
    // Points that are no curve's: what is dimensioned to them needs them.
    for e in &sketch.entities {
        let locus = Locus::Whole(e.id.clone());
        let (Shape::Point(_), Some(k)) = (&e.shape, places.of(&locus)) else {
            continue;
        };
        let drilled = sketch.drilled && e.alone;
        let p = match points.entry(k) {
            Entry::Vacant(free) => *free.insert(args.add_point(places.at[k].0)),
            Entry::Occupied(p) if drilled => *p.get(),
            Entry::Occupied(_) => continue,
        };
        let id = args.add(Drawn::Point(p));
        if let Some(entity) = args.entities.get_mut(&id) {
            entity.construction = !drilled;
        }
    }
    let mut made = Made {
        args,
        curves,
        notes: Vec::new(),
        doubtful: false,
    };
    let unread = sketch.entities.iter();
    let unread = unread.filter(|e| matches!(e.shape, Shape::Unread) && !e.construction);
    let unread = unread.count();
    if unread > 0 {
        made.doubtful = true;
        made.notes
            .push(format!("{unread} of its curves could not be read"));
    }
    if sketch.constraints.len() > MOST {
        let n = sketch.constraints.len();
        let note = format!("its {n} constraints are too many to check: it is drawn without them");
        made.notes.push(note);
        return Ok(made);
    }
    let at = |locus: &Locus| places.of(locus).and_then(|k| points.get(&k).copied());
    let mut left: BTreeMap<String, usize> = BTreeMap::new();
    for loci in loose {
        let extra = Constraint {
            says: Ok(Says::Coincident(loci)),
            driving: true,
            value: None,
        };
        if let Err(why) = constrain(&mut made, &extra, &at) {
            *left.entry(format!("{why:#}")).or_default() += 1;
        }
    }
    for c in &sketch.constraints {
        if matches!(c.says, Ok(Says::Coincident(_) | Says::Concentric(..))) {
            continue;
        }
        if let Err(why) = constrain(&mut made, c, &at) {
            *left.entry(format!("{why:#}")).or_default() += 1;
        }
    }
    let notes = left
        .into_iter()
        .map(|(why, n)| format!("{n} of its constraints left out: {why}"));
    made.notes.extend(notes);
    Ok(made)
}

/// Adds `c` to the sketch, if it holds as the sketch is drawn and says
/// something new. (A dimension that says nothing new measures only.)
fn constrain(
    made: &mut Made,
    c: &Constraint,
    at: &dyn Fn(&Locus) -> Option<Id>,
) -> anyhow::Result<()> {
    let says = c.says.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?;
    let curve = |name: &String| {
        let id = made.curves.get(name).copied();
        id.context("of something that is not in the sketch")
    };
    let place = |l: &Locus| at(l).context("of something that is not in the sketch");
    let ends = |name: &String| {
        anyhow::Ok(match made.args.entities[&curve(name)?].shape {
            Drawn::Line(a, b) => (a, b),
            _ => bail!("of a curve where a line is meant"),
        })
    };
    let along = |name: &String, axis| {
        let (a, b) = ends(name)?;
        anyhow::Ok(Kind::Along { a, b, axis })
    };
    let mut diameter = false;
    let kind = match says {
        Says::Coincident(loci) => {
            let [a, b] = loci.as_slice() else {
                bail!("of more than two places")
            };
            match (at(a), at(b), a, b) {
                (Some(a), Some(b), ..) => Kind::Coincident(a, b),
                (Some(point), None, _, Locus::Whole(e))
                | (None, Some(point), Locus::Whole(e), _) => Kind::PointOn {
                    point,
                    entity: curve(e)?,
                },
                _ => bail!("of something that is not in the sketch"),
            }
        }
        Says::Horizontal(e) => along(e, SketchAxis::U)?,
        Says::Vertical(e) => along(e, SketchAxis::V)?,
        Says::Parallel(a, b) => Kind::Parallel(curve(a)?, curve(b)?),
        Says::Perpendicular(a, b) => Kind::Perpendicular(curve(a)?, curve(b)?),
        Says::Collinear(a, b) => Kind::Collinear(curve(a)?, curve(b)?),
        Says::Equal(a, b) => Kind::Equal(curve(a)?, curve(b)?),
        Says::Tangent(a, b) => {
            let (a, b) = (curve(a)?, curve(b)?);
            let internal = match (made.args.circle(a), made.args.circle(b)) {
                (Some((_, c, r)), Some((_, d, s))) => c.distance(d) < r.max(s),
                _ => false,
            };
            Kind::Tangent { a, b, internal }
        }
        Says::Concentric(..) => return Ok(()),
        Says::Midpoint(p, line) => Kind::Midpoint {
            point: place(p)?,
            line: curve(line)?,
        },
        Says::Fixed(l) => {
            let fixed = match (at(l), l) {
                (Some(p), _) => vec![p],
                (None, Locus::Whole(e)) => made.args.points_of(curve(e)?),
                _ => bail!("of something that is not in the sketch"),
            };
            for p in fixed {
                if let Some(p) = made.args.points.get_mut(&p) {
                    p.fixed = true;
                }
            }
            return Ok(());
        }
        Says::Distance(a, b) => match (at(a), at(b), a, b) {
            (Some(a), Some(b), ..) => Kind::Distance(a, b),
            (Some(point), None, _, Locus::Whole(e)) | (None, Some(point), Locus::Whole(e), _) => {
                let line = curve(e)?;
                anyhow::ensure!(made.args.is_line(line), "a distance to a round curve");
                Kind::PointLine { point, line }
            }
            (None, None, Locus::Whole(a), Locus::Whole(b)) => {
                let line = curve(b)?;
                anyhow::ensure!(made.args.is_line(line), "a distance to a round curve");
                Kind::PointLine {
                    point: ends(a)?.0,
                    line,
                }
            }
            _ => bail!("of something that is not in the sketch"),
        },
        Says::Across(a, b) | Says::Up(a, b) => {
            let axis = if matches!(says, Says::Across(..)) {
                SketchAxis::U
            } else {
                SketchAxis::V
            };
            // (A line dimensioned to stands for either of its ends: it
            // is square to the way measured.)
            let end = |l: &Locus| match (at(l), l) {
                (Some(p), _) => Ok(p),
                (None, Locus::Whole(e)) => Ok(ends(e)?.0),
                _ => bail!("of something that is not in the sketch"),
            };
            Kind::DistanceAlong {
                a: end(a)?,
                b: end(b)?,
                axis,
            }
        }
        Says::Radius(e) => Kind::Size(curve(e)?),
        Says::Diameter(e) => {
            diameter = true;
            Kind::Size(curve(e)?)
        }
        Says::Angle(a, b) => Kind::Angle(curve(a)?, curve(b)?),
    };

    let mut with = made.args.clone();
    let id = if kind.is_dimension() {
        let (points, entities) = kind.operands();
        let mut spots: Vec<Point2> = points.iter().map(|&p| with.at(p)).collect();
        spots.extend(entities.iter().map(|&e| with.middle(e)));
        let label = spots.iter().sum::<Point2>() / spots.len().max(1) as f64;
        let id = with.dimension_of(kind, 0.0, label, diameter);
        let measured = with.measured(id).context("that cannot be measured")?;
        // The source's number where it is what is drawn: 24, not
        // 24.000000000000004.
        let value = match c.value.map(f64::abs) {
            Some(v) if (v - measured).abs() <= SAME => v,
            _ => measured,
        };
        if let Some(d) = with.dimension_mut(id) {
            d.value = value;
        }
        with.set_driven(id, !c.driving);
        id
    } else {
        with.constrain(kind)
    };
    let mut solved = with.clone();
    anyhow::ensure!(solved.solve(), "they do not hold as it is drawn");
    let moved = solved.points.iter().any(|(k, p)| {
        let was = made.args.points.get(k);
        was.is_none_or(|w| w.at.distance(p.at) > SAME)
    });
    let resized = made.args.entities.keys().any(|k| {
        let radius = |s: &SketchArgs| s.circle(*k).map(|c| c.2);
        match (radius(&made.args), radius(&solved)) {
            (Some(a), Some(b)) => (a - b).abs() > SAME,
            _ => false,
        }
    });
    anyhow::ensure!(!moved && !resized, "they do not hold as it is drawn");
    if solved.diagnose().redundant.contains(&id) {
        if !kind.is_dimension() {
            // The sketch says it already.
            return Ok(());
        }
        solved.set_driven(id, true);
    }
    made.args = solved;
    Ok(())
}

/// A reference to the sketch the step `id` draws.
pub fn profile(id: &str) -> Source {
    Source::Profile(id.to_owned())
}

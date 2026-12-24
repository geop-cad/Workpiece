//! A design's history as this module takes it, whoever hands it over:
//! features in their order, and what each says, in millimetres and
//! radians. [`crate::source`] fills it.

use std::collections::BTreeMap;

/// A point or a direction in space.
pub type V3 = [f64; 3];
/// A point in a sketch's plane.
pub type V2 = [f64; 2];

/// A design's history.
#[derive(Debug, Clone, Default)]
pub struct History {
    /// The features, in the order they are made.
    pub features: Vec<Feature>,
    /// The sketches, by id.
    pub sketches: BTreeMap<String, Sketch>,
}

/// One feature of the source.
#[derive(Debug, Clone)]
pub struct Feature {
    /// Its id in the source.
    pub id: String,
    /// What the source calls it.
    pub name: String,
    /// Its kind, as the source's reader names it.
    pub kind: String,
    /// Whether it is suppressed.
    pub suppressed: bool,
    /// What it does, or why that is not known here.
    pub what: Result<What, String>,
}

/// What a feature does.
#[derive(Debug, Clone)]
pub enum What {
    /// Draws the sketch of this id.
    Sketch(String),
    /// A plane, an axis or a point to build on: makes nothing itself.
    Datum,
    /// A box.
    Block {
        /// Its corner.
        origin: V3,
        /// Its x direction.
        x: V3,
        /// Its y direction.
        y: V3,
        /// Its sizes along x, y and z.
        size: V3,
        /// What it does to the bodies there are.
        op: Op,
    },
    /// Areas of a sketch, swept along its normal.
    Extrude {
        /// The areas.
        profile: Areas,
        /// How far it goes along the normal: (from, to), signed.
        reach: (f64, f64),
        /// What it does to the bodies there are.
        op: Op,
    },
    /// Areas of a sketch, turned about an axis.
    Revolve {
        /// The areas.
        profile: Areas,
        /// A point of the axis.
        origin: V3,
        /// The axis's direction.
        direction: V3,
        /// The angle, signed.
        angle: f64,
        /// Whether half of it goes either way.
        symmetric: bool,
        /// What it does to the bodies there are.
        op: Op,
    },
    /// Edges rounded.
    Fillet {
        /// The edges.
        edges: Vec<EdgeAt>,
        /// The radius.
        radius: f64,
    },
    /// Edges bevelled, as far on both sides.
    Chamfer {
        /// The edges.
        edges: Vec<EdgeAt>,
        /// The distance.
        distance: f64,
    },
}

/// What a solid does to the bodies there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// It is a body of its own.
    New,
    /// It is added.
    Join,
    /// It is cut away.
    Cut,
    /// What it has in common with them stays.
    Intersect,
}

/// The areas of a sketch that a feature takes.
#[derive(Debug, Clone)]
pub struct Areas {
    /// The sketch.
    pub sketch: String,
    /// Which of its areas; none for the whole sketch.
    pub picks: Vec<Area>,
}

/// One area of a sketch.
#[derive(Debug, Clone)]
pub enum Area {
    /// The area these whole curves are the outer boundary of.
    Around(Vec<String>),
    /// The area beside these stretches of curves.
    Beside(Vec<Stretch>),
}

/// A piece of a curve, and the side an area is on there.
#[derive(Debug, Clone)]
pub struct Stretch {
    /// The curve.
    pub curve: String,
    /// Which of the pieces that other curves cut it into, in its own
    /// direction (a circle's from its first cut on), and how many there
    /// are.
    pub piece: (usize, usize),
    /// Whether the area is to the left of the curve as it runs.
    pub left: bool,
}

/// An edge, by where it is just before the feature that picks it.
#[derive(Debug, Clone)]
pub struct EdgeAt {
    /// Where it starts.
    pub start: V3,
    /// Where it ends.
    pub end: V3,
    /// A point between.
    pub between: V3,
}

/// A sketch.
#[derive(Debug, Clone)]
pub struct Sketch {
    /// The origin of its plane.
    pub origin: V3,
    /// The plane's x direction.
    pub x: V3,
    /// The plane's normal.
    pub normal: V3,
    /// Its curves and points, in order.
    pub entities: Vec<Entity>,
    /// Its constraints and dimensions, in order.
    pub constraints: Vec<Constraint>,
}

/// Something drawn in a sketch.
#[derive(Debug, Clone)]
pub struct Entity {
    /// Its id.
    pub id: String,
    /// Whether it is only there to constrain against.
    pub construction: bool,
    /// Its geometry.
    pub shape: Shape,
    /// The points said to be its start and its end.
    pub ends: Vec<String>,
}

/// The geometry of an entity.
#[derive(Debug, Clone)]
pub enum Shape {
    /// A point.
    Point(V2),
    /// A segment.
    Line(V2, V2),
    /// A circle: its centre and radius.
    Circle(V2, f64),
    /// An arc, counter-clockwise: centre, radius, start and end angle.
    Arc(V2, f64, f64, f64),
    /// A curve by its poles.
    Spline {
        /// The degree.
        degree: usize,
        /// The poles.
        poles: Vec<V2>,
        /// The knots, each as often as it counts.
        knots: Vec<f64>,
        /// The poles' weights; none for all 1.
        weights: Vec<f64>,
    },
    /// Something not known here: what it is.
    Other(String),
}

/// A place on an entity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Locus {
    /// The sketch's origin.
    Origin,
    /// The entity itself: a point, or the whole curve.
    Whole(String),
    /// Where a curve starts.
    Start(String),
    /// Where a curve ends.
    End(String),
    /// A round curve's centre.
    Centre(String),
}

/// A constraint, or a dimension.
#[derive(Debug, Clone)]
pub struct Constraint {
    /// What it says; or the name of what is not known here.
    pub says: Result<Says, String>,
    /// Whether it holds a value, rather than only measuring it.
    pub driving: bool,
    /// A dimension's value as the source has it (degrees for an angle).
    pub value: Option<f64>,
}

/// What a constraint says.
#[derive(Debug, Clone)]
pub enum Says {
    /// The places are one.
    Coincident(Vec<Locus>),
    /// The line is along the plane's x.
    Horizontal(String),
    /// The line is along the plane's y.
    Vertical(String),
    /// Two lines are parallel.
    Parallel(String, String),
    /// Two lines are square to each other.
    Perpendicular(String, String),
    /// Two lines are on one line.
    Collinear(String, String),
    /// Two curves touch.
    Tangent(String, String),
    /// Two lines are as long, or two rounds as large.
    Equal(String, String),
    /// Two rounds have one centre.
    Concentric(String, String),
    /// A point is a line's middle.
    Midpoint(Locus, String),
    /// The place does not move.
    Fixed(Locus),
    /// How far two places are apart.
    Distance(Locus, Locus),
    /// How far along x.
    Across(Locus, Locus),
    /// How far along y.
    Up(Locus, Locus),
    /// A round's radius.
    Radius(String),
    /// A round's diameter.
    Diameter(String),
    /// The angle between two lines.
    Angle(String, String),
}

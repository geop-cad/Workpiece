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
    /// Says something of the part that is no shape: what that is.
    Says(String),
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
    /// Areas of a sketch, or a face, swept along the normal.
    Extrude {
        /// The areas.
        profile: Swept,
        /// How far it goes.
        reach: Reach,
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
        edges: Vec<EdgePick>,
        /// The radius.
        radius: f64,
    },
    /// Edges bevelled.
    Chamfer {
        /// The edges.
        edges: Vec<EdgePick>,
        /// How.
        cut: Bevel,
    },
    /// Holes at the points of a sketch.
    Hole {
        /// The sketch.
        sketch: String,
        /// The face they are drilled into.
        face: Option<FacePick>,
        /// What each is like.
        drill: Drill,
    },
    /// Bodies made into one, or one cut by others.
    Combine {
        /// The body that is changed.
        target: BodyPick,
        /// The bodies it is changed with; they are used up.
        tools: Vec<BodyPick>,
        /// How.
        op: Op,
    },
    /// Bodies cut in two by a plane.
    Split {
        /// The bodies.
        bodies: Vec<BodyPick>,
        /// A point of the plane.
        origin: V3,
        /// Its normal.
        normal: V3,
    },
    /// Bodies turned, then moved.
    Move {
        /// The bodies.
        bodies: Vec<BodyPick>,
        /// The axis they are turned about, a point of it and its
        /// direction, and by how much (radians).
        turn: Option<(V3, V3, f64)>,
        /// How far they are moved then.
        by: V3,
        /// Whether they stay, and copies of them go there.
        copy: bool,
    },
    /// Bodies taken away.
    Delete(Vec<BodyPick>),
    /// A body hollowed.
    Shell {
        /// The faces it is open at.
        open: Vec<FacePick>,
        /// How thick its wall is.
        thickness: f64,
    },
    /// Whole bodies done again at other places.
    RepeatBodies {
        /// The bodies.
        bodies: Vec<BodyPick>,
        /// Where.
        places: Places,
        /// Whether each copy is one with the body.
        join: bool,
    },
    /// Features done again at other places.
    Repeat {
        /// The features, by their ids.
        features: Vec<String>,
        /// Where.
        places: Places,
    },
}

/// How far an extrusion goes along its sketch's normal.
#[derive(Debug, Clone)]
pub enum Reach {
    /// From one distance to another, signed.
    Between(f64, f64),
    /// From the sketch, or so far off it the way it goes, to where it
    /// ends.
    To {
        /// How far off the sketch it starts.
        start: f64,
        /// Where that is.
        end: End,
        /// Whether it goes against the normal.
        against: bool,
    },
    /// Through everything, both ways.
    ThroughBoth,
}

/// Where an extrusion ends that is not said by a distance.
#[derive(Debug, Clone)]
pub enum End {
    /// Beyond everything there is.
    Through,
    /// At the first face it meets.
    Next,
    /// At this face.
    Face(FacePick),
    /// At this plane.
    Plane {
        /// A point of it.
        origin: V3,
        /// Its normal.
        normal: V3,
    },
}

/// How an edge is bevelled.
#[derive(Debug, Clone, Copy)]
pub enum Bevel {
    /// As far across both faces.
    Equal(f64),
    /// So far across the first face of each edge, and at an angle
    /// (radians) to it.
    Angled(f64, f64),
    /// So far across the first face of each edge, and so far across the
    /// other.
    Two(f64, f64),
}

/// What a hole is like.
#[derive(Debug, Clone)]
pub struct Drill {
    /// The bore's diameter.
    pub diameter: f64,
    /// Where its full width ends.
    pub end: Deep,
    /// The angle of the point at its bottom (radians); none for a flat
    /// one.
    pub point: Option<f64>,
    /// Its mouth.
    pub head: Head,
    /// The thread in it.
    pub thread: Option<Thread>,
}

/// How deep a hole is.
#[derive(Debug, Clone)]
pub enum Deep {
    /// So deep.
    By(f64),
    /// To somewhere.
    To(End),
}

/// The mouth of a hole.
#[derive(Debug, Clone, Copy)]
pub enum Head {
    /// As wide as the rest.
    Plain,
    /// A wider bore of this diameter, so deep.
    Counterbore(f64, f64),
    /// A cone that starts with this diameter, of this angle (radians).
    Countersink(f64, f64),
}

/// A thread in a hole, as the source names it.
#[derive(Debug, Clone)]
pub struct Thread {
    /// Its designation.
    pub name: String,
    /// How deep it goes, if that is said.
    pub depth: Option<f64>,
}

/// Where features are done again.
#[derive(Debug, Clone)]
pub enum Places {
    /// Turned about an axis.
    Circle {
        /// A point of the axis.
        origin: V3,
        /// The axis's direction.
        direction: V3,
        /// How many there are, the first one counted.
        count: usize,
        /// The angle from each to the next (radians); none to share a
        /// whole turn.
        apart: Option<f64>,
    },
    /// Moved along a line, and those of it along another.
    Rows {
        /// The first line.
        first: Row,
        /// The second.
        second: Option<Row>,
        /// Whether only what is repeated goes along the second line too,
        /// not its copies.
        only_first: bool,
    },
    /// Mirrored in a plane.
    Mirror {
        /// A point of the plane.
        origin: V3,
        /// Its normal.
        normal: V3,
    },
}

/// Copies along a line.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    /// The way they go.
    pub direction: V3,
    /// How many there are, the first one counted.
    pub count: usize,
    /// How far each is from the one before.
    pub apart: f64,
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

/// What an extrusion sweeps.
#[derive(Debug, Clone)]
pub enum Swept {
    /// Areas of a sketch, along its plane's normal.
    Areas(Areas),
    /// A flat face, out of its body.
    Face(FacePick),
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
    /// The area these whole curves are the outer boundary of, but for
    /// what is inside each of these rings of whole curves.
    Around(Vec<String>, Vec<Vec<String>>),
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

/// An edge that a feature picks: where it is, or what faces it is
/// between, or both.
#[derive(Debug, Clone, Default)]
pub struct EdgePick {
    /// Where it is.
    pub at: Option<EdgeAt>,
    /// The faces beside it.
    pub beside: Vec<FaceName>,
    /// The faces it runs up to.
    pub ends: Vec<FaceName>,
    /// The edges round that one of the faces beside it that a size said
    /// of one of them is of.
    pub first: Vec<EdgeAt>,
}

impl From<EdgeAt> for EdgePick {
    fn from(at: EdgeAt) -> Self {
        Self {
            at: Some(at),
            ..Self::default()
        }
    }
}

/// A face that a feature picks: by the edges round it, or by what made
/// it, or both.
#[derive(Debug, Clone, Default)]
pub struct FacePick {
    /// The edges round it.
    pub edges: Vec<EdgeAt>,
    /// What made it.
    pub name: Option<FaceName>,
    /// The plane it is in: a point of that, and its normal.
    pub flat: Option<(V3, V3)>,
}

/// A body that a feature picks, by the edges it has just before that;
/// none where the source does not say it.
#[derive(Debug, Clone, Default)]
pub struct BodyPick {
    /// The edges.
    pub edges: Vec<EdgeAt>,
}

/// A face, by what made it.
#[derive(Debug, Clone)]
pub struct FaceName {
    /// The feature that made it.
    pub feature: String,
    /// Which of its faces it is.
    pub part: FacePart,
}

/// Which of a feature's faces one is.
#[derive(Debug, Clone)]
pub enum FacePart {
    /// The flat one it starts at.
    Start,
    /// The flat one it ends at.
    End,
    /// The one this curve sweeps, or one a curve does.
    Side(Option<String>),
    /// Not known.
    Any,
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
    /// Whether holes are drilled at its points.
    pub drilled: bool,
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
    /// Whether it is a point by itself, of no curve: where a hole goes.
    pub alone: bool,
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
    /// Something the file could not be read of.
    Unread,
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

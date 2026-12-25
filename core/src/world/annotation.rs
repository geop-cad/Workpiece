//! Annotations: what is said of the model on the model itself — its
//! dimensions with their tolerances, its datum features, its geometric
//! tolerances. A drawing shows them; nothing of the geometry follows
//! from them.

use crate::math::Point3;
use workpiece_notation::{Tolerance, number};

/// What a dimension measures, where it is in the model.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Measured {
    /// The distance from one point to another: as they lie, or along a
    /// direction.
    Length {
        /// From here.
        from: Point3,
        /// To here.
        to: Point3,
        /// Along this (a unit vector), if not straight from one to the
        /// other.
        along: Option<Point3>,
    },
    /// How far one round thing is off another about the same axis — a
    /// wall's thickness, an offset: from the one radius to the other,
    /// whichever way across the axis a view shows it.
    Radial {
        /// A point of the axis, where the round things are.
        centre: Point3,
        /// The axis (a unit vector).
        axis: Point3,
        /// The one radius.
        inner: f64,
        /// The other.
        outer: f64,
    },
    /// The diameter of something round about an axis.
    Diameter {
        /// A point of the axis, where the round thing is.
        centre: Point3,
        /// The axis (a unit vector); nothing (zero) for a ball, which
        /// is round every way and is seen so from anywhere.
        axis: Point3,
        /// Its radius.
        radius: f64,
        /// The faces of the model it is the diameter of, by their names
        /// (none where it is of no face: a sketch's circle, an edge): on
        /// the model its leader ends on them — on a bore's rim (see
        /// [`rim`]), on a shaft's side — wherever they are as the
        /// model is built.
        faces: Vec<String>,
        /// Whether those faces are the wall of a hole, not the outside
        /// of a shaft.
        hole: bool,
    },
    /// The radius of something round about an axis.
    Radius {
        /// A point of the axis, where the round thing is.
        centre: Point3,
        /// The axis (a unit vector); nothing (zero) for a ball.
        axis: Point3,
        /// Its radius.
        radius: f64,
    },
    /// The angle between two directions at a point.
    Angle {
        /// Where they meet.
        at: Point3,
        /// The one (a unit vector).
        first: Point3,
        /// The other (a unit vector).
        second: Point3,
    },
}

/// What a geometric tolerance is of (ISO 1101).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[allow(missing_docs)]
pub enum Characteristic {
    Straightness,
    #[default]
    Flatness,
    Circularity,
    Cylindricity,
    LineProfile,
    SurfaceProfile,
    Parallelism,
    Perpendicularity,
    Angularity,
    Position,
    Concentricity,
    Symmetry,
    CircularRunout,
    TotalRunout,
}

impl Characteristic {
    /// Every characteristic: of form, of orientation, of location, of
    /// run-out.
    pub const ALL: [Characteristic; 14] = [
        Characteristic::Straightness,
        Characteristic::Flatness,
        Characteristic::Circularity,
        Characteristic::Cylindricity,
        Characteristic::LineProfile,
        Characteristic::SurfaceProfile,
        Characteristic::Parallelism,
        Characteristic::Perpendicularity,
        Characteristic::Angularity,
        Characteristic::Position,
        Characteristic::Concentricity,
        Characteristic::Symmetry,
        Characteristic::CircularRunout,
        Characteristic::TotalRunout,
    ];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            Characteristic::Straightness => "Straightness",
            Characteristic::Flatness => "Flatness",
            Characteristic::Circularity => "Roundness",
            Characteristic::Cylindricity => "Cylindricity",
            Characteristic::LineProfile => "Profile of a line",
            Characteristic::SurfaceProfile => "Profile of a surface",
            Characteristic::Parallelism => "Parallelism",
            Characteristic::Perpendicularity => "Perpendicularity",
            Characteristic::Angularity => "Angularity",
            Characteristic::Position => "Position",
            Characteristic::Concentricity => "Concentricity",
            Characteristic::Symmetry => "Symmetry",
            Characteristic::CircularRunout => "Circular run-out",
            Characteristic::TotalRunout => "Total run-out",
        }
    }

    /// Whether it is of the feature's form alone: it takes no datum.
    pub fn of_form(self) -> bool {
        matches!(
            self,
            Characteristic::Straightness
                | Characteristic::Flatness
                | Characteristic::Circularity
                | Characteristic::Cylindricity
        )
    }

    /// Whether, of a round feature (a bore, a shaft), it tolerances the
    /// axis rather than the surface (ISO 1101): position and
    /// concentricity always; straightness and an orientation
    /// (parallelism, perpendicularity, angularity) where its zone is
    /// round (`diametral`). Roundness, cylindricity, profiles and runout
    /// are of the surface.
    pub fn of_axis(self, diametral: bool) -> bool {
        match self {
            Characteristic::Position | Characteristic::Concentricity => true,
            Characteristic::Straightness
            | Characteristic::Parallelism
            | Characteristic::Perpendicularity
            | Characteristic::Angularity => diametral,
            _ => false,
        }
    }
}

/// A piece of a hole's callout (ISO 129-1).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Callout {
    /// How many holes alike it is of (more than one): `4× ` before it,
    /// or as a sheet may write it, `(4) PLACES` after it.
    Count(usize),
    /// Words as they are: ` THRU`, a tolerance class.
    Text(String),
    /// A number, written as the sheet writes numbers.
    Number(f64),
    /// The depth sign (↧).
    Depth,
    /// The counterbore sign (⌴).
    Counterbore,
    /// The countersink sign (⌵).
    Countersink,
    /// The tolerance of the size before it (` H7`, ` ±0,1`), written as
    /// the sheet writes tolerances.
    Tolerance {
        /// The tolerance.
        tolerance: Tolerance,
        /// The nominal size it is of.
        size: f64,
    },
}

impl Annotation {
    /// Of a hole's callout, it as of `times` as many holes alike (a
    /// pattern, a mirror image of the hole made after it): its count so
    /// many times what it was. Nothing of anything else.
    #[must_use]
    pub fn counted(&self, times: usize) -> Option<Self> {
        let Note::Hole { lines, .. } = &self.note else {
            return None;
        };
        let had = lines
            .first()
            .and_then(|l| {
                l.iter().find_map(|c| match c {
                    Callout::Count(n) => Some(*n),
                    _ => None,
                })
            })
            .unwrap_or(1);
        let mut said = self.clone();
        if let Note::Hole { lines, .. } = &mut said.note {
            let first = lines.first_mut()?;
            first.retain(|c| !matches!(c, Callout::Count(_)));
            if had * times > 1 {
                first.insert(0, Callout::Count(had * times));
            }
        }
        Some(said)
    }
}

impl Callout {
    /// As it is written in plain text.
    pub fn said(&self) -> String {
        match self {
            Callout::Count(n) => format!("{n}× "),
            Callout::Text(text) => text.clone(),
            Callout::Number(x) => number(*x),
            Callout::Depth => "↧".into(),
            Callout::Counterbore => "⌴".into(),
            Callout::Countersink => "⌵".into(),
            Callout::Tolerance { tolerance, size } => tolerance.suffix(*size, ""),
        }
    }
}

/// What an annotation says.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Note {
    /// What a hole or a thread is (ISO 129-1, ISO 6410-2), on one
    /// leader to its rim: a hole's diameter and depth, its counterbore
    /// or countersink, how many there are — `4× Ø6 ↧10` over `⌴Ø11 ↧6`;
    /// a thread's designation — `M16×1.5`.
    Hole {
        /// The middle of its mouth (of the first, where there are
        /// several).
        centre: Point3,
        /// Its axis, into the material (a unit vector).
        axis: Point3,
        /// The radius of its rim, where the leader ends.
        radius: f64,
        /// The lines of the callout, each of pieces.
        lines: Vec<Vec<Callout>>,
        /// Whether it is on the outside of a rod (a screw's thread):
        /// its leader ends on the rod's outline, best seen from the
        /// side.
        outside: bool,
        /// The faces of its wall (of the first hole), by their names in
        /// the model: on the model the leader ends on its rim, where
        /// they meet the face it is entered from (see [`rim`]) — as the
        /// model is built, whatever came after the hole. Of a rod's
        /// thread, the rod's face.
        faces: Vec<String>,
    },
    /// A dimension: what it measures, its value, its tolerance.
    Dimension {
        /// What is measured.
        measured: Measured,
        /// The value: a length, or an angle in degrees.
        value: f64,
        /// Its tolerance.
        tolerance: Tolerance,
        /// The same size measured at other places of the model (along
        /// each edge of a chamfer, where it turns across a view): a
        /// view that does not see `measured` true shows the first of
        /// these it does.
        elsewhere: Vec<Measured>,
    },
    /// A datum feature (ISO 5459): a face the model is measured from,
    /// by its letter.
    Datum {
        /// The letter.
        letter: String,
        /// A point of the feature.
        on: Point3,
        /// The way out of the body there (a unit vector).
        out: Point3,
        /// Of a round feature (a bore, a shaft), its axis: the datum is
        /// the axis (ISO 5459), and its triangle stands on the
        /// extension of the feature's size dimension line.
        axis: Option<FeatureAxis>,
    },
    /// A geometric tolerance (ISO 1101).
    Geometric {
        /// What is toleranced.
        characteristic: Characteristic,
        /// The width of the tolerance zone.
        value: f64,
        /// Whether the zone is round: the value is its diameter.
        diametral: bool,
        /// The datums it is taken from, in order.
        datums: Vec<String>,
        /// A point of the feature.
        on: Point3,
        /// The way out of the body there (a unit vector).
        out: Point3,
        /// Where what is toleranced is the axis of a round feature (a
        /// derived feature, ISO 1101: the position or the squareness of
        /// a bore), that axis: the leader's arrow stands on the
        /// extension of the feature's size dimension line, in line with
        /// its arrow — not on the surface.
        axis: Option<FeatureAxis>,
    },
    /// A surface texture requirement (ISO 21920-1, as ISO 1302 drew
    /// it): the graphical symbol on the face's outline (or on a leader
    /// to it) with its parameter and limit, `Ra 1,6`.
    Texture {
        /// The requirement, as written: `Ra 1,6`, `Rz 6,3`.
        text: String,
        /// Whether material is to be removed.
        removal: Removal,
        /// A point of the face.
        on: Point3,
        /// The way out of the body there (a unit vector).
        out: Point3,
    },
}

/// Whether making a surface has to take material off it (ISO 21920-1,
/// ISO 1302): the graphical symbol of its texture.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Removal {
    /// Any process: the basic symbol, two legs.
    #[default]
    Any,
    /// Material is to be removed (machined): a bar closes the legs.
    Required,
    /// Material is not to be removed: a circle in the legs.
    Prohibited,
}

/// The axis of a round feature — a bore, a shaft — that a datum or a
/// geometric tolerance is of (ISO 1101 / ISO 5459 derived feature).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FeatureAxis {
    /// A point of the axis: the middle of the feature.
    pub centre: Point3,
    /// The axis (a unit vector).
    pub axis: Point3,
    /// The feature's radius.
    pub radius: f64,
    /// How long it is along its axis, about `centre`.
    pub length: f64,
}

impl FeatureAxis {
    /// It where a part is placed by `pose`.
    #[must_use]
    pub fn placed(&self, pose: crate::Pose) -> Self {
        Self {
            centre: pose.transform_point(self.centre),
            axis: pose.transform_vector(self.axis),
            radius: self.radius,
            length: self.length,
        }
    }

    /// Whether the diameter `centre`, `axis`, `radius` measures this
    /// feature: the same radius about the same line, measured where the
    /// feature is along it (not at another seat as large on the shaft).
    #[must_use]
    pub fn sized_by(&self, centre: Point3, axis: Point3, radius: f64) -> bool {
        let tol = 1e-6 * (1.0 + self.radius + self.length);
        (radius - self.radius).abs() <= tol
            && axis.cross(self.axis).length() <= 1e-6
            && (centre - self.centre).cross(self.axis).length() <= tol
            && (centre - self.centre).dot(self.axis).abs() <= self.length / 2.0 + tol
    }
}

/// Something said of the model, where the model is. It shows on the
/// model only where what is said of it is looked at (the Annotate tab,
/// a sketch its own in the sketch), and on the model's drawings.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Annotation {
    /// What it says.
    pub note: Note,
    /// Where its text stands.
    pub at: Point3,
    /// The sketch it is a dimension of, if it is one: it lies in that
    /// sketch's plane, and shows with the sketch.
    pub sketch: Option<SketchOf>,
}

impl Annotation {
    /// Changes the names of the faces it is said of by `f`.
    pub fn each_face(&mut self, f: &mut dyn FnMut(&mut String)) {
        let mut of = |m: &mut Measured| {
            if let Measured::Diameter { faces, .. } = m {
                faces.iter_mut().for_each(&mut *f);
            }
        };
        match &mut self.note {
            Note::Dimension {
                measured,
                elsewhere,
                ..
            } => {
                of(measured);
                elsewhere.iter_mut().for_each(of);
            }
            Note::Hole { faces, .. } => faces.iter_mut().for_each(f),
            Note::Datum { .. } | Note::Geometric { .. } | Note::Texture { .. } => {}
        }
    }

    /// It as it is said of a part placed by `pose`: its points and ways
    /// where the part is.
    #[must_use]
    pub fn placed(&self, pose: crate::Pose) -> Self {
        let p = |q: Point3| pose.transform_point(q);
        let v = |q: Point3| pose.transform_vector(q);
        let measured = |m: &Measured| match m {
            Measured::Length { from, to, along } => Measured::Length {
                from: p(*from),
                to: p(*to),
                along: along.map(v),
            },
            Measured::Radial {
                centre,
                axis,
                inner,
                outer,
            } => Measured::Radial {
                centre: p(*centre),
                axis: v(*axis),
                inner: *inner,
                outer: *outer,
            },
            Measured::Diameter {
                centre,
                axis,
                radius,
                faces,
                hole,
            } => Measured::Diameter {
                centre: p(*centre),
                axis: v(*axis),
                radius: *radius,
                faces: faces.clone(),
                hole: *hole,
            },
            Measured::Radius {
                centre,
                axis,
                radius,
            } => Measured::Radius {
                centre: p(*centre),
                axis: v(*axis),
                radius: *radius,
            },
            Measured::Angle { at, first, second } => Measured::Angle {
                at: p(*at),
                first: v(*first),
                second: v(*second),
            },
        };
        let note = match &self.note {
            Note::Hole {
                centre,
                axis,
                radius,
                lines,
                outside,
                faces,
            } => Note::Hole {
                centre: p(*centre),
                axis: v(*axis),
                radius: *radius,
                lines: lines.clone(),
                outside: *outside,
                faces: faces.clone(),
            },
            Note::Dimension {
                measured: m,
                value,
                tolerance,
                elsewhere,
            } => Note::Dimension {
                measured: measured(m),
                value: *value,
                tolerance: tolerance.clone(),
                elsewhere: elsewhere.iter().map(measured).collect(),
            },
            Note::Datum {
                letter,
                on,
                out,
                axis,
            } => Note::Datum {
                letter: letter.clone(),
                on: p(*on),
                out: v(*out),
                axis: axis.map(|a| a.placed(pose)),
            },
            Note::Geometric {
                characteristic,
                value,
                diametral,
                datums,
                on,
                out,
                axis,
            } => Note::Geometric {
                characteristic: *characteristic,
                value: *value,
                diametral: *diametral,
                datums: datums.clone(),
                on: p(*on),
                out: v(*out),
                axis: axis.map(|a| a.placed(pose)),
            },
            Note::Texture {
                text,
                removal,
                on,
                out,
            } => Note::Texture {
                text: text.clone(),
                removal: *removal,
                on: p(*on),
                out: v(*out),
            },
        };
        Self {
            note,
            at: p(self.at),
            sketch: self.sketch.as_ref().map(|s| SketchOf {
                id: s.id.clone(),
                constraint: s.constraint,
                geometry: s.geometry.clone(),
                origin: p(s.origin),
                x: v(s.x),
                y: v(s.y),
            }),
        }
    }
}

/// The sketch an annotation is a dimension of, and the plane it lies in.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SketchOf {
    /// The sketch's name.
    pub id: String,
    /// The sketch's constraint the dimension is.
    pub constraint: u32,
    /// The sketch as it was solved, for the layout of its dimensions (the
    /// sketch operation puts in and reads out what it likes; the
    /// dimension is laid out in the sketch's own coordinates).
    pub geometry: Opaque,
    /// Where the sketch's (0, 0) is.
    pub origin: Point3,
    /// Along the plane, where the sketch's u points.
    pub x: Point3,
    /// Along the plane, where the sketch's v points.
    pub y: Point3,
}

/// Something an operation keeps in the world for itself to read back:
/// shared, equal only to itself. Kept as [written](Opaque::written), it
/// is written with the world (see [`crate::world::store`]); else a world
/// that holds it is not written.
#[derive(Clone)]
pub struct Opaque {
    value: std::sync::Arc<dyn std::any::Any + Send + Sync>,
    /// What it is called where it is written, and how it is written.
    writes: Option<(&'static str, WriteOpaque)>,
}

/// How a kind of kept value is written.
type WriteOpaque = fn(&(dyn std::any::Any + Send + Sync)) -> serde_json::Result<serde_json::Value>;
/// How a kind of kept value is read.
type ReadOpaque =
    fn(serde_json::Value) -> serde_json::Result<std::sync::Arc<dyn std::any::Any + Send + Sync>>;

/// How each kind of kept value is read and written, by what it is
/// called.
type Kinds = std::collections::HashMap<&'static str, (ReadOpaque, WriteOpaque)>;

fn kinds() -> &'static std::sync::RwLock<Kinds> {
    static KINDS: std::sync::OnceLock<std::sync::RwLock<Kinds>> = std::sync::OnceLock::new();
    KINDS.get_or_init(Default::default)
}

/// Says how values of `T` kept as `kind` are written and read back:
/// before a world that holds some is read.
pub fn readable<T>(kind: &'static str)
where
    T: std::any::Any + Send + Sync + serde::Serialize + serde::de::DeserializeOwned,
{
    fn read<T: std::any::Any + Send + Sync + serde::de::DeserializeOwned>(
        value: serde_json::Value,
    ) -> serde_json::Result<std::sync::Arc<dyn std::any::Any + Send + Sync>> {
        Ok(std::sync::Arc::new(serde_json::from_value::<T>(value)?))
    }
    fn write<T: std::any::Any + serde::Serialize>(
        value: &(dyn std::any::Any + Send + Sync),
    ) -> serde_json::Result<serde_json::Value> {
        match value.downcast_ref::<T>() {
            Some(value) => serde_json::to_value(value),
            None => Err(serde::ser::Error::custom("kept as another kind")),
        }
    }
    let mut all = kinds()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    all.insert(kind, (read::<T>, write::<T>));
}

/// How what is kept as `kind` is read and written, if that was said.
fn kind_of(kind: &str) -> Option<(&'static str, ReadOpaque, WriteOpaque)> {
    let all = kinds()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    all.get_key_value(kind).map(|(k, (r, w))| (*k, *r, *w))
}

impl Opaque {
    /// `value`, kept; a world that holds it is not written.
    pub fn new<T: std::any::Any + Send + Sync>(value: T) -> Self {
        Self {
            value: std::sync::Arc::new(value),
            writes: None,
        }
    }

    /// `value`, kept as `kind`: written with the world, and read back
    /// as what it was (see [`readable`]).
    pub fn written<T>(kind: &'static str, value: T) -> Self
    where
        T: std::any::Any + Send + Sync + serde::Serialize + serde::de::DeserializeOwned,
    {
        readable::<T>(kind);
        Self {
            value: std::sync::Arc::new(value),
            writes: kind_of(kind).map(|(kind, _, write)| (kind, write)),
        }
    }

    /// What was kept, if it is a `T`.
    pub fn get<T: std::any::Any>(&self) -> Option<&T> {
        self.value.downcast_ref()
    }
}

/// A kept value as it is written: what it is called and what it is,
/// the first time; after that, which of those written before it is.
#[derive(serde::Serialize, serde::Deserialize)]
struct WrittenOpaque {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    same: Option<usize>,
}

impl serde::Serialize for Opaque {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some((kind, write)) = self.writes else {
            return Err(serde::ser::Error::custom(
                "what an operation keeps for itself is not written",
            ));
        };
        let key = std::sync::Arc::as_ptr(&self.value).cast::<()>() as usize;
        let written = match crate::world::store::opaque_written(key) {
            Some(same) => WrittenOpaque {
                kind: None,
                value: None,
                same: Some(same),
            },
            None => WrittenOpaque {
                kind: Some(kind.to_owned()),
                value: Some(write(&*self.value).map_err(serde::ser::Error::custom)?),
                same: None,
            },
        };
        written.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Opaque {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let written = WrittenOpaque::deserialize(d)?;
        if let Some(same) = written.same {
            return crate::world::store::opaque_read(same)
                .ok_or_else(|| D::Error::custom(format!("no kept value {same} before it")));
        }
        let (Some(kind), Some(value)) = (written.kind, written.value) else {
            return Err(D::Error::custom(
                "a kept value says neither what nor which it is",
            ));
        };
        let Some((kind, read, write)) = kind_of(&kind) else {
            return Err(D::Error::custom(format!(
                "no way to read what is kept as {kind}"
            )));
        };
        let made = Opaque {
            value: read(value).map_err(D::Error::custom)?,
            writes: Some((kind, write)),
        };
        crate::world::store::opaque_was_read(made.clone());
        Ok(made)
    }
}

impl std::fmt::Debug for Opaque {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opaque")
    }
}

impl PartialEq for Opaque {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.value, &other.value)
    }
}

/// A direction across `axis`; any, for a ball (which has none).
fn across(axis: Point3) -> Point3 {
    match axis.try_normalize() {
        Some(axis) => axis.any_orthonormal_vector(),
        None => Point3::X,
    }
}

impl Measured {
    /// Where its text stands by itself: off what it measures, by a
    /// share of how large that is (`reach`, for an angle, which has no
    /// size of its own).
    pub fn beside(&self, reach: f64) -> Point3 {
        match self {
            Measured::Length { from, to, .. } => {
                // Off its middle away from the origin — about which a
                // part is mostly made, so mostly off the part — or,
                // where its middle is on a line through the origin along
                // it, any way across.
                let middle = (*from + *to) / 2.0;
                let along = (*to - *from).normalize_or_zero();
                let off = middle - along * middle.dot(along);
                let across = off.try_normalize().unwrap_or_else(|| across(along));
                middle + across * (from.distance(*to) * 0.3 + 1e-9)
            }
            Measured::Diameter {
                centre,
                axis,
                radius,
                ..
            }
            | Measured::Radius {
                centre,
                axis,
                radius,
            } => *centre + across(*axis) * (radius * 1.6),
            Measured::Radial {
                centre,
                axis,
                inner,
                outer,
            } => *centre + across(*axis) * ((inner + outer) / 2.0),
            Measured::Angle { at, first, second } => {
                let between = (*first + *second).normalize_or_zero();
                *at + between * reach
            }
        }
    }
}

impl Annotation {
    /// A size a step holds the model to: `measure` of its arguments,
    /// `value` as it is in the part built, where `measured` says. It
    /// shows on the model's drawing, and on the model where what is
    /// said of it is looked at.
    pub fn held(measured: Measured, value: f64, measure: &crate::Measure, reach: f64) -> Self {
        Self {
            sketch: None,
            at: measured.beside(reach),
            note: Note::Dimension {
                measured,
                value,
                tolerance: measure.tolerance.clone(),
                elsewhere: Vec::new(),
            },
        }
    }

    /// What it says, in a line: `⌀10 H7`, `25 ±0,1`, `Flatness 0,05`,
    /// `Position ⌀0,1 | A | B`, `Datum A`.
    pub fn text(&self) -> String {
        match &self.note {
            Note::Dimension {
                measured,
                value,
                tolerance,
                ..
            } => {
                let prefix = match measured {
                    Measured::Diameter { .. } => "⌀",
                    Measured::Radius { .. } => "R",
                    _ => "",
                };
                let unit = match measured {
                    Measured::Angle { .. } => "°",
                    _ => "",
                };
                let said = format!(
                    "{prefix}{}{unit}{}",
                    number(*value),
                    tolerance.suffix(*value, unit)
                );
                match tolerance {
                    Tolerance::Reference => format!("({said})"),
                    Tolerance::Exact => format!("[{said}]"),
                    _ => said,
                }
            }
            Note::Hole { lines, .. } => lines
                .iter()
                .map(|line| line.iter().map(Callout::said).collect::<String>())
                .collect::<Vec<_>>()
                .join(" "),
            Note::Datum { letter, .. } => format!("Datum {letter}"),
            Note::Geometric {
                characteristic,
                value,
                diametral,
                datums,
                ..
            } => {
                let zone = if *diametral { "⌀" } else { "" };
                let mut text = format!("{} {zone}{}", characteristic.label(), number(*value));
                for datum in datums {
                    text += &format!(" | {datum}");
                }
                text
            }
            Note::Texture { text, .. } => format!("√ {text}"),
        }
    }

    /// The points of the model it is about: where its leaders go.
    pub fn anchors(&self) -> Vec<Point3> {
        match &self.note {
            Note::Dimension { measured, .. } => match measured {
                Measured::Length { from, to, .. } => vec![*from, *to],
                Measured::Diameter { centre, .. }
                | Measured::Radius { centre, .. }
                | Measured::Radial { centre, .. } => {
                    vec![*centre]
                }
                Measured::Angle { at, .. } => vec![*at],
            },
            Note::Datum { on, .. } | Note::Geometric { on, .. } | Note::Texture { on, .. } => {
                vec![*on]
            }
            Note::Hole { centre, .. } => vec![*centre],
        }
    }
}

impl Annotation {
    /// The point of the model its text is kept from where the user
    /// stands it elsewhere: the middle of what it is about. The text
    /// goes along when that moves (a hole placed elsewhere, a longer
    /// part).
    pub fn origin(&self) -> Point3 {
        let anchors = self.anchors();
        anchors.iter().copied().sum::<Point3>() / anchors.len().max(1) as f64
    }
}

/// Where the faces called `faces` in `topo` meet other faces: the rims
/// of a hole whose wall they are — where it is entered, where it comes
/// out — or the ends of a shaft; each edge as points along it, in the
/// model's coordinates. A piece of one of them (`name#2`, what a later
/// step cut it into) is of it too. Nothing where none of them is in
/// `topo` any more.
pub fn rim(topo: &crate::world::Topo, faces: &[String]) -> Vec<Vec<Point3>> {
    use crate::world::topo::{CoedgeKind, EdgeId, FaceId};
    use std::collections::{BTreeMap, BTreeSet};
    let names = topo.names();
    let mine: BTreeSet<FaceId> = faces
        .iter()
        .flat_map(|name| {
            let pieces = format!("{name}#");
            names
                .with_prefix(&pieces)
                .filter_map(|(_, id)| FaceId::try_from(id).ok())
                .chain(topo.resolve::<FaceId>(name))
                .collect::<Vec<_>>()
        })
        .collect();
    if mine.is_empty() {
        return Vec::new();
    }
    let mut face_of_loop = BTreeMap::new();
    for (id, face) in topo.faces().iter() {
        for l in &face.loops {
            face_of_loop.insert(*l, id);
        }
    }
    let mut faces_of_edge: BTreeMap<EdgeId, Vec<FaceId>> = BTreeMap::new();
    for (id, l) in topo.loops().iter() {
        let Some(face) = face_of_loop.get(&id) else {
            continue;
        };
        for c in &l.coedges {
            if let Some(CoedgeKind::Edge { edge, .. }) = topo.coedge(*c).map(|c| c.kind) {
                faces_of_edge.entry(edge).or_default().push(*face);
            }
        }
    }
    faces_of_edge
        .into_iter()
        .filter(|(_, of)| {
            of.iter().any(|f| mine.contains(f)) && of.iter().any(|f| !mine.contains(f))
        })
        .filter_map(|(edge, _)| {
            let edge = topo.edge(edge)?;
            let curve = topo.curve(edge.curve)?;
            const STEPS: usize = 48;
            Some(
                (0..=STEPS)
                    .map(|k| {
                        curve.point_at(edge.t0 + (edge.t1 - edge.t0) * k as f64 / STEPS as f64)
                    })
                    .collect(),
            )
        })
        .collect()
}

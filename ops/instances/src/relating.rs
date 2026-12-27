//! How two things picked one on each of two parts lie to each other: the
//! mates of classic CAD. Each is a vertex, an edge or a face as it is —
//! a point, a line (a straight edge, the axis of a round edge or face) or
//! a plane — and a mate holds one thing between them, no more.

use anyhow::Context;
use workpiece_core::world::{Holds, JointKind, Limits, World};
use workpiece_core::{Axis, Pose};

use crate::Anchor;
use crate::connector::{self, EdgeAt, Snap};
use crate::placing::Mating;

/// What a classic mate holds between its two references.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Relating {
    /// They meet: two planes, two points or two lines are one; a point is
    /// on the line or the plane, a line in the plane.
    #[default]
    Coincident,
    /// Their axes are one.
    Concentric,
    /// Their centres are one, whichever way they look: two round edges held
    /// as by a ball.
    Centred,
    /// They look the same way.
    Parallel,
    /// They are square to each other.
    Perpendicular,
    /// The round one touches the other.
    Tangent,
    /// They are as far apart as its value.
    Distance,
    /// They are at the angle that is its value, in degrees.
    Angle,
}

impl workpiece_core::Choices for Relating {
    const ALL: &'static [Self] = &[
        Relating::Coincident,
        Relating::Concentric,
        Relating::Centred,
        Relating::Parallel,
        Relating::Perpendicular,
        Relating::Tangent,
        Relating::Distance,
        Relating::Angle,
    ];

    fn label(self) -> &'static str {
        match self {
            Relating::Coincident => "Coincident",
            Relating::Concentric => "Concentric",
            Relating::Centred => "Centred",
            Relating::Parallel => "Parallel",
            Relating::Perpendicular => "Perpendicular",
            Relating::Tangent => "Tangent",
            Relating::Distance => "Distance",
            Relating::Angle => "Angle",
        }
    }

    fn icon(self) -> Option<&'static str> {
        Some(match self {
            Relating::Coincident => "rel-coincident",
            Relating::Concentric => "rel-concentric",
            Relating::Centred => "rel-centred",
            Relating::Parallel => "rel-parallel",
            Relating::Perpendicular => "rel-perpendicular",
            Relating::Tangent => "rel-tangent",
            Relating::Distance => "rel-distance",
            Relating::Angle => "rel-angle",
        })
    }
}

/// One reference of a mate, as the geometry has it.
#[derive(Debug, Clone, PartialEq)]
struct Side {
    /// What it can stand for, what it is taken for first before the rest.
    as_: Vec<Holds>,
    /// Whether it goes around an axis.
    around: bool,
    /// The radius of the cylinder it is, and whether that is a bore.
    round: Option<(f64, bool)>,
}

impl Side {
    /// The side `anchor` is, told from `world`.
    fn of(anchor: &Anchor, world: &World) -> Option<Side> {
        let mut within = world;
        for name in &anchor.instance {
            within = &within.instances.get(name)?.world;
        }
        Some(Side {
            as_: connector::holds(within, &anchor.source, &anchor.snap),
            around: matches!(
                anchor.snap,
                Snap::FaceAxis
                    | Snap::ArcCentre
                    | Snap::Datum
                    | Snap::FaceEdge {
                        at: EdgeAt::Centre,
                        ..
                    }
            ),
            round: match anchor.snap {
                Snap::FaceAxis => connector::cylinder(within, &anchor.source),
                _ => None,
            },
        })
    }

    fn can(&self, as_: Holds) -> bool {
        self.as_.contains(&as_)
    }
}

/// The two references of a mate, looked up.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sides(Side, Side);

impl Sides {
    /// Those of `mate`, once both are picked: the first told from
    /// `world`, the second from `placed`, the part itself.
    pub(crate) fn of(mate: &Mating, world: &World, placed: &World) -> Option<Sides> {
        let (onto, with) = mate.pair()?;
        Some(Sides(Side::of(onto, world)?, Side::of(with, placed)?))
    }

    /// What each stands for in the mate `kind`; `None` where that cannot
    /// be between them.
    fn stand(&self, kind: Relating) -> Option<(Holds, Holds)> {
        use Holds::{Line, Plane, Point};
        let Sides(a, b) = self;
        let alike = |ways: &[Holds]| {
            let both = ways.iter().find(|w| a.can(**w) && b.can(**w));
            let first = |s: &Side| s.as_.iter().copied().find(|w| ways.contains(w));
            both.map(|w| (*w, *w)).or_else(|| first(a).zip(first(b)))
        };
        match kind {
            Relating::Coincident | Relating::Distance => alike(&[Plane, Line, Point]),
            Relating::Concentric => {
                (a.can(Line) && b.can(Line) && (a.around || b.around)).then_some((Line, Line))
            }
            Relating::Centred => {
                let round = |s: &Side| s.around && s.can(Point);
                (round(a) && round(b)).then_some((Point, Point))
            }
            Relating::Parallel | Relating::Perpendicular | Relating::Angle => alike(&[Plane, Line]),
            Relating::Tangent => match (a.round, b.round) {
                (Some(_), Some(_)) => Some((Line, Line)),
                (Some(_), None) => b.can(Plane).then_some((Line, Plane)),
                (None, Some(_)) => a.can(Plane).then_some((Plane, Line)),
                (None, None) => None,
            },
        }
    }

    /// The mates that can be between them, in the order they are offered.
    pub(crate) fn fitting(&self) -> Vec<Relating> {
        use workpiece_core::Choices;
        Relating::ALL
            .iter()
            .copied()
            .filter(|kind| self.stand(*kind).is_some())
            .collect()
    }

    /// The mate they are most likely picked for.
    pub(crate) fn likely(&self) -> Relating {
        let Sides(a, b) = self;
        let axes = a.can(Holds::Line) && b.can(Holds::Line);
        if axes && a.around && b.around {
            Relating::Concentric
        } else if (a.round.is_some() || b.round.is_some())
            && self.stand(Relating::Tangent).is_some()
        {
            Relating::Tangent
        } else {
            Relating::Coincident
        }
    }

    /// Whether the mate `kind` holds which way they look to each other:
    /// turned over, the part is the other way round.
    pub(crate) fn aligned(&self, kind: Relating) -> bool {
        let Some((a, b)) = self.stand(kind) else {
            return false;
        };
        match kind {
            Relating::Coincident | Relating::Concentric | Relating::Distance => {
                a == b && a != Holds::Point
            }
            Relating::Parallel => a == b,
            Relating::Perpendicular => a != b,
            Relating::Tangent | Relating::Angle | Relating::Centred => false,
        }
    }

    /// Whether both are planes in the mate `kind`.
    pub(crate) fn flat(&self, kind: Relating) -> bool {
        self.stand(kind) == Some((Holds::Plane, Holds::Plane))
    }

    /// Whether both are cylinders.
    pub(crate) fn rounds(&self) -> bool {
        self.0.round.is_some() && self.1.round.is_some()
    }

    /// Whether a distance between them is off the first, a plane.
    pub(crate) fn measures_off_first(&self) -> bool {
        matches!(self.stand(Relating::Distance), Some((Holds::Plane, _)))
    }

    /// The direction an angle to the second (at `b`) is told from, the
    /// first at `a`: its own, or in the plane one of them is.
    pub(crate) fn angle_from(&self, a: &Pose, b: &Pose) -> Option<glam::DVec3> {
        let (on_a, on_b) = self.stand(Relating::Angle)?;
        let (za, zb) = (a.axis(Axis::Z), b.axis(Axis::Z));
        match on_a {
            _ if on_a == on_b => Some(za),
            Holds::Plane => zb.reject_from_normalized(za).try_normalize(),
            _ => None,
        }
    }

    /// Whether what touches, touches from inside: a shaft in a bore.
    pub(crate) fn nested(&self) -> bool {
        match (self.0.round, self.1.round) {
            (Some((_, a)), Some((_, b))) => a != b,
            _ => false,
        }
    }

    /// What `kind` measures of the two as they lie, the first at `a`, the
    /// second at `b`: how far apart, or at what angle (in degrees).
    pub(crate) fn measured(&self, kind: Relating, a: &Pose, b: &Pose) -> f64 {
        let Some((on_a, on_b)) = self.stand(kind) else {
            return 0.0;
        };
        let (za, zb) = (a.axis(Axis::Z), b.axis(Axis::Z));
        let apart = b.translation() - a.translation();
        if kind == Relating::Angle {
            let cos = za.dot(zb).clamp(-1.0, 1.0);
            return match on_a == on_b {
                true => libm::acos(cos),
                false => libm::asin(cos),
            }
            .to_degrees();
        }
        match (on_a, on_b) {
            (Holds::Plane, _) => apart.dot(za),
            (_, Holds::Plane) => -apart.dot(zb),
            (Holds::Line, _) => apart.reject_from_normalized(za).length(),
            (_, Holds::Line) => apart.reject_from_normalized(zb).length(),
            _ => apart.length(),
        }
    }

    /// What the solver holds for the classic mate `mate`: a joint's kind
    /// and how far, or at what angle.
    pub(crate) fn joint(
        &self,
        mate: &Mating,
        kind: Relating,
    ) -> anyhow::Result<(JointKind, Limits)> {
        use workpiece_core::Choices;
        let (a, b) = self.stand(kind).with_context(|| {
            let not = |s: &Side| s.as_.is_empty();
            if not(&self.0) || not(&self.1) {
                "a mate holds vertices, straight and round edges, and flat and round faces: \
                 one of the two picked is none of these"
                    .to_owned()
            } else {
                format!(
                    "the two picked cannot be {}: choose another mate, or pick others",
                    kind.label().to_lowercase()
                )
            }
        })?;
        let distance = |d: f64| Limits {
            distance: Some((d, d)),
            ..Limits::default()
        };
        let angle = |degrees: f64| {
            let r = degrees.to_radians();
            (
                JointKind::Angled,
                Limits {
                    angle: Some((r, r)),
                    ..Limits::default()
                },
            )
        };
        let apart = JointKind::Apart(a, b);
        Ok(match kind {
            Relating::Coincident | Relating::Concentric | Relating::Centred => {
                (apart, Limits::default())
            }
            Relating::Distance => (apart, distance(mate.value)),
            Relating::Tangent => {
                let far = match (self.0.round, self.1.round) {
                    (Some((a, _)), Some((b, _))) if mate.flip_with => (a - b).abs(),
                    (Some((a, _)), Some((b, _))) => a + b,
                    (Some((r, _)), _) | (_, Some((r, _))) if mate.flip_with => -r,
                    (Some((r, _)), _) | (_, Some((r, _))) => r,
                    (None, None) => 0.0,
                };
                (apart, distance(far))
            }
            // (Told by the normal of a plane, a line in it is square to
            // that.)
            Relating::Parallel => angle(if a == b { 0.0 } else { 90.0 }),
            Relating::Perpendicular => angle(if a == b { 90.0 } else { 0.0 }),
            Relating::Angle if a == b => angle(mate.value),
            Relating::Angle => angle(90.0 - mate.value),
        })
    }
}

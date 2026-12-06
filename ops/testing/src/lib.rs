//! What the tests of the operations on bodies share: sketches, and
//! boxes, cylinders, cones, spheres and tori sketched and extruded or
//! revolved, to start from; and what is checked of what is made.

pub use workpiece_core::math::{Axis, Point2};
pub use workpiece_core::world::ORIGIN;
pub use workpiece_core::world::topo::{BodyId, BodyKind};
pub use workpiece_core::{Measure, Operation, Reference, Source, Standalone};
use workpiece_ops_sketch::SketchArgs;
pub use workpiece_ops_sketch::{Shape, Sketch};
use workpiece_ops_sweep::ExtrudeArgs;
use workpiece_ops_sweep::RevolveArgs;
pub use workpiece_ops_sweep::{Extent, Extrude, Revolve};
pub use workpiece_rasterize::tessellate::volume;
pub use workpiece_shape::bodies::Combine;

/// π.
pub const PI: f64 = std::f64::consts::PI;

/// A sketch `id` on `plane`: a rectangle from `lo` to `hi`, and circles
/// (center, radius).
pub fn sketch(
    b: &mut Standalone,
    id: &str,
    plane: Reference<workpiece_core::world::DatumPlane>,
    rectangle: Option<([f64; 2], [f64; 2])>,
    circles: &[([f64; 2], f64)],
) -> anyhow::Result<()> {
    sketch_step(id, plane, rectangle, circles).apply(b)
}

/// The step of [`sketch`], to apply or to put in a part's program.
pub fn sketch_step(
    id: &str,
    plane: Reference<workpiece_core::world::DatumPlane>,
    rectangle: Option<([f64; 2], [f64; 2])>,
    circles: &[([f64; 2], f64)],
) -> Sketch {
    let mut sketch = SketchArgs::new(id);
    sketch.args.plane = Some(plane);
    let args = &mut sketch.args;
    if let Some((lo, hi)) = rectangle {
        let corners = [
            [lo[0], lo[1]],
            [hi[0], lo[1]],
            [hi[0], hi[1]],
            [lo[0], hi[1]],
        ]
        .map(|p| args.add_point(Point2::from_array(p)));
        for k in 0..4 {
            args.add_line(corners[k], corners[(k + 1) % 4]);
        }
    }
    for &(center, radius) in circles {
        let center = args.add_point(Point2::from_array(center));
        args.add(Shape::Circle { center, radius });
    }
    sketch
}

/// The plane of x and y through the origin.
pub fn xy() -> Reference<workpiece_core::world::DatumPlane> {
    Reference::frame_axis(ORIGIN, Axis::Z)
}

/// A box `base`, 4 × 4 × 2 around the origin (see [`block`]).
pub fn base(b: &mut Standalone) -> anyhow::Result<()> {
    block(b, "base", ORIGIN, [4.0, 4.0, 2.0])
}

/// A frame `name` at `at`, its axes the world's; `name` back, to put
/// shapes on.
pub fn frame_at(b: &mut Standalone, name: &str, at: [f64; 3]) -> String {
    let pose = workpiece_core::Pose::from_translation(workpiece_core::math::Point3::from_array(at));
    let frame = workpiece_core::world::DatumFrame::from_pose(pose).expect("a frame");
    b.world
        .datums
        .insert(name.to_owned(), workpiece_core::world::Datum::Frame(frame));
    name.to_owned()
}

/// A box `id` centred on `frame`, `size` along its x, y and z: a
/// rectangle sketched (`{id}-sketch`) on its xy plane and extruded half
/// each way. Its faces are `{id}/end` (+z), `{id}/start` (−z) and
/// `{id}/side/…`; [`block_face`] names them.
pub fn block(b: &mut Standalone, id: &str, frame: &str, size: [f64; 3]) -> anyhow::Result<()> {
    let (sketch, extrude) = block_steps(id, frame, size);
    sketch.apply(b)?;
    extrude.apply(b)
}

/// The steps of [`block`]: the sketch and its extrusion, to apply or to
/// put in a part's program.
pub fn block_steps(id: &str, frame: &str, size: [f64; 3]) -> (Sketch, Extrude) {
    let [x, y, z] = size.map(|s| s / 2.0);
    let plane = Reference::frame_axis(frame, Axis::Z);
    let sketch = sketch_step(
        &format!("{id}-sketch"),
        plane,
        Some(([-x, -y], [x, y])),
        &[],
    );
    let mut extrude = ExtrudeArgs::of(id, Some(format!("{id}-sketch")), false);
    extrude.args.extent = Extent::Symmetric;
    extrude.args.distance = Measure::new(2.0 * z);
    extrude.args.combine = Combine::NewBody;
    (sketch, extrude)
}

/// The name of the face of [`block`] `id` that a box's face was called:
/// `top` (+z), `bottom`, `front` (+x), `back`, `right` (+y) or `left`.
pub fn block_face(id: &str, which: &str) -> String {
    let side = match which {
        "top" => return format!("{id}/end"),
        "bottom" => return format!("{id}/start"),
        "left" => "e11",
        "front" => "e12",
        "right" => "e13",
        "back" => "e14",
        _ => panic!("a box has no face {which:?}"),
    };
    format!("{id}/side/{side}")
}

/// A cylinder `id` standing on `frame`, along its z: a circle sketched
/// (`{id}-sketch`) on its xy plane and extruded. Its faces are
/// `{id}/start` (the bottom), `{id}/end` (the top) and the wall
/// [`cylinder_wall`].
pub fn cylinder(
    b: &mut Standalone,
    id: &str,
    frame: &str,
    radius: f64,
    height: f64,
) -> anyhow::Result<()> {
    let (sketch, extrude) = cylinder_steps(id, frame, radius, height);
    sketch.apply(b)?;
    extrude.apply(b)
}

/// The steps of [`cylinder`]: the sketch and its extrusion, to apply or
/// to put in a part's program.
pub fn cylinder_steps(id: &str, frame: &str, radius: f64, height: f64) -> (Sketch, Extrude) {
    let plane = Reference::frame_axis(frame, Axis::Z);
    let sketch = sketch_step(
        &format!("{id}-sketch"),
        plane,
        None,
        &[([0.0, 0.0], radius)],
    );
    let mut extrude = ExtrudeArgs::of(id, Some(format!("{id}-sketch")), false);
    extrude.args.distance = Measure::new(height);
    extrude.args.combine = Combine::NewBody;
    (sketch, extrude)
}

/// The name of the wall of [`cylinder`] `id`.
pub fn cylinder_wall(id: &str) -> String {
    format!("{id}/side/e8")
}

/// A solid `id` turned all the way around the z axis of `frame` from the
/// outline drawn in its zx plane: `points` (distance from the axis,
/// height) joined by lines, `arcs` (centre, start, end) counter-clockwise
/// in the sketch's (u, v), which is (height, distance), and a `circle`.
fn turned(
    b: &mut Standalone,
    id: &str,
    frame: &str,
    points: &[[f64; 2]],
    arcs: &[([f64; 2], [f64; 2], [f64; 2])],
    circle: Option<([f64; 2], f64)>,
) -> anyhow::Result<()> {
    // (The plane square to y has z for its u and x for its v.)
    let along = |[r, h]: [f64; 2]| Point2::new(h, r);
    let mut s = SketchArgs::new(format!("{id}-sketch"));
    s.args.plane = Some(Reference::frame_axis(frame, Axis::Y));
    let args = &mut s.args;
    let ids: Vec<_> = points.iter().map(|&p| args.add_point(along(p))).collect();
    for k in 0..ids.len().saturating_sub(1) {
        args.add_line(ids[k], ids[k + 1]);
    }
    for &(c, from, to) in arcs {
        let [c, from, to] = [c, from, to].map(|p| args.add_point(along(p)));
        args.add(Shape::Arc {
            center: c,
            start: from,
            end: to,
        });
    }
    if let Some((c, radius)) = circle {
        let center = args.add_point(along(c));
        args.add(Shape::Circle { center, radius });
    }
    s.apply(b)?;
    let mut revolve = RevolveArgs::of(id, Some(format!("{id}-sketch")), false);
    revolve.args.axis = Some(Reference::frame_axis(frame, Axis::Z));
    revolve.args.combine = Combine::NewBody;
    revolve.apply(b)
}

/// A cone `id` standing on `frame`, along its z: `radius` at its foot,
/// `top` (nothing for a point) `height` up, revolved from its outline.
pub fn cone(
    b: &mut Standalone,
    id: &str,
    frame: &str,
    radius: f64,
    top: f64,
    height: f64,
) -> anyhow::Result<()> {
    let mut points = vec![[0.0, 0.0], [radius, 0.0], [top, height], [0.0, height]];
    if top == 0.0 {
        points.pop();
    }
    points.push([0.0, 0.0]);
    turned(b, id, frame, &points, &[], None)
}

/// A sphere `id` of `radius` centred on `frame`, its poles on its z
/// axis: a half disk revolved.
pub fn sphere(b: &mut Standalone, id: &str, frame: &str, radius: f64) -> anyhow::Result<()> {
    turned(
        b,
        id,
        frame,
        &[[0.0, radius], [0.0, -radius]],
        &[([0.0, 0.0], [0.0, radius], [0.0, -radius])],
        None,
    )
}

/// A torus `id` around the z axis of `frame`, through its centre: a
/// circle of radius `tube`, `radius` from the axis, revolved.
pub fn torus(
    b: &mut Standalone,
    id: &str,
    frame: &str,
    radius: f64,
    tube: f64,
) -> anyhow::Result<()> {
    turned(b, id, frame, &[], &[], Some(([radius, 0.0], tube)))
}

/// The body called `name`.
pub fn body(b: &Standalone, name: &str) -> BodyId {
    b.world.topo.resolve(name).expect("the body")
}

/// Fails unless `got` is within `within` of `wanted`.
pub fn close(got: f64, wanted: f64, within: f64) {
    assert!((got - wanted).abs() <= within, "{got} is not {wanted}");
}

/// Fails unless what was built is sound.
pub fn check(b: &Standalone) {
    assert_eq!(b.world.topo.validate(), Ok(()));
}

/// The names of the edges of `body` that `pick` takes by their ends.
pub fn edges_where(
    b: &Standalone,
    name: &str,
    pick: impl Fn(workpiece_core::math::Point3, workpiece_core::math::Point3) -> bool,
) -> Vec<Source> {
    let topo = &b.world.topo;
    let solid = workpiece_boolean::read(topo, body(b, name)).unwrap();
    solid
        .edges
        .iter()
        .filter(|e| {
            pick(
                solid.vertices[e.ends[0]].point,
                solid.vertices[e.ends[1]].point,
            )
        })
        .map(|e| Source::Topology(e.name.clone().unwrap()))
        .collect()
}

/// The volume and area of `solid`, which has to be a valid closed one.
pub fn sound(solid: &workpiece_boolean::Solid) -> anyhow::Result<(f64, f64)> {
    let mut topo = workpiece_core::world::topo::Topo::new();
    workpiece_boolean::write(&mut topo, solid, "it")?;
    assert_eq!(topo.validate(), Ok(()));
    let m = workpiece_boolean::measure(solid);
    Ok((m.volume, m.area))
}

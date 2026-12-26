//! What components are put together from: plates, blocks and turned
//! bodies made straight from their outlines (nothing is cut or joined, so
//! that they build at once), and the ports and frames that come with
//! them.

use std::f64::consts::TAU;

use workpiece_boolean::Solid;
use workpiece_core::Pose;
use workpiece_core::math::{Point2, Point3, from_angle};
use workpiece_core::world::topo::{Curve2, Topo};
use workpiece_core::world::wiring::{Fitting, Pin};
use workpiece_core::world::{
    DatumPlane, Look, Port, Profile, ProfileEdge, ProfileRegion, ProfileVertex,
};
use workpiece_shape::sweep::{self, Make};
use workpiece_shape::swept::{Outline, swept};

use crate::standard::{Corner, arc, turned};

/// A closed outline in a plane.
#[derive(Debug, Clone)]
pub enum Ring {
    /// A rectangle about its middle, its corners rounded.
    Rect([f64; 2], [f64; 2], f64),
    /// A circle.
    Circle([f64; 2], f64),
    /// A polygon through its corners, counter-clockwise.
    Polygon(Vec<[f64; 2]>),
    /// Round ends about two points, straight between them, the end about
    /// each as wide as its radius.
    Arm([f64; 2], f64, [f64; 2], f64),
}

impl Ring {
    /// Its corners, counter-clockwise, each with the centre of the arc to
    /// the next.
    fn corners(&self) -> Vec<(Point2, Option<Point2>)> {
        let p = Point2::from_array;
        match self {
            Ring::Rect(middle, size, radius) => {
                let (m, h) = (p(*middle), p(*size) / 2.0);
                let r = radius.min(h.x.min(h.y) * 0.999);
                let signs = [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)];
                let mut out = Vec::new();
                for (k, (x, y)) in signs.into_iter().enumerate() {
                    let corner = m + Point2::new(x * h.x, y * h.y);
                    if r <= 1e-9 {
                        out.push((corner, None));
                        continue;
                    }
                    let centre = m + Point2::new(x * (h.x - r), y * (h.y - r));
                    let start = from_angle(TAU / 4.0 * (k as f64 - 1.0));
                    out.push((centre + start * r, Some(centre)));
                    out.push((centre + start.perp() * r, None));
                }
                out
            }
            Ring::Circle(middle, r) => {
                let m = p(*middle);
                (0..4)
                    .map(|k| (m + from_angle(TAU / 4.0 * f64::from(k)) * *r, Some(m)))
                    .collect()
            }
            Ring::Polygon(corners) => corners.iter().map(|c| (p(*c), None)).collect(),
            Ring::Arm(a, ra, b, rb) => {
                let (a, b) = (p(*a), p(*b));
                let along = b - a;
                // (Where the straight sides touch both circles.)
                let lean = libm::acos(((ra - rb) / along.length()).clamp(-1.0, 1.0));
                let base = libm::atan2(along.y, along.x);
                let at = |c: Point2, r: f64, angle: f64| c + from_angle(base + angle) * r;
                let back = a - along.normalize() * *ra;
                let front = b + along.normalize() * *rb;
                vec![
                    (at(b, *rb, -lean), Some(b)),
                    (front, Some(b)),
                    (at(b, *rb, lean), None),
                    (at(a, *ra, lean), Some(a)),
                    (back, Some(a)),
                    (at(a, *ra, -lean), None),
                ]
            }
        }
    }
}

/// What a body is made of and its colour.
pub type Stuff = (&'static str, [u8; 3]);

/// Black plastic: housings.
pub const BLACK: Stuff = ("ABS, black", [28, 28, 30]);
/// White plastic.
pub const WHITE: Stuff = ("ABS", [232, 230, 222]);
/// Grey plastic.
pub const GREY: Stuff = ("ABS", [120, 124, 130]);
/// Yellow plastic.
pub const YELLOW: Stuff = ("ABS", [240, 196, 40]);
/// Red plastic.
pub const RED: Stuff = ("ABS", [196, 40, 36]);
/// Orange plastic.
pub const ORANGE: Stuff = ("ABS", [236, 120, 32]);
/// Blue plastic.
pub const BLUE: Stuff = ("ABS", [36, 84, 168]);
/// Green plastic.
pub const GREEN: Stuff = ("ABS", [46, 140, 84]);
/// Clear plastic.
pub const CLEAR: Stuff = ("Polycarbonate", [214, 228, 236]);
/// Steel.
pub const STEEL: Stuff = ("Steel", [150, 154, 160]);
/// Aluminium.
pub const ALUMINIUM: Stuff = ("Aluminium", [202, 205, 210]);
/// Black aluminium.
pub const ANODISED: Stuff = ("Aluminium", [44, 46, 52]);
/// Brass.
pub const BRASS: Stuff = ("Brass", [201, 170, 92]);
/// Gold-plated contacts.
pub const GOLD: Stuff = ("Brass", [230, 190, 95]);
/// Copper.
pub const COPPER: Stuff = ("Copper", [196, 118, 82]);
/// Rubber.
pub const RUBBER: Stuff = ("Rubber", [38, 38, 40]);
/// Carbon fibre.
pub const CARBON: Stuff = ("Carbon fibre", [40, 42, 46]);

/// A component as it is put together.
pub struct Kit {
    id: String,
    /// Its bodies: each with its name and how it looks.
    pub bodies: Vec<(Solid, String, Look)>,
    /// Its ports, by name.
    pub ports: Vec<(String, Port)>,
    /// Its frames, by name: its mounting holes, its shaft.
    pub frames: Vec<(String, Pose)>,
}

/// The frame at `at` whose z is `out`, its x along `x` as nearly as that
/// allows.
pub fn frame(at: Point3, out: Point3, x: Point3) -> Pose {
    let z = out.normalize_or(Point3::Z);
    let x = x
        .reject_from_normalized(z)
        .try_normalize()
        .unwrap_or_else(|| z.any_orthonormal_vector());
    Pose::from_axes(at, x, z.cross(x))
}

impl Kit {
    /// An empty one, its bodies called after `id`.
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            bodies: Vec::new(),
            ports: Vec::new(),
            frames: Vec::new(),
        }
    }

    /// The name of the next body: the first is called as the part.
    fn name(&self, name: &str) -> String {
        if self.bodies.is_empty() {
            return self.id.clone();
        }
        let taken = |n: &String| self.bodies.iter().any(|b| b.1 == *n);
        let plain = format!("{}/{name}", self.id);
        if !taken(&plain) {
            return plain;
        }
        (2..)
            .map(|k| format!("{plain}{k}"))
            .find(|n| !taken(n))
            .expect("unbounded range")
    }

    /// Adds `solid`.
    pub fn put(&mut self, name: String, solid: Solid, stuff: Stuff) {
        let look = Look {
            material: Some(stuff.0.into()),
            colour: Some(stuff.1),
            ..Look::default()
        };
        self.bodies.push((solid, name, look));
    }

    /// Adds what the outlines `around` (apart from each other) with the
    /// `holes` in them sweep up the z of `on`, from `range.0` to
    /// `range.1`: one body.
    pub fn plate_on(
        &mut self,
        name: &str,
        on: Pose,
        around: &[Ring],
        holes: &[Ring],
        range: (f64, f64),
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        let plane = DatumPlane::new(Point3::ZERO, Point3::Z, Point3::X)?;
        let mut profile = Profile::new(plane);
        let mut walks = Vec::new();
        for (ring, hole) in around
            .iter()
            .map(|r| (r, false))
            .chain(holes.iter().map(|r| (r, true)))
        {
            let corners = ring.corners();
            let (first, n) = (profile.vertices.len(), corners.len());
            let mut walk = Vec::new();
            for (k, &(p, centre)) in corners.iter().enumerate() {
                let next = corners[(k + 1) % n].0;
                profile.vertices.push(ProfileVertex {
                    name: format!("v{}", first + k),
                    point: p,
                    tolerance: 1e-9,
                });
                let e = profile.edges.len();
                profile.edges.push(ProfileEdge {
                    name: format!("e{e}"),
                    entity: format!("e{e}"),
                    span: (0.0, 1.0),
                    curve: match centre {
                        None => Curve2::line(p, next)?,
                        Some(centre) => arc(centre, p, next, true)?,
                    },
                    t0: 0.0,
                    t1: 1.0,
                    start: first + k,
                    end: first + (k + 1) % n,
                    tolerance: 1e-9,
                });
                walk.push((e, hole));
            }
            if hole {
                walk.reverse();
            } else {
                profile.regions.push(ProfileRegion {
                    outer: walk.clone(),
                    holes: Vec::new(),
                    area: 0.0,
                });
            }
            walks.push(walk);
        }
        let name = self.name(name);
        let mut scratch = Topo::new();
        let body = sweep::extrude(
            &mut scratch,
            &name,
            &profile,
            &walks,
            true,
            range,
            Make::Solid,
        )?;
        let solid = workpiece_boolean::read(&scratch, body)?;
        let solid = if on == Pose::IDENTITY {
            solid
        } else {
            solid.moved(&|p| on.transform_point(p))?
        };
        self.put(name, solid, stuff);
        Ok(())
    }

    /// [`plate_on`](Self::plate_on) the xy plane, one outline.
    pub fn plate(
        &mut self,
        name: &str,
        around: Ring,
        holes: &[Ring],
        range: (f64, f64),
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        self.plate_on(name, Pose::IDENTITY, &[around], holes, range, stuff)
    }

    /// Adds a block standing at `at` (the middle of its foot), as large
    /// as `size`.
    pub fn block(
        &mut self,
        name: &str,
        at: [f64; 3],
        size: [f64; 3],
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        self.plate(
            name,
            Ring::Rect([at[0], at[1]], [size[0], size[1]], 0.0),
            &[],
            (at[2], at[2] + size[2]),
            stuff,
        )
    }

    /// Adds a round body about the z of `on`, of the diameter `across`
    /// and with a bore if `bore` is any.
    pub fn round_on(
        &mut self,
        name: &str,
        on: Pose,
        (across, bore): (f64, f64),
        range: (f64, f64),
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        let hole = (bore > 0.0).then_some(Ring::Circle([0.0; 2], bore / 2.0));
        self.plate_on(
            name,
            on,
            &[Ring::Circle([0.0; 2], across / 2.0)],
            hole.as_slice(),
            range,
            stuff,
        )
    }

    /// [`round_on`](Self::round_on) the xy plane.
    pub fn round(
        &mut self,
        name: &str,
        across: (f64, f64),
        range: (f64, f64),
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        self.round_on(name, Pose::IDENTITY, across, range, stuff)
    }

    /// Adds what turning the closed outline through `corners` (radius and
    /// height, counter-clockwise, on straight sides) about the z of `on`
    /// makes.
    pub fn turn_on(
        &mut self,
        name: &str,
        on: Pose,
        corners: &[[f64; 2]],
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        let corners: Vec<Corner> = corners
            .iter()
            .map(|c| (Point2::from_array(*c), None))
            .collect();
        self.turn_arcs(name, on, &corners, stuff)
    }

    /// [`turn_on`](Self::turn_on) with arcs among its sides.
    pub fn turn_arcs(
        &mut self,
        name: &str,
        on: Pose,
        corners: &[Corner],
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        let name = self.name(name);
        let solid = turned(&name, corners)?;
        let solid = if on == Pose::IDENTITY {
            solid
        } else {
            solid.moved(&|p| on.transform_point(p))?
        };
        self.put(name, solid, stuff);
        Ok(())
    }

    /// Adds `count` blades about z, each from the radius `from` to `to`,
    /// pitched to screw forward by `pitch` in a turn and as wide as
    /// `chord` says at a share of its length; `thick` is how thick it is
    /// for its width. Joined to the body made last, the hub.
    pub fn blades(
        &mut self,
        count: usize,
        (from, to): (f64, f64),
        height: f64,
        pitch: f64,
        (chord, thick): (&dyn Fn(f64) -> f64, f64),
    ) -> anyhow::Result<()> {
        use workpiece_core::world::topo::Curve3;
        let curved = (2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], 3);
        // (Over it, its blunt trailing edge, under it.)
        let sides = vec![curved.clone(), (1, vec![0.0, 0.0, 1.0, 1.0], 2), curved];
        let section = |share: f64| -> Vec<(Point2, f64)> {
            let r = from + (to - from) * share;
            let lean = workpiece_core::math::from_angle(libm::atan2(pitch, TAU * r));
            let c = chord(share);
            // (Flat below, hollow a little; round above.)
            let at = |x: f64, y: f64| (lean.rotate(Point2::new(x * c, y * c * thick)), 1.0);
            vec![
                at(0.45, 0.0),
                at(0.05, 2.0),
                at(-0.55, 0.25),
                at(-0.55, 0.25),
                at(-0.55, 0.0),
                at(-0.55, 0.0),
                at(0.0, 0.2),
                at(0.45, 0.0),
            ]
        };
        anyhow::ensure!(to > from, "a blade has some length");
        let Some((mut hub, name, look)) = self.bodies.pop() else {
            anyhow::bail!("blades go on a hub");
        };
        for k in 0..count {
            let way = from_angle(TAU * k as f64 / count as f64).extend(0.0);
            let up = Point3::new(0.0, 0.0, height);
            let path = Curve3::line(way * from + up, way * to + up)?;
            let blade = swept(
                &format!("{name}/blade/{k}"),
                &Outline {
                    sides: sides.clone(),
                    at: &section,
                },
                &path,
                path.domain(),
                Point3::Z,
                to * 2.0,
            )?;
            hub = workpiece_boolean::combine(workpiece_boolean::Op::Union, &hub, &blade)?.solid;
        }
        self.bodies.push((hub, name, look));
        Ok(())
    }

    /// Turns the last body into its mirror image in the zx plane.
    pub fn mirror_last(&mut self) -> anyhow::Result<()> {
        let Some((solid, name, look)) = self.bodies.pop() else {
            anyhow::bail!("no body to mirror");
        };
        let image = solid.mapped(&|p| Point3::new(p.x, -p.y, p.z), true, 1.0)?;
        self.bodies.push((image, name, look));
        Ok(())
    }

    /// Adds the port `name` at `at`, a wire leaving it along `out`; its
    /// pins, in the connector's order, along `x` in `rows` rows.
    #[allow(clippy::too_many_arguments)]
    pub fn port(
        &mut self,
        name: &str,
        at: [f64; 3],
        out: Point3,
        x: Point3,
        connector: &str,
        pins: &str,
        rows: usize,
    ) {
        let pitch = Fitting::read(connector).map_or(2.54, |f| f.family.pitch);
        let pins = Pin::list(pins, pitch, rows);
        self.ports.push((
            name.to_owned(),
            Port {
                pins,
                ..Port::new(frame(Point3::from_array(at), out, x), connector)
            },
        ));
    }

    /// Adds the port `name` at the end of a lead of its own that leaves
    /// the part at `at` along `out`, `long`.
    pub fn lead(
        &mut self,
        name: &str,
        at: [f64; 3],
        out: Point3,
        connector: &str,
        pins: &str,
        long: f64,
    ) {
        self.port(name, at, out, Point3::Z.cross(out), connector, pins, 1);
        if let Some((_, port)) = self.ports.last_mut() {
            port.tail = Some(long);
            // (They leave the part side by side, near each other.)
            for pin in &mut port.pins {
                pin.at = [0.0; 2];
            }
        }
    }

    /// Adds a frame at `at`, its z along `out`.
    pub fn frame(&mut self, name: &str, at: [f64; 3], out: Point3) {
        self.frames.push((
            name.to_owned(),
            frame(Point3::from_array(at), out, Point3::X),
        ));
    }

    /// Adds a frame for each of `holes`, numbered, on top of what is
    /// `high`.
    pub fn holes(&mut self, holes: &[[f64; 2]], high: f64) {
        for (k, [x, y]) in holes.iter().enumerate() {
            self.frame(&format!("hole/{}", k + 1), [*x, *y, high], Point3::Z);
        }
    }

    /// Adds a male pin header (with `sockets`, a female one) standing at
    /// `at` (its middle) along `up`, its rows along `x`, and its port.
    #[allow(clippy::too_many_arguments)]
    pub fn header(
        &mut self,
        name: &str,
        at: [f64; 3],
        up: Point3,
        x: Point3,
        pins: &str,
        rows: usize,
        sockets: bool,
    ) -> anyhow::Result<()> {
        let count = pins.split(',').count();
        let long = count.div_ceil(rows) as f64 * 2.54;
        let at = Point3::from_array(at);
        let base = frame(at, up, x);
        let places: Vec<[f64; 2]> = Pin::list(pins, 2.54, rows).iter().map(|p| p.at).collect();
        let square = |size: f64| -> Vec<Ring> {
            places
                .iter()
                .map(|p| Ring::Rect(*p, [size, size], 0.0))
                .collect()
        };
        let body = [Ring::Rect([0.0; 2], [long, rows as f64 * 2.54], 0.0)];
        let (high, half) = if sockets {
            self.plate_on(name, base, &body, &square(0.8), (0.0, 8.5), BLACK)?;
            (8.5, "female")
        } else {
            self.plate_on(name, base, &body, &[], (0.0, 2.5), BLACK)?;
            self.plate_on(
                &format!("{name}/pins"),
                base,
                &square(0.64),
                &[],
                (2.5, 8.5),
                GOLD,
            )?;
            // (A plug's sockets go down on the pins to the base.)
            (2.5, "male")
        };
        self.port(
            name,
            (at + up * high).to_array(),
            up,
            x,
            &format!("Dupont {count}-pin {half}"),
            pins,
            rows,
        );
        Ok(())
    }

    /// Adds a connector's housing at the edge of a board on the height
    /// `on`, as large as `size` (along the edge, back from its mouth,
    /// high), its mouth at `at`, facing `out`, and its port.
    #[allow(clippy::too_many_arguments)]
    pub fn socket(
        &mut self,
        name: &str,
        at: [f64; 2],
        on: f64,
        out: Point3,
        size: [f64; 3],
        stuff: Stuff,
        connector: &str,
        pins: &str,
    ) -> anyhow::Result<()> {
        let mouth = Point3::new(at[0], at[1], on);
        if out.z.abs() > 0.5 {
            // (Plugged into from above.)
            self.block(name, mouth.to_array(), size, stuff)?;
            let top = mouth + Point3::Z * size[2];
            self.port(name, top.to_array(), out, Point3::X, connector, pins, 1);
            return Ok(());
        }
        let x = Point3::Z.cross(out);
        let base = frame(mouth - out * size[1] / 2.0, Point3::Z, x);
        self.plate_on(
            name,
            base,
            &[Ring::Rect([0.0; 2], [size[0], size[1]], 0.0)],
            &[],
            (0.0, size[2]),
            stuff,
        )?;
        self.port(
            name,
            (mouth + Point3::Z * size[2] / 2.0).to_array(),
            out,
            x,
            connector,
            pins,
            1,
        );
        Ok(())
    }

    /// Adds a row of solder pads on the height `on`, its middle at `at`,
    /// `step` from pad to pad along `x`, a wire leaving them along `out`,
    /// and its port.
    #[allow(clippy::too_many_arguments)]
    pub fn pads(
        &mut self,
        name: &str,
        at: [f64; 2],
        on: f64,
        (x, step): (Point3, f64),
        out: Point3,
        pins: &str,
    ) -> anyhow::Result<()> {
        let count = pins.split(',').count();
        let base = frame(Point3::new(at[0], at[1], on), Point3::Z, x);
        let place = |k: usize| [(k as f64 - (count as f64 - 1.0) / 2.0) * step, 0.0];
        let size = (step * 0.7).min(2.5);
        let rings: Vec<Ring> = (0..count)
            .map(|k| Ring::Rect(place(k), [size, size], 0.0))
            .collect();
        self.plate_on(name, base, &rings, &[], (0.0, 0.1), GOLD)?;
        let port = Point3::new(at[0], at[1], on + 0.1);
        self.port(
            name,
            port.to_array(),
            out,
            x,
            &format!("Solder pad {count}-pin"),
            pins,
            1,
        );
        if let Some((_, port)) = self.ports.last_mut() {
            for (k, pin) in port.pins.iter_mut().enumerate() {
                pin.at = place(k);
            }
        }
        Ok(())
    }

    /// Adds a screw terminal on the height `on`, its mouth at `at`,
    /// facing `out`, `pitch` from pole to pole, and its port.
    #[allow(clippy::too_many_arguments)]
    pub fn terminal(
        &mut self,
        name: &str,
        at: [f64; 2],
        on: f64,
        out: Point3,
        pitch: f64,
        pins: &str,
        stuff: Stuff,
    ) -> anyhow::Result<()> {
        let count = pins.split(',').count();
        let size = [count as f64 * pitch, pitch * 1.5, pitch * 1.9];
        self.socket(
            name,
            at,
            on,
            out,
            size,
            stuff,
            &format!("Screw terminal {count}-pin"),
            pins,
        )?;
        // The screws on top, and the wires' way in low on the front.
        let x = Point3::Z.cross(out);
        let middle = Point3::new(at[0], at[1], on + size[2]) - out * size[1] / 2.0;
        let screws: Vec<Ring> = (0..count)
            .map(|k| {
                let across = (k as f64 - (count as f64 - 1.0) / 2.0) * pitch;
                Ring::Circle([across, 0.0], pitch * 0.33)
            })
            .collect();
        self.plate_on(
            &format!("{name}/screws"),
            frame(middle, Point3::Z, x),
            &screws,
            &[],
            (0.0, 0.3),
            STEEL,
        )?;
        if let Some((_, port)) = self.ports.last_mut() {
            let low = Point3::new(at[0], at[1], on + pitch * 0.55);
            port.frame = frame(low, out, x);
            for (k, pin) in port.pins.iter_mut().enumerate() {
                pin.at = [(k as f64 - (count as f64 - 1.0) / 2.0) * pitch, 0.0];
            }
        }
        Ok(())
    }
}

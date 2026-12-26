//! [`MirrorPart`]: a placed part's mirror image in a plane.

use std::sync::Arc;

use anyhow::Context;
use workpiece_core::math::Point3;
use workpiece_core::world::topo::BodyKind;
use workpiece_core::world::{Connector, DatumPlane, Instance, Joint, JointKind, Limits};
use workpiece_core::{Builder, Operation, Pose, Reference};

/// The part mirrored, and the plane it is mirrored in.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct MirrorPartArgs {
    /// The instance that is mirrored: a part placed in this one.
    #[arg(with = "part_field")]
    pub of: Option<String>,
    /// The plane.
    pub plane: Option<Reference<DatumPlane>>,
}

/// Places the mirror image of a placed part: an instance named after
/// the operation's id whose bodies are the part's, mirrored, on the
/// other side of the plane. It is fastened to the part it mirrors.
pub type MirrorPart = workpiece_core::Step<MirrorPartArgs>;

/// The part `world` with its bodies mirrored in its own xy plane.
pub fn image(world: &workpiece_core::World) -> anyhow::Result<workpiece_core::World> {
    let mut image = world.clone();
    let bodies: Vec<_> = image
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == BodyKind::Solid)
        .map(|(id, _)| id)
        .collect();
    for body in bodies {
        let name = image.topo.name_of(body).unwrap_or("body").to_owned();
        let solid = workpiece_boolean::read(&image.topo, body)?;
        let flipped = solid.mapped(&|p| Point3::new(p.x, p.y, -p.z), true, 1.0)?;
        workpiece_boolean::remove(&mut image.topo, body);
        workpiece_boolean::write(&mut image.topo, &flipped, &name)?;
    }
    // (It is known by a stamp of its own: what is kept of the part by the
    // part's, as where its faces are, is not so of its image.)
    if image.stamp != 0 {
        image.stamp = (image.stamp ^ 0x6d69_7272_6f72)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .max(1);
    }
    Ok(image)
}

impl Operation for MirrorPartArgs {
    const KIND: &'static str = "MirrorPart";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        // (Nothing is changed here: what it makes is put in by the
        // builder.)
        let mut out = workpiece_boolean::Out::default();
        let args = self;
        let of = args.of.as_ref().context("pick the part to mirror")?;
        let plane = args.plane.as_ref().context("pick the plane to mirror in")?;
        let plane = builder.resolve(plane)?;
        anyhow::ensure!(
            !builder.peek().instances.contains_key(id),
            "instance {:?} exists",
            id
        );
        let first = builder
            .placed(of)
            .with_context(|| format!("there is no placed part {of:?}"))?
            .clone();
        anyhow::ensure!(
            first.world.instances.is_empty(),
            "{of} places parts of its own: an assembly is not mirrored yet"
        );
        // The part's own bodies, mirrored in its xy plane; then placed
        // so that all of it is the part's image in the plane.
        let image = image(&first.world)?;
        let (origin, normal) = (plane.origin(), plane.normal());
        let point = |p: Point3| p - normal * (2.0 * (p - origin).dot(normal));
        let way = |v: Point3| v - normal * (2.0 * v.dot(normal));
        let pose = Pose::from_axes(
            point(first.pose.transform_point(Point3::ZERO)),
            way(first.pose.transform_vector(Point3::X)),
            way(first.pose.transform_vector(Point3::Y)),
        );
        let mirrored = Instance {
            pose,
            world: Arc::new(image),
            fixed: false,
            assembling: Default::default(),
        };
        out.made.instances.push((id.to_owned(), Some(mirrored)));
        // Fastened to the part it mirrors: it goes where that goes.
        out.made.joints.push(Joint {
            name: id.to_owned(),
            kind: JointKind::Fastened,
            a: Connector {
                instance: Some(of.clone()),
                frame: first.pose.inverse() * pose,
            },
            b: Connector {
                instance: Some(id.to_owned()),
                frame: Pose::IDENTITY,
            },
            limits: Limits::default(),
        });
        Ok(out.made)
    }

    fn image_of(&self) -> Option<&str> {
        self.of.as_deref()
    }

    fn summary(&self) -> String {
        format!("of {}", self.of.as_deref().unwrap_or("nothing yet"))
    }
}

/// The part, clicked in the view.
fn part_field(
    args: &MirrorPartArgs,
    context: &workpiece_core::EditContext<'_>,
) -> Vec<workpiece_core::Widget<MirrorPartArgs>> {
    let with = args.clone();
    vec![crate::placed_part::field(
        args.of.as_deref(),
        context,
        move |of| MirrorPartArgs {
            of: Some(of),
            ..with.clone()
        },
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use workpiece_core::world::ORIGIN;
    use workpiece_core::{Axis, Standalone};

    #[test]
    fn placed_parts_are_mirrored_in_planes() -> anyhow::Result<()> {
        // A part with a box off to one side, placed 5 along x: its image
        // in the yz plane is 5 the other way, the box on the other side.
        let mut part = Standalone::new();
        let off = workpiece_ops_testing::frame_at(&mut part, "off", [1.0, 2.0, 3.0]);
        workpiece_ops_testing::block(&mut part, "box", &off, [1.0; 3])?;
        part.world.stamp = 7;
        let mut b = Standalone::new();
        b.world.instances.insert(
            "one".into(),
            Instance {
                pose: Pose::from_translation(Point3::new(5.0, 0.0, 0.0)),
                world: Arc::new(part.world),
                fixed: true,
                assembling: Default::default(),
            },
        );
        MirrorPart {
            id: "other".into(),
            args: MirrorPartArgs {
                of: Some("one".into()),
                plane: Some(Reference::frame_axis(ORIGIN, Axis::X)),
            },
        }
        .apply(&mut b)?;
        let image = &b.world.instances["other"];
        assert_eq!(image.world.topo.validate(), Ok(()));
        assert_ne!(image.world.stamp, b.world.instances["one"].world.stamp);
        let body = image.world.topo.resolve("box").expect("the box");
        let solid = workpiece_boolean::read(&image.world.topo, body)?;
        let measured = workpiece_boolean::measure(&solid);
        assert!((measured.volume - 1.0).abs() < 1e-9, "{}", measured.volume);
        let centre = image.pose.transform_point(measured.centre);
        assert!(
            centre.distance(Point3::new(-6.0, 2.0, 3.0)) < 1e-9,
            "{centre}"
        );
        assert_eq!(b.world.joints.len(), 1);
        Ok(())
    }
}

//! Sweep: a section carried along a path, kept upright as asked, or
//! along rails that turn it, scale it and change its shape.

use anyhow::Context;
use workpiece_core::world::DatumAxis;
use workpiece_core::{Anything, Builder, Measure, Operation, Reference, Source};
use workpiece_shape::bodies::{self, Combine, Joined};
use workpiece_shape::swept::{Shaping, along_rails, through_open_sections, through_sections};

use crate::swept_loft::{Curves, Rail, Role, Section, SweptLoftArgs, curves_of, plane_normal};

/// How a section carried along one path is kept upright.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Upright {
    /// It never turns about the path (the rotation-minimizing frame):
    /// the least twist there can be.
    #[default]
    LeastTwist,
    /// Its up stays along an axis, as nearly as the path allows.
    Axis,
}

impl workpiece_core::arguments::Choices for Upright {
    const ALL: &'static [Self] = &[Self::LeastTwist, Self::Axis];

    fn label(self) -> &'static str {
        match self {
            Self::LeastTwist => "Least twist",
            Self::Axis => "Along an axis",
        }
    }
}

/// What a sweep carries, along what, and how.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct SweepArgs {
    /// The section: a sketch (its areas; for a surface its curves, open
    /// too), a face (its outline), or curves one after the other.
    #[arg(required = "pick the section to sweep")]
    pub section: Vec<Reference<Anything>>,
    /// The path: curves one after the other (a sketch's, edges, curve
    /// bodies).
    #[arg(required = "pick the path to sweep along")]
    pub path: Vec<Reference<Anything>>,
    /// Rails besides the path, each one curve: the first turns the
    /// section with it (and scales it, if asked); points of the section
    /// on others follow them, changing its shape.
    #[serde(default)]
    pub rails: Vec<Reference<Anything>>,
    /// How the section is kept upright along the path alone.
    #[serde(default)]
    #[arg(choice, label = "Keep upright", when = "self.rails.is_empty()")]
    pub upright: Upright,
    /// The axis it keeps upright to.
    #[serde(default)]
    #[arg(
        label = "Axis",
        when = "self.rails.is_empty() && self.upright == Upright::Axis"
    )]
    pub axis: Option<Reference<DatumAxis>>,
    /// With rails: whether the section grows and shrinks as the gap from
    /// the path to the first rail does, or only turns.
    #[serde(default)]
    #[arg(
        label = "With the rail",
        options = "Turn|Turn and scale",
        when = "self.rails.len() == 1"
    )]
    pub stretch: bool,
    /// How far it turns about the path from start to end, in degrees.
    #[arg(row, group = "Along the path", when = "self.rails.is_empty()")]
    pub twist: Measure,
    /// How many times its size it is at the path's end.
    #[arg(row, group = "Along the path", when = "self.rails.is_empty()")]
    pub scale: Measure,
    /// Whether it makes a surface, not a solid.
    #[serde(default)]
    #[arg(hidden)]
    pub surface: bool,
    /// What the solid does to the bodies there are.
    #[serde(default)]
    #[arg(choice, label = "Result", group = "Result", when = "!self.surface")]
    pub combine: Combine,
    /// The body it is combined with; `None` for every solid body.
    #[serde(default)]
    #[arg(
        label = "With",
        empty = "All bodies",
        group = "Result",
        when = "!self.surface && self.combine != Combine::NewBody"
    )]
    pub target: Option<Reference<workpiece_core::world::topo::BodyId>>,
    /// Whether the surface is sewn to the surfaces it runs along, or is
    /// one of its own.
    #[serde(default)]
    #[arg(choice, label = "Result", group = "Result", when = "self.surface")]
    pub joined: Joined,
}

impl Default for SweepArgs {
    fn default() -> Self {
        Self {
            section: Vec::new(),
            path: Vec::new(),
            rails: Vec::new(),
            upright: Upright::LeastTwist,
            axis: None,
            stretch: false,
            twist: Measure::new(0.0),
            scale: Measure::new(1.0),
            surface: false,
            combine: Combine::Join,
            target: None,
            joined: Joined::Join,
        }
    }
}

/// Carries a section along a path: a solid (`{id}/…`, combined as asked)
/// or a surface. Along the path alone it is kept upright as asked, and
/// twisted and scaled on the way; along rails it turns with the first
/// (scaled with it, if asked), and each point of it on a further rail
/// follows that rail, the section changing shape with them.
pub type Sweep = workpiece_core::Step<SweepArgs>;

impl SweepArgs {
    /// The section, as the sweep and loft step has it.
    fn section_of(&self) -> anyhow::Result<Section> {
        let (first, rest) = self
            .section
            .split_first()
            .context("pick the section to sweep")?;
        let mut section = Section::of(first.source.clone());
        section.also = rest.to_vec();
        Ok(section)
    }

    /// The same sweep along its path alone, as the sweep and loft step.
    fn along_path(&self) -> anyhow::Result<SweptLoftArgs> {
        let (first, rest) = self
            .path
            .split_first()
            .context("pick the path to sweep along")?;
        Ok(SweptLoftArgs {
            sections: vec![self.section_of()?],
            rails: vec![Rail {
                of: first.clone(),
                also: rest.to_vec(),
                role: Role::Path,
            }],
            twist: self.twist.clone(),
            scale: self.scale.clone(),
            surface: self.surface,
            combine: self.combine,
            target: self.target.clone(),
            joined: self.joined,
            least_twist: self.upright == Upright::LeastTwist,
            upright: match self.upright {
                Upright::Axis => self.axis.clone(),
                Upright::LeastTwist => None,
            },
            ..SweptLoftArgs::default()
        })
    }
}

impl SweepArgs {
    /// What it makes (see [`Operation::make`]).
    fn made(
        &self,
        id: &str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'static>> {
        if self.rails.is_empty() {
            // (Built as the step that did both always built a sweep.)
            return self.along_path()?.made(id, builder);
        }
        let world = builder.tracked();
        let section = self.section_of()?;
        let start = |curves: &[workpiece_core::world::topo::Curve3]| {
            curves[0].point_at(curves[0].domain().0)
        };
        let (profile, closed) = match curves_of(world, &section, self.surface)? {
            Curves::Closed(mut loops) => {
                anyhow::ensure!(
                    loops.len() == 1,
                    "a section swept along rails is one outline: it has {}",
                    loops.len()
                );
                (loops.remove(0).0, true)
            }
            Curves::Open(curves, _) => (curves, false),
        };
        // The path, and each rail, as curves from their starts.
        let sources = |r: &[Reference<Anything>]| -> Vec<Source> {
            r.iter().map(|x| x.source.clone()).collect()
        };
        let mut rails = Vec::new();
        let (path, _, _) =
            workpiece_shape::paths::path_of(world, &sources(&self.path), start(&profile))?;
        rails.push(path);
        for rail in &self.rails {
            let (curves, _, _) = workpiece_shape::paths::path_of(
                world,
                std::slice::from_ref(&rail.source),
                start(&profile),
            )?;
            rails.push(curves);
        }
        let stations = along_rails(&profile, &rails, self.stretch, 33)?;
        let mut out = bodies::Out::default();
        let topo = &world.topo;
        if closed {
            let tool = through_sections(id, &stations, &Shaping::default())?;
            if self.surface {
                let sides: Vec<usize> = (0..tool.faces.len())
                    .filter(|&f| {
                        let name = tool.faces[f].name.as_deref().unwrap_or("");
                        !(name.ends_with("/start") || name.ends_with("/end"))
                    })
                    .collect();
                let sheet = workpiece_shape::surface::faces_of(&tool, &sides);
                bodies::put_sheet(topo, &mut out, &sheet, id, self.joined)?;
            } else {
                let targets = bodies::targets(topo, id, &self.target)?;
                bodies::settle_into(topo, &mut out, id, tool, self.combine, &targets)?;
            }
        } else {
            anyhow::ensure!(
                self.surface,
                "an open section sweeps a surface, not a solid"
            );
            let runs: Vec<_> = stations
                .into_iter()
                .map(|curves| {
                    let normal = plane_normal(&curves);
                    (curves, normal)
                })
                .collect();
            let sheet = through_open_sections(id, &runs, &Shaping::default())?;
            bodies::put_sheet(topo, &mut out, &sheet, id, self.joined)?;
        }
        Ok(out.made)
    }
}

impl Operation for SweepArgs {
    const KIND: &'static str = "Sweep";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        crate::swept_loft::or_attempt(self.made(id, builder), || self.made(id, builder))
    }

    fn summary(&self) -> String {
        let names: Vec<&str> = self.section.iter().map(|s| s.name()).collect();
        let path: Vec<&str> = self.path.iter().map(|s| s.name()).collect();
        match self.rails.len() {
            0 => format!("{} along {}", names.join(", "), path.join(", ")),
            n => format!(
                "{} along {} and {n} rail{}",
                names.join(", "),
                path.join(", "),
                if n == 1 { "" } else { "s" }
            ),
        }
    }
}

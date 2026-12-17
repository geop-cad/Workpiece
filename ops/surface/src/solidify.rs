//! Solidify: surfaces that close around a volume, made a solid.

use anyhow::{Context, ensure};
use workpiece_boolean::{Solid, read_sheet};
use workpiece_core::world::topo::{BodyId, BodyKind};
use workpiece_core::{Builder, Operation};
use workpiece_shape::bodies::sewing_reach;

/// What is made a solid.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct SolidifyArgs {
    /// The surfaces: picked whole, or by any of their faces (a face
    /// stands for the whole surface it is of); none picked, every
    /// surface there is.
    #[arg(label = "Surfaces", empty = "All surfaces")]
    pub surfaces: Vec<workpiece_core::Reference<workpiece_core::FaceOrBody>>,
}

/// Makes surfaces that close around a volume one solid: sewn where
/// their edges lie on each other (an edge split where another surface
/// meets it part way), and refused, with where it is still open, unless
/// no edge is left free. Named as the first surface; the surfaces are
/// used up.
pub type Solidify = workpiece_core::Step<SolidifyArgs>;

impl Operation for SolidifyArgs {
    const KIND: &'static str = "Solidify";
    type EditState = ();

    fn make<'a>(
        &'a self,
        _id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let topo = &builder.tracked().topo;
        let mut bodies: Vec<BodyId> = Vec::new();
        if self.surfaces.is_empty() {
            for (body, b) in topo.bodies().iter() {
                if b.kind == BodyKind::Sheet && topo.name_of(body).is_some() {
                    bodies.push(body);
                }
            }
            ensure!(!bodies.is_empty(), "there is no surface to make a solid of");
        } else {
            for picked in &self.surfaces {
                let name = picked.name();
                let id = topo
                    .referred(name)
                    .with_context(|| format!("there is nothing called {name:?}"))?;
                let body = match topo.owner(id) {
                    Some(body) => body,
                    None => topo
                        .resolve::<BodyId>(name)
                        .with_context(|| format!("{name:?} is of no body"))?,
                };
                let kind = topo.body(body).map(|b| b.kind);
                ensure!(
                    kind == Some(BodyKind::Sheet),
                    "{name:?} is not of a surface: only surfaces are made solids"
                );
                if !bodies.contains(&body) {
                    bodies.push(body);
                }
            }
        }
        let sheets: Vec<Solid> = bodies
            .iter()
            .map(|&b| read_sheet(topo, b))
            .collect::<Result<_, _>>()?;
        let size = sheets
            .iter()
            .map(|p| {
                let (lo, hi) = p.extent();
                (hi - lo).length()
            })
            .fold(0.0, f64::max);
        let (solid, closed) = workpiece_boolean::stitched_splitting(&sheets, sewing_reach(size))
            .context("sewing the surfaces")?;
        if !closed {
            // Where it is open: the free edges, by name where they have one.
            let mut times = vec![0; solid.edges.len()];
            for step in solid.faces.iter().flat_map(|f| f.loops.iter().flatten()) {
                if let workpiece_boolean::model::Walk::Edge { edge, .. } = step.walk {
                    times[edge] += 1;
                }
            }
            let free: Vec<String> = (0..solid.edges.len())
                .filter(|e| times[*e] == 1)
                .map(|e| {
                    solid.edges[e].name.clone().unwrap_or_else(|| {
                        let p = solid.edges[e].point(solid.edges[e].middle());
                        format!("at ({:.3}, {:.3}, {:.3})", p.x, p.y, p.z)
                    })
                })
                .collect();
            let shown: Vec<&str> = free.iter().take(6).map(String::as_str).collect();
            anyhow::bail!(
                "the surfaces do not close around a volume: {} edge{} still free ({}{})",
                free.len(),
                if free.len() == 1 { " is" } else { "s are" },
                shown.join(", "),
                if free.len() > shown.len() {
                    ", …"
                } else {
                    ""
                }
            );
        }
        let name = topo
            .name_of(bodies[0])
            .context("a surface without a name")?
            .to_owned();
        let mut out = workpiece_shape::bodies::Out::default();
        for &body in &bodies {
            out.remove(topo, body);
        }
        out.write(&solid, &name);
        Ok(out.made)
    }

    fn summary(&self) -> String {
        match self.surfaces.len() {
            0 => "all surfaces".to_owned(),
            1 => self.surfaces[0].name().to_owned(),
            n => format!("{n} surfaces"),
        }
    }
}

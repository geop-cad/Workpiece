//! Shell: a body hollowed to a wall, open at the faces picked.

use std::collections::BTreeSet;

use anyhow::ensure;
use workpiece_boolean::{Solid, face_area, read};
use workpiece_core::{Builder, Measure, Operation};

/// Where a body is opened, and how thick its wall is left.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct ShellArgs {
    /// The faces the body is open at; a body, picked itself, is
    /// hollowed with no opening.
    #[arg(
        edits,
        label = "Open at",
        required = "pick the faces to open the body at"
    )]
    pub faces: Vec<workpiece_core::Reference<workpiece_core::FaceOrBody>>,
    /// How thick the wall is.
    pub thickness: Measure,
}

impl Default for ShellArgs {
    fn default() -> Self {
        Self {
            faces: Vec::new(),
            thickness: Measure::new(1.0),
        }
    }
}

/// Hollows bodies: of each, what is within the thickness of its faces
/// stays as its wall, but for the faces picked, where it is left open.
pub type Shell = workpiece_core::Step<ShellArgs>;

impl Operation for ShellArgs {
    const KIND: &'static str = "Shell";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let args = self;
        let thickness = (*builder).measure(&args.thickness, "the wall's thickness")?;
        ensure!(thickness > 0.0, "a wall has some thickness");
        let picked: Vec<&str> = args.faces.iter().map(|r| r.name()).collect();
        // (Nothing is changed here: the bodies it makes of those it reads
        // are written by the builder.)
        let topo = &builder.tracked().topo;
        let mut out = workpiece_core::Made::default();
        let mut found: BTreeSet<&str> = BTreeSet::new();
        for (body, name) in workpiece_shape::bodies::solids_with(topo, &picked) {
            let solid = read(topo, body)?;
            let open: Vec<usize> = (0..solid.faces.len())
                .filter(|&f| {
                    let named = solid.faces[f].name.as_deref();
                    let also = solid.faces[f].also.iter().map(String::as_str);
                    let hit = named.into_iter().chain(also).find(|n| picked.contains(n));
                    found.extend(hit.and_then(|n| picked.iter().find(|p| **p == n)));
                    hit.is_some()
                })
                .collect();
            let whole = picked.iter().find(|p| **p == name);
            found.extend(whole);
            if open.is_empty() && whole.is_none() {
                continue;
            }
            // The wall's thickness, said once, at a face that stays (more
            // are added by hand where they are wanted).
            let stays = (0..solid.faces.len()).find(|f| !open.contains(f));
            if let (true, Some(face)) = (out.annotations.is_empty(), stays) {
                out.annotations.push(workpiece_shape::on::held(
                    id,
                    "thickness",
                    (&solid, face),
                    (-thickness, None),
                    &args.thickness,
                    thickness,
                ));
            }
            let hollow = workpiece_shape::thick::shelled(&solid, thickness, &open)?;
            if let Some(why) = shut(&solid, &open, &hollow, &picked) {
                out.warnings.push((id.to_owned(), why));
            }
            out.removed.push(name.clone());
            out = out.and(name.clone(), hollow);
        }
        if let Some(missing) = picked.iter().find(|p| !found.contains(*p)) {
            anyhow::bail!("there is no face or body {missing:?} to open");
        }
        Ok(out)
    }

    fn summary(&self) -> String {
        let n = self.faces.len();
        format!(
            "wall {} thick, open at {n} {}",
            self.thickness,
            if n == 1 { "pick" } else { "picks" }
        )
    }
}

/// What to say of the openings `open` of `solid` that `hollow`, its shell,
/// is not open at (by the names they were `picked` by), if there are any.
fn shut(solid: &Solid, open: &[usize], hollow: &Solid, picked: &[&str]) -> Option<String> {
    // (All of it: what is left of a flat one is the ends of the walls.)
    let there = |f: usize| {
        let name = solid.faces[f].name.as_ref();
        let known = (0..hollow.faces.len()).filter(|g| hollow.faces[*g].name.as_ref() == name);
        let left: f64 = known.map(|g| face_area(hollow, g)).sum();
        name.is_some() && left > face_area(solid, f) * 0.999
    };
    let mut names: Vec<&str> = Vec::new();
    let mut left = 0;
    for f in open.iter().copied().filter(|f| there(*f)) {
        let face = &solid.faces[f];
        left += 1;
        let also = face.also.iter().map(String::as_str);
        let known = face.name.as_deref().into_iter().chain(also);
        for name in known.filter(|n| picked.contains(n)).take(1) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    if names.is_empty() {
        return None;
    }
    let names = names.join(", ");
    Some(if left == open.len() {
        format!("the body is not hollow: walls this thick fill it, and it stays closed at {names}")
    } else {
        format!(
            "it stays closed at {names}: the walls beside it are so thick that they meet behind \
             it. Make the walls thinner to open it"
        )
    })
}

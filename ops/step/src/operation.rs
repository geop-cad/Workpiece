//! [`ImportStep`]: the solids of a STEP file, as bodies.

use anyhow::Context;
use workpiece_core::{Builder, Operation};

/// Which file to import.
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct ImportStepArgs {
    /// The path of the STEP file.
    #[arg(label = "STEP, IGES or mesh file (STL, 3MF, OBJ, PLY, OFF, AMF, glTF)")]
    pub path: String,
}

/// Adds the solids of a STEP file: the first is the body `{id}`, the
/// others `{id}/body2`, `{id}/body3`, …; their faces, edges and vertices
/// are named after their body. Lengths are in millimetres, whatever
/// unit the file uses. A solid that cannot be read is left out, with a
/// warning that says why; a file with none that can be read is refused.
pub type ImportStep = workpiece_core::Step<ImportStepArgs>;

impl Operation for ImportStepArgs {
    const KIND: &'static str = "ImportStep";
    type EditState = ();

    fn files(&self) -> Vec<&str> {
        vec![&self.path]
    }

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        // (Nothing of the world is read or changed here: the bodies the
        // file holds are written by the builder.)
        let _ = builder;
        let mut out = workpiece_boolean::Out::default();
        let path = self.path.trim();
        anyhow::ensure!(
            !path.is_empty(),
            "enter the path of a STEP or IGES file, or of a mesh file (STL, 3MF, OBJ, PLY, OFF, AMF, GLB or glTF)"
        );
        let bytes = workpiece_core::files::read(path).with_context(|| format!("reading {path}"))?;
        // An IGES file: its trimmed surfaces, sewn.
        if crate::is_iges(path) {
            let found =
                crate::import_iges(&bytes, id).with_context(|| format!("reading {path}"))?;
            if let Some(why) = found.refused.first() {
                anyhow::bail!(
                    "{path}: {} of its faces cannot be read: {why}",
                    found.refused.len()
                );
            }
            for (k, (body, closed)) in found.bodies.iter().enumerate() {
                let name = match k {
                    0 => id.to_owned(),
                    k => format!("{}/body{}", id, k + 1),
                };
                if *closed {
                    out.write(body, &name);
                } else {
                    out.write_sheet(body, &name);
                }
            }
            return Ok(out.made);
        }
        // A mesh: the solid its triangles bound.
        if crate::is_mesh(path) {
            let solids =
                crate::import_mesh(&bytes, path, id).with_context(|| format!("reading {path}"))?;
            for (k, solid) in solids.iter().enumerate() {
                let name = match k {
                    0 => id.to_owned(),
                    k => format!("{}/body{}", id, k + 1),
                };
                out.write(solid, &name);
            }
            return Ok(out.made);
        }
        let found = crate::import(&bytes).with_context(|| format!("reading {path}"))?;
        // What cannot be read is left out, and said.
        let file = std::path::Path::new(path)
            .file_name()
            .map_or_else(|| path.to_owned(), |f| f.to_string_lossy().into_owned());
        for why in &found.refused {
            out.made
                .warnings
                .push((id.to_owned(), format!("{file}: left out {why}")));
        }
        anyhow::ensure!(
            !found.bodies.is_empty(),
            "{path} has no solids that can be read{}",
            found
                .refused
                .first()
                .map_or_else(String::new, |why| format!(": {why}"))
        );
        for (k, body) in found.bodies.iter().enumerate() {
            let name = if k == 0 {
                id.to_owned()
            } else {
                format!("{}/body{}", id, k + 1)
            };
            out.write(&body.solid, &name);
        }
        Ok(out.made)
    }

    fn summary(&self) -> String {
        let op = self;
        let file = std::path::Path::new(&op.path).file_name();
        file.map_or_else(
            || "(no file)".to_owned(),
            |f| f.to_string_lossy().into_owned(),
        )
    }
}

use workpiece_part::Material;

use crate::{Model, Panel};

/// The materials of the library, as their panel shows them to be
/// changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Materials {
    /// The materials, in order.
    pub library: Vec<Material>,
    /// What the focused part is made of, if there is one and it says.
    pub of_part: Option<String>,
    /// Whether a part is focused: what can be made of one of them.
    pub part: bool,
    /// The file the library is kept in, in the working directory.
    pub file: &'static str,
}

impl Materials {
    /// The materials, while their panel shows.
    pub fn new(model: &Model) -> Option<Self> {
        if model.panel != Some(Panel::Materials) {
            return None;
        }
        let part = model
            .focused_part()
            .and_then(|path| model.workspace.part(&path).ok());
        Some(Self {
            library: model.workspace.library.materials.clone(),
            of_part: part.and_then(|p| p.material.clone()),
            part: part.is_some(),
            file: workpiece_part::LIBRARY_FILE,
        })
    }
}

/// What the focused part says of itself, and the properties parts
/// have, as their panel shows them to be changed.
#[derive(Debug, Clone, PartialEq)]
pub struct PartProperties {
    /// The properties parts have, in order.
    pub schema: Vec<workpiece_part::Property>,
    /// What the focused part says of them itself, by name.
    pub said: std::collections::BTreeMap<String, String>,
    /// What is wrong with what it says: what it has to say and does
    /// not, what is not of its property's kind.
    pub problems: Vec<String>,
    /// Whether a part is focused.
    pub part: bool,
    /// The unit of length the focused part's numbers are in.
    pub unit: workpiece_core::Unit,
    /// The file the properties are kept in, in the working directory.
    pub file: &'static str,
}

impl PartProperties {
    /// The properties, while their panel shows.
    pub fn new(model: &Model) -> Option<Self> {
        if model.panel != Some(Panel::Properties) {
            return None;
        }
        let part = model
            .focused_part()
            .and_then(|path| model.workspace.part(&path).ok());
        let schema = &model.workspace.schema;
        Some(Self {
            schema: schema.properties.clone(),
            said: part.map(|p| p.properties.clone()).unwrap_or_default(),
            problems: part.map_or_else(Vec::new, |p| schema.problems(&p.properties)),
            part: part.is_some(),
            unit: model.unit(),
            file: workpiece_part::SCHEMA_FILE,
        })
    }
}

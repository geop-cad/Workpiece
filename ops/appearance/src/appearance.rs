//! Appearance: the step that says what bodies and faces are made of and
//! what colour they have.

use anyhow::ensure;
use workpiece_core::world::Look;
use workpiece_core::{Builder, FaceOrBody, Made, Operation, Reference};

/// What gets a look, and the look.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct AppearanceArgs {
    /// The bodies and the faces it is given to.
    #[arg(required = "pick the bodies or the faces to give a look", label = "Of")]
    pub of: Vec<Reference<FaceOrBody>>,
    /// The material they are made of, by its name in the library; none
    /// leaves them of what they are made of.
    #[serde(default)]
    #[arg(one_of = "context.parts.materials()", empty = "As it is")]
    pub material: Option<String>,
    /// Their colour, over their material's.
    #[serde(default)]
    #[arg(field)]
    pub colour: Option<[u8; 3]>,
    /// How much of them shows in the editor, in percent (a shell drawn
    /// see-through, so that what it holds shows); none: all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[arg(field, label = "Opacity in the editor, %")]
    pub opacity: Option<u8>,
}

/// Gives bodies and faces a material or a colour of their own: a face
/// over its body's, a body over the part's. Nothing of the shape
/// changes.
pub type Appearance = workpiece_core::Step<AppearanceArgs>;

impl Operation for AppearanceArgs {
    const KIND: &'static str = "Appearance";
    type EditState = ();

    fn make<'a>(&'a self, _id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let args = self;
        let topo = &builder.tracked().topo;
        let look = Look {
            material: args.material.clone(),
            colour: args.colour,
            opacity: args.opacity.map(|o| o.min(100)),
            seams: None,
        };
        let mut made = Made::default();
        for picked in &args.of {
            let name = picked.name();
            ensure!(
                topo.referred(name).is_some(),
                "there is no body or face {name:?}"
            );
            made.looks.push((name.to_owned(), look.clone()));
        }
        Ok(made)
    }

    fn summary(&self) -> String {
        let args = self;
        let what = match (&args.material, args.colour) {
            (Some(material), Some(_)) => format!("{material}, coloured"),
            (Some(material), None) => material.clone(),
            (None, Some([r, g, b])) => format!("#{r:02x}{g:02x}{b:02x}"),
            (None, None) => "as it is".to_owned(),
        };
        format!("{what}, of {}", args.of.len())
    }
}

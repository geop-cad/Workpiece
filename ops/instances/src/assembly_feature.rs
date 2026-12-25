//! [`AssemblyFeature`]: where, among a part's own steps, a step of an
//! assembly edits it.

use workpiece_core::widgets::{Label, Mood, VBox};
use workpiece_core::{
    Builder, Edit, EditContext, EditVisualization, Made, Operation, Source, Widget,
};

/// Which step of which assembly edits the part here.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AssemblyFeatureArgs {
    /// The assembly's path in the workspace; in a file, relative to the
    /// folder the part's file is in, as the parts it places are.
    pub assembly: String,
    /// The id of the assembly's step.
    pub feature: String,
}

impl workpiece_core::Arguments for AssemblyFeatureArgs {
    // (It refers to nothing of its own world: what it does is said by
    // the assembly's step.)
    fn references(&self) -> Vec<Source> {
        Vec::new()
    }

    fn references_mut(&mut self) -> Vec<&mut Source> {
        Vec::new()
    }

    fn fields(&self, _: &EditContext<'_>) -> Vec<Widget<Self>> {
        let said = format!("{} of {}, edited there", self.feature, self.assembly);
        vec![Label::new("Made by", said, Mood::Plain).into()]
    }
}

/// The place in a part's program where an assembly feature edits the
/// part: a step of an assembly that places the part and changes its
/// bodies there (a hole drilled through two parts once they are put
/// together). The step holds nothing but which step of which assembly
/// that is; what is done is said, and edited, in the assembly. The bodies
/// it changes keep their names, and what is new on them is named after
/// this step's id, so that the part's later steps refer to it as to what
/// any step made.
///
/// No tool adds it: it is put in, renamed and taken out with the
/// assembly's step.
pub type AssemblyFeature = workpiece_core::Step<AssemblyFeatureArgs>;

impl Operation for AssemblyFeatureArgs {
    const KIND: &'static str = "AssemblyFeature";
    type EditState = ();

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        builder.feature(&self.assembly, &self.feature, id)
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        (): &(),
    ) -> EditVisualization<Edit<Self, ()>> {
        let fields = workpiece_core::Arguments::fields(self, context);
        EditVisualization::new(VBox::new(fields), Default::default()).map(Edit::args)
    }

    fn summary(&self) -> String {
        let file = self.assembly.rsplit(['/', '\\']).next();
        format!("{} of {}", self.feature, file.unwrap_or_default())
    }
}

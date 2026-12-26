//! The field that says which placed part a step is about: clicked in the
//! view.

use workpiece_core::reference::ReferenceKind;
use workpiece_core::widgets::ReferenceInput;
use workpiece_core::{EditContext, Source, Widget, World};

/// The field for the placed part called `of`, clicked anywhere on it in
/// the view; `put` makes the arguments with the part's name.
pub(crate) fn field<A: 'static>(
    of: Option<&str>,
    context: &EditContext<'_>,
    put: impl Fn(String) -> A + 'static,
) -> Widget<A> {
    let value = of.map(|name| Source::Placed {
        instance: name.to_owned(),
        source: Box::new(
            context
                .world
                .instances
                .get(name)
                .and_then(|placed| a_body(&placed.world))
                .unwrap_or_else(|| Source::Topology(String::new())),
        ),
    });
    let field = ReferenceInput::of_kind("Part", ReferenceKind::Body, value, move |source| {
        put(source.instance().unwrap_or_default().to_owned())
    });
    field.of_placed(true).into()
}

/// A body of `world`, its own or a placed part's: what the part is
/// highlighted by.
fn a_body(world: &World) -> Option<Source> {
    let topo = &world.topo;
    topo.bodies()
        .ids()
        .find_map(|body| Some(Source::Topology(topo.name_of(body)?.to_owned())))
        .or_else(|| {
            world.instances.iter().find_map(|(name, placed)| {
                Some(Source::Placed {
                    instance: name.clone(),
                    source: Box::new(a_body(&placed.world)?),
                })
            })
        })
}

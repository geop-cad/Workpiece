//! The outputs of a part (see [`Part::outputs`]): made after its
//! program, of the world it leaves, each by itself and side by side.

use std::sync::Arc;

use workpiece_core::{Builder, Cache, Made, Parameters, World};

use crate::{AnyOperation, Part};

/// What became of one output: its id, and why it could not be made.
pub type Outcome = (String, Result<(), String>);

/// Makes the outputs of `part` of `world`, the world its whole program
/// leaves (with the `parameters` and `cache` it was built with): what
/// became of each, in the order of the outputs. They run side by side
/// where there are threads, as none reads another or changes the world.
pub fn make(part: &Part, world: &World, parameters: &Parameters, cache: &Cache) -> Vec<Outcome> {
    let one = |op: &AnyOperation| -> Outcome {
        let mut reading = Reading {
            world,
            parameters,
            cache,
        };
        let said = op.apply(&mut reading).map_err(|e| format!("{e:#}"));
        (op.id().to_owned(), said)
    };
    if workpiece_core::HAS_THREADS && part.outputs.len() > 1 {
        return std::thread::scope(|scope| {
            let running: Vec<_> = part
                .outputs
                .iter()
                .map(|op| (op.id(), scope.spawn(move || one(op))))
                .collect();
            running
                .into_iter()
                .map(|(id, run)| {
                    run.join().unwrap_or_else(|_| {
                        (id.to_owned(), Err("it broke off (a fault)".to_owned()))
                    })
                })
                .collect()
        });
    }
    part.outputs.iter().map(one).collect()
}

/// A builder that only reads: what an output is made with. An output
/// that would put something in the world is refused.
struct Reading<'a> {
    world: &'a World,
    parameters: &'a Parameters,
    cache: &'a Cache,
}

impl Builder for Reading<'_> {
    fn world(&self) -> &World {
        self.world
    }

    fn put(&mut self, made: Made<'_>) -> anyhow::Result<()> {
        anyhow::ensure!(
            made.is_empty(),
            "an output makes nothing of the part, but this one made something: a fault of its kind"
        );
        Ok(())
    }

    fn cache(&self) -> &Cache {
        self.cache
    }

    fn parameters(&self) -> &Parameters {
        self.parameters
    }

    fn build(&self, path: &str, _: Option<&str>) -> anyhow::Result<Arc<World>> {
        anyhow::bail!("an output is made of its own part, not of {path:?}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use workpiece_ops_datum::AddFrameArgs;
    use workpiece_ops_drawing::{Drawing, Sheet};

    fn sheet(id: &str) -> AnyOperation {
        Drawing {
            id: id.into(),
            args: Sheet::default(),
        }
        .into()
    }

    #[test]
    fn the_outputs_are_made_each_by_itself_in_their_order() {
        let part = Part::new(vec![sheet("a"), sheet("b"), sheet("c")]);
        let made = make(&part, &World::new(), &Parameters::new(), &Cache::default());
        let ids: Vec<&str> = made.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert!(made.iter().all(|(_, said)| said.is_ok()));
    }

    #[test]
    fn an_output_that_would_make_something_is_refused() {
        let world = World::new();
        let (parameters, cache) = (Parameters::new(), Cache::default());
        let mut reading = Reading {
            world: &world,
            parameters: &parameters,
            cache: &cache,
        };
        assert!(reading.put(Made::default()).is_ok());
        let frame: AnyOperation = AddFrameArgs::at("frame", workpiece_core::Pose::IDENTITY).into();
        let said = frame.apply(&mut reading).expect_err("refused");
        assert!(
            format!("{said:#}").contains("an output makes nothing"),
            "{said:#}"
        );
    }
}

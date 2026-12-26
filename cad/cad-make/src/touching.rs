//! `workpiece touching`: the mates that would hold the placed parts of an
//! assembly where they are, for a script that knows where they go.

use anyhow::Context;
use workpiece_core::world::{JointKind, World};
use workpiece_ops_instances::{Mating, Relating, joined, touching as found};

/// What is asked of one placed part.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Asked {
    /// The placed part.
    part: String,
    /// What it may be mated onto: any of the others, if none is said.
    #[serde(default)]
    onto: Vec<String>,
    /// In how many ways it is left to move.
    #[serde(default)]
    free: usize,
    /// Mates of these kinds only: all of them, if none is said.
    #[serde(default)]
    only: Vec<Relating>,
    /// One joint of this kind instead of classic mates.
    #[serde(default)]
    joint: Option<JointKind>,
}

/// What was found for it.
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct Found {
    part: String,
    mates: Vec<Mating>,
    /// In how many ways it can still move.
    free: usize,
    /// The angle a joint is at now, in degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    angle: Option<f64>,
}

impl std::fmt::Display for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "touching {}: free in {} way(s)", self.part, self.free)?;
        for mate in &self.mates {
            let what = match mate.relation {
                Some(relation) => format!("{relation:?}"),
                None => format!("{:?}", mate.kind),
            };
            write!(f, "\n  {what}")?;
            if mate.value != 0.0 {
                write!(f, " {}", mate.value)?;
            }
            if mate.offset[2] != 0.0 {
                write!(f, " {} off", mate.offset[2])?;
            }
            if let Some((onto, with)) = mate.pair() {
                write!(
                    f,
                    ": {} on {} of {}",
                    with.source.name(),
                    onto.source.name(),
                    onto.instance.join("/")
                )?;
            }
        }
        Ok(())
    }
}

/// What `text` asks: names with commas between, or a list in JSON.
pub(crate) fn asked(text: &str) -> anyhow::Result<Vec<Asked>> {
    if text.trim_start().starts_with('[') {
        return serde_json::from_str(text).context("the list of what is asked");
    }
    Ok(text
        .split(',')
        .map(|part| Asked {
            part: part.trim().to_owned(),
            onto: Vec::new(),
            free: 0,
            only: Vec::new(),
            joint: None,
        })
        .collect())
}

pub(crate) fn touching(world: &World, asked: &[Asked]) -> anyhow::Result<Vec<Found>> {
    asked
        .iter()
        .map(|a| {
            // (A pattern's name is all of its copies.)
            let named = |name: &str| -> anyhow::Result<Vec<String>> {
                let copies = format!("{name}/");
                let mut all: Vec<String> = world
                    .instances
                    .keys()
                    .filter(|k| *k == name || k.starts_with(&copies))
                    .cloned()
                    .collect();
                // (Or a part of an assembly placed in it: `wing/servo`.)
                if all.is_empty() && workpiece_ops_instances::flexible::path(world, name).is_some()
                {
                    all.push(name.to_owned());
                }
                anyhow::ensure!(
                    !all.is_empty(),
                    "no placed part {name}: there are {}",
                    world
                        .instances
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                Ok(all)
            };
            named(&a.part)?;
            let mut onto = Vec::new();
            for name in &a.onto {
                onto.extend(named(name)?);
            }
            if onto.is_empty() {
                onto = world.instances.keys().cloned().collect();
            }
            if let Some(kind) = a.joint {
                let (mate, angle) = joined(world, &a.part, &onto, kind).with_context(|| {
                    format!(
                        "{} has no round edge on one axis with one of {}: a joint needs two",
                        a.part,
                        onto.join(", ")
                    )
                })?;
                return Ok(Found {
                    part: a.part.clone(),
                    mates: vec![mate],
                    free: match kind {
                        JointKind::Fastened => 0,
                        JointKind::Revolute | JointKind::Slider => 1,
                        JointKind::Cylindrical => 2,
                        _ => 3,
                    },
                    angle: Some(angle),
                });
            }
            let held = found(world, &a.part, &onto, a.free, &a.only);
            Ok(Found {
                part: a.part.clone(),
                mates: held.mates,
                free: held.free,
                angle: None,
            })
        })
        .collect()
}

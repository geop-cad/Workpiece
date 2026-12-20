//! Worlds written out and read back as text: what an engine keeps of
//! what it built on disk, to start from the next time.
//!
//! A world and every world placed in it, all the way down, are written
//! once each — a part placed twelve times is one world — children
//! before the worlds they are placed in, the world itself last; an
//! instance names the world it places by where that is in the list.
//! What an operation keeps in a world for itself only
//! ([`super::annotation::Opaque`]) is not data: a world that holds some
//! is not written.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use super::World;

/// What the format is: a world written by another cannot be read.
const FORMAT: u32 = 1;

thread_local! {
    /// While worlds are written: where each placed world is in the list.
    static WRITING: RefCell<Option<HashMap<usize, usize>>> = const { RefCell::new(None) };
    /// While they are read: those read so far.
    static READING: RefCell<Option<Vec<Arc<World>>>> = const { RefCell::new(None) };
    /// While worlds are written: the values operations keep written so
    /// far (by where they are), each its number; while they are read,
    /// those read so far. (A sketch's dimensions share their sketch: it
    /// is written once.)
    static KEPT_WRITTEN: RefCell<HashMap<usize, usize>> = RefCell::new(HashMap::new());
    static KEPT_READ: RefCell<Vec<super::annotation::Opaque>> = const { RefCell::new(Vec::new()) };
}

/// While worlds are written: the number of the kept value at `key`, if
/// it was written before; else it is numbered now, to be written.
pub(crate) fn opaque_written(key: usize) -> Option<usize> {
    KEPT_WRITTEN.with_borrow_mut(|all| {
        if let Some(&at) = all.get(&key) {
            return Some(at);
        }
        let next = all.len();
        all.insert(key, next);
        None
    })
}

/// While worlds are read: the kept value numbered `at`.
pub(crate) fn opaque_read(at: usize) -> Option<super::annotation::Opaque> {
    KEPT_READ.with_borrow(|all| all.get(at).cloned())
}

/// While worlds are read: `kept` was read, the next number.
pub(crate) fn opaque_was_read(kept: super::annotation::Opaque) {
    KEPT_READ.with_borrow_mut(|all| all.push(kept));
}

/// The key of a shared world while it is written: where it is.
fn key(world: &Arc<World>) -> usize {
    Arc::as_ptr(world) as usize
}

/// How an instance's world is written: as where it is in the list.
pub(crate) mod shared {
    use super::{Arc, READING, WRITING, World, key};

    pub fn serialize<S: serde::Serializer>(world: &Arc<World>, s: S) -> Result<S::Ok, S::Error> {
        let at = WRITING.with_borrow(|w| w.as_ref().and_then(|w| w.get(&key(world)).copied()));
        match at {
            Some(at) => s.serialize_u64(at as u64),
            None => Err(serde::ser::Error::custom(
                "a placed world is written only with the world it is placed in",
            )),
        }
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Arc<World>, D::Error> {
        let at = <u64 as serde::Deserialize>::deserialize(d)? as usize;
        READING
            .with_borrow(|r| r.as_ref().and_then(|r| r.get(at).cloned()))
            .ok_or_else(|| serde::de::Error::custom(format!("no world {at} before it")))
    }
}

/// Puts a thread-local table back as it was however its work ends.
struct Reset;

impl Drop for Reset {
    fn drop(&mut self) {
        WRITING.set(None);
        READING.set(None);
        KEPT_WRITTEN.with_borrow_mut(HashMap::clear);
        KEPT_READ.with_borrow_mut(Vec::clear);
    }
}

#[derive(serde::Serialize)]
struct Written<'a> {
    format: u32,
    worlds: Vec<&'a World>,
}

/// `world` and every world placed in it, as text.
pub fn to_json(world: &Arc<World>) -> anyhow::Result<String> {
    fn walk(world: &Arc<World>, order: &mut Vec<Arc<World>>, at: &mut HashMap<usize, usize>) {
        if at.contains_key(&key(world)) {
            return;
        }
        for instance in world.instances.values() {
            walk(&instance.world, order, at);
        }
        at.insert(key(world), order.len());
        order.push(world.clone());
    }
    let (mut order, mut at) = (Vec::new(), HashMap::new());
    walk(world, &mut order, &mut at);
    let _reset = Reset;
    KEPT_WRITTEN.with_borrow_mut(HashMap::clear);
    WRITING.set(Some(at));
    let written = Written {
        format: FORMAT,
        worlds: order.iter().map(|w| &**w).collect(),
    };
    Ok(serde_json::to_string(&written)?)
}

/// The world `text` is (see [`to_json`]).
pub fn from_json(text: &str) -> anyhow::Result<Arc<World>> {
    #[derive(serde::Deserialize)]
    struct Read {
        format: u32,
        #[serde(deserialize_with = "worlds")]
        worlds: Option<Arc<World>>,
    }
    fn worlds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Arc<World>>, D::Error> {
        struct Each;
        impl<'de> serde::de::Visitor<'de> for Each {
            type Value = Option<Arc<World>>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the worlds, those placed first")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut last = None;
                while let Some(world) = seq.next_element::<World>()? {
                    let world = Arc::new(world);
                    READING.with_borrow_mut(|r| r.get_or_insert_with(Vec::new).push(world.clone()));
                    last = Some(world);
                }
                Ok(last)
            }
        }
        d.deserialize_seq(Each)
    }
    // (The format first — it is written first: a world written
    // otherwise is not looked into.)
    anyhow::ensure!(
        text.starts_with(&format!("{{\"format\":{FORMAT},")),
        "written in another format"
    );
    let _reset = Reset;
    KEPT_READ.with_borrow_mut(Vec::clear);
    READING.set(Some(Vec::new()));
    let read: Read = serde_json::from_str(text)?;
    anyhow::ensure!(read.format == FORMAT, "written in another format");
    read.worlds.ok_or_else(|| anyhow::anyhow!("no world in it"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Point3;
    use crate::pose::Pose;
    use crate::world::Instance;
    use crate::world::topo::tests::square;

    #[test]
    fn a_world_reads_back_as_it_was_written_its_placed_worlds_shared() -> anyhow::Result<()> {
        let (topo, _, _) = square()?;
        let part = Arc::new(World {
            topo,
            material: Some("Steel".into()),
            stamp: 7,
            ..World::new()
        });
        let mut assembly = World::new();
        for (name, x) in [("a", 0.0), ("b", 5.0)] {
            assembly.instances.insert(
                name.into(),
                Instance {
                    pose: Pose::from_translation(Point3::new(x, 0.0, 0.0)),
                    world: part.clone(),
                    fixed: false,
                    assembling: Default::default(),
                },
            );
        }
        let assembly = Arc::new(assembly);
        let text = to_json(&assembly)?;
        let read = from_json(&text)?;
        // The same, written again: and the part placed twice is one world.
        assert_eq!(to_json(&read)?, text);
        let (a, b) = (&read.instances["a"].world, &read.instances["b"].world);
        assert!(Arc::ptr_eq(a, b));
        assert_eq!(a.topo.names(), part.topo.names());
        assert_eq!(a.topo.faces().len(), part.topo.faces().len());
        assert_eq!(read.instances["b"].pose, assembly.instances["b"].pose);
        // Another format is not read; nor what an operation kept for
        // itself written.
        assert!(from_json(&text.replacen("\"format\":1", "\"format\":0", 1)).is_err());
        use crate::world::annotation::{Opaque, SketchOf};
        let of = |geometry: Opaque| SketchOf {
            id: "s".into(),
            constraint: 1,
            geometry,
            origin: Point3::ZERO,
            x: Point3::X,
            y: Point3::Y,
        };
        let kept = |geometry: Opaque| {
            let mut world = World::new();
            for name in ["d1", "d2"] {
                world.annotations.insert(
                    name.into(),
                    crate::world::annotation::Annotation {
                        note: crate::world::annotation::Note::Datum {
                            letter: "A".into(),
                            on: Point3::ZERO,
                            out: Point3::Z,
                            axis: None,
                        },
                        at: Point3::ZERO,
                        sketch: Some(of(geometry.clone())),
                    },
                );
            }
            Arc::new(world)
        };
        assert!(to_json(&kept(Opaque::new(1_u8))).is_err());
        // Kept as written: once, and read back shared and as it was.
        let text = to_json(&kept(Opaque::written("numbers", vec![1.5_f64, 2.5])))?;
        assert_eq!(text.matches("2.5").count(), 1, "{text}");
        let read = from_json(&text)?;
        let (a, b) = (&read.annotations["d1"], &read.annotations["d2"]);
        let (Some(a), Some(b)) = (&a.sketch, &b.sketch) else {
            anyhow::bail!("the sketches");
        };
        assert_eq!(a.geometry, b.geometry);
        assert_eq!(a.geometry.get::<Vec<f64>>(), Some(&vec![1.5, 2.5]));
        assert_eq!(to_json(&read)?, text);
        Ok(())
    }
}

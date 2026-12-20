//! A [`Drawing`]: what is drawn of a world and the parts placed in it,
//! as scenes with poses.
//!
//! Each world is rasterized on its own, in its own coordinates, into a
//! [`Scene`] that is kept by the world's [stamp](World::stamp); a drawing
//! lists those scenes with where each is placed. Moving a part of an
//! assembly makes a drawing with the same scenes and other poses: nothing
//! is rasterized again, and whoever draws it has nothing new to upload.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use workpiece_core::world::{Visibility, World};
use workpiece_core::{Pose, Source};

use crate::world::Style;
use crate::{Pick, PickId, Scene};

/// One world's scene, placed.
#[derive(Debug, Clone)]
pub struct Placed {
    /// The world's own things, in its coordinates. Its picks are as of a
    /// world on its own: without instances.
    pub scene: Arc<Scene>,
    /// Where the world is.
    pub pose: Pose,
    /// The instances it is in, from the drawn world down.
    pub instance: Vec<String>,
    /// What is added to the scene's pick ids to make them the
    /// drawing's.
    pub base: PickId,
    /// How it is stretched beyond where it is (a part shown giving way
    /// as it goes in): a transform of the drawing's coordinates, after
    /// its pose. None: as it is.
    pub warp: Option<glam::DMat4>,
}

/// Scenes with poses: a world and everything placed in it.
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    /// The scenes, the drawn world's own first.
    pub items: Vec<Placed>,
}

impl Drawing {
    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(|i| i.scene.is_empty())
    }

    /// The id of `pick` in the drawing, if it shows it.
    pub fn index_of(&self, pick: &Pick) -> Option<PickId> {
        let (instance, local) = match pick {
            Pick::Entity { instance, source } => (
                instance,
                Pick::Entity {
                    instance: Vec::new(),
                    source: source.clone(),
                },
            ),
            Pick::Cable { instance, name } => (
                instance,
                Pick::Cable {
                    instance: Vec::new(),
                    name: name.clone(),
                },
            ),
            _ => return None,
        };
        // (A world's own scene and its cables' share its instances.)
        self.items
            .iter()
            .filter(|i| i.instance == *instance)
            .find_map(|item| Some(item.base + item.scene.index_of(&local)?))
    }

    /// Everything the drawing shows that can be picked.
    pub fn picks(&self) -> Vec<Pick> {
        let mut out = Vec::new();
        for item in &self.items {
            for pick in item.scene.picks() {
                match pick {
                    Pick::Entity { source, .. } => out.push(Pick::Entity {
                        instance: item.instance.clone(),
                        source: source.clone(),
                    }),
                    Pick::Cable { name, .. } => out.push(Pick::Cable {
                        instance: item.instance.clone(),
                        name: name.clone(),
                    }),
                    _ => {}
                }
            }
        }
        out
    }

    /// Adds the scenes of `other`, after this one's.
    pub fn extend(&mut self, other: Drawing) {
        let mut base = self.next_base();
        for mut item in other.items {
            item.base = base;
            base += item.scene.picks().len() as PickId;
            self.items.push(item);
        }
    }

    fn next_base(&self) -> PickId {
        self.items
            .last()
            .map_or(0, |i| i.base + i.scene.picks().len() as PickId)
    }

    /// Whether `source` of the instance at `instance` is drawn.
    pub fn shows(&self, instance: &[String], source: &Source) -> bool {
        self.index_of(&Pick::Entity {
            instance: instance.to_vec(),
            source: source.clone(),
        })
        .is_some()
    }
}

/// Locks `mutex`; in a browser by spinning, as the page's thread may
/// not wait (the build threads hold it for a moment).
pub(crate) fn held<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    if cfg!(target_arch = "wasm32") {
        loop {
            match mutex.try_lock() {
                Ok(guard) => return guard,
                Err(std::sync::TryLockError::Poisoned(e)) => return e.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => std::hint::spin_loop(),
            }
        }
    }
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The scenes kept: by what world they are of, how it is drawn and what
/// of it is hidden.
#[derive(Debug, Default)]
pub struct Scenes {
    kept: Mutex<HashMap<(u64, Style, u64), Arc<Scene>>>,
}

/// How many scenes are kept before the oldest are let go (all of them:
/// what is still drawn is rasterized again).
const KEPT: usize = 2048;

impl Scenes {
    /// None kept yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The scene of `world` on its own.
    fn of(&self, world: &World, style: Style, visibility: &Visibility) -> Arc<Scene> {
        let make = || {
            let mut scene = Scene::default();
            crate::world::own(&mut scene, world, style, visibility);
            Arc::new(scene)
        };
        // A world no engine built has no stamp: nothing to keep it by.
        if world.stamp == 0 {
            return make();
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        format!("{visibility:?}").hash(&mut hasher);
        let key = (world.stamp, style, hasher.finish());
        if let Some(scene) = held(&self.kept).get(&key) {
            return scene.clone();
        }
        // (Made without holding the others: a thread that wants another
        // scene meanwhile — the interface's, drawing — does not wait.)
        let scene = make();
        let mut kept = held(&self.kept);
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.entry(key).or_insert(scene).clone()
    }

    /// The drawing of `world`, placed by `pose`, leaving out what
    /// `visibility` hides of it. What it places shows as parts do in an
    /// assembly: their bodies, without the datums and sketches they were
    /// built from.
    pub fn draw(
        &self,
        world: &World,
        pose: Pose,
        style: Style,
        visibility: &Visibility,
    ) -> Drawing {
        self.draw_warped(world, pose, style, visibility, &BTreeMap::new())
    }

    /// The same, the instances `warps` names (by their paths from the
    /// drawn world down) stretched as it says, with what they place
    /// (see [`Placed::warp`]).
    pub fn draw_warped(
        &self,
        world: &World,
        pose: Pose,
        style: Style,
        visibility: &Visibility,
        warps: &BTreeMap<Vec<String>, glam::DMat4>,
    ) -> Drawing {
        let mut drawing = Drawing::default();
        self.add(
            &mut drawing,
            world,
            (pose, None),
            style,
            visibility,
            (&mut Vec::new(), warps),
        );
        drawing
    }

    fn add(
        &self,
        drawing: &mut Drawing,
        world: &World,
        (pose, warp): (Pose, Option<glam::DMat4>),
        style: Style,
        visibility: &Visibility,
        (instance, warps): (&mut Vec<String>, &BTreeMap<Vec<String>, glam::DMat4>),
    ) {
        let warp = warps.get(instance.as_slice()).copied().or(warp);
        let scene = self.of(world, style, visibility);
        let base = drawing.next_base();
        drawing.items.push(Placed {
            scene,
            pose,
            instance: instance.clone(),
            base,
            warp,
        });
        // Its cables, where its parts are now (never kept: the parts
        // move, and the cables bend with them).
        if let Some(cables) = crate::cable::cables(world, style, &visibility.cables) {
            let base = drawing.next_base();
            drawing.items.push(Placed {
                scene: Arc::new(cables),
                pose,
                instance: instance.clone(),
                base,
                warp,
            });
        }
        for (name, placed) in world.shown_instances(visibility) {
            instance.push(name.clone());
            self.add(
                drawing,
                &placed.world,
                (pose * placed.pose, warp),
                style,
                &visibility.inside(name, &placed.world),
                (instance, warps),
            );
            instance.pop();
        }
    }
}

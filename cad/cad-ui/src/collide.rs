//! What the parts an assembly's steps put in go through on their way
//! in (see [`workpiece_ops_drawing::collisions`]), and what its cables run
//! through (see [`workpiece_ops_cable::through`]): looked for beside the
//! interface, as it takes seconds for a large assembly, and said by the
//! steps once it is found — in yellow, as what went wrong without
//! failing them.

use std::sync::{Arc, Mutex};

use workpiece_core::World;
use workpiece_core::operation::Facts;

/// What collisions are to be looked for in next (a world, by which it
/// is, and its steps); what they were last found to be, and in what;
/// and whether they are being looked for.
#[derive(Default)]
struct Looking {
    asked: Option<(Arc<World>, Facts)>,
    found: Option<(Arc<World>, Vec<String>, Found)>,
    busy: bool,
}

/// What was found: by the id of each step whose parts go through
/// something, what is said of it.
pub type Found = Arc<Vec<(String, String)>>;
static LOOKING: Mutex<Option<Looking>> = Mutex::new(None);

/// Whether collisions are looked for where they are asked (see
/// [`at_once`]).
static AT_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From here on collisions are looked for where they are asked, and
/// waited for: for tests, which look right after a build.
pub fn at_once() {
    AT_ONCE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether collisions are being looked for beside the interface (whoever
/// draws looks again shortly).
pub fn looking() -> bool {
    LOOKING
        .lock()
        .is_ok_and(|l| l.as_ref().is_some_and(|l| l.busy))
}

/// What is found in `world`: what its parts go through on their way in,
/// and what its cables run through where they lie.
fn found_in(world: &World, facts: &Facts) -> Vec<(String, String)> {
    let mut found = workpiece_ops_drawing::collisions(world, facts);
    let cables = workpiece_ops_cable::through(world).into_iter();
    // (One of an assembly placed in this one is said there.)
    found.extend(
        cables
            .filter(|met| !met.cable.contains('/'))
            .map(|met| (met.cable.clone(), format!("collision: {}", met.said()))),
    );
    found
}

/// The ids of the steps of `facts`.
fn ids(facts: &Facts) -> Vec<String> {
    facts.steps.iter().map(|(_, id)| id.clone()).collect()
}

/// What the parts the steps (`facts`) of `world` put in go through on
/// their way in, by step: `None` while it is being looked for (asked
/// for, if it was not yet). One thread looks, for the last world asked
/// about: one asked about meanwhile waits, and one asked about after it
/// is let go.
pub fn found(world: &Arc<World>, facts: &Facts) -> Option<Found> {
    if world.instances.is_empty() {
        return Some(Arc::new(Vec::new()));
    }
    let steps = ids(facts);
    let mut held = LOOKING.lock().unwrap_or_else(|e| e.into_inner());
    let looking = held.get_or_insert_with(Looking::default);
    if let Some((w, s, found)) = &looking.found
        && Arc::ptr_eq(w, world)
        && *s == steps
    {
        return Some(found.clone());
    }
    // (In a browser, and for tests, looked for here and now, and kept:
    // the tree is made again every frame.)
    if cfg!(target_arch = "wasm32") || AT_ONCE.load(std::sync::atomic::Ordering::Relaxed) {
        let found: Found = Arc::new(found_in(world, facts));
        looking.found = Some((world.clone(), steps, found.clone()));
        return Some(found);
    }
    looking.asked = Some((world.clone(), facts.clone()));
    if looking.busy {
        return None;
    }
    looking.busy = true;
    drop(held);
    let spawned = std::thread::Builder::new()
        .name("collisions".into())
        .spawn(|| {
            loop {
                let asked = {
                    let mut held = LOOKING.lock().unwrap_or_else(|e| e.into_inner());
                    let looking = held.get_or_insert_with(Looking::default);
                    match looking.asked.take() {
                        Some(asked) => asked,
                        None => {
                            looking.busy = false;
                            return;
                        }
                    }
                };
                let (world, facts) = asked;
                let found = Arc::new(found_in(&world, &facts));
                let mut held = LOOKING.lock().unwrap_or_else(|e| e.into_inner());
                let looking = held.get_or_insert_with(Looking::default);
                looking.found = Some((world, ids(&facts), found));
            }
        });
    if spawned.is_err() {
        if let Some(looking) = LOOKING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            looking.busy = false;
        }
        return Some(Arc::new(found_in(world, facts)));
    }
    None
}

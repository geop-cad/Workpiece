//! The [`Engine`]: what builds parts, and builds no more than it must.
//!
//! **Everything is keyed by what it is made from.** The world a part's
//! program has made after a step depends on the steps so far (their
//! arguments), the part's parameters, what the steps start solving from
//! (their entries of the part's cache), the parts they place (keyed the
//! same way, all the way down) and the files they read. Those are hashed
//! into a key, step after step; the world after every step is kept under
//! that step's key. A build looks for the longest stretch of its steps
//! that is kept, and only applies what comes after: a change to step 7
//! builds from step 6, a part placed twelve times is built once, and a
//! STEP file imported into a part of its own stays imported whatever
//! happens to the parts it is placed in.
//!
//! **Where instances are is not part of it.** The poses an assembly's
//! joints leave its parts at are worked out after the last step, on a
//! copy of the world that step made, and its [stamp](World::stamp) says
//! what it is apart from them: dragging a part changes poses and nothing
//! that is drawn has to be made again.
//!
//! **Parts build side by side.** Before a part's steps are applied, the
//! parts they place are started on a [`Pool`] of threads; a part is built
//! by one thread, a build that needs a part another thread is building
//! helps with other work until it is there (unless that one waits, over
//! however many others, for what this thread has under way: then it is
//! built here as well). A [`Cancel`] stops a build at the next [checkpoint](workpiece_core::cancel::checkpoint) the step
//! being applied passes; a step that panics is a step that failed.
//!
//! **An assembly feature is made of prefixes.** A step of an assembly that
//! edits a part is made of the assembly's steps before it and of the
//! part's (see [`features`]): both are builds like any other, kept by
//! their keys, and what is made of the two is kept by both (`Edit`). So
//! the assembly and each part it edits get it from whoever needs it
//! first, and a change to a later step of either builds nothing of the
//! other again.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use workpiece_core::{Builder, Cache, Parameters, World};
use workpiece_ops_instances::AddPart;

use crate::borrow::Edit;
use crate::effect::{self, Effect};
use crate::features::{self, Plan, Upto};
use crate::naming;
use crate::pool::Pool;
use crate::{Part, Workspace, WorkspaceError};

/// What a world is made from, hashed.
pub type Key = u64;

/// How many worlds are kept.
const KEPT: usize = 512;
/// How many whole parts' worlds are kept (besides [`KEPT`] of their
/// steps').
const WHOLES: usize = 2048;

pub use workpiece_core::{Cancel, Cancelled};

/// What a build made: the world, and the part's cache as the build
/// leaves it (what its steps worked out, to start the next build from).
#[derive(Debug, Clone)]
pub struct Built {
    /// The world.
    pub world: Arc<World>,
    /// The cache.
    pub cache: Cache,
    /// The references that lost what they named and were pointed at
    /// what is now where that was: the part's program is to follow.
    pub repaired: Vec<naming::Repair>,
}

/// What a step did where it read `reads` of a world and they were
/// `input` (see [`effect::input`]).
#[derive(Clone)]
struct Met {
    reads: Arc<[workpiece_core::Read]>,
    input: u64,
    effect: Arc<Effect>,
}

/// How many ways of reading the world are kept of one step.
const WAYS: usize = 8;

struct Memo {
    kept: HashMap<Key, Built>,
    /// The keys kept of the worlds after a part's steps, used longest
    /// ago first.
    order: VecDeque<Key>,
    /// The same of whole parts, kept apart: a large assembly's parts'
    /// steps would otherwise push out the parts it places, and every
    /// change of where they are built them all again.
    wholes: VecDeque<Key>,
    /// The parts being built (or waiting to be), by the key of what is
    /// built, with the thread that builds each once one does.
    running: HashMap<Key, Option<std::thread::ThreadId>>,
    /// What each thread waits for, by the same keys: the first of them
    /// under all it does in the meantime.
    waiting: HashMap<std::thread::ThreadId, Vec<Key>>,
    /// What assembly features made of the parts they edit, by what it is
    /// made of, and the keys, oldest first.
    edits: HashMap<Key, Vec<EditMet>>,
    edit_order: VecDeque<Key>,
    /// Whether assembly features could be made as a whole, by what each
    /// is made of (why not, if not), and the keys, oldest first.
    whole: HashMap<Key, Option<String>>,
    whole_order: VecDeque<Key>,
    /// How many times an assembly feature was applied to a part: for
    /// tests.
    edited: usize,
    /// What steps did, by what they were and what they read (see
    /// [`crate::effect`]), and their keys, oldest first.
    effects: HashMap<Key, Vec<Met>>,
    effect_order: VecDeque<Key>,
    /// How many steps were applied (not found kept, nor their effects):
    /// for tests.
    applied: usize,
}

/// What an assembly feature made of a part where it read `reads` of the
/// assembly with the part's bodies in it and they were `input` (see
/// [`effect::input`]).
#[derive(Clone)]
struct EditMet {
    reads: Arc<[workpiece_core::Read]>,
    input: u64,
    edit: Arc<Edit>,
}

impl Memo {
    /// Whether the thread `me` may wait for what is built under `key`:
    /// not if the thread that builds it waits, over however many others,
    /// for something `me` has under way.
    fn may_wait(&self, me: std::thread::ThreadId, key: Key) -> bool {
        let mut seen = HashSet::new();
        let mut todo = vec![key];
        while let Some(key) = todo.pop() {
            let Some(Some(by)) = self.running.get(&key) else {
                continue;
            };
            if *by == me {
                return false;
            }
            if seen.insert(*by) {
                todo.extend(self.waiting.get(by).into_iter().flatten().copied());
            }
        }
        true
    }
}

/// Something a thread is making that others wait for (see [`Run::once`]):
/// until it is dropped, however that comes.
struct Making<'a>(&'a Inner, Key);

impl Drop for Making<'_> {
    fn drop(&mut self) {
        lock(&self.0.memo).running.remove(&self.1);
    }
}

struct Inner {
    memo: Mutex<Memo>,
    pool: Option<Pool>,
    /// Where what is built is kept on disk as well, if anywhere (see
    /// [`crate::disk`]).
    /// With how long a part must have taken to build to be written.
    disk: Mutex<Option<(std::path::PathBuf, f64)>>,
}

/// Builds parts, keeping what it built. Cloning it shares what is kept.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Engine({:?})", self.inner.pool)
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::inline()
    }
}

use crate::pool::lock;

impl Engine {
    fn with(pool: Option<Pool>) -> Self {
        Self {
            inner: Arc::new(Inner {
                memo: Mutex::new(Memo {
                    kept: HashMap::new(),
                    order: VecDeque::new(),
                    wholes: VecDeque::new(),
                    running: HashMap::new(),
                    waiting: HashMap::new(),
                    edits: HashMap::new(),
                    edit_order: VecDeque::new(),
                    whole: HashMap::new(),
                    whole_order: VecDeque::new(),
                    edited: 0,
                    effects: HashMap::new(),
                    effect_order: VecDeque::new(),
                    applied: 0,
                }),
                pool,
                disk: Mutex::new(None),
            }),
        }
    }

    /// Keeps what is built on disk as well, in `folder` (relative to the
    /// working directory where it is relative), and starts from what is
    /// there: a part opened again is not built again. `None` keeps it
    /// in memory only.
    pub fn keep_on_disk(&self, folder: Option<std::path::PathBuf>) {
        crate::disk::keep_edits_in(folder.as_deref());
        *lock(&self.inner.disk) = folder.map(|f| (f, 0.3));
    }

    /// [`keep_on_disk`](Self::keep_on_disk), writing only what took more
    /// than `seconds` to build (what is made again in an instant is not
    /// worth keeping; by default, a third of a second).
    pub fn keep_on_disk_after(&self, folder: std::path::PathBuf, seconds: f64) {
        crate::disk::keep_edits_in(Some(&folder));
        *lock(&self.inner.disk) = Some((folder, seconds));
    }

    /// An engine that builds on the thread that asks.
    pub fn inline() -> Self {
        Self::with(None)
    }

    /// An engine that builds the parts a part places on `threads`
    /// threads beside the one that asks.
    pub fn threaded(threads: usize) -> Self {
        Self::with(Some(Pool::new(threads)))
    }

    /// The pool of threads, if it has one: for running whole builds off
    /// the thread that asks.
    pub fn pool(&self) -> Option<&Pool> {
        self.inner.pool.as_ref()
    }

    /// Builds `variant` of the part at `path` (the part as it is by
    /// default, for `None`) with the steps whose positions `keep` takes.
    pub fn build(
        &self,
        workspace: &Arc<Workspace>,
        path: &str,
        variant: Option<&str>,
        keep: &dyn Fn(usize) -> bool,
        cancel: &Cancel,
    ) -> anyhow::Result<Built> {
        // (That it can be built in some order: found out before anything
        // is, as a build going round in a circle would not end.)
        let steps = workspace.resolve(path).map_or(0, |p| p.program.len());
        let upto = (0..steps).rev().find(|i| keep(*i)).map_or(0, |i| i + 1);
        features::first_stuck(workspace, path, Some(upto)).map_err(|(e, at)| {
            let e = anyhow::Error::from(e);
            match workspace.part(path).ok().and_then(|p| p.program.get(at)) {
                Some(op) => e.context(StepFailed(op.id().to_owned())),
                None => e,
            }
            .context(format!("building part {:?}", workspace.called(path)))
        })?;
        Run {
            inner: self.inner.clone(),
            workspace: workspace.clone(),
            cancel: cancel.clone(),
            world: World::new(),
            cache: Cache::default(),
            trace: workpiece_core::Trace::default(),
            parameters: Parameters::new(),
            stack: Vec::new(),
            variant: None,
            keys: HashMap::new(),
            mine: None,
            own: HashMap::new(),
            plan: Arc::default(),
            seen: 0,
        }
        .part(path, variant, keep)
    }

    /// Makes the outputs of the part at `path` (see [`Part::outputs`]) of
    /// `built`, what a build of its whole program made: what became of
    /// each, in their order, made side by side.
    pub fn outputs(
        &self,
        workspace: &Workspace,
        path: &str,
        variant: Option<&str>,
        built: &Built,
    ) -> anyhow::Result<Vec<crate::outputs::Outcome>> {
        let part = workspace.part(path)?;
        let parameters = part.resolve(variant)?;
        Ok(crate::outputs::make(
            part,
            &built.world,
            &parameters,
            &built.cache,
        ))
    }

    /// How many steps were applied so far, rather than found kept: for
    /// tests.
    pub fn applied(&self) -> usize {
        lock(&self.inner.memo).applied
    }

    /// How many times an assembly feature was applied to a part so far,
    /// rather than found kept: for tests.
    pub fn edited(&self) -> usize {
        lock(&self.inner.memo).edited
    }

    /// How many worlds are kept: for tests.
    pub fn kept(&self) -> usize {
        lock(&self.inner.memo).kept.len()
    }
}

/// Which step of the part that was built failed, as the context of why:
/// the outermost in an error is of the part asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepFailed(pub String);

impl std::fmt::Display for StepFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "operation {:?}", self.0)
    }
}

/// One build: a part being built, on top of those that place it.
struct Run {
    inner: Arc<Inner>,
    workspace: Arc<Workspace>,
    cancel: Cancel,
    /// The world being built: the innermost part on `stack`.
    world: World,
    /// What the step being applied reads of it.
    trace: workpiece_core::Trace,
    cache: Cache,
    parameters: Parameters,
    /// The paths of the parts being built, outermost first.
    stack: Vec<String>,
    /// The variant the innermost of them is built as.
    variant: Option<String>,
    /// The keys of parts worked out so far, each built as far as is said
    /// (whole, for none).
    keys: HashMap<(String, Option<String>, Upto), Key>,
    /// The part this run was started to build, by its key as
    /// [`Run::key_of`] has it (and the parts being built are marked
    /// running by): the one it must not wait for.
    mine: Option<Key>,
    /// Of the part whose step keys were worked out last: what each of
    /// its steps is by itself (its arguments, what it starts solving
    /// from, the part or file it names), whatever came before it.
    own: HashMap<usize, Key>,
    /// How far the parts are built that the part being built places.
    plan: Arc<Plan>,
    /// Of that part: the key of what its steps make for a part that
    /// places it — of all of them but those that only document it (a
    /// drawing, instructions), which change nothing a placer sees.
    seen: Key,
}

/// `of`, hashed as the engine hashes what worlds are made from.
pub(crate) fn hash_of(of: impl Hash) -> Key {
    hash(of)
}

fn hash(of: impl Hash) -> Key {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// What `cache` has of the steps of `part` that are settled after its
/// last step (where what it places is, which joints were made), as
/// text: what a build of the part keeps them by besides its steps. Of
/// those steps whose positions `keep` takes.
fn settled(part: &Part, cache: &Cache, keep: &dyn Fn(usize) -> bool) -> String {
    let mut entries = String::new();
    for (i, op) in part.program.iter().enumerate() {
        if op.settles() && keep(i) {
            let of: Vec<(&str, &[f64])> = cache.of(op.id()).collect();
            entries.push_str(&format!("{}{of:?}", op.id()));
        }
    }
    entries
}

/// What a file is, as far as can be told without reading it.
fn file_stamp(path: &str) -> Key {
    workpiece_core::files::stamp(path).unwrap_or(0)
}

impl Run {
    fn resolve(&self, path: &str) -> Result<Cow<'_, Part>, WorkspaceError> {
        self.workspace.resolve(path)
    }

    /// A run of its own on top of the parts in `stack`: nothing of this
    /// one changes with it.
    fn aside(&self, stack: Vec<String>) -> Run {
        Run {
            inner: self.inner.clone(),
            workspace: self.workspace.clone(),
            cancel: self.cancel.clone(),
            world: World::new(),
            cache: Cache::default(),
            trace: workpiece_core::Trace::default(),
            parameters: Parameters::new(),
            stack,
            variant: None,
            keys: self.keys.clone(),
            mine: None,
            own: HashMap::new(),
            plan: Arc::default(),
            seen: 0,
        }
    }

    /// The key of the part at `path`, built `upto` a step or whole: of
    /// its last step. `above` are the parts that (would) place it, for finding a part that
    /// contains itself.
    fn key_of(
        &mut self,
        path: &str,
        variant: Option<&str>,
        upto: Upto,
        above: &mut Vec<String>,
    ) -> anyhow::Result<Key> {
        let name = (path.to_owned(), variant.map(str::to_owned), upto);
        if let Some(&key) = self.keys.get(&name) {
            return Ok(key);
        }
        let part = self.resolve(path)?.into_owned();
        let parameters = part
            .resolve(variant)
            .map_err(|e| e.context(format!("building part {:?}", self.workspace.called(path))))?;
        let keep = |i: usize| upto.is_none_or(|n| i < n);
        let keys = self.step_keys(path, &part, &parameters, &part.cache, &keep, above)?;
        // (By what it makes: a drawing of it edited leaves what places
        // it as it was.)
        let key = if keys.is_empty() {
            hash(("empty", path, format!("{parameters:?}")))
        } else {
            self.seen
        };
        // With where what it places is: a drag inside it changes only
        // that, and what places it shows it moved.
        let key = hash((key, settled(&part, &part.cache, &keep)));
        self.keys.insert(name, key);
        Ok(key)
    }

    /// The key after each kept step of `part`, with the step's position.
    fn step_keys(
        &mut self,
        path: &str,
        part: &Part,
        parameters: &Parameters,
        cache: &Cache,
        keep: &dyn Fn(usize) -> bool,
        above: &mut Vec<String>,
    ) -> anyhow::Result<Vec<(usize, Key)>> {
        if let Some(first) = above.iter().position(|p| p == path) {
            let mut cycle = above[first..].to_vec();
            cycle.push(path.into());
            return Err(WorkspaceError::Cycle(cycle).into());
        }
        above.push(path.to_owned());
        let mut key = hash(("part", format!("{parameters:?}"), &part.material));
        let mut seen = key;
        let mut out = Vec::new();
        let mut own = HashMap::new();
        let mut failed = None;
        let mut placing = String::new();
        let plan = Plan::of(&self.workspace, path, part);
        for (i, op) in part.program.iter().enumerate().filter(|(i, _)| keep(*i)) {
            let text = serde_json::to_string(op).unwrap_or_default();
            // (Where a placed part is and whether a joint was made are
            // settled after the last step: no step starts from them.)
            let settled = op.settles();
            // (A feature edits parts where they are.)
            let feature = plan.features.get(&i);
            let solved: Vec<(&str, &[f64])> = if settled {
                Vec::new()
            } else {
                cache.of(op.id()).collect()
            };
            let mut solved = format!("{solved:?}");
            // A step after those that place and join sees what is placed
            // where its joints leave it, from where the part has it.
            if settled {
                let of: Vec<(&str, &[f64])> = cache.of(op.id()).collect();
                if feature.is_some() {
                    solved.push_str(&placing);
                }
                placing.push_str(&format!("{}{of:?}", op.id()));
            } else {
                solved.push_str(&placing);
            }
            // Where what it refers to was: what it finds it by, once its
            // name is lost (see [`naming`]).
            let refs = naming::owner(op.id());
            let was: Vec<(&str, &[f64])> = cache.of(&refs).collect();
            if !was.is_empty() {
                solved.push_str(&format!("{was:?}"));
            }
            // A step that refers to something of a placed part is built
            // against where that part is: it follows the part.
            for source in op.references() {
                if let Some(instance) = source.instance() {
                    let at: Vec<(&str, &[f64])> = cache.of(instance).collect();
                    solved.push_str(&format!("{instance}{at:?}"));
                }
            }
            // What it is built from besides the part: the part it places,
            // as that is; the files it reads, as they are.
            let needs = match op.placed() {
                Some((placed, variant)) => {
                    match self.key_of(placed, variant, plan.placed(placed), above) {
                        Ok(key) => key,
                        // A part that places itself is no part.
                        Err(e)
                            if e.downcast_ref::<WorkspaceError>()
                                .is_some_and(|e| matches!(e, WorkspaceError::Cycle(_))) =>
                        {
                            failed = Some(e);
                            break;
                        }
                        // A part that cannot be read or built: the step is
                        // left out when it is applied (see [`Run::steps`]), the
                        // rest of the part is built; kept by what went wrong.
                        Err(e) => hash(("not built", format!("{e:#}"))),
                    }
                }
                None => match features::stands_for(op) {
                    Some(stands) => self.feature_key(path, stands),
                    None => op.files().first().map_or(0, |file| file_stamp(file)),
                },
            };
            let needs = match feature {
                Some(Err(why)) => hash((needs, why)),
                _ => needs,
            };
            let needs = match op.placed().and_then(|(placed, _)| plan.wrong(placed)) {
                Some(wrong) => hash((needs, wrong)),
                None => needs,
            };
            own.insert(i, hash((&text, &solved, needs)));
            if !op.output() {
                seen = hash((seen, &text, &solved, needs));
            }
            key = hash((key, text, solved, needs));
            // The parts that go on after it, as they are from then on.
            for (path, variant, upto) in self.going_on(part, &plan, i, keep) {
                let needs = self
                    .key_of(&path, variant.as_deref(), upto, above)
                    .unwrap_or_else(|e| hash(("not built", format!("{e:#}"))));
                key = hash((key, needs));
                seen = hash((seen, needs));
            }
            out.push((i, key));
        }
        self.own = own;
        self.seen = seen;
        above.pop();
        match failed {
            Some(e) => Err(e),
            None => Ok(out),
        }
    }

    /// What the step of the part at `path` that stands for `feature` is
    /// made from besides the part: the assembly's steps before that
    /// feature, where they leave what they place, and the feature.
    fn feature_key(
        &mut self,
        path: &str,
        feature: &workpiece_ops_instances::AssemblyFeatureArgs,
    ) -> Key {
        let workspace = self.workspace.clone();
        let (assembly, at, instances) = match features::found(&workspace, path, feature) {
            Ok(found) => found,
            Err(why) => return hash(("no feature", why)),
        };
        // (Not on top of the parts that place this one: that nothing goes
        // round in a circle was found out before.)
        let before = self
            .key_of(&feature.assembly, None, Some(at), &mut Vec::new())
            .unwrap_or_else(|e| hash(("not built", format!("{e:#}"))));
        let op = &assembly.program[at];
        let solved: Vec<(&str, &[f64])> = match op.settles() {
            true => Vec::new(),
            false => assembly.cache.of(op.id()).collect(),
        };
        let text = serde_json::to_string(op).unwrap_or_default();
        // (What another part it edits lacks for it fails it here too.)
        let mut plan = Plan::of(&workspace, &feature.assembly, assembly);
        let unfit = plan.features.remove(&at).and_then(Result::err);
        hash((before, text, format!("{solved:?}"), instances, unfit))
    }

    /// The parts `part` places that go on once its step at `k` is done
    /// (see [`Plan::going_on`]), each variant of them placed by one of
    /// the steps `keep` takes so far.
    fn going_on(
        &self,
        part: &Part,
        plan: &Plan,
        k: usize,
        keep: &dyn Fn(usize) -> bool,
    ) -> Vec<(String, Option<String>, Upto)> {
        if plan.is_plain() {
            return Vec::new();
        }
        let mut all: Vec<(String, Option<String>, Upto)> = Vec::new();
        let going = plan.going_on(k);
        for (i, op) in part.program[..=k].iter().enumerate() {
            let Some((path, variant)) = op.placed().filter(|_| keep(i)) else {
                continue;
            };
            // (One placed just now goes on to where the others are.)
            let upto = match going.iter().find(|g| g.0 == path) {
                Some((_, upto)) => *upto,
                None if i == k && plan.upto(path, k + 1) != plan.placed(path) => {
                    plan.upto(path, k + 1)
                }
                None => continue,
            };
            let one = (path.to_owned(), variant.map(str::to_owned), upto);
            if !all.contains(&one) {
                all.push(one);
            }
        }
        all
    }

    fn kept(&self, key: Key) -> Option<Built> {
        let mut memo = lock(&self.inner.memo);
        let found = memo.kept.get(&key).cloned()?;
        // (Used now: the last to go.)
        let memo = &mut *memo;
        for order in [&mut memo.order, &mut memo.wholes] {
            if let Some(at) = order.iter().rposition(|k| *k == key) {
                order.remove(at);
                order.push_back(key);
            }
        }
        Some(found)
    }

    /// Keeps `built` by `key`, the world after some of a part's steps.
    fn keep(&self, key: Key, built: &Built) {
        self.keep_as(key, built, false);
    }

    /// Keeps `built` by `key`, a whole part's world (see
    /// [`Memo::wholes`]).
    fn keep_whole(&self, key: Key, built: &Built) {
        self.keep_as(key, built, true);
    }

    fn keep_as(&self, key: Key, built: &Built, whole: bool) {
        let mut memo = lock(&self.inner.memo);
        let memo = &mut *memo;
        let fresh = memo.kept.insert(key, built.clone()).is_none();
        let (order, other, most) = if whole {
            (&mut memo.wholes, &mut memo.order, WHOLES)
        } else {
            (&mut memo.order, &mut memo.wholes, KEPT)
        };
        if fresh {
            order.push_back(key);
        } else if whole && let Some(at) = other.iter().position(|k| *k == key) {
            // (A step's world that is the whole part's too: kept as that.)
            other.remove(at);
            order.push_back(key);
        }
        while order.len() > most {
            if let Some(old) = order.pop_front() {
                memo.kept.remove(&old);
            }
        }
    }

    /// Starts the parts the steps `ahead` place on the pool.
    fn start_placed(&mut self, part: &Part, plan: &Plan, ahead: &[usize]) {
        let placed = ahead.iter().filter_map(|&i| part.program[i].placed());
        let wanted = placed
            .map(|(path, variant)| {
                let upto = plan.placed(path);
                (path.to_owned(), variant.map(str::to_owned), upto)
            })
            .collect();
        self.start(wanted);
    }

    /// Starts the parts `wanted` (by path, variant and how far each is
    /// built) on the pool, those that are neither kept nor being built.
    fn start(&mut self, parts: Vec<(String, Option<String>, Upto)>) {
        if self.inner.pool.is_none() {
            return;
        }
        let mut wanted: Vec<(String, Option<String>, Upto, Key)> = Vec::new();
        for (path, variant, upto) in parts {
            let mut above = self.stack.clone();
            let Ok(key) = self.key_of(&path, variant.as_deref(), upto, &mut above) else {
                continue;
            };
            if !wanted.iter().any(|w| w.3 == key) {
                wanted.push((path, variant, upto, key));
            }
        }
        for (path, variant, upto, key) in wanted {
            {
                let mut memo = lock(&self.inner.memo);
                if memo.kept.contains_key(&key) || memo.running.contains_key(&key) {
                    continue;
                }
                memo.running.insert(key, None);
            }
            let mut run = self.aside(self.stack.clone());
            run.mine = Some(key);
            let inner = self.inner.clone();
            let task = move || {
                if let Some(by) = lock(&inner.memo).running.get_mut(&key) {
                    *by = Some(std::thread::current().id());
                }
                // What fails here fails again, and is told, where the
                // part is placed.
                // (And however it ends, nobody waits for it after.)
                let cancel = run.cancel.clone();
                let keep = |i: usize| upto.is_none_or(|n| i < n);
                let _ = cancel.run(|| run.part(&path, variant.as_deref(), &keep));
                lock(&inner.memo).running.remove(&key);
            };
            if let Some(pool) = &self.inner.pool {
                pool.spawn(task);
            }
        }
    }

    /// Helps with other work until what another thread builds under `key`
    /// is there, if one does and it does not wait for this one.
    fn wait_for(&self, key: Key) {
        let Some(pool) = &self.inner.pool else {
            return;
        };
        let me = std::thread::current().id();
        {
            let mut memo = lock(&self.inner.memo);
            if !memo.running.contains_key(&key) || !memo.may_wait(me, key) {
                return;
            }
            memo.waiting.entry(me).or_default().push(key);
        }
        // (Taken off again however the wait ends: a build told to stop
        // unwinds from here.)
        struct Waited<'a>(&'a Inner, std::thread::ThreadId);
        impl Drop for Waited<'_> {
            fn drop(&mut self) {
                let mut memo = lock(&self.0.memo);
                if let Some(waits) = memo.waiting.get_mut(&self.1) {
                    waits.pop();
                    if waits.is_empty() {
                        memo.waiting.remove(&self.1);
                    }
                }
            }
        }
        let _waited = Waited(&self.inner, me);
        pool.help_until(&|| !lock(&self.inner.memo).running.contains_key(&key));
    }

    /// The part at `path` built `upto` a step or whole, as it is placed:
    /// a build of its own, on top of the parts this one is built on.
    fn placed_world(
        &self,
        path: &str,
        variant: Option<&str>,
        upto: Upto,
    ) -> anyhow::Result<Arc<World>> {
        let mut run = self.aside(self.stack.clone());
        let keep = |i: usize| upto.is_none_or(|n| i < n);
        let world = run.part(path, variant, &keep)?.world;
        // (Placed, it is the part alone, without its flat patterns.)
        Ok(match world.part() {
            Cow::Owned(part) => Arc::new(part),
            Cow::Borrowed(_) => world,
        })
    }

    /// The assembly at `path` as its first `at` steps make it, with its
    /// parts where those leave them. Not on top of the parts being built
    /// (it is one of them that asks, and an earlier stage of it that the
    /// assembly places), and built once if several parts ask at a time.
    fn assembly_before(&self, path: &str, at: usize) -> anyhow::Result<Arc<World>> {
        let mut run = self.aside(Vec::new());
        let key = run.key_of(path, None, Some(at), &mut Vec::new())?;
        let _once = self.once(hash(("stage", key)));
        Ok(run.part(path, None, &|i| i < at)?.world)
    }

    /// Waits until no other thread is making what `key` stands for, and
    /// has the others wait for this one until what is given back is
    /// dropped: so that it is made once and found kept by the others.
    /// (Where waiting could go round in a circle it is made twice.)
    fn once(&self, key: Key) -> Option<Making<'_>> {
        self.inner.pool.as_ref()?;
        let me = std::thread::current().id();
        loop {
            self.wait_for(key);
            let mut memo = lock(&self.inner.memo);
            if let std::collections::hash_map::Entry::Vacant(free) = memo.running.entry(key) {
                free.insert(Some(me));
                return Some(Making(&self.inner, key));
            }
            // (Another began it since: waited for too, if that may be.)
            if !memo.may_wait(me, key) {
                return None;
            }
        }
    }

    /// Has the parts placed so far that the features before the step at
    /// `k` edited stand as they were placed. What stood there, by name:
    /// nothing, if that changes nothing.
    fn stand_as_placed(
        &mut self,
        part: &Part,
        plan: &Plan,
        k: usize,
    ) -> anyhow::Result<Vec<(String, Arc<World>)>> {
        if plan.is_plain() {
            return Ok(Vec::new());
        }
        let on = |path: &str| plan.upto(path, k) != plan.placed(path);
        let wanted: Vec<(&AddPart, Upto)> = part.program[..k]
            .iter()
            .filter_map(|op| op.downcast_ref::<AddPart>())
            .filter(|add| on(&add.args.part))
            .map(|add| (add, plan.placed(&add.args.part)))
            .collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let stood = self
            .world
            .instances
            .iter()
            .map(|(name, i)| (name.clone(), i.world.clone()))
            .collect();
        self.stand(&part.program[..k], &wanted)?;
        Ok(stood)
    }

    /// Has the parts that go on once the step at `k` is done stand as
    /// they are from then on: those it edited, with what it made of them.
    fn go_on(
        &mut self,
        part: &Part,
        plan: &Plan,
        k: usize,
        keep: &dyn Fn(usize) -> bool,
    ) -> anyhow::Result<()> {
        let going = self.going_on(part, plan, k, keep);
        if going.is_empty() {
            return Ok(());
        }
        // (All but the first beside this thread, which needs them next.)
        self.start(going.iter().skip(1).cloned().collect());
        let steps = &part.program[..=k];
        let mut wanted = Vec::new();
        for (i, op) in steps.iter().enumerate().filter(|(i, _)| keep(*i)) {
            let Some(add) = op.downcast_ref::<AddPart>() else {
                continue;
            };
            let path = &add.args.part;
            let of = |g: &&(String, Option<String>, Upto)| g.0 == *path && g.1 == add.args.variant;
            let (Some(to), Some(instance)) =
                (going.iter().find(of), self.world.instances.get(&add.id))
            else {
                continue;
            };
            let from = match i == k {
                true => plan.placed(path),
                false => plan.upto(path, k),
            };
            self.as_built(add, from, &instance.world)?;
            wanted.push((add, to.2));
        }
        self.stand(steps, &wanted)
    }

    /// Fails if `world`, what stands where `add` placed its part, is not the
    /// part built `upto` there: what a step of the assembly made of the
    /// placed part alone (a cut that is not in the part) would be lost with
    /// it as the part goes on.
    fn as_built(&self, add: &AddPart, upto: Upto, world: &World) -> anyhow::Result<()> {
        let was = self.placed_world(&add.args.part, add.args.variant.as_deref(), upto)?;
        anyhow::ensure!(
            add.args.taken(was)?.stamp == world.stamp,
            "{} is changed by a step before it that changes the part only as it is placed \
             here (Cut parts): move that step after the last one that edits the part itself",
            add.id
        );
        Ok(())
    }

    /// Has the parts placed by the steps `wanted` stand as they are built
    /// so far: what stands where they do is another world, in the same
    /// place. What `steps` made of them as they are placed — copies, mirror
    /// images — follows.
    fn stand(
        &mut self,
        steps: &[crate::AnyOperation],
        wanted: &[(&AddPart, Upto)],
    ) -> anyhow::Result<()> {
        use workpiece_ops_instances::{MirrorPart, PatternPart};
        let mut changed: HashSet<String> = HashSet::new();
        for op in steps {
            let id = op.id();
            if let Some(add) = op.downcast_ref::<AddPart>() {
                let Some((_, upto)) = wanted.iter().find(|w| w.0.id == id) else {
                    continue;
                };
                // (Left out: said there.)
                let Some(instance) = self.world.instances.get(id) else {
                    continue;
                };
                let was = instance.world.stamp;
                let world =
                    self.placed_world(&add.args.part, add.args.variant.as_deref(), *upto)?;
                let world = add.args.taken(world)?;
                if world.stamp != was
                    && let Some(instance) = self.world.instances.get_mut(id)
                {
                    instance.world = world;
                    changed.insert(id.to_owned());
                }
                continue;
            }
            let (of, mirrored) = if let Some(copies) = op.downcast_ref::<PatternPart>() {
                (copies.args.of.as_ref(), false)
            } else if let Some(image) = op.downcast_ref::<MirrorPart>() {
                (image.args.of.as_ref(), true)
            } else {
                continue;
            };
            let Some(first) = of
                .filter(|of| changed.contains(*of))
                .and_then(|of| self.world.instances.get(of))
            else {
                continue;
            };
            let world = match mirrored {
                true => Arc::new(workpiece_ops_instances::image(&first.world)?),
                false => first.world.clone(),
            };
            for (name, copy) in &mut self.world.instances {
                let made = name
                    .strip_prefix(id)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
                if made {
                    copy.world = world.clone();
                    changed.insert(name.clone());
                }
            }
        }
        Ok(())
    }

    /// Applies the step at `i` of the assembly being built, an assembly
    /// feature that edits `edits`, to the assembly itself: what of it is
    /// done there. The parts it edits have it in their own steps.
    fn apply_feature(
        &mut self,
        op: &crate::AnyOperation,
        edits: &[features::Edited],
    ) -> anyhow::Result<()> {
        // What it uses up of the assembly's own bodies (one cut out of a
        // part): as it says where it is done to the first part.
        let uses_own = op
            .references()
            .iter()
            .any(|s| matches!(s, workpiece_core::Source::Topology(_)));
        let mut used_up = Vec::new();
        if uses_own
            && let Some(first) = edits.first()
            && let Some(instance) = first.instances.first()
            && let Some(placed) = self.world.instances.get(instance)
        {
            let part = placed.world.clone();
            let one = std::slice::from_ref(instance);
            let at = self.world.clone();
            let cache = self.cache.clone();
            let edit = self.edit(&at, (&self.parameters, &cache), op, one, &part, op.id())?;
            used_up.clone_from(&edit.used_up);
        }
        if let Some(here) = op.done_here() {
            let (scratch, here) = crate::borrow::borrowed(&self.world, &here, None)?;
            let run = self.on(scratch, &self.parameters, &self.cache);
            let made = here.make(&run)?;
            self.put(made)?;
        }
        let gone: Vec<_> = used_up
            .iter()
            .filter_map(|name| self.world.topo.resolve(name))
            .collect();
        self.world.topo.remove_bodies(&gone);
        Ok(())
    }

    /// Fails if the feature at `at` of `assembly` (at `path`) cannot be
    /// made as a whole — in every part it edits, and in the assembly itself
    /// — with the reason the assembly's own step fails with: it is made in
    /// all of them or in none. `before` is the assembly up to it.
    fn made_whole(
        &self,
        path: &str,
        assembly: &Part,
        at: usize,
        before: &World,
        parameters: &Parameters,
    ) -> anyhow::Result<()> {
        // (Not on top of the parts being built, some of which it builds as
        // far as before it.)
        let mut run = self.aside(Vec::new());
        let op = &assembly.program[at];
        let text = serde_json::to_string(op).unwrap_or_default();
        let solved: Vec<(&str, &[f64])> = assembly.cache.of(op.id()).collect();
        let key = run.key_of(path, None, Some(at), &mut Vec::new())?;
        let plan = Plan::of(&self.workspace, path, assembly);
        let edits = match plan.features.get(&at) {
            Some(Ok(edits)) => edits.clone(),
            Some(Err(why)) => anyhow::bail!("{why}"),
            None => return Ok(()),
        };
        let key = hash(("whole", key, text, format!("{solved:?}{parameters:?}")));
        let _once = self.once(key);
        let known = lock(&self.inner.memo).whole.get(&key).cloned();
        let failed = match known {
            Some(failed) => failed,
            None => {
                run.world = before.clone();
                run.parameters = parameters.clone();
                run.cache = assembly.cache.clone();
                run.plan = Arc::new(plan);
                let failed = match run.make_whole(path, assembly, at, &edits) {
                    Ok(()) => None,
                    Err(e) if e.chain().any(|c| c.is::<Cancelled>()) => return Err(e),
                    Err(e) => Some(format!("{e:#}")),
                };
                let mut memo = lock(&self.inner.memo);
                if memo.whole.insert(key, failed.clone()).is_none() {
                    memo.whole_order.push_back(key);
                }
                while memo.whole_order.len() > KEPT {
                    if let Some(old) = memo.whole_order.pop_front() {
                        memo.whole.remove(&old);
                    }
                }
                failed
            }
        };
        match failed {
            Some(why) => Err(anyhow::anyhow!("{why}")),
            None => Ok(()),
        }
    }

    /// Makes the feature at `at` of `assembly` (at `path`), which edits `edits`, in all
    /// of them and in the assembly, whose world as far as before it this run
    /// has: only to find out whether that can be done.
    fn make_whole(
        &mut self,
        path: &str,
        assembly: &Part,
        at: usize,
        edits: &[features::Edited],
    ) -> anyhow::Result<()> {
        use anyhow::Context;
        let op = &assembly.program[at];
        let workspace = self.workspace.clone();
        let before = self.world.clone();
        let cache = self.cache.clone();
        for edited in edits {
            let called = workspace.called(&edited.path);
            let id = features::step_of(&workspace, &edited.path, path, op.id());
            // (Each variant of it that is placed is another world.)
            let mut done: Vec<u64> = Vec::new();
            for instance in &edited.instances {
                if let Some(placed) = before.instances.get(instance) {
                    if done.contains(&placed.world.stamp) {
                        continue;
                    }
                    done.push(placed.world.stamp);
                    let add = assembly.program[..at].iter().find(|o| o.id() == instance);
                    if let Some(add) = add.and_then(|o| o.downcast_ref::<AddPart>()) {
                        let upto = self.plan.upto(&edited.path, at);
                        self.as_built(add, upto, &placed.world)?;
                    }
                }
                let none = World::new();
                let part = before.instances.get(instance).map_or(&none, |i| &i.world);
                let with = (&self.parameters, &cache);
                self.edit(&before, with, op, &edited.instances, part, &id)
                    .with_context(|| format!("it cannot be made in {called}"))?;
            }
        }
        self.apply_feature(op, edits)
    }

    /// A run of its own on `world`, for a step to read it by.
    fn on(&self, world: World, parameters: &Parameters, cache: &Cache) -> Run {
        let mut run = self.aside(self.stack.clone());
        run.world = world;
        run.parameters = parameters.clone();
        run.cache = cache.clone();
        run.plan = self.plan.clone();
        run
    }

    /// What the assembly feature `op` makes of `part`, placed in the
    /// assembly `at` (as it is before the feature, with the assembly's
    /// parameters and cache) as `instances`: what is new named after `id`.
    fn edit(
        &self,
        at: &World,
        (parameters, cache): (&Parameters, &Cache),
        op: &crate::AnyOperation,
        instances: &[String],
        part: &World,
        id: &str,
    ) -> anyhow::Result<Arc<Edit>> {
        use anyhow::Context;
        let solved: Vec<(&str, &[f64])> = cache.of(op.id()).collect();
        let text = serde_json::to_string(op).unwrap_or_default();
        let what = (text, format!("{solved:?}{parameters:?}"), id);
        let mut edit = Edit::default();
        let mut now: Cow<'_, World> = Cow::Borrowed(part);
        for (n, instance) in instances.iter().enumerate() {
            if n > 0 {
                edit.put(&mut now.to_mut().topo)?;
            }
            // (Where each placement of the part is edited, what the others
            // before made of it is there.)
            let pose = {
                let placed = at.instances.get(instance).with_context(|| {
                    let why = at.warnings.get(instance).and_then(|w| w.first());
                    format!(
                        "{instance} is not placed{}",
                        why.map(|w| format!(": {w}")).unwrap_or_default()
                    )
                })?;
                placed.pose
            };
            let mut there = at.clone();
            if let Some(placed) = there.instances.get_mut(instance) {
                let mut world = now.clone().into_owned();
                world.stamp = effect::input(&world, &[workpiece_core::Read::Everything]);
                placed.world = Arc::new(world);
            }
            let done = op.done_to(instance);
            let (scratch, done) = crate::borrow::borrowed(&there, &done, Some(instance))?;
            // The same step of the same part, where it reads the same of
            // the assembly, makes the same of it.
            let key = hash((&what, instance, n));
            let _once = self.once(hash(("edit", key)));
            let ways = lock(&self.inner.memo).edits.get(&key).cloned();
            let mut seen = effect::Now::of(&scratch);
            let known = ways
                .unwrap_or_default()
                .into_iter()
                .find_map(|way| (seen.input(&way.reads) == way.input).then_some(way.edit));
            if let Some(known) = known {
                edit.and(&known);
                continue;
            }
            let mut run = self.on(scratch, parameters, cache);
            run.world.topo.watch();
            let made = done.make(&run)?;
            let looked = run.world.topo.watched();
            (&run as &dyn Builder).looked(looked);
            for source in done.references() {
                run.trace.note(workpiece_core::Read::Owner(source));
            }
            let reads = run.trace.take();
            let name = match n {
                0 => id.to_owned(),
                n => format!("{id}/at{}", n + 1),
            };
            let one = Arc::new(Edit::of(made, &run.world, pose, instance, op.id(), &name)?);
            let way = EditMet {
                input: effect::input(&run.world, &reads),
                reads: reads.into(),
                edit: one.clone(),
            };
            let mut memo = lock(&self.inner.memo);
            memo.edited += 1;
            let fresh = !memo.edits.contains_key(&key);
            let ways = memo.edits.entry(key).or_default();
            ways.insert(0, way);
            ways.truncate(WAYS);
            if fresh {
                memo.edit_order.push_back(key);
            }
            while memo.edit_order.len() > KEPT {
                if let Some(old) = memo.edit_order.pop_front() {
                    memo.edits.remove(&old);
                }
            }
            drop(memo);
            edit.and(&one);
        }
        Ok(Arc::new(edit))
    }

    /// Builds the part in a world of its own, on top of the one being
    /// built, which it leaves as it was: its steps, and then where its
    /// joints leave what it places.
    fn part(
        &mut self,
        path: &str,
        variant: Option<&str>,
        keep: &dyn Fn(usize) -> bool,
    ) -> anyhow::Result<Built> {
        let mut built = self.settled_part(path, variant, keep)?;
        // (A build that was kept has what the steps left out of it had in
        // the cache then: it is found by its own steps. What they have
        // now is the part's to say.)
        let part = self.resolve(path)?.into_owned();
        for (i, op) in part.program.iter().enumerate() {
            if keep(i) {
                continue;
            }
            for id in [op.id().to_owned(), naming::owner(op.id())] {
                let entries: Vec<(String, Vec<f64>)> = part
                    .cache
                    .of(&id)
                    .map(|(name, values)| (name.to_owned(), values.to_vec()))
                    .collect();
                built.cache.replace(&id, entries);
            }
        }
        Ok(built)
    }

    /// The part with what it places where its joints put it.
    fn settled_part(
        &mut self,
        path: &str,
        variant: Option<&str>,
        keep: &dyn Fn(usize) -> bool,
    ) -> anyhow::Result<Built> {
        let steps = self.steps(path, variant, keep)?;
        if steps.world.instances.is_empty() && steps.world.cables.is_empty() {
            return Ok(steps);
        }
        // Kept under the steps and what the part's cache has of where
        // its instances are: a drag changes only that.
        let part = self.resolve(path)?.into_owned();
        let settled_from =
            |cache: &Cache| hash(("settled", steps.world.stamp, settled(&part, cache, keep)));
        let key = settled_from(&part.cache);
        if let Some(built) = self.kept(key) {
            return Ok(built);
        }
        let mut world = (*steps.world).clone();
        // What the steps left, with where the part has its instances.
        let mut cache = steps.cache.clone();
        for op in &part.program {
            if op.settles() {
                let entries: Vec<(String, Vec<f64>)> = part
                    .cache
                    .of(op.id())
                    .map(|(name, values)| (name.to_owned(), values.to_vec()))
                    .collect();
                cache.replace(op.id(), entries);
            }
        }
        workpiece_ops_instances::assembly::settle(&mut world, &mut cache);
        // (How a cable lies is known only now: what is wrong with it is
        // said of the step that makes it.)
        let said: Vec<(String, Vec<String>)> = world
            .cables
            .iter()
            .map(|(name, cable)| (name.clone(), cable.complaints(&world)))
            .filter(|(_, said)| !said.is_empty())
            .collect();
        for (name, said) in said {
            world.warnings.entry(name).or_default().extend(said);
        }
        let built = Built {
            world: Arc::new(world),
            cache,
            repaired: steps.repaired.clone(),
        };
        self.keep_whole(key, &built);
        self.keep_whole(settled_from(&built.cache), &built);
        Ok(built)
    }

    /// The world the part's steps make.
    fn steps(
        &mut self,
        path: &str,
        variant: Option<&str>,
        keep: &dyn Fn(usize) -> bool,
    ) -> anyhow::Result<Built> {
        let part = self.resolve(path)?.into_owned();
        let called = self.workspace.called(path).to_owned();
        let naming = |e: anyhow::Error| e.context(format!("building part {called:?}"));
        let parameters = part.resolve(variant).map_err(naming)?;
        let mut above = self.stack.clone();
        let keys = self.step_keys(path, &part, &parameters, &part.cache, keep, &mut above)?;
        let own = std::mem::take(&mut self.own);
        let seen = self.seen;
        // (A part of no steps is kept too: every instance of it shares
        // one world.)
        let last = keys
            .last()
            .map_or_else(|| hash(("empty", path, format!("{parameters:?}"))), |k| k.1);
        // Another thread may be building just this: help until it has.
        // (It is marked running by the key of the whole part, as
        // `key_of` has it: of the steps that make something, with
        // where what it places is.)
        let whole = hash((
            if keys.is_empty() { last } else { seen },
            settled(&part, &part.cache, keep),
        ));
        if self.mine != Some(whole) {
            self.wait_for(whole);
        }
        if let Some(built) = self.kept(last) {
            return Ok(built);
        }
        // Built before, and kept on disk: as it was.
        let disk = lock(&self.inner.disk).clone();
        if let Some(built) = disk.as_ref().and_then(|(d, _)| crate::disk::read(d, last)) {
            self.keep_whole(last, &built);
            return Ok(built);
        }
        let started = web_time::Instant::now();
        // The longest stretch of the steps that is kept.
        let found = keys
            .iter()
            .enumerate()
            .rev()
            .find_map(|(n, (_, key))| Some((n, self.kept(*key)?)));
        let ahead: Vec<usize> = keys[found.as_ref().map_or(0, |f| f.0 + 1)..]
            .iter()
            .map(|k| k.0)
            .collect();
        self.stack.push(path.to_owned());
        let outer_variant = std::mem::replace(&mut self.variant, variant.map(str::to_owned));
        let plan = Arc::new(Plan::of(&self.workspace, path, &part));
        let outer_plan = std::mem::replace(&mut self.plan, plan.clone());
        self.start_placed(&part, &plan, &ahead);

        let (world, cache) = match &found {
            Some((_, built)) => ((*built.world).clone(), {
                // What the kept steps worked out, over what the part
                // has for the steps still to come.
                let mut cache = part.cache.clone();
                for (i, _) in &keys[..=found.as_ref().map_or(0, |f| f.0)] {
                    // (Where parts are is the part's to say, not what a
                    // kept world was built with: it is no part of the
                    // key the world is kept under.)
                    if part.program[*i].settles() {
                        continue;
                    }
                    let id = part.program[*i].id();
                    let entries: Vec<(String, Vec<f64>)> = built
                        .cache
                        .of(id)
                        .map(|(name, values)| (name.to_owned(), values.to_vec()))
                        .collect();
                    cache.replace(id, entries);
                }
                cache
            }),
            None => (
                World {
                    material: part.material.clone(),
                    // (A part said not to be sectioned — a shaft, a pin —
                    // is drawn whole where a section runs through it.)
                    sectioned: match part.properties.get("Sectioned").map(String::as_str) {
                        Some("No") => workpiece_core::world::Sectioned::Whole,
                        _ => workpiece_core::world::Sectioned::Cut,
                    },
                    ..World::new()
                },
                part.cache.clone(),
            ),
        };
        let outer = (
            std::mem::replace(&mut self.world, world),
            std::mem::replace(&mut self.cache, cache),
            std::mem::replace(&mut self.parameters, parameters.clone()),
        );
        let mut result = Ok(());
        // (What the kept steps had found again, and what these do.)
        let mut repaired = found
            .as_ref()
            .map_or_else(Vec::new, |f| f.1.repaired.clone());
        // Whether what is placed may lie elsewhere than its joints
        // leave it.
        let mut unsettled = !self.world.instances.is_empty();
        // The steps left out: a step that places a part which cannot be
        // read or built, and after one, every step that fails (what was
        // fastened to the part, a cable to it). The rest of the part
        // still builds; each says why in the world's warnings.
        let mut left_out: Vec<String> = Vec::new();
        for (n, &i) in ahead.iter().enumerate() {
            if self.cancel.is_cancelled() {
                result = Err(Cancelled.into());
                break;
            }
            // How far it is, for whoever waits for the build.
            self.cancel
                .report(path, part.program[i].id(), n, ahead.len());
            // What it refers to and no longer finds by name, found by
            // where it was (see [`naming`]).
            let pointed = naming::settle(
                &part.program[i],
                &self.world,
                &mut self.cache,
                &mut repaired,
            );
            let op = pointed.as_ref().unwrap_or(&part.program[i]);
            // What is placed, where its joints leave it: a step after
            // the steps that place and join sees it there, as the last
            // step leaves it. (Worked out on a copy of the cache: what
            // the part keeps of it is settled after its last step.)
            // (A feature edits what is placed, where it is, whatever else
            // it settles.)
            let feature = plan.features.get(&i);
            if unsettled && (!op.settles() || feature.is_some()) {
                let mut scratch = self.cache.clone();
                workpiece_ops_instances::assembly::settle(&mut self.world, &mut scratch);
                unsettled = false;
            }
            let held = (self.world.instances.len(), self.world.joints.len());
            // What says where parts are sees them as they were placed,
            // before the first feature of each.
            let stood = match op.settles() && feature.is_none() {
                true => self.stand_as_placed(&part, &plan, i),
                false => Ok(Vec::new()),
            };
            // The step as it is, with what it reads of the world as it
            // is now: if it met that before, what it did then is done
            // again, and the step is not applied.
            // (What it read is not known before it is applied: it is what
            // it read the times it was, looked at again.)
            let met = own
                .get(&i)
                .filter(|_| feature.is_none() && stood.is_ok() && !op.borrows_placed())
                .map(|own| hash((*own, format!("{parameters:?}"))));
            let ways = met.and_then(|key| lock(&self.inner.memo).effects.get(&key).cloned());
            let mut now = effect::Now::of(&self.world);
            let known = ways
                .unwrap_or_default()
                .into_iter()
                .find_map(|way| (now.input(&way.reads) == way.input).then_some(way.effect));
            if let Some(known) = known
                && let Ok(solved) = known.apply(&mut self.world)
            {
                self.cache.replace(op.id(), solved.to_vec());
            } else {
                let before = effect::Index::light(&self.world);
                // What it reads of the world as it is now, noted while
                // it is applied.
                let was = met.map(|_| self.world.clone());
                lock(&self.inner.memo).applied += 1;
                self.trace.take();
                self.world.topo.take_written();
                self.world.topo.watch();
                // (Stopped or broken, the world it was changing is
                // dropped with the build.)
                let may_leave_out = op.placed().is_some() || !left_out.is_empty();
                let backup = may_leave_out.then(|| (self.world.clone(), self.cache.clone()));
                let cancel = self.cancel.clone();
                let applied = match cancel.run(|| match (&stood, feature) {
                    (Err(e), _) => Err(anyhow::anyhow!("{e:#}")),
                    (_, Some(Err(why))) => Err(anyhow::anyhow!("{why}")),
                    (_, Some(Ok(edits))) => self.apply_feature(op, edits),
                    _ if op.borrows_placed() => self.apply_feature(op, &[]),
                    _ => op.apply(self).map_err(|e| {
                        match features::made_later(&self.workspace, &part, &plan, op) {
                            Some(why) => e.context(why),
                            None => e,
                        }
                    }),
                }) {
                    Ok(applied) => applied,
                    Err(workpiece_core::Stopped::Cancelled) => Err(Cancelled.into()),
                    Err(broke) => Err(anyhow::anyhow!("{broke}")),
                };
                if let Err(e) = applied {
                    let cancelled = e.chain().any(|c| c.is::<Cancelled>());
                    match backup.filter(|_| !cancelled) {
                        Some((world, cache)) => {
                            self.world = world;
                            self.cache = cache;
                            for (instance, world) in stood.unwrap_or_default() {
                                if let Some(instance) = self.world.instances.get_mut(&instance) {
                                    instance.world = world;
                                }
                            }
                            self.world
                                .warnings
                                .entry(op.id().to_owned())
                                .or_default()
                                .push(format!("left out: {e:#}"));
                            left_out.push(op.id().to_owned());
                            self.world.topo.take_written();
                            self.trace.take();
                            if let Some((_, key)) =
                                keys.iter().find(|k| k.0 == i).filter(|k| k.1 != last)
                            {
                                let mut world = self.world.clone();
                                world.stamp = *key;
                                let step = Built {
                                    world: Arc::new(world),
                                    cache: self.cache.clone(),
                                    repaired: repaired.clone(),
                                };
                                self.keep(*key, &step);
                            }
                            continue;
                        }
                        None => {
                            result = Err(e.context(StepFailed(op.id().to_owned())));
                            break;
                        }
                    }
                }
                // The bodies it wrote: as the world noted.
                // What it read: of the bodies, what the world saw it
                // look at; of the rest, what it refers to.
                let looked = self.world.topo.watched();
                (&*self as &dyn Builder).looked(looked);
                for source in op.references() {
                    if !matches!(source, workpiece_core::Source::Topology(_)) {
                        self.trace.note(workpiece_core::Read::Source(source));
                    }
                }
                let reads = self.trace.take();
                let wrote = self.world.topo.take_written();
                let solved: Vec<(String, Vec<f64>)> = self
                    .cache
                    .of(op.id())
                    .map(|(name, values)| (name.to_owned(), values.to_vec()))
                    .collect();
                if let Some(key) = met
                    && let Some(was) = was
                    && let Some(done) = Effect::of(&before, &was, &self.world, &wrote, solved)
                    && done.settle(&mut self.world).is_ok()
                {
                    let way = Met {
                        input: effect::input(&was, &reads),
                        reads: reads.into(),
                        effect: Arc::new(done),
                    };
                    let mut memo = lock(&self.inner.memo);
                    let fresh = !memo.effects.contains_key(&key);
                    let ways = memo.effects.entry(key).or_default();
                    ways.retain(|w| w.reads != way.reads || w.input != way.input);
                    ways.insert(0, way);
                    ways.truncate(WAYS);
                    if fresh {
                        memo.effect_order.push_back(key);
                    }
                    while memo.effect_order.len() > KEPT {
                        if let Some(old) = memo.effect_order.pop_front() {
                            memo.effects.remove(&old);
                        }
                    }
                }
            }
            for (instance, world) in stood.unwrap_or_default() {
                if let Some(instance) = self.world.instances.get_mut(&instance) {
                    instance.world = world;
                }
            }
            unsettled |=
                op.settles() || held != (self.world.instances.len(), self.world.joints.len());
            // The parts that go on from here: what the features so far
            // made of them, and what they do by themselves after it.
            if let Err(e) = self.go_on(&part, &plan, i, keep) {
                result = Err(e.context(StepFailed(op.id().to_owned())));
                break;
            }
            // The world after every step is kept, not only after the
            // last: going back through a part's steps (the scrubber,
            // an edit of an earlier step) builds nothing again.
            if let Some((_, key)) = keys.iter().find(|k| k.0 == i).filter(|k| k.1 != last) {
                let mut world = self.world.clone();
                world.stamp = *key;
                let step = Built {
                    world: Arc::new(world),
                    cache: self.cache.clone(),
                    repaired: repaired.clone(),
                };
                self.keep(*key, &step);
            }
        }
        self.cancel.finished(path);
        self.stack.pop();
        self.plan = outer_plan;
        self.variant = outer_variant;
        let mut world = std::mem::replace(&mut self.world, outer.0);
        let cache = std::mem::replace(&mut self.cache, outer.1);
        self.parameters = outer.2;
        result.map_err(naming)?;

        world.stamp = last;
        let built = Built {
            world: Arc::new(world),
            cache,
            repaired,
        };
        {
            self.keep_whole(last, &built);
            // The same steps, started from what they just worked out,
            // make the same world: the next build asks for that.
            let mut above = self.stack.clone();
            let mut keys = vec![last];
            if let Ok(again) =
                self.step_keys(path, &part, &parameters, &built.cache, keep, &mut above)
                && let Some((_, key)) = again.last()
            {
                self.keep_whole(*key, &built);
                keys.insert(0, *key);
            }
            // On disk too, where that is asked for: what took a while to
            // build (not what a quick change of one step makes again).
            if let Some((disk, _)) =
                disk.filter(|(_, after)| started.elapsed().as_secs_f64() > *after)
            {
                crate::disk::write(disk, keys, built.clone());
            }
        }
        Ok(built)
    }
}

impl Builder for Run {
    fn world(&self) -> &World {
        self.trace.note(workpiece_core::Read::Everything);
        &self.world
    }

    fn put(&mut self, made: workpiece_core::Made<'_>) -> anyhow::Result<()> {
        made.put(&mut self.world, &mut self.cache)
    }

    fn peek(&self) -> &World {
        &self.world
    }

    fn trace(&self) -> Option<&workpiece_core::Trace> {
        Some(&self.trace)
    }

    fn cache(&self) -> &Cache {
        &self.cache
    }

    fn parameters(&self) -> &Parameters {
        &self.parameters
    }

    fn build(&self, path: &str, variant: Option<&str>) -> anyhow::Result<Arc<World>> {
        if let Some(first) = self.stack.iter().position(|p| p == path) {
            let mut cycle = self.stack[first..].to_vec();
            cycle.push(path.into());
            return Err(WorkspaceError::Cycle(cycle).into());
        }
        if let Some(wrong) = self.plan.wrong(path) {
            anyhow::bail!("{wrong}");
        }
        // (As far as before the first step of its own that is made here:
        // where it is does not depend on what is made of it here.)
        self.placed_world(path, variant, self.plan.placed(path))
    }

    fn feature(
        &self,
        assembly: &str,
        feature: &str,
        id: &str,
    ) -> anyhow::Result<workpiece_core::Made<'static>> {
        use anyhow::Context;
        self.trace.note(workpiece_core::Read::Everything);
        let path = self.stack.last().context("no part is being built")?;
        let stands = workpiece_ops_instances::AssemblyFeatureArgs {
            assembly: assembly.to_owned(),
            feature: feature.to_owned(),
        };
        let (part, at, instances) =
            features::found(&self.workspace, path, &stands).map_err(anyhow::Error::msg)?;
        let called = self.workspace.called(assembly).to_owned();
        let before = self
            .assembly_before(assembly, at)
            .with_context(|| format!("building the assembly {called} as far as {feature}"))?;
        let parameters = part.resolve(None)?;
        self.made_whole(assembly, part, at, &before, &parameters)
            .with_context(|| format!("{feature} of the assembly {called}"))?;
        let edit = self
            .edit(
                &before,
                (&parameters, &part.cache),
                &part.program[at],
                &instances,
                &self.world,
                id,
            )
            .with_context(|| format!("{feature} of the assembly {called}"))?;
        Ok(edit.made(id))
    }

    fn spanning(&self, steps: &[String]) -> anyhow::Result<(Arc<World>, Arc<World>)> {
        use anyhow::Context;
        self.trace.note(workpiece_core::Read::Everything);
        let (path, above) = self.stack.split_last().context("no part is being built")?;
        let part = self.resolve(path)?.into_owned();
        let mut span: Option<(usize, usize)> = None;
        for step in steps {
            let at = part
                .program
                .iter()
                .position(|op| op.id() == step)
                .with_context(|| format!("there is no step {step:?}"))?;
            span = Some(span.map_or((at, at), |(lo, hi)| (lo.min(at), hi.max(at))));
        }
        let (first, last) = span.context("no steps are named")?;
        // (Builds of their own of the part's first steps: kept ones, as
        // the part was just built through them.)
        let upto = |n: usize| -> anyhow::Result<Arc<World>> {
            let mut run = Run {
                inner: self.inner.clone(),
                workspace: self.workspace.clone(),
                cancel: self.cancel.clone(),
                world: World::new(),
                cache: Cache::default(),
                trace: workpiece_core::Trace::default(),
                parameters: Parameters::new(),
                stack: above.to_vec(),
                variant: None,
                keys: self.keys.clone(),
                mine: None,
                own: HashMap::new(),
                plan: Arc::default(),
                seen: 0,
            };
            Ok(run.steps(path, self.variant.as_deref(), &|i| i < n)?.world)
        };
        Ok((upto(first)?, upto(last + 1)?))
    }

    fn redone(&self, steps: &[String], on: World) -> anyhow::Result<World> {
        use anyhow::Context;
        self.trace.note(workpiece_core::Read::Everything);
        let path = self.stack.last().context("no part is being built")?;
        let part = self.resolve(path)?.into_owned();
        let mut span: Option<(usize, usize)> = None;
        for step in steps {
            let at = part
                .program
                .iter()
                .position(|op| op.id() == step)
                .with_context(|| format!("there is no step {step:?}"))?;
            span = Some(span.map_or((at, at), |(lo, hi)| (lo.min(at), hi.max(at))));
        }
        let (first, last) = span.context("no steps are named")?;
        // (A run of its own on the world given: nothing of this one
        // changes, and nothing of it is kept.)
        let mut run = Run {
            inner: self.inner.clone(),
            workspace: self.workspace.clone(),
            cancel: self.cancel.clone(),
            world: on,
            cache: Cache::default(),
            trace: workpiece_core::Trace::default(),
            parameters: self.parameters.clone(),
            stack: self.stack.clone(),
            variant: self.variant.clone(),
            keys: self.keys.clone(),
            mine: None,
            own: HashMap::new(),
            plan: Arc::default(),
            seen: 0,
        };
        for op in &part.program[first..=last] {
            op.apply(&mut run)
                .with_context(|| format!("operation {:?}, done again", op.id()))?;
        }
        Ok(run.world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AnyOperation;
    use std::collections::BTreeMap;
    use workpiece_core::world::ORIGIN;
    use workpiece_core::{Measure, Pose, Reference};
    use workpiece_ops_instances::{AddPart, AddPartArgs};
    use workpiece_ops_sweep::ExtrudeArgs;

    /// A cube `id` of `size` around the origin: its sketch and the
    /// extrusion of it.
    fn block(id: &str, size: f64) -> Vec<AnyOperation> {
        let (sketch, extrude) = workpiece_ops_testing::block_steps(id, ORIGIN, [size; 3]);
        vec![sketch.into(), extrude.into()]
    }

    /// The name of the face `which` (`top`, `right`, …) of the block
    /// `body`.
    fn side(which: &str) -> String {
        workpiece_ops_testing::block_face("body", which)
    }

    fn place(id: &str, part: &str) -> AnyOperation {
        AddPart {
            id: id.into(),
            args: AddPartArgs {
                part: part.into(),
                variant: None,
                hold: Default::default(),
                bodies: Vec::new(),
                ..Default::default()
            },
        }
        .into()
    }

    /// An assembly placing `n` different blocks, each twice.
    fn workspace(n: usize) -> Workspace {
        let mut parts = BTreeMap::new();
        let mut program = Vec::new();
        for k in 0..n {
            let path = format!("block{k}");
            parts.insert(path.clone(), Part::new(block("body", 1.0 + k as f64)));
            program.push(place(&format!("a{k}"), &path));
            program.push(place(&format!("b{k}"), &path));
        }
        parts.insert("all".into(), Part::new(program));
        Workspace::new(parts)
    }

    fn build(engine: &Engine, ws: &Workspace, path: &str) -> anyhow::Result<Built> {
        engine.build(&Arc::new(ws.clone()), path, None, &|_| true, &Cancel::new())
    }

    #[test]
    fn what_was_built_is_kept_on_disk_and_another_engine_starts_from_it() -> anyhow::Result<()> {
        // A folder of its own (the files are written beside the build).
        let folder = std::env::temp_dir().join(format!("workpiece-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let ws = workspace(2);
        let first = Engine::inline();
        first.keep_on_disk_after(folder.clone(), 0.0);
        let built = build(&first, &ws, "all")?;
        assert!(first.applied() > 0);
        // (Written beside: wait for the files.)
        let key = built.world.stamp;
        let path = crate::disk::path_of(&folder, key);
        for _ in 0..500 {
            if path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(path.exists(), "{path:?}");
        std::thread::sleep(std::time::Duration::from_millis(200));
        // Another engine (the program started again) builds nothing: the
        // assembly and its blocks are read, the same as they were made.
        let second = Engine::inline();
        second.keep_on_disk(Some(folder.clone()));
        let again = build(&second, &ws, "all")?;
        assert_eq!(second.applied(), 0);
        assert_eq!(
            workpiece_core::world::store::to_json(&again.world)?,
            workpiece_core::world::store::to_json(&built.world)?
        );
        assert_eq!(again.cache, built.cache);
        // What is not on disk is built, as ever.
        let third = Engine::inline();
        third.keep_on_disk(Some(folder.join("elsewhere")));
        build(&third, &ws, "all")?;
        assert!(third.applied() > 0);
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }

    #[test]
    fn features_are_repeated_by_what_their_steps_did() -> anyhow::Result<()> {
        use workpiece_core::math::Axis;
        use workpiece_core::{Source, world::topo::BodyId};
        use workpiece_ops_bodies::{Along, Pattern, PatternArgs};
        use workpiece_ops_features::{Hole, HoleArgs, HolePlace};
        // A block 4 wide with a hole ⌀0.5 through it, 1 in from two of
        // its sides.
        let hole = Hole {
            id: "hole".into(),
            args: HoleArgs {
                place: HolePlace::Offsets,
                face: Some(Source::Topology(side("top")).into()),
                first: Some(Source::Topology(side("right")).into()),
                first_offset: Measure::new(1.0),
                second: Some(Source::Topology(side("back")).into()),
                second_offset: Measure::new(1.0),
                diameter: Measure::new(0.5),
                extent: workpiece_ops_sweep::Extent::ThroughAll,
                ..Default::default()
            },
        };
        let engine = Engine::inline();
        let mut ws = Workspace::new(BTreeMap::from([(
            "plate".to_owned(),
            Part::new([block("body", 4.0), vec![hole.into()]].concat()),
        )]));
        let volume = |built: &Built| -> anyhow::Result<f64> {
            let topo = &built.world.topo;
            let body = topo.resolve::<BodyId>("body").expect("the body");
            Ok(workpiece_boolean::measure(&workpiece_boolean::read(topo, body)?).volume)
        };
        let one = std::f64::consts::PI * 0.25 * 0.25 * 4.0;
        let drilled = build(&engine, &ws, "plate")?;
        assert!((volume(&drilled)? - (64.0 - one)).abs() < 1e-6);
        // The hole, four times around the axis through the middle: a
        // face of it says which feature.
        let face = drilled
            .world
            .topo
            .names()
            .with_prefix("hole")
            .map(|(name, _)| name.to_owned())
            .find(|name| {
                let topo = &drilled.world.topo;
                topo.resolve::<workpiece_core::world::topo::FaceId>(name)
                    .is_some()
            })
            .expect("a face of the hole");
        let pattern = Pattern {
            id: "around".into(),
            args: PatternArgs {
                features: vec![Source::Topology(face).into()],
                along: Along::Circle,
                axis: Some(Reference::frame_axis(ORIGIN, Axis::Z)),
                count: 4,
                ..Default::default()
            },
        };
        let part = ws.parts.get_mut("plate").expect("the part");
        part.program.push(pattern.into());
        let all = build(&engine, &ws, "plate")?;
        assert_eq!(all.world.topo.validate(), Ok(()));
        assert!((volume(&all)? - (64.0 - 4.0 * one)).abs() < 1e-6);
        Ok(())
    }

    /// A block 4 wide (`body`) with a hole ⌀0.5 through it 1 in from
    /// two of its sides, and the name of a face of the hole; and the
    /// volume of the hole.
    fn drilled_block(
        engine: &Engine,
    ) -> anyhow::Result<(Vec<AnyOperation>, String, workpiece_core::math::Point3, f64)> {
        use workpiece_core::Source;
        use workpiece_ops_features::{Hole, HoleArgs, HolePlace};
        let hole = Hole {
            id: "hole".into(),
            args: HoleArgs {
                place: HolePlace::Offsets,
                face: Some(Source::Topology(side("top")).into()),
                first: Some(Source::Topology(side("right")).into()),
                first_offset: Measure::new(1.0),
                second: Some(Source::Topology(side("back")).into()),
                second_offset: Measure::new(1.0),
                diameter: Measure::new(0.5),
                extent: workpiece_ops_sweep::Extent::ThroughAll,
                ..Default::default()
            },
        };
        let program = [block("body", 4.0), vec![hole.into()]].concat();
        let ws = Workspace::new(BTreeMap::from([(
            "plate".to_owned(),
            Part::new(program.clone()),
        )]));
        let built = build(engine, &ws, "plate")?;
        let topo = &built.world.topo;
        let body = topo
            .resolve::<workpiece_core::world::topo::BodyId>("body")
            .expect("the body");
        let solid = workpiece_boolean::read(topo, body)?;
        let wall = solid
            .faces
            .iter()
            .find(|f| f.name.as_deref().is_some_and(|n| n.starts_with("hole")))
            .expect("the hole's wall");
        // (Where its axis is: the middle of its wall's points.)
        let points = wall.surface.control_points();
        let middle =
            points.iter().copied().sum::<workpiece_core::math::Point3>() / points.len() as f64;
        let name = wall.name.clone().expect("named");
        Ok((
            program,
            name,
            middle,
            std::f64::consts::PI * 0.25 * 0.25 * 4.0,
        ))
    }

    #[test]
    fn a_feature_goes_to_each_point_of_a_sketch_wherever_it_is() -> anyhow::Result<()> {
        // In practic1, a pattern of a hole at the one point of a sketch
        // failed ("fewer than two points"), and one at four points, none
        // of them at the hole, put the copies off the part: the hole was
        // taken to be at the point nearest it. It is moved to each point
        // from where it is, unless it is at one already.
        use workpiece_core::math::{Axis, Point2};
        use workpiece_core::{Source, world::topo::BodyId};
        use workpiece_ops_bodies::{Along, Pattern, PatternArgs};
        let engine = Engine::inline();
        let (program, wall, at, one) = drilled_block(&engine)?;
        let volume = |points: &[[f64; 2]]| -> anyhow::Result<f64> {
            let mut sketch = workpiece_ops_sketch::SketchArgs::new("spots");
            sketch.args.plane = Some(Reference::frame_axis(ORIGIN, Axis::Z));
            for p in points {
                let p = sketch.args.add_point(Point2::from_array(*p));
                sketch.args.add(workpiece_ops_sketch::Shape::Point(p));
            }
            let pattern = Pattern {
                id: "spread".into(),
                args: PatternArgs {
                    features: vec![Source::Topology(wall.clone()).into()],
                    along: Along::Points,
                    sketch: Some(Source::Profile("spots".into()).into()),
                    ..Default::default()
                },
            };
            let mut all = program.clone();
            all.extend([sketch.into(), pattern.into()]);
            let ws = Workspace::new(BTreeMap::from([("plate".to_owned(), Part::new(all))]));
            let built = build(&engine, &ws, "plate")?;
            assert_eq!(built.world.topo.validate(), Ok(()));
            let topo = &built.world.topo;
            let body = topo.resolve::<BodyId>("body").expect("the body");
            Ok(workpiece_boolean::measure(&workpiece_boolean::read(topo, body)?).volume)
        };
        // One point, away from the hole: a second hole there.
        assert!((volume(&[[-1.0, -1.0]])? - (64.0 - 2.0 * one)).abs() < 1e-6);
        // Three, none at the hole: three more.
        let three = volume(&[[-1.0, -1.0], [0.0, 0.0], [0.0, -1.0]])?;
        assert!((three - (64.0 - 4.0 * one)).abs() < 1e-6, "{three}");
        // Two, one of them at the hole: one more.
        let two = volume(&[[at.x, at.y], [-1.0, -1.0]])?;
        assert!((two - (64.0 - 2.0 * one)).abs() < 1e-6, "{two}");
        Ok(())
    }

    #[test]
    fn a_hole_fills_a_face_as_far_as_the_margin() -> anyhow::Result<()> {
        use workpiece_core::{Source, world::topo::BodyId};
        use workpiece_ops_bodies::{Along, Grid, Pattern, PatternArgs};
        let engine = Engine::inline();
        let (mut program, wall, _, one) = drilled_block(&engine)?;
        // A square grid 1 apart from the hole at (1, 1) over the top,
        // each copy a margin of 0.25 in from the edges besides its own
        // radius: x and y of −1, 0 and 1.
        program.push(
            Pattern {
                id: "grid".into(),
                args: PatternArgs {
                    features: vec![Source::Topology(wall).into()],
                    along: Along::Fill,
                    face: Some(Source::Topology(side("top")).into()),
                    grid: Grid::Square,
                    spacing: Measure::new(1.0),
                    margin: Measure::new(0.25),
                    ..Default::default()
                },
            }
            .into(),
        );
        let ws = Workspace::new(BTreeMap::from([("plate".to_owned(), Part::new(program))]));
        let built = build(&engine, &ws, "plate")?;
        let topo = &built.world.topo;
        let body = topo.resolve::<BodyId>("body").expect("the body");
        let volume = workpiece_boolean::measure(&workpiece_boolean::read(topo, body)?).volume;
        assert!((volume - (64.0 - 9.0 * one)).abs() < 1e-6, "{volume}");
        Ok(())
    }

    #[test]
    fn a_cut_repeated_cuts_what_its_tool_meets_there() -> anyhow::Result<()> {
        use workpiece_core::math::{Axis, Point2};
        use workpiece_core::{Source, world::topo::BodyId};
        use workpiece_ops_bodies::{Along, Pattern, PatternArgs};
        use workpiece_ops_sweep::Extent;
        // A block 4 across around the origin, and a slot 1 wide cut
        // through it from x = 1 to x = 3: half of the slot's outline is
        // past the block, so only 1 × 1 × 4 is cut.
        let mut sketch = workpiece_ops_sketch::SketchArgs::new("s");
        sketch.args.plane = Some(Reference::frame_axis(ORIGIN, Axis::Z));
        let corners = [[1.0, -0.5], [3.0, -0.5], [3.0, 0.5], [1.0, 0.5]]
            .map(|p| sketch.args.add_point(Point2::from_array(p)));
        for k in 0..4 {
            sketch.args.add_line(corners[k], corners[(k + 1) % 4]);
        }
        let mut slot = ExtrudeArgs::of("slot", Some("s".into()), false);
        slot.args.combine = serde_json::from_str("\"Cut\"")?;
        slot.args.extent = Extent::ThroughBoth;
        // Again 2 to the left: all of its outline is in the block
        // there, and all of it is cut — not a copy of the half.
        let pattern = Pattern {
            id: "again".into(),
            args: PatternArgs {
                features: vec![Source::Topology("slot/side/e7".into()).into()],
                along: Along::Line,
                axis: Some(Reference::frame_axis(ORIGIN, Axis::X)),
                count: 2,
                spacing: Measure::new(-2.0),
                ..Default::default()
            },
        };
        let engine = Engine::inline();
        let mut ws = Workspace::new(BTreeMap::from([(
            "part".to_owned(),
            Part::new([block("body", 4.0), vec![sketch.into(), slot.into()]].concat()),
        )]));
        let volume = |built: &Built| -> anyhow::Result<f64> {
            let topo = &built.world.topo;
            let body = topo.resolve::<BodyId>("body").expect("the body");
            Ok(workpiece_boolean::measure(&workpiece_boolean::read(topo, body)?).volume)
        };
        let once = build(&engine, &ws, "part")?;
        assert!((volume(&once)? - (64.0 - 4.0)).abs() < 1e-9);
        // (A face of the slot says which feature.)
        let face = once
            .world
            .topo
            .names()
            .with_prefix("slot")
            .map(|(name, _)| name.to_owned())
            .find(|name| {
                let topo = &once.world.topo;
                topo.resolve::<workpiece_core::world::topo::FaceId>(name)
                    .is_some()
            })
            .expect("a face of the slot");
        let mut pattern = pattern;
        pattern.args.features = vec![Source::Topology(face).into()];
        ws.part_mut("part")?.program.push(pattern.into());
        let twice = build(&engine, &ws, "part")?;
        assert_eq!(twice.world.topo.validate(), Ok(()));
        assert!((volume(&twice)? - (64.0 - 4.0 - 8.0)).abs() < 1e-9);
        Ok(())
    }

    /// A rectangle `[u0, v0, u1, v1]` sketched on `plane`, called `id`.
    fn rectangle(
        id: &str,
        plane: Reference<workpiece_core::world::DatumPlane>,
        r: [f64; 4],
    ) -> AnyOperation {
        use workpiece_core::math::Point2;
        let mut sketch = workpiece_ops_sketch::SketchArgs::new(id);
        sketch.args.plane = Some(plane);
        let corners = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]]
            .map(|p| sketch.args.add_point(Point2::from_array(p)));
        for k in 0..4 {
            sketch.args.add_line(corners[k], corners[(k + 1) % 4]);
        }
        sketch.into()
    }

    /// An extrusion of the sketch `of`, `by` far, cutting or joining.
    fn extruded(id: &str, of: &str, by: f64, cut: bool) -> AnyOperation {
        let mut extrude = workpiece_ops_sweep::ExtrudeArgs::of(id, Some(of.into()), false);
        extrude.args.distance = Measure::new(by);
        extrude.args.combine = serde_json::from_str(if cut { "\"Cut\"" } else { "\"Join\"" })
            .expect("a way to combine");
        extrude.into()
    }

    /// A fillet of radius `r` of all edges of the face `face`.
    fn rounded(id: &str, face: &str, r: f64) -> AnyOperation {
        use workpiece_ops_blend::{Fillet, FilletArgs};
        Fillet {
            id: id.into(),
            args: FilletArgs {
                edges: vec![workpiece_core::Source::Topology(face.to_owned()).into()],
                size: Measure::new(r),
                ..Default::default()
            },
        }
        .into()
    }

    /// The name of a face of the step `step` all of whose points have
    /// `along` (a coordinate of 0, 1 or 2) equal to `at`.
    fn flat_at(built: &Built, step: &str, along: usize, at: f64) -> String {
        let topo = &built.world.topo;
        let body = topo
            .resolve::<workpiece_core::world::topo::BodyId>("body")
            .expect("the body");
        let solid = workpiece_boolean::read(topo, body).expect("a solid");
        let face = solid.faces.iter().find(|f| {
            f.name.as_deref().is_some_and(|n| n.starts_with(step))
                && f.surface
                    .control_points()
                    .iter()
                    .all(|p| (p[along] - at).abs() < 1e-9)
        });
        face.and_then(|f| f.name.clone()).expect("a flat face")
    }

    /// The name of a face of the step `step`.
    fn face_of(built: &Built, step: &str) -> String {
        let topo = &built.world.topo;
        let body = topo
            .resolve::<workpiece_core::world::topo::BodyId>("body")
            .expect("the body");
        let solid = workpiece_boolean::read(topo, body).expect("a solid");
        let face = solid
            .faces
            .iter()
            .find(|f| f.name.as_deref().is_some_and(|n| n.starts_with(step)));
        face.and_then(|f| f.name.clone())
            .expect("a face of the step")
    }

    fn body_volume(built: &Built) -> f64 {
        let topo = &built.world.topo;
        let body = topo
            .resolve::<workpiece_core::world::topo::BodyId>("body")
            .expect("the body");
        workpiece_boolean::measure(&workpiece_boolean::read(topo, body).expect("a solid")).volume
    }

    fn mirrored(
        id: &str,
        faces: &[&str],
        plane: Reference<workpiece_core::world::DatumPlane>,
    ) -> AnyOperation {
        use workpiece_ops_bodies::{Mirror, MirrorArgs};
        Mirror {
            id: id.into(),
            args: MirrorArgs {
                features: faces
                    .iter()
                    .map(|f| workpiece_core::Source::Topology((*f).to_owned()).into())
                    .collect(),
                plane: Some(plane),
                ..Default::default()
            },
        }
        .into()
    }

    fn same_solid(a: &Built, b: &Built) {
        assert_eq!(a.world.topo.validate(), Ok(()));
        assert_eq!(b.world.topo.validate(), Ok(()));
        let (va, vb) = (body_volume(a), body_volume(b));
        assert!((va - vb).abs() < 1e-9, "{va} against {vb}");
    }

    #[test]
    fn a_pocket_and_its_fillet_mirrored_are_two_pockets_by_hand() -> anyhow::Result<()> {
        use workpiece_core::math::Axis;
        let top = || Reference::<workpiece_core::world::DatumPlane>::topology(side("top"));
        let engine = Engine::inline();
        let mut by_hand = Workspace::new(BTreeMap::from([(
            "part".to_owned(),
            Part::new(
                [
                    block("body", 4.0),
                    vec![
                        rectangle("s1", top(), [0.5, 0.5, 1.5, 1.5]),
                        extruded("pocket", "s1", 1.0, true),
                    ],
                ]
                .concat(),
            ),
        )]));
        let one = build(&engine, &by_hand, "part")?;
        assert!((body_volume(&one) - 63.0).abs() < 1e-9);
        let floor = flat_at(&one, "pocket", 2, 1.0);
        // The two pockets, each with its fillet, drawn by hand: u and
        // v are x and y of the top face, as the sketch frame lays them
        // out, so a mirror in y is v → −v.
        let program = &mut by_hand.part_mut("part")?.program;
        program.push(rounded("round", &floor, 0.2));
        program.push(rectangle("s2", top(), [0.5, -1.5, 1.5, -0.5]));
        program.push(extruded("pocket2", "s2", 1.0, true));
        let floor2 = flat_at(&build(&engine, &by_hand, "part")?, "pocket2", 2, 1.0);
        by_hand
            .part_mut("part")?
            .program
            .push(rounded("round2", &floor2, 0.2));
        let by_hand = build(&engine, &by_hand, "part")?;
        // The same with the features told once and mirrored.
        let once = Workspace::new(BTreeMap::from([(
            "part".to_owned(),
            Part::new(
                [
                    block("body", 4.0),
                    vec![
                        rectangle("s1", top(), [0.5, 0.5, 1.5, 1.5]),
                        extruded("pocket", "s1", 1.0, true),
                        rounded("round", &floor, 0.2),
                    ],
                ]
                .concat(),
            ),
        )]));
        let mut mirror = once.clone();
        let round = face_of(&build(&engine, &once, "part")?, "round");
        mirror.part_mut("part")?.program.push(mirrored(
            "mirror",
            &[&floor, &round],
            Reference::frame_axis(ORIGIN, Axis::Y),
        ));
        let mirror = build(&engine, &mirror, "part")?;
        same_solid(&by_hand, &mirror);
        assert!(body_volume(&mirror) < 62.2);
        // What the steps made there is named under the mirror's id.
        let names = mirror.world.topo.names();
        assert!(names.with_prefix("mirror/pocket").next().is_some());
        assert!(names.with_prefix("mirror/round").next().is_some());
        Ok(())
    }

    #[test]
    fn a_counterbored_hole_mirrored_is_a_hole_by_hand() -> anyhow::Result<()> {
        use workpiece_core::math::Axis;
        use workpiece_core::{Source, world::topo::FaceId};
        use workpiece_ops_features::{Hole, HoleArgs, HoleKind, HolePlace};
        let hole = |id: &str, first: &str| -> AnyOperation {
            Hole {
                id: id.into(),
                args: HoleArgs {
                    place: HolePlace::Offsets,
                    face: Some(Source::Topology(side("top")).into()),
                    first: Some(Source::Topology(side(first)).into()),
                    first_offset: Measure::new(1.0),
                    second: Some(Source::Topology(side("back")).into()),
                    second_offset: Measure::new(1.0),
                    diameter: Measure::new(0.5),
                    kind: HoleKind::Counterbore,
                    head: Measure::new(1.0),
                    head_depth: Measure::new(0.5),
                    extent: workpiece_ops_sweep::Extent::ThroughAll,
                    ..Default::default()
                },
            }
            .into()
        };
        let engine = Engine::inline();
        let part =
            |program| Workspace::new(BTreeMap::from([("part".to_owned(), Part::new(program))]));
        let once = build(
            &engine,
            &part([block("body", 4.0), vec![hole("hole", "right")]].concat()),
            "part",
        )?;
        let both = build(
            &engine,
            &part(
                [
                    block("body", 4.0),
                    vec![hole("hole", "right"), hole("other", "left")],
                ]
                .concat(),
            ),
            "part",
        )?;
        let face = face_of(&once, "hole");
        let mut ws = part([block("body", 4.0), vec![hole("hole", "right")]].concat());
        ws.part_mut("part")?.program.push(mirrored(
            "mirror",
            &[&face],
            Reference::frame_axis(ORIGIN, Axis::Y),
        ));
        let mirror = build(&engine, &ws, "part")?;
        assert!(mirror.world.topo.resolve::<FaceId>(&face).is_some());
        assert!(body_volume(&mirror) < body_volume(&once) - 1.0);
        same_solid(&both, &mirror);
        Ok(())
    }

    #[test]
    fn a_boss_mirrored_about_a_flat_face_is_a_boss_by_hand() -> anyhow::Result<()> {
        // A boss on the top face reaching 0.5 past the right face and
        // so out over it, mirrored in that face (a plane 2 from the
        // middle): a second boss from 1.5 to 3.5, which joins the first.
        let top = || Reference::<workpiece_core::world::DatumPlane>::topology(side("top"));
        let engine = Engine::inline();
        let part =
            |program| Workspace::new(BTreeMap::from([("part".to_owned(), Part::new(program))]));
        let first = |id: &str| -> Vec<AnyOperation> {
            [
                block("body", 4.0),
                vec![
                    rectangle("s1", top(), [-1.0, 0.5, 1.0, 2.5]),
                    extruded(id, "s1", 1.0, false),
                ],
            ]
            .concat()
        };
        let one = build(&engine, &part(first("boss")), "part")?;
        assert!((body_volume(&one) - (64.0 + 4.0)).abs() < 1e-9);
        let mut by_hand = first("boss");
        by_hand.push(rectangle("s2", top(), [-1.0, 1.5, 1.0, 3.5]));
        by_hand.push(extruded("boss2", "s2", 1.0, false));
        let by_hand = build(&engine, &part(by_hand), "part")?;
        let face = face_of(&one, "boss");
        let mut ws = part(first("boss"));
        ws.part_mut("part")?.program.push(mirrored(
            "mirror",
            &[&face],
            Reference::topology(side("right")),
        ));
        let mirror = build(&engine, &ws, "part")?;
        assert!(body_volume(&mirror) > body_volume(&one) + 1.0);
        same_solid(&by_hand, &mirror);
        Ok(())
    }

    #[test]
    fn what_did_not_change_is_not_built_again() -> anyhow::Result<()> {
        let engine = Engine::inline();
        let mut ws = workspace(3);
        let first = build(&engine, &ws, "all")?;
        // The same again: the very same world.
        let again = build(&engine, &ws, "all")?;
        assert!(Arc::ptr_eq(&first.world, &again.world));
        // One block changed: the others' worlds are the ones kept.
        ws.parts
            .insert("block1".into(), Part::new(block("body", 9.0)));
        let changed = build(&engine, &ws, "all")?;
        let world = |b: &Built, name: &str| b.world.instances[name].world.clone();
        assert!(Arc::ptr_eq(&world(&first, "a0"), &world(&changed, "a0")));
        assert!(Arc::ptr_eq(&world(&first, "b2"), &world(&changed, "b2")));
        assert!(!Arc::ptr_eq(&world(&first, "a1"), &world(&changed, "a1")));
        // Both instances of a part share one world.
        assert!(Arc::ptr_eq(&world(&changed, "a1"), &world(&changed, "b1")));
        Ok(())
    }

    #[test]
    fn a_drawing_edited_builds_nothing_of_what_places_the_part() -> anyhow::Result<()> {
        use workpiece_ops_drawing::{Drawing, Sheet};
        let sheet = |name: &str| -> AnyOperation {
            Drawing {
                id: "drawing".into(),
                args: Sheet {
                    name: name.to_owned(),
                    ..Default::default()
                },
            }
            .into()
        };
        let engine = Engine::inline();
        let mut ws = workspace(2);
        ws.part_mut("block1")?.outputs.push(sheet("first"));
        let first = build(&engine, &ws, "all")?;
        let applied = engine.applied();
        // The drawing edited: the part itself has a step to apply, and
        // what places it none; its world there is the one kept.
        ws.part_mut("block1")?.outputs.pop();
        ws.part_mut("block1")?.outputs.push(sheet("second"));
        let again = build(&engine, &ws, "all")?;
        assert_eq!(engine.applied(), applied);
        assert!(Arc::ptr_eq(&first.world, &again.world));
        // And taken away, or one more added: the same.
        ws.part_mut("block1")?.outputs.pop();
        let without = build(&engine, &ws, "all")?;
        assert_eq!(engine.applied(), applied);
        assert!(Arc::ptr_eq(&first.world, &without.world));
        // (A step that makes something is still seen.)
        ws.part_mut("block1")?.program.extend(block("more", 2.0));
        let more = build(&engine, &ws, "all")?;
        assert!(!Arc::ptr_eq(&first.world, &more.world));
        Ok(())
    }

    #[test]
    fn a_step_added_builds_from_the_steps_before_it() -> anyhow::Result<()> {
        let engine = Engine::inline();
        let mut ws = Workspace::new(BTreeMap::from([(
            "part".to_owned(),
            Part::new([block("one", 1.0), block("two", 2.0)].concat()),
        )]));
        let two = build(&engine, &ws, "part")?;
        let kept = engine.kept();
        ws.part_mut("part")?.program.extend(block("three", 3.0));
        let three = build(&engine, &ws, "part")?;
        assert!(three.world.topo.lookup("three").is_some());
        assert!(three.world.topo.lookup("one").is_some());
        // Only the new steps were added to what is kept: the world after
        // the sketch, and the new end (under the key it was asked by, and
        // the key of what it worked out).
        assert!(engine.kept() <= kept + 3, "{} then {}", kept, engine.kept());
        // What is drawn of a world is told apart by its stamp.
        assert_ne!(two.world.stamp, three.world.stamp);
        assert_ne!(three.world.stamp, 0);
        Ok(())
    }

    #[test]
    fn what_a_step_refers_to_is_found_where_it_was_once_its_name_is_lost() -> anyhow::Result<()> {
        use workpiece_core::world::topo::EntityId;
        use workpiece_ops_blend::{Fillet, FilletArgs};
        let round = |edge: &str| -> AnyOperation {
            Fillet {
                id: "round".into(),
                args: FilletArgs {
                    edges: vec![workpiece_core::Source::Topology(edge.to_owned()).into()],
                    size: workpiece_core::Measure::new(0.1),
                    ..Default::default()
                },
            }
            .into()
        };
        // Some edge of the block, rounded: where it is is kept.
        let engine = Engine::inline();
        let block_alone = Workspace::new(BTreeMap::from([(
            "part".to_owned(),
            Part::new(block("one", 1.0)),
        )]));
        let alone = build(&engine, &block_alone, "part")?;
        let names = alone.world.topo.names();
        let edge = names.iter().find(|(_, id)| matches!(id, EntityId::Edge(_)));
        let edge = edge.map(|(name, _)| name.to_owned()).expect("an edge");
        let mut ws = Workspace::new(BTreeMap::from([(
            "part".to_owned(),
            Part::new([block("one", 1.0), vec![round(&edge)]].concat()),
        )]));
        let first = build(&engine, &ws, "part")?;
        let kept = first.cache.get(&format!("round@refs/{edge}"));
        let kept = kept.expect("where the edge is").to_vec();
        let faces = |built: &Built| built.world.topo.faces().len();
        assert_eq!(faces(&first), 7);
        // What the round made has no name of its own: its edges are
        // called by the faces they lie between, not by a number that
        // another edge upstream would shift.
        let made: Vec<&str> = first
            .world
            .topo
            .names()
            .iter()
            .map(|(name, _)| name)
            .collect();
        let between = made.iter().filter(|n| n.starts_with("one/edge[")).count();
        assert!(between >= 4, "{made:?}");
        assert!(made.iter().any(|n| n.contains("+round/")), "{made:?}");
        // The edge under a name that is no more (as after a change
        // upstream that makes it another way): it is found where it
        // was, and rounded as before.
        let part = ws.part_mut("part")?;
        part.program[2] = round("one/gone");
        part.cache = first.cache.clone();
        part.cache
            .replace("round@refs", [("one/gone".to_owned(), kept)]);
        let second = build(&engine, &ws, "part")?;
        assert_eq!(faces(&second), 7);
        // The build says so: the program is to refer to it from now on.
        let [repair] = &second.repaired[..] else {
            anyhow::bail!("expected the edge found again");
        };
        assert_eq!(repair.step, "round");
        assert_eq!(repair.to, workpiece_core::Source::Topology(edge.clone()));
        assert!(first.repaired.is_empty());
        // With nothing kept of where it was, it is lost: never guessed.
        ws.part_mut("part")?.cache = Cache::default();
        let lost = build(&engine, &ws, "part")
            .map(|_| ())
            .expect_err("no such edge");
        assert!(format!("{lost:#}").contains("one/gone"), "{lost:#}");
        Ok(())
    }

    #[test]
    fn what_cuts_through_parts_reads_only_those_it_could_run_into() -> anyhow::Result<()> {
        use workpiece_ops_instances::{CutParts, CutPartsArgs};
        let cut: AnyOperation = CutParts {
            id: "cut".into(),
            args: CutPartsArgs {
                tools: vec![workpiece_core::Source::Topology("tool".into()).into()],
            },
        }
        .into();
        // A part where the tool is, and one far from it.
        let assembly = Part::new(
            [
                block("tool", 0.5),
                vec![place("near", "near"), place("far", "far"), cut],
            ]
            .concat(),
        )
        .placing(
            "far",
            &Pose::from_translation(workpiece_core::math::Point3::X * 10.0),
        );
        let engine = Engine::inline();
        let mut ws = Workspace::new(BTreeMap::from([
            ("near".to_owned(), Part::new(block("a", 1.0))),
            ("far".to_owned(), Part::new(block("a", 1.0))),
            ("all".to_owned(), assembly),
        ]));
        build(&engine, &ws, "all")?;
        let first = engine.applied();
        // Something more inside the far part, which reaches no further
        // for it: the far part is built and placed again, but nothing is
        // cut again.
        ws.part_mut("far")?.program.extend(block("b", 0.5));
        build(&engine, &ws, "all")?;
        let far = engine.applied() - first;
        // The same inside the near part: it is cut again too.
        ws.part_mut("near")?.program.extend(block("b", 0.4));
        build(&engine, &ws, "all")?;
        let near = engine.applied() - first - far;
        assert_eq!(near, far + 1, "{far} then {near}");
        Ok(())
    }

    #[test]
    fn a_step_is_applied_again_only_if_what_it_reads_changed() -> anyhow::Result<()> {
        use workpiece_ops_blend::{Fillet, FilletArgs};
        let round = |body: &str| -> AnyOperation {
            Fillet {
                id: format!("round-{body}"),
                args: FilletArgs {
                    edges: vec![workpiece_core::Source::Topology(body.to_owned()).into()],
                    mitered: true,
                    ..Default::default()
                },
            }
            .into()
        };
        let engine = Engine::inline();
        let mut ws = Workspace::new(BTreeMap::from([(
            "part".to_owned(),
            Part::new([block("one", 1.0), block("two", 2.0), vec![round("two")]].concat()),
        )]));
        let first = build(&engine, &ws, "part")?;
        assert_eq!(engine.applied(), 5);
        // The first block changes: the second is made of nothing of it,
        // and its rounds are of the second alone. Neither is applied
        // again, and the world is as if they had been.
        ws.part_mut("part")?.program.splice(0..2, block("one", 1.5));
        let second = build(&engine, &ws, "part")?;
        assert_eq!(engine.applied(), 7, "only the changed block");
        let faces = |built: &Built, body: &str| {
            let topo = &built.world.topo;
            let id = topo.resolve::<workpiece_core::world::topo::BodyId>(body);
            id.and_then(|b| topo.body_faces(b)).map(|f| f.len())
        };
        assert_eq!(faces(&second, "two"), faces(&first, "two"));
        assert_eq!(faces(&second, "one"), Some(6));
        assert_eq!(second.world.topo.validate(), Ok(()));
        // A step moved to another place among the others (here the
        // blocks, each a sketch and its extrusion), with the same to
        // read there, is not applied again either.
        ws.part_mut("part")?.program[..4].rotate_left(2);
        let third = build(&engine, &ws, "part")?;
        assert_eq!(engine.applied(), 7);
        assert_eq!(faces(&third, "two"), faces(&first, "two"));
        // The rounds are made again when their body changes.
        ws.part_mut("part")?.program.splice(0..2, block("two", 2.5));
        build(&engine, &ws, "part")?;
        assert_eq!(engine.applied(), 10, "the block and its rounds");
        Ok(())
    }

    #[test]
    fn where_parts_are_does_not_change_what_they_are() -> anyhow::Result<()> {
        let engine = Engine::inline();
        let mut ws = workspace(2);
        let first = build(&engine, &ws, "all")?;
        // The part moved by a drag: only its place in the cache changes.
        let moved = Pose::from_translation(workpiece_core::math::Point3::new(5.0, 0.0, 0.0));
        let put = BTreeMap::from([("a0".to_owned(), moved)]);
        workpiece_ops_instances::assembly::keep(&mut ws.part_mut("all")?.cache, &first.world, &put);
        let second = build(&engine, &ws, "all")?;
        assert_eq!(second.world.instances["a0"].pose, moved);
        assert_eq!(second.world.instances["b0"].pose, Pose::IDENTITY);
        // The same worlds placed, and the same stamp: nothing to draw
        // anew.
        assert!(Arc::ptr_eq(
            &first.world.instances["a0"].world,
            &second.world.instances["a0"].world
        ));
        assert_eq!(first.world.stamp, second.world.stamp);
        Ok(())
    }

    #[test]
    fn a_build_of_some_steps_leaves_what_the_cache_has_of_the_others() -> anyhow::Result<()> {
        use crate::Cancel;
        let engine = Engine::inline();
        let mut ws = workspace(2);
        let some = |ws: &Workspace| {
            let ws = Arc::new(ws.clone());
            engine.build(&ws, "all", None, &|i| i < 1, &Cancel::new())
        };
        some(&ws)?;
        // What is placed later is moved; then the first steps are built as
        // before, out of what was kept of them.
        let whole = build(&engine, &ws, "all")?;
        let moved = Pose::from_translation(workpiece_core::math::Point3::new(5.0, 0.0, 0.0));
        let last = ws.parts["all"]
            .program
            .last()
            .expect("a step")
            .id()
            .to_owned();
        let put = BTreeMap::from([(last.clone(), moved)]);
        workpiece_ops_instances::assembly::keep(&mut ws.part_mut("all")?.cache, &whole.world, &put);
        let has = |cache: &Cache| -> Vec<(String, Vec<f64>)> {
            let of = cache.of(&last);
            of.map(|(n, v)| (n.to_owned(), v.to_vec())).collect()
        };
        let now = has(&ws.parts["all"].cache);
        assert!(!now.is_empty());
        assert_eq!(has(&some(&ws)?.cache), now);
        assert_eq!(has(&some(&ws)?.cache), now);
        Ok(())
    }

    #[test]
    fn a_step_can_stand_on_a_placed_part_and_follows_it() -> anyhow::Result<()> {
        use workpiece_core::Source;
        use workpiece_core::world::Datum;
        use workpiece_ops_datum::{AddPlane, AddPlaneArgs, PlaneMode};
        // A plane a little above the top of a block placed in the part.
        let top = Source::placed(&["a".to_owned()], Source::Topology(side("top")));
        let plane = AddPlane {
            id: "above".into(),
            args: AddPlaneArgs {
                mode: PlaneMode::Offset,
                references: vec![top.into()],
                distance: 2.0,
                ..AddPlaneArgs::default()
            },
        };
        let mut ws = Workspace::new(BTreeMap::from([
            ("block".to_owned(), Part::new(block("body", 1.0))),
            (
                "on".to_owned(),
                Part::new(vec![place("a", "block"), plane.into()]),
            ),
        ]));
        let engine = Engine::inline();
        let height = |ws: &Workspace| -> anyhow::Result<f64> {
            let built = build(&engine, ws, "on")?;
            let Some(Datum::Plane(plane)) = built.world.datums.get("above") else {
                anyhow::bail!("no plane");
            };
            assert!(
                plane
                    .normal()
                    .abs_diff_eq(workpiece_core::math::Point3::Z, 1e-9)
            );
            Ok(plane.origin().z)
        };
        assert!((height(&ws)? - 2.5).abs() < 1e-9);
        // The block is lifted: the plane goes with it.
        let lifted = Pose::from_translation(workpiece_core::math::Point3::new(0.0, 0.0, 10.0));
        let part = ws.part_mut("on")?.clone().placing("a", &lifted);
        ws.parts.insert("on".into(), part);
        assert!((height(&ws)? - 12.5).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn a_placed_part_that_cannot_be_read_is_left_out_and_the_rest_still_builds()
    -> anyhow::Result<()> {
        use workpiece_core::Source;
        use workpiece_ops_datum::{AddPlane, AddPlaneArgs, PlaneMode};
        // An assembly that places a block, a part whose file is gone, a
        // plane on that missing part's top, and another block.
        let on_missing: AnyOperation = AddPlane {
            id: "on".into(),
            args: AddPlaneArgs {
                mode: PlaneMode::Offset,
                references: vec![
                    Source::placed(&["gone".to_owned()], Source::Topology(side("top"))).into(),
                ],
                distance: 0.0,
                ..AddPlaneArgs::default()
            },
        }
        .into();
        let ws = Workspace::new(BTreeMap::from([
            ("block".to_owned(), Part::new(block("body", 1.0))),
            (
                "all".to_owned(),
                Part::new(vec![
                    place("first", "block"),
                    place("gone", "missing.wpc"),
                    on_missing,
                    place("last", "block"),
                ]),
            ),
        ]));
        let engine = Engine::inline();
        let built = build(&engine, &ws, "all")?;
        let world = &built.world;
        assert!(world.instances.contains_key("first"));
        assert!(
            world.instances.contains_key("last"),
            "built past what is missing"
        );
        assert!(!world.instances.contains_key("gone"));
        assert!(!world.datums.contains_key("on"));
        // Each left-out step says why.
        let said = |id: &str| {
            world
                .warnings
                .get(id)
                .map(|w| w.join(" "))
                .unwrap_or_default()
        };
        assert!(said("gone").contains("missing.wpc"), "{}", said("gone"));
        assert!(said("on").starts_with("left out"), "{}", said("on"));
        // Built again, it is kept as it was.
        let applied = engine.applied();
        build(&engine, &ws, "all")?;
        assert_eq!(engine.applied(), applied);
        // A step that fails in a part that places nothing missing still
        // fails the build.
        let broken = Workspace::new(BTreeMap::from([(
            "p".to_owned(),
            Part::new(vec![
                AddPlane {
                    id: "nowhere".into(),
                    args: AddPlaneArgs {
                        mode: PlaneMode::Offset,
                        references: vec![Source::Topology(side("top")).into()],
                        ..AddPlaneArgs::default()
                    },
                }
                .into(),
            ]),
        )]));
        assert!(build(&engine, &broken, "p").is_err());
        Ok(())
    }

    #[test]
    fn steps_after_a_joint_see_the_parts_where_it_holds_them() -> anyhow::Result<()> {
        use workpiece_core::Source;
        use workpiece_core::world::{Datum, JointKind};
        use workpiece_ops_datum::{AddPlane, AddPlaneArgs, PlaneMode};
        use workpiece_ops_instances::connector::Snap;
        use workpiece_ops_instances::{Anchor, Hold};
        // A block of 1 fastened, its bottom against the top of a block of
        // 2 (at z = 1), `offset` off that top's middle; then a plane on
        // its top.
        let face = |instance: &[&str], name: &str| Anchor {
            instance: instance.iter().map(|s| (*s).to_owned()).collect(),
            source: Source::Topology(side(name)),
            snap: Snap::FaceCentre,
        };
        let assembly = |offset: [f64; 3]| -> AnyOperation {
            let mut hold = Hold::joint(
                JointKind::Fastened,
                face(&["plate"], "top"),
                face(&[], "bottom"),
            );
            hold.mates[0].flip_with = true;
            hold.mates[0].offset = offset;
            AddPart {
                id: "pin".into(),
                args: AddPartArgs {
                    part: "pin".into(),
                    hold,
                    ..AddPartArgs::default()
                },
            }
            .into()
        };
        let top = Source::placed(&["pin".to_owned()], Source::Topology(side("top")));
        let plane: AnyOperation = AddPlane {
            id: "on".into(),
            args: AddPlaneArgs {
                mode: PlaneMode::Offset,
                references: vec![top.into()],
                distance: 0.0,
                ..AddPlaneArgs::default()
            },
        }
        .into();
        let fixed: AnyOperation = AddPart {
            id: "plate".into(),
            args: AddPartArgs {
                part: "plate".into(),
                hold: Hold::fixed(),
                ..AddPartArgs::default()
            },
        }
        .into();
        let engine = Engine::inline();
        for offset in [[0.0; 3], [3.2, -1.0, 0.5]] {
            let ws = Workspace::new(BTreeMap::from([
                ("plate".to_owned(), Part::new(block("body", 2.0))),
                ("pin".to_owned(), Part::new(block("body", 1.0))),
                (
                    "all".to_owned(),
                    Part::new(vec![fixed.clone(), assembly(offset), plane.clone()]),
                ),
            ]));
            let built = build(&engine, &ws, "all")?;
            // The pin's origin is half its height over the plate's top,
            // moved by the offset in the top's own frame (x and y the
            // part's, z up).
            let [u, v, w] = offset;
            let at = workpiece_core::math::Point3::new(u, v, 1.5 + w);
            let pin = built.world.instances["pin"].pose.translation();
            assert!(pin.abs_diff_eq(at, 1e-7), "{pin} for {offset:?}");
            // The plane, a step after, is on its top where the joint
            // holds it: not where the pin was put (its top at 0.5).
            let Some(Datum::Plane(on)) = built.world.datums.get("on") else {
                anyhow::bail!("no plane");
            };
            assert!((on.origin().z - (2.0 + w)).abs() < 1e-7, "{}", on.origin());
        }
        Ok(())
    }

    #[test]
    fn parts_build_side_by_side_and_come_out_the_same() -> anyhow::Result<()> {
        let ws = workspace(24);
        let alone = build(&Engine::inline(), &ws, "all")?;
        let engine = Engine::threaded(4);
        let together = build(&engine, &ws, "all")?;
        assert_eq!(together.world.instances.len(), 48);
        for (name, instance) in &alone.world.instances {
            let other = &together.world.instances[name];
            assert_eq!(
                instance.world.topo.vertices().iter().count(),
                other.world.topo.vertices().iter().count()
            );
            assert_eq!(instance.world.stamp, other.world.stamp);
        }
        Ok(())
    }

    #[test]
    fn a_cancelled_build_stops() {
        let ws = workspace(2);
        let cancel = Cancel::new();
        cancel.cancel();
        let err = Engine::inline()
            .build(&Arc::new(ws), "all", None, &|_| true, &cancel)
            .expect_err("cancelled");
        assert!(err.downcast_ref::<Cancelled>().is_some(), "{err:#}");
    }

    #[test]
    fn a_step_file_is_a_part_of_its_own() -> anyhow::Result<()> {
        // A file that is no STEP file still stands for a part: building
        // it fails where the import does, not for there being no part.
        let ws = Workspace::default();
        assert!(ws.resolve("missing.wpc").is_err());
        let part = ws.resolve("bracket.STEP")?;
        assert!(matches!(&part.program[..], [op] if op.is::<workpiece_ops_step::ImportStep>()));
        let err = build(&Engine::inline(), &ws, "bracket.step").expect_err("no such file");
        assert!(format!("{err:#}").contains("bracket.step"), "{err:#}");
        Ok(())
    }
}

#[cfg(test)]
mod step_tests {
    use super::*;
    use std::collections::BTreeMap;
    use workpiece_ops_instances::{AddPart, AddPartArgs};

    /// A rod of radius and height in inches, as most systems write a
    /// cylinder.
    const ROD: &str = include_str!("../../../ops/step/src/rod.step");

    #[test]
    fn a_step_file_placed_twice_is_imported_once_and_stays_imported() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("workpiece-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("rod.step").to_string_lossy().into_owned();
        std::fs::write(&file, ROD)?;
        let place = |id: &str, _: f64| -> crate::AnyOperation {
            AddPart {
                id: id.into(),
                args: AddPartArgs {
                    part: file.clone(),
                    variant: None,
                    hold: Default::default(),
                    bodies: Vec::new(),
                    ..Default::default()
                },
            }
            .into()
        };
        let mut ws = Workspace::new(BTreeMap::from([(
            "pair".to_owned(),
            Part::new(vec![place("left", -50.0), place("right", 50.0)]),
        )]));
        let engine = Engine::threaded(2);
        let build = |ws: &Workspace| {
            engine.build(
                &Arc::new(ws.clone()),
                "pair",
                None,
                &|_| true,
                &Cancel::new(),
            )
        };
        let first = build(&ws)?;
        let rod = &first.world.instances["left"].world;
        // The file's solid, as a body of the part that stands for it.
        assert!(rod.topo.lookup("step").is_some());
        assert!(Arc::ptr_eq(rod, &first.world.instances["right"].world));
        // The part that places it changes; the import does not run
        // again.
        ws.part_mut("pair")?.program.push(place("third", 0.0));
        let second = build(&ws)?;
        assert!(Arc::ptr_eq(rod, &second.world.instances["third"].world));
        // The file changes: it is read again.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&file, ROD.replace("'rod'", "'bar'"))?;
        let third = build(&ws)?;
        assert!(!Arc::ptr_eq(rod, &third.world.instances["left"].world));
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

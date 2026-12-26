//! Assembly instructions as a film: each step's new parts come in from
//! outside along the way they go in (a screw along its axis), settle in
//! their place and stay a moment; then the next step. The camera stands
//! where the step's page looks from, and moves there from the last
//! step's place in the first frames of a step. Before the first, the
//! finished assembly turns round once: what it is all for.
//!
//! What it draws is the instruction pages' picture, as pixels: the
//! parts shaded light grey, the step's new ones blue, their outlines and
//! the edges where faces meet at a kink drawn dark — by a depth buffer
//! the size of the frame, so that a film of a large assembly draws a
//! frame in a fraction of a second.

use std::ops::Range;

use workpiece_core::Pose;
use workpiece_core::math::Point3;
use workpiece_core::world::World;

use crate::sheet::Side;

/// A step of a film: the assembly as it leaves the step, the bodies it
/// puts in (by their numbers, as [`crate::quick::shape`] meets them),
/// from where its page looks, and its caption.
pub struct FilmStep {
    /// What its page says: its number and the parts it puts in.
    pub caption: String,
    /// The assembly as the step leaves it.
    pub world: World,
    /// What is said of how it is done.
    pub notes: Vec<String>,
    /// The bodies the step puts in.
    pub new: Vec<Range<usize>>,
    /// The cables it lays, by name: each drawn from its first end on.
    pub laying: Vec<String>,
    /// From where it is looked at: a side (unless its parts would come
    /// straight at the camera from there) …
    pub side: Side,
    /// … or exactly from where its step says.
    pub view: Option<workpiece_core::world::Viewpoint>,
}

impl FilmStep {
    /// The directions across, up and towards who looks, from where it is
    /// looked at as its parts come in along `ways`.
    pub fn basis(&self, ways: &[crate::way::Way]) -> [Point3; 3] {
        match self.view {
            Some(view) => [view.right, view.up, view.towards],
            None => aside(self.side, ways).basis(),
        }
    }
}

/// How a film is made.
#[derive(Debug, Clone, Copy)]
pub struct Film {
    /// Its frames' width, in pixels.
    pub width: usize,
    /// And height.
    pub height: usize,
    /// Frames a second.
    pub fps: u32,
    /// How long a step's parts take to come in, in seconds.
    pub coming: f64,
    /// How long they then stay before the next step, in seconds.
    pub staying: f64,
    /// How long the camera takes to move to a step's place, in seconds.
    pub turning: f64,
    /// How long the finished assembly turns before the first step, in
    /// seconds (none at 0).
    pub teaser: f64,
    /// The band at the top kept free for the captions, in pixels.
    pub band: usize,
}

impl Default for Film {
    fn default() -> Self {
        Film {
            width: 1280,
            height: 720,
            fps: 30,
            coming: 0.8,
            staying: 0.5,
            turning: 0.5,
            teaser: 4.0,
            band: 64,
        }
    }
}

/// What a step's caption is shown for: from which frame, to which.
pub struct Said {
    /// What it says.
    pub text: String,
    /// Its first frame.
    pub from: usize,
    /// The frame after its last.
    pub to: usize,
}

/// The camera: the directions across, up and towards who looks; where
/// it looks at, and how many pixels a millimetre is.
#[derive(Clone, Copy)]
struct Eye {
    basis: [Point3; 3],
    at: Point3,
    per_mm: f64,
}

impl Eye {
    fn between(a: &Eye, b: &Eye, t: f64) -> Eye {
        let mix = |p: Point3, q: Point3| p * (1.0 - t) + q * t;
        let towards = mix(a.basis[2], b.basis[2]).normalize_or_zero();
        let up = mix(a.basis[1], b.basis[1]);
        let up = (up - towards * up.dot(towards)).normalize_or_zero();
        Eye {
            basis: [up.cross(towards), up, towards],
            at: mix(a.at, b.at),
            per_mm: a.per_mm * (1.0 - t) + b.per_mm * t,
        }
    }
}

/// The triangles of a step's assembly, each with its body, and the way
/// each of the step's new parts comes in.
struct Scene {
    triangles: Vec<([Point3; 3], [Point3; 3])>,
    owners: Vec<usize>,
    /// Of each body, the way it comes in (none: it was there before).
    coming: Vec<Vec<Point3>>,
    /// Of each body that gives way as it goes in (an O-ring), how it is
    /// stretched on the way: see [`crate::way::Way::stretch`].
    stretch: Vec<Option<(Point3, Point3, f64)>>,
    /// The cables, all of them laid but those the step lays: with the
    /// numbers they have after the bodies.
    cables: Vec<(usize, crate::quick::Triangles)>,
    /// Those the step lays, by number, and the assembly they are laid in.
    laying: Vec<(usize, String)>,
    world: World,
}

impl Scene {
    /// The cables with those the step lays laid as far as they are `out`:
    /// 1, not begun; 0, plugged in at both ends.
    fn cables(&self, out: f64) -> Vec<(usize, crate::quick::Triangles)> {
        let style = workpiece_rasterize::Style::Normal;
        let new = self.laying.iter().filter_map(|(owner, name)| {
            let others = self.world.cables.keys().filter(|n| *n != name);
            let others = others.cloned().collect();
            let scene =
                workpiece_rasterize::cable::growing(&self.world, style, &others, &|_| 1.0 - out)?;
            let triangles = scene.triangles.triangles.iter();
            let triangles = triangles.map(|t| {
                (
                    t.positions.map(|p| p.as_dvec3()),
                    t.normals.map(|n| n.as_dvec3()),
                )
            });
            Some((*owner, triangles.collect()))
        });
        new.collect()
    }

    /// Whether the body or cable `owner` is one the step puts in.
    fn is_new(&self, owner: usize) -> bool {
        self.coming.get(owner).is_some_and(|c| !c.is_empty())
            || self.laying.iter().any(|(k, _)| *k == owner)
    }
}

/// The film of `steps`: each frame given to `frame` as its pixels (red,
/// green, blue, row by row from the top); what each step's caption is,
/// and when, returned; and the ways the parts went in (see [`check`]).
pub fn film(
    steps: &[FilmStep],
    how: &Film,
    frame: &mut dyn FnMut(&[u8]),
) -> (Vec<Said>, Vec<(String, Vec<crate::way::Way>)>) {
    let mut said = Vec::new();
    let mut all = Vec::new();
    let mut count = 0;
    let mut last: Option<Eye> = None;
    if let Some(finished) = finished(steps, how) {
        let scene = scene_of(&finished).0;
        let n = teaser_of(how);
        for k in 0..n {
            let eye = round(&scene, std::f64::consts::TAU * k as f64 / n as f64, how);
            frame(&draw(&scene, &eye, 0.0, how));
        }
        count = n;
        said.push(Said {
            text: said_of(&finished),
            from: 0,
            to: n,
        });
    }
    let (n_turn, n_come, n_stay) = frames_of(how);
    for step in steps {
        let (scene, ways) = scene_of(step);
        let basis = step.basis(&ways);
        all.push((step.caption.clone(), ways));
        let eye = framing(&scene, basis, how);
        let from = count;
        // (The camera moves to its place while the parts are still out.)
        let turning = match last {
            Some(_) if n_turn > 0 => n_turn,
            _ => 0,
        };
        for k in 0..turning {
            let t = ease((k + 1) as f64 / turning as f64);
            let e = Eye::between(&last.unwrap_or(eye), &eye, t);
            frame(&draw(&scene, &e, 1.0, how));
            count += 1;
        }
        for k in 0..n_come {
            let t = ease((k + 1) as f64 / n_come as f64);
            frame(&draw(&scene, &eye, 1.0 - t, how));
            count += 1;
        }
        let still = draw(&scene, &eye, 0.0, how);
        for _ in 0..n_stay {
            frame(&still);
            count += 1;
        }
        said.push(Said {
            text: said_of(step),
            from,
            to: count,
        });
        last = Some(eye);
    }
    (said, all)
}

/// How many frames a step's camera takes to move to its place (but the
/// first's, which starts there), its parts take to come in, and they
/// then stay.
fn frames_of(how: &Film) -> (usize, usize, usize) {
    let fps = f64::from(how.fps);
    (
        (how.turning * fps).round() as usize,
        (how.coming * fps).round().max(1.0) as usize,
        (how.staying * fps).round() as usize,
    )
}

/// How many frames the finished assembly turns.
fn teaser_of(how: &Film) -> usize {
    (how.teaser * f64::from(how.fps)).round() as usize
}

/// The assembly as the last of `steps` leaves it, with nothing new to it:
/// what the film opens with, if it does.
fn finished(steps: &[FilmStep], how: &Film) -> Option<FilmStep> {
    let last = steps.last().filter(|_| teaser_of(how) > 0)?;
    Some(FilmStep {
        caption: "The finished assembly".into(),
        world: last.world.clone(),
        notes: Vec::new(),
        new: Vec::new(),
        laying: Vec::new(),
        side: Side::Isometric,
        view: None,
    })
}

/// The camera gone `turn` (in radians) round the assembly, from the front
/// right and above: as near as leaves all of it in the frame whichever way
/// it is turned.
fn round(scene: &Scene, turn: f64, how: &Film) -> Eye {
    let basis = Side::Isometric.basis();
    let points = || scene.triangles.iter().flat_map(|(t, _)| t);
    let (lo, hi) = points().fold((Point3::INFINITY, Point3::NEG_INFINITY), |(lo, hi), p| {
        (lo.min(*p), hi.max(*p))
    });
    let at = if lo.x <= hi.x {
        (lo + hi) / 2.0
    } else {
        Point3::ZERO
    };
    // (Turned about the middle, a point is seen as far to the side as it is
    // from the axis, and as far up as that and its height come to.)
    let (tilt, level) = (basis[1].truncate().length(), basis[1].z.abs());
    let (mut wide, mut high) = (1e-6_f64, 1e-6_f64);
    for p in points() {
        let d = *p - at;
        let out = d.truncate().length();
        wide = wide.max(out);
        high = high.max(out * tilt + d.z.abs() * level);
    }
    let per_mm = (how.width as f64 * 0.44 / wide)
        .min(how.height.saturating_sub(how.band) as f64 * 0.44 / high);
    let (sin, cos) = libm::sincos(turn);
    let turned = |v: Point3| Point3::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos, v.z);
    Eye {
        basis: basis.map(turned),
        at,
        per_mm,
    }
}

/// What each of `steps` says in their film, and when: what [`film`]
/// returns, known before it is drawn.
#[cfg(not(target_arch = "wasm32"))]
fn timing(steps: &[FilmStep], how: &Film) -> Vec<Said> {
    let (n_turn, n_come, n_stay) = frames_of(how);
    let opening = finished(steps, how).map(|finished| Said {
        text: said_of(&finished),
        from: 0,
        to: teaser_of(how),
    });
    let mut at = opening.as_ref().map_or(0, |said| said.to);
    let steps = steps.iter().enumerate().map(|(k, step)| {
        let from = at;
        at += if k > 0 { n_turn } else { 0 } + n_come + n_stay;
        Said {
            text: said_of(step),
            from,
            to: at,
        }
    });
    opening.into_iter().chain(steps).collect()
}

/// What a step says in a film: its caption, then (a line each) what is
/// said of how it is done.
fn said_of(step: &FilmStep) -> String {
    std::iter::once(&step.caption)
        .chain(&step.notes)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

/// The side a step is filmed from: `side`, unless a part comes in
/// straight at the camera or away from it there (within 30° of how it
/// looks: its way would not show, the part only growing or shrinking in
/// place) — then the isometric side nearest to `side` that sees every
/// part's way from beside it.
fn aside(side: Side, ways: &[crate::way::Way]) -> Side {
    const STRAIGHT: f64 = 0.866;
    // (Each leg of each way, and the last one into its place.)
    let legs: Vec<Point3> = ways
        .iter()
        .flat_map(|way| {
            let ends = way
                .path
                .iter()
                .copied()
                .chain(std::iter::once(Point3::ZERO));
            let points: Vec<Point3> = ends.collect();
            points
                .windows(2)
                .filter_map(|w| (w[1] - w[0]).try_normalize())
                .collect::<Vec<_>>()
        })
        .collect();
    let along = |side: Side| {
        let towards = side.basis()[2];
        legs.iter()
            .map(|leg| leg.dot(towards).abs())
            .fold(0.0, f64::max)
    };
    if along(side) < STRAIGHT {
        return side;
    }
    let towards = side.basis()[2];
    [
        Side::Isometric,
        Side::IsometricFrontLeft,
        Side::IsometricBackRight,
        Side::IsometricBackLeft,
        Side::IsometricBelowFrontRight,
        Side::IsometricBelowFrontLeft,
        Side::IsometricBelowBackRight,
        Side::IsometricBelowBackLeft,
    ]
    .into_iter()
    .filter(|s| along(*s) < STRAIGHT)
    .max_by(|a, b| {
        let near = |s: &Side| s.basis()[2].dot(towards);
        near(a).total_cmp(&near(b))
    })
    .unwrap_or(side)
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The triangles of `step`'s assembly, and the way each of its new
/// parts comes in (see [`crate::way`]).
fn scene_of(step: &FilmStep) -> (Scene, Vec<crate::way::Way>) {
    // (Its faces as fine as they are drawn anywhere: a bearing in its
    // bore fits to the facets.)
    let mut shape = crate::quick::Shape {
        coarse: 1,
        ..Default::default()
    };
    crate::quick::shape(&step.world, Pose::IDENTITY, &mut shape);
    let mut coming = vec![Vec::new(); shape.solids.max(1)];
    let mut stretch = vec![None; shape.solids.max(1)];
    // (Its sharp edges: points near them are not tried.)
    let sharp: Vec<Vec<Point3>> = shape
        .runs
        .iter()
        .zip(&shape.smooth)
        .filter(|(_, smooth)| !**smooth)
        .map(|(run, _)| run.clone())
        .collect();
    let ways = crate::way::ways(
        &step.world,
        &shape.triangles,
        &shape.owners,
        &step.new,
        &sharp,
        &|_| true,
    );
    for way in &ways {
        for b in way.bodies.clone() {
            if let Some(c) = coming.get_mut(b) {
                *c = way.path.clone();
            }
            if let Some(s) = stretch.get_mut(b) {
                *s = way.stretch;
            }
        }
    }
    // (The cables: one a part that comes in brings with it comes with it,
    // as the bodies of the part do.)
    let mut laid = Vec::new();
    crate::quick::laid(&step.world, Pose::IDENTITY, &|_| 1.0, &mut laid);
    let own: Vec<&String> = step.world.cables.keys().collect();
    let bodies = shape.solids;
    let laying = own
        .iter()
        .enumerate()
        .filter(|(_, name)| step.laying.contains(name))
        .map(|(k, name)| (bodies + k, (*name).clone()))
        .collect();
    coming.resize(bodies + laid.len(), Vec::new());
    stretch.resize(bodies + laid.len(), None);
    let mut at = bodies + own.len();
    for (name, instance) in &step.world.instances {
        let n = crate::instructions::cables_in(&instance.world);
        if let Some(way) = ways.iter().find(|w| w.part == *name) {
            coming[at..at + n].fill(way.path.clone());
        }
        at += n;
    }
    let cables = laid
        .into_iter()
        .enumerate()
        .filter(|(k, _)| own.get(*k).is_none_or(|name| !step.laying.contains(name)))
        .map(|(k, (_, _, triangles))| (bodies + k, triangles))
        .collect();
    (
        Scene {
            triangles: shape.triangles,
            owners: shape.owners,
            coming,
            stretch,
            cables,
            laying,
            world: step.world.clone(),
        },
        ways,
    )
}

/// The ways the parts of each of `steps` go in, and what they go
/// through where they cannot get in without: what a film would show,
/// without drawing it.
pub fn check(steps: &[FilmStep]) -> Vec<(String, Vec<crate::way::Way>)> {
    steps
        .iter()
        .map(|step| (step.caption.clone(), scene_of(step).1))
        .collect()
}

/// The steps as the 3D view plays them (see
/// [`workpiece_core::playback`]): each step's assembly, its parts' ways
/// in, what it says and from where it is seen.
pub fn shots(steps: Vec<FilmStep>) -> Vec<workpiece_core::playback::Shot> {
    use workpiece_core::playback::{Mover, Shot};
    use workpiece_core::world::Viewpoint;
    steps
        .into_iter()
        .map(|step| {
            let ways = scene_of(&step).1;
            let [right, up, towards] = step.basis(&ways);
            let view = Viewpoint {
                right,
                up,
                towards,
                orthographic: step.view.is_none_or(|v| v.orthographic),
                at: step.view.and_then(|v| v.at),
            };
            Shot {
                movers: ways
                    .into_iter()
                    .map(|way| Mover {
                        instance: way.part,
                        path: way.path,
                        stretch: way.stretch,
                        through: way.clashes.into_iter().map(|c| c.with).collect(),
                    })
                    .collect(),
                laying: step.laying,
                world: std::sync::Arc::new(step.world),
                caption: step.caption,
                notes: step.notes,
                view,
            }
        })
        .collect()
}

/// The part `instance` of `world` (the assembly as the step that places
/// it leaves it) going in, as the 3D view plays it: past everything else
/// of the assembly.
pub fn inserting(world: &World, instance: &str) -> Option<workpiece_core::playback::Shot> {
    let placed = world.instances.get(instance)?;
    let view = placed.assembling.view.view_in(&world.views);
    let text = placed.assembling.text.clone();
    let mut world = world.clone();
    world.joints.clear();
    world.couplings.clear();
    let new = crate::instructions::bodies_of(&world, &[instance.to_owned()]);
    let step = FilmStep {
        caption: format!("Going in: {instance}"),
        notes: text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        world,
        new,
        laying: Vec::new(),
        side: Side::IsometricFrontLeft,
        view,
    };
    shots(vec![step]).pop()
}

/// The film of `steps` written to `out` (an .mp4, by ffmpeg, which has
/// to be on the PATH): each step's parts coming in, its caption and what
/// is said of it over the picture. The ways the parts went in (see
/// [`check`]), and how many frames it is.
#[cfg(not(target_arch = "wasm32"))]
pub fn encode(
    steps: &[FilmStep],
    how: &Film,
    out: &std::path::Path,
) -> anyhow::Result<(Checked, usize)> {
    use anyhow::Context;
    use std::io::Write;
    let stem = format!(
        "workpiece-film-{}-{}",
        std::process::id(),
        FILMS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    // (What each step says, and when, is known before it is drawn: the
    // frames go to ffmpeg as they are drawn, none kept.)
    let said = timing(steps, how);
    // The captions, as subtitles burnt into the picture (an ASS file, so
    // that they stand where they are put, in the frame's own pixels).
    let subs = std::env::temp_dir().join(format!("{stem}.ass"));
    let time = |frame: usize| {
        let cs = frame as u64 * 100 / u64::from(how.fps);
        format!(
            "{}:{:02}:{:02}.{:02}",
            cs / 360_000,
            cs / 6000 % 60,
            cs / 100 % 60,
            cs % 100
        )
    };
    let mut text = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\nWrapStyle: 2\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, OutlineColour, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV\n\
         Style: Step,DejaVu Sans,{},&H00262420,&H00FFFFFF,1,0,0,7,{},{},{}\n\
         Style: Note,DejaVu Sans,{},&H00262420,&H00FFFFFF,1,0,0,1,{},{},{}\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Text\n",
        how.width,
        how.height,
        how.band * 4 / 10,
        how.band / 2,
        how.band / 2,
        how.band * 3 / 10,
        how.band * 3 / 10,
        how.band / 2,
        how.band / 2,
        how.band * 3 / 10,
    );
    for s in &said {
        let mut lines = s.text.lines().map(|l| l.replace(['{', '}'], " "));
        if let Some(caption) = lines.next() {
            text += &format!(
                "Dialogue: 0,{},{},Step,{caption}\n",
                time(s.from),
                time(s.to)
            );
        }
        let notes: Vec<String> = lines.collect();
        if !notes.is_empty() {
            text += &format!(
                "Dialogue: 0,{},{},Note,{}\n",
                time(s.from),
                time(s.to),
                notes.join("\\N")
            );
        }
    }
    std::fs::write(&subs, text)?;
    let filter = format!(
        "ass='{}'",
        subs.display()
            .to_string()
            .replace('\\', "/")
            .replace(':', "\\:")
    );
    let mut ffmpeg = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
        ])
        .arg(format!("{}x{}", how.width, how.height))
        .args(["-r", &how.fps.to_string(), "-i", "-"])
        .args([
            "-vf",
            &filter,
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "22",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .context("running ffmpeg (is it on the PATH?)")?;
    let mut count = 0usize;
    let ways = {
        let stdin = ffmpeg.stdin.take().context("ffmpeg takes no frames")?;
        let mut pipe = std::io::BufWriter::with_capacity(1 << 22, stdin);
        let mut broken = false;
        let (_, ways) = film(steps, how, &mut |rgb| {
            // (Once ffmpeg stops taking them, the rest is drawn for
            // nothing: what it said is told below.)
            broken = broken || pipe.write_all(rgb).is_err();
            count += 1;
        });
        let _ = pipe.flush();
        ways
    };
    let status = ffmpeg.wait();
    let _ = std::fs::remove_file(&subs);
    anyhow::ensure!(
        status?.success(),
        "ffmpeg could not write {}",
        out.display()
    );
    Ok((ways, count))
}

/// The ways the parts of each step of a film went in, by its caption.
pub type Checked = Vec<(String, Vec<crate::way::Way>)>;

/// How many films this program wrote: each writes its captions to a file
/// of its own.
#[cfg(not(target_arch = "wasm32"))]
static FILMS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Where the camera stands for a step: looking from its side at the
/// assembly as the step leaves it, filling most of the frame (the parts
/// come in from beyond it, from outside the picture).
fn framing(scene: &Scene, basis: [Point3; 3], how: &Film) -> Eye {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut mid = Point3::ZERO;
    let mut n = 0.0;
    // (The assembly in its place: the parts come in from beyond it,
    // from outside the picture.)
    for (t, _) in &scene.triangles {
        for p in t {
            for k in 0..2 {
                let c = p.dot(basis[k]);
                lo[k] = lo[k].min(c);
                hi[k] = hi[k].max(c);
            }
            mid += *p;
            n += 1.0;
        }
    }
    if n == 0.0 {
        return Eye {
            basis,
            at: Point3::ZERO,
            per_mm: 1.0,
        };
    }
    let mid = mid / n;
    let centre = basis[0] * ((lo[0] + hi[0]) / 2.0) + basis[1] * ((lo[1] + hi[1]) / 2.0);
    let at = centre + basis[2] * mid.dot(basis[2]);
    let per_mm = (how.width as f64 * 0.88 / (hi[0] - lo[0]).max(1e-6))
        .min(how.height.saturating_sub(how.band) as f64 * 0.88 / (hi[1] - lo[1]).max(1e-6));
    Eye { basis, at, per_mm }
}

const PAPER: [f64; 3] = [1.0, 1.0, 1.0];
const PART: [f64; 3] = [0.86, 0.87, 0.89];
const NEW: [f64; 3] = [0.25, 0.55, 0.92];
const INK: [f64; 3] = [0.12, 0.13, 0.15];

/// A frame: the scene with the new parts `out` of the way out (1: where
/// they start, 0: in their place), seen by `eye`.
fn draw(scene: &Scene, eye: &Eye, out: f64, how: &Film) -> Vec<u8> {
    let (w, h) = (how.width, how.height);
    let mut depth = vec![f64::NEG_INFINITY; w * h];
    let mut owner = vec![usize::MAX; w * h];
    let mut normal = vec![Point3::ZERO; w * h];
    // (The new parts' own nearest depth, so that where the assembly hides
    // them they still show through, faintly.)
    let mut fresh = vec![f64::NEG_INFINITY; w * h];
    let [x, y, z] = eye.basis;
    let (cx, cy) = (w as f64 / 2.0, (h + how.band.min(h)) as f64 / 2.0);
    let flat = |p: Point3| {
        let d = p - eye.at;
        (
            cx + d.dot(x) * eye.per_mm,
            cy - d.dot(y) * eye.per_mm,
            d.dot(z),
        )
    };
    let laying = scene.cables(out);
    let cables = scene.cables.iter().chain(&laying);
    let cables = cables.flat_map(|(o, triangles)| triangles.iter().map(move |t| (t, o)));
    let all = scene.triangles.iter().zip(&scene.owners).chain(cables);
    for ((t, ns), o) in all {
        let coming = scene.coming.get(*o).map_or(&[][..], Vec::as_slice);
        let moving = scene.is_new(*o);
        let shift = crate::way::along(coming, out);
        // (Stretched over what it goes past, and back to its own size
        // as it gets to its place.)
        let grown = |q: Point3| match scene.stretch.get(*o).copied().flatten() {
            Some((centre, axis, by)) if out > 0.0 => {
                let k = 1.0 + (by - 1.0) * ease((out * 4.0).min(1.0));
                let v = q - centre;
                let along = axis * v.dot(axis);
                centre + along + (v - along) * k
            }
            _ => q,
        };
        let p = [
            flat(grown(t[0]) + shift),
            flat(grown(t[1]) + shift),
            flat(grown(t[2]) + shift),
        ];
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-12 {
            continue;
        }
        let n = (ns[0] + ns[1] + ns[2]).normalize_or_zero();
        let x0 = p
            .iter()
            .map(|q| q.0)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let x1 = p
            .iter()
            .map(|q| q.0)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .min(w as f64 - 1.0);
        let y0 = p
            .iter()
            .map(|q| q.1)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let y1 = p
            .iter()
            .map(|q| q.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .min(h as f64 - 1.0);
        if x1 < 0.0 || y1 < 0.0 {
            continue;
        }
        for py in y0..=(y1 as usize) {
            for px in x0..=(x1 as usize) {
                let (qx, qy) = (px as f64 + 0.5, py as f64 + 0.5);
                let w0 = ((p[1].0 - qx) * (p[2].1 - qy) - (p[2].0 - qx) * (p[1].1 - qy)) / area;
                let w1 = ((p[2].0 - qx) * (p[0].1 - qy) - (p[0].0 - qx) * (p[2].1 - qy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let d = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                let c = py * w + px;
                if moving && d > fresh[c] {
                    fresh[c] = d;
                }
                if d > depth[c] {
                    depth[c] = d;
                    owner[c] = *o;
                    normal[c] = n;
                }
            }
        }
    }
    // Shaded, then the outlines: where a pixel's body differs from its
    // neighbour's, where the depth jumps, where the faces kink.
    let light = (x * -0.35 + y * 0.6 + z * 0.72).normalize();
    let new = |o: usize| scene.is_new(o);
    let mut rgb = vec![0u8; w * h * 3];
    let jump = 2.0 / eye.per_mm.max(1e-9);
    for py in 0..h {
        for px in 0..w {
            let c = py * w + px;
            let colour = if owner[c] == usize::MAX {
                PAPER
            } else {
                let n = normal[c];
                let lit = 0.55 + 0.45 * n.dot(light).abs();
                let base = if new(owner[c]) { NEW } else { PART };
                let mut edge = false;
                // (A face seen from the side falls away from one pixel to
                // the next: that is no edge.)
                let facing = n.dot(z).abs().max(0.01);
                let steep = (1.0 - facing * facing).max(0.0).sqrt() / facing;
                let jump = jump * 3.0 + 1.5 * steep / eye.per_mm.max(1e-9);
                for (dx, dy) in [(1i64, 0i64), (0, 1)] {
                    let (nx, ny) = (px as i64 + dx, py as i64 + dy);
                    if nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let k = ny as usize * w + nx as usize;
                    if owner[k] != owner[c]
                        || (depth[k] - depth[c]).abs() > jump
                        || normal[k].dot(n) < 0.85
                    {
                        edge = true;
                    }
                }
                if edge {
                    INK
                } else {
                    [base[0] * lit, base[1] * lit, base[2] * lit]
                }
            };
            // (A new part behind others: seen through them.)
            let colour = if fresh[c] > f64::NEG_INFINITY && !new(owner[c]) {
                let k = 0.35;
                [
                    colour[0] * (1.0 - k) + NEW[0] * k,
                    colour[1] * (1.0 - k) + NEW[1] * k,
                    colour[2] * (1.0 - k) + NEW[2] * k,
                ]
            } else {
                colour
            };
            // (Where nothing is drawn but a body's edge is beside it.)
            let colour = if owner[c] == usize::MAX
                && [(1i64, 0i64), (0, 1)].iter().any(|(dx, dy)| {
                    let (nx, ny) = (px as i64 + dx, py as i64 + dy);
                    nx < w as i64
                        && ny < h as i64
                        && owner[ny as usize * w + nx as usize] != usize::MAX
                }) {
                INK
            } else {
                colour
            };
            for k in 0..3 {
                rgb[c * 3 + k] = (colour[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    rgb
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(path: Vec<Point3>) -> crate::way::Way {
        crate::way::Way {
            part: "screw".into(),
            bodies: 0..1,
            path,
            said: false,
            clashes: Vec::new(),
            stretch: None,
        }
    }

    #[test]
    fn a_part_that_comes_straight_at_the_camera_is_filmed_from_beside() {
        // From the front (looking along x), a screw that goes in along x
        // would only grow in place: seen from a corner at the front.
        let along_x = [way(vec![Point3::new(80.0, 0.0, 0.0)])];
        let side = aside(Side::Front, &along_x);
        assert_ne!(side, Side::Front);
        let towards = side.basis()[2];
        assert!(towards.dot(Point3::X) > 0.5, "{side:?}");
        assert!(towards.dot(Point3::X) < 0.866, "{side:?}");
        // One that crosses the view stays as it is; so does one seen
        // from a corner; and a way of two legs counts by each of them.
        let along_z = [way(vec![Point3::new(0.0, 0.0, 80.0)])];
        assert_eq!(aside(Side::Front, &along_z), Side::Front);
        assert_eq!(aside(Side::Isometric, &along_x), Side::Isometric);
        let bent = [way(vec![
            Point3::new(0.0, 40.0, 30.0),
            Point3::new(0.0, 0.0, 30.0),
        ])];
        assert_ne!(aside(Side::Right, &bent), Side::Right);
    }

    #[test]
    fn what_a_film_says_and_when_is_known_before_it_is_drawn() {
        let step = |caption: &str, notes: Vec<String>| FilmStep {
            caption: caption.into(),
            notes,
            world: World::new(),
            new: Vec::new(),
            laying: Vec::new(),
            side: Side::Isometric,
            view: None,
        };
        let steps = [
            step("1   Housing", Vec::new()),
            step("2   Cover", vec!["Finger tight".into()]),
        ];
        let how = Film {
            width: 32,
            height: 24,
            band: 4,
            ..Film::default()
        };
        let mut frames = 0;
        let (said, _) = film(&steps, &how, &mut |_| frames += 1);
        let known = timing(&steps, &how);
        let at = |s: &[Said]| {
            s.iter()
                .map(|s| (s.text.clone(), s.from, s.to))
                .collect::<Vec<_>>()
        };
        assert_eq!(at(&said), at(&known));
        assert_eq!(known[0].text, "The finished assembly");
        assert_eq!((known[0].from, known[0].to), (0, 120));
        assert_eq!(known[2].text, "2   Cover\nFinger tight");
        assert_eq!(known.last().map(|s| s.to), Some(frames));
    }
}

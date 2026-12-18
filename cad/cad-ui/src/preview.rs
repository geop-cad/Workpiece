//! Previews: small pictures of parts, for lists of them. A preview is
//! taken of a part as it is built, from the front right and above, all
//! of it in view, and kept in the part's file (see
//! [`Preview`](workpiece_part::Preview)).

use std::sync::Arc;

use workpiece_core::world::{Visibility, World};
use workpiece_part::{Cancel, Engine, Library, Preview, Workspace};

use crate::model::Camera;

/// How wide a preview is, in pixels.
pub const WIDTH: usize = 192;
/// How high a preview is, in pixels.
pub const HEIGHT: usize = 144;
/// How many samples a pixel of a preview gets: enough for a picture
/// this small to come out smooth.
const SAMPLES: usize = 96;
/// How long taking the preview saved with a part may take, at most
/// (after its first ray a pixel).
const PREVIEW_TIME: std::time::Duration = std::time::Duration::from_millis(250);

/// A picture of `world`, made of what `library` has: [`WIDTH`] by
/// [`HEIGHT`] pixels of red, green, blue and alpha. Nothing, for a
/// world with no body to see.
pub fn picture(world: &World, library: &Library) -> Option<Vec<u8>> {
    shot(
        world,
        library,
        &Taking::new([WIDTH, HEIGHT], SAMPLES),
        &|| true,
    )
}

/// How a picture is taken (see [`shot`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Taking {
    /// How many pixels wide and high.
    pub size: [usize; 2],
    /// How many rays each pixel gets, at most.
    pub samples: usize,
    /// From where: the way `back` points to, with `up` up in the
    /// picture; or from the front right and above as the view starts
    /// out.
    pub from: Option<(glam::Vec3, glam::Vec3)>,
    /// Whether the model stands on a floor that catches its shadow.
    pub ground: bool,
    /// The box the picture is framed on, where it is not the model's
    /// own: the frames of a film of a model that moves all look at the
    /// same place from the same distance.
    pub framed: Option<(glam::Vec3, glam::Vec3)>,
}

impl Taking {
    /// `size` pixels of `samples` rays, from the front right and above,
    /// on no floor, however long it takes.
    pub fn new(size: [usize; 2], samples: usize) -> Self {
        Self {
            size,
            samples,
            from: None,
            ground: false,
            framed: None,
        }
    }
}

/// The box about all that a picture of `world` shows: what a picture is
/// framed on, unless it is told another (`Taking::framed`).
pub fn bounds(world: &World, library: &Library) -> Option<(glam::Vec3, glam::Vec3)> {
    let visibility = Visibility {
        shades: library.shades(),
        ..Visibility::placed(world, &Default::default())
    };
    crate::view::scene(world, &visibility, library).bounds()
}

/// A picture of `world`, taken as `taking` says while `more` says so
/// (asked before each ray a pixel after the first): its pixels' red,
/// green, blue and alpha, all of the model in view. Nothing, for a
/// world with no body to see.
pub fn shot(
    world: &World,
    library: &Library,
    taking: &Taking,
    more: &dyn Fn() -> bool,
) -> Option<Vec<u8>> {
    let visibility = Visibility {
        shades: library.shades(),
        ..Visibility::placed(world, &Default::default())
    };
    let scene = crate::view::scene(world, &visibility, library);
    let (lo, hi) = scene.bounds()?;
    let (lo, hi) = taking.framed.unwrap_or((lo, hi));
    let fov_y = 30f32.to_radians();
    let start = Camera {
        target: (lo + hi) / 2.0,
        distance: (hi - lo).length().max(1e-6) * 0.58 / libm::tanf(fov_y / 2.0),
        fov_y,
        orthographic: false,
        ..Camera::default()
    };
    let from = match taking.from {
        Some((back, up)) => start.facing(start.target, back, up),
        None => start,
    };
    let shot = workpiece_ops_appearance::Shot {
        ground: taking.ground,
        ..Default::default()
    };
    let camera = crate::view::camera(&from, &scene);
    let lighting = crate::view::lighting(&shot);
    let [width, height] = taking.size;
    let mut film = workpiece_render::Film::new(width, height);
    for k in 0..taking.samples.max(1) {
        workpiece_core::cancel::checkpoint();
        if k > 0 && !more() {
            break;
        }
        workpiece_render::pass(&scene, &camera, &lighting, &mut film);
    }
    Some(film.rgba())
}

/// `rgba` ([`WIDTH`] by [`HEIGHT`] pixels) as a PNG file's bytes.
fn png(rgba: &[u8]) -> anyhow::Result<Vec<u8>> {
    // (Without alpha: a preview has a backdrop all over.)
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    encoder.write_header()?.write_image_data(&rgb)?;
    Ok(bytes)
}

/// The pixels of `preview`: its width, its height, and red, green, blue
/// and alpha of each. Nothing, if it holds no picture that can be read.
pub fn pixels(preview: &Preview) -> Option<(usize, usize, Vec<u8>)> {
    let bytes = preview.png()?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgb => buffer
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Rgba => buffer,
        _ => return None,
    };
    Some((info.width as usize, info.height as usize, rgba))
}

/// A preview of the part at `path` of `workspace` as it is now, built
/// by `engine`. Nothing, for a part with no body to see.
pub fn take(
    workspace: &Arc<Workspace>,
    engine: &Engine,
    path: &str,
    cancel: &Cancel,
) -> anyhow::Result<Option<Preview>> {
    let stamp = workspace.part(path)?.stamp();
    let built = engine.build(workspace, path, None, &|_| true, cancel)?;
    // (Saving waits for it: a big assembly gets as many rays a pixel as
    // a fraction of a second allows, a small part all of them.)
    let started = web_time::Instant::now();
    let Some(rgba) = shot(
        &built.world,
        &workspace.library,
        &Taking::new([WIDTH, HEIGHT], SAMPLES),
        &|| started.elapsed() < PREVIEW_TIME,
    ) else {
        return Ok(None);
    };
    Ok(Some(Preview::new(stamp, &png(&rgba)?)))
}

/// How long saving waits for a preview that is taken beside it: one
/// that takes longer (of a whole machine: its faces cut into triangles
/// and sorted before the first ray) is saved with the part the next
/// time. (Not in a browser, whose interface's thread may not wait.)
#[cfg(not(target_arch = "wasm32"))]
const PREVIEW_WAIT: std::time::Duration = std::time::Duration::from_millis(300);

impl crate::Model {
    /// Takes a preview of the part at `path` as it is now, unless it
    /// has one: what is saved with it. A part that does not build keeps
    /// the preview it had. Where the engine has threads, it is taken
    /// beside, and waited for only a moment: saving a part never waits
    /// on a picture of it (one that comes later is the part's from
    /// then on, and saved with it the next time).
    pub fn take_preview(&mut self, path: &str) -> anyhow::Result<()> {
        self.take_previewed();
        if self.workspace.part(path)?.fresh_preview().is_some() {
            return Ok(());
        }
        let workspace = Arc::new(self.workspace.clone());
        let cancel = Cancel::new();
        let Some(pool) = self.engine.pool() else {
            let taken = cancel.run(|| take(&workspace, &self.engine, path, &cancel));
            if let Ok(Ok(Some(preview))) = taken {
                self.workspace.part_mut(path)?.preview.0 = Some(preview);
            }
            return Ok(());
        };
        // (One of this part on its way already: not another.)
        if self.previewing.as_ref().is_none_or(|p| p.path != path) {
            let (sender, receiver) = std::sync::mpsc::channel();
            let (engine, of) = (self.engine.clone(), path.to_owned());
            pool.spawn(move || {
                let taken = cancel.run(|| take(&workspace, &engine, &of, &cancel));
                let _ = sender.send(taken.ok().and_then(Result::ok).flatten());
            });
            self.previewing = Some(crate::model::Previewing {
                path: path.to_owned(),
                done: Arc::new(std::sync::Mutex::new(receiver)),
            });
        }
        // (The interface's thread in a browser may not wait.)
        #[cfg(not(target_arch = "wasm32"))]
        {
            let started = web_time::Instant::now();
            while self.previewing.is_some() && started.elapsed() < PREVIEW_WAIT {
                std::thread::sleep(std::time::Duration::from_millis(5));
                self.take_previewed();
            }
        }
        Ok(())
    }

    /// The preview taken beside, if it is there: the part's, if the part
    /// is still as it was pictured.
    pub(crate) fn take_previewed(&mut self) {
        let Some(previewing) = &self.previewing else {
            return;
        };
        let done = match previewing.done.lock() {
            Ok(receiver) => receiver.try_recv(),
            Err(_) => Err(std::sync::mpsc::TryRecvError::Disconnected),
        };
        match done {
            Ok(preview) => {
                let path = previewing.path.clone();
                self.previewing = None;
                if let (Some(preview), Ok(part)) = (preview, self.workspace.part_mut(&path))
                    && preview.of == part.stamp()
                {
                    part.preview.0 = Some(preview);
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.previewing = None,
        }
    }
}

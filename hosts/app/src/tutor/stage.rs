//! The application played without a window: its frames are run one after
//! another on a clock of their own, with a pointer and a keyboard that are
//! made up, and painted into memory where they are filmed.

#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::ffi::CString;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

use anyhow::Context as _;
use eframe::egui_glow::Painter;
use eframe::glow::{self, HasContext};
use eframe::{App as _, egui};

use crate::App;
use crate::ui::marks::{self, Mark, Place};

/// The frames a second of a film.
const FPS: f64 = 30.0;

/// An OpenGL context that belongs to no window, and what is painted into.
struct Canvas {
    gl: Arc<glow::Context>,
    painter: Painter,
    /// Painted into, with several samples a pixel; and what they come to.
    many: glow::Framebuffer,
    one: glow::Framebuffer,
    /// (Kept: the context is current as long as it is there.)
    _context: glutin::api::egl::context::PossiblyCurrentContext,
    _display: glutin::api::egl::display::Display,
}

/// A context on a graphics card, else on the processor.
fn context() -> anyhow::Result<(
    glutin::api::egl::display::Display,
    glutin::api::egl::context::PossiblyCurrentContext,
)> {
    use glutin::api::egl::{device::Device, display::Display};
    use glutin::config::{ConfigSurfaceTypes, ConfigTemplateBuilder};
    use glutin::context::{ContextApi, ContextAttributesBuilder, Version};
    use glutin::display::GlDisplay as _;
    let mut why = String::from("no device");
    for device in Device::query_devices().map_err(|e| anyhow::anyhow!("no EGL: {e}"))? {
        // SAFETY: the device was just listed, and there is no handle of a
        // display to be valid.
        let made = (|| unsafe {
            let display = Display::with_device(&device, None)?;
            let template = ConfigTemplateBuilder::new()
                .with_surface_type(ConfigSurfaceTypes::empty())
                .build();
            let config = display
                .find_configs(template)?
                .next()
                .ok_or(glutin::error::ErrorKind::BadConfig)?;
            let wanted = ContextAttributesBuilder::new()
                .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
                .build(None);
            let context = display.create_context(&config, &wanted)?;
            Ok::<_, glutin::error::Error>((display, context.make_current_surfaceless()?))
        })();
        match made {
            Ok(made) => return Ok(made),
            Err(e) => why = e.to_string(),
        }
    }
    anyhow::bail!("nothing to paint with: {why}")
}

impl Canvas {
    fn new([w, h]: [u32; 2]) -> anyhow::Result<Self> {
        use glutin::display::GlDisplay as _;
        let (display, context) = context()?;
        // SAFETY: the context is current on this thread, and stays so; the
        // functions are looked up in the display it is of.
        unsafe {
            let gl = glow::Context::from_loader_function(|name| {
                CString::new(name).map_or(std::ptr::null(), |name| display.get_proc_address(&name))
            });
            let gl = Arc::new(gl);
            let fail = |e: String| anyhow::anyhow!("OpenGL: {e}");
            let (w, h) = (w as i32, h as i32);
            let samples = gl.get_parameter_i32(glow::MAX_SAMPLES).clamp(0, 4);
            let buffer = |samples: i32| -> anyhow::Result<glow::Framebuffer> {
                let frame = gl.create_framebuffer().map_err(fail)?;
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
                for (format, at) in [
                    (glow::RGBA8, glow::COLOR_ATTACHMENT0),
                    (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT),
                ] {
                    let store = gl.create_renderbuffer().map_err(fail)?;
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(store));
                    gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, format, w, h);
                    gl.framebuffer_renderbuffer(
                        glow::FRAMEBUFFER,
                        at,
                        glow::RENDERBUFFER,
                        Some(store),
                    );
                }
                let whole = gl.check_framebuffer_status(glow::FRAMEBUFFER);
                anyhow::ensure!(whole == glow::FRAMEBUFFER_COMPLETE, "nothing to paint into");
                Ok(frame)
            };
            let one = buffer(0)?;
            let many = buffer(samples)?;
            let painter = Painter::new(gl.clone(), "", None, true)?;
            Ok(Self {
                gl,
                painter,
                many,
                one,
                _context: context,
                _display: display,
            })
        }
    }

    /// Paints `shapes`, and gives the picture: rows from the bottom up, red,
    /// green and blue.
    fn paint(
        &mut self,
        [w, h]: [u32; 2],
        points: f32,
        shapes: &[egui::ClippedPrimitive],
    ) -> Vec<u8> {
        let (iw, ih) = (w as i32, h as i32);
        // SAFETY: the context is current, and the buffers are its own.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.many));
            self.painter.clear([w, h], [0.9, 0.9, 0.9, 1.0]);
            self.painter.paint_primitives([w, h], points, shapes);
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl
                .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.many));
            self.gl
                .bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.one));
            self.gl.blit_framebuffer(
                0,
                0,
                iw,
                ih,
                0,
                0,
                iw,
                ih,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.one));
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
        }
        self.painter.read_screen_rgb([w, h])
    }
}

/// A film being written.
struct Film {
    encoder: Child,
    canvas: Canvas,
    /// The last picture, shown again while nothing moves.
    last: Vec<u8>,
    /// Pictures written.
    frames: u64,
}

/// What is said under the picture.
#[derive(Debug, Clone, Default)]
pub struct Said {
    /// What is being made.
    pub title: String,
    /// What is done just now.
    pub doing: String,
    /// How far along the whole is, from 0 to 1.
    pub along: f32,
}

/// The application, a hand that works it, and the film of it.
pub struct Stage {
    pub app: App,
    ctx: egui::Context,
    frame: eframe::Frame,
    size: [u32; 2],
    points: f32,
    time: f64,
    film: Option<Film>,
    /// Where the pointer is, and until when the click made last shows.
    pointer: egui::Pos2,
    clicked: f64,
    held: bool,
    modifiers: egui::Modifiers,
    /// The key pressed last, and until when it shows.
    key: (String, f64),
    pub said: Said,
    /// Where the controls were in the last frame.
    marks: BTreeMap<Mark, Place>,
    /// How many times as fast as a person the hand goes.
    pub pace: f64,
    /// Until when what is said stays, to be read.
    said_until: f64,
    /// Only the view shows, without the panels round it.
    bare: bool,
}

impl Stage {
    /// The application on `part` (a file), filmed to `film` if there is
    /// one, in pictures of `size`.
    pub fn new(
        app: impl FnOnce(Option<&glow::Context>) -> anyhow::Result<App>,
        size: [u32; 2],
        film: Option<&Path>,
    ) -> anyhow::Result<Self> {
        let canvas = film.map(|_| Canvas::new(size)).transpose()?;
        let app = app(canvas.as_ref().map(|c| &*c.gl))?;
        let film = match (film, canvas) {
            (Some(path), Some(canvas)) => {
                let encoder = Command::new("ffmpeg")
                    .args([
                        "-loglevel",
                        "error",
                        "-y",
                        "-f",
                        "rawvideo",
                        "-pix_fmt",
                        "rgb24",
                    ])
                    .args(["-s", &format!("{}x{}", size[0], size[1])])
                    .args(["-r", &FPS.to_string(), "-i", "-", "-vf", "vflip"])
                    .args(["-c:v", "libx264", "-preset", "medium", "-crf", "23"])
                    .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart"])
                    .arg(path)
                    .stdin(Stdio::piped())
                    .spawn()
                    .context("ffmpeg writes the film: is it installed?")?;
                Some(Film {
                    encoder,
                    canvas,
                    last: Vec::new(),
                    frames: 0,
                })
            }
            _ => None,
        };
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        egui_extras::install_image_loaders(&ctx);
        marks::listen();
        let mut stage = Self {
            app,
            ctx,
            frame: eframe::Frame::_new_kittest(),
            size,
            // (As wide as every ribbon needs to show all its tools.)
            points: size[0] as f32 / 1600.0,
            time: 0.0,
            film,
            pointer: egui::pos2(800.0, 450.0),
            clicked: -1.0,
            held: false,
            modifiers: egui::Modifiers::NONE,
            key: (String::new(), -1.0),
            said: Said::default(),
            marks: BTreeMap::new(),
            pace: 1.0,
            said_until: 0.0,
            bare: false,
        };
        for _ in 0..3 {
            stage.step(Vec::new(), false);
        }
        Ok(stage)
    }

    /// Has the application be another, and all else stay.
    pub fn enter(
        &mut self,
        app: impl FnOnce(Option<&glow::Context>) -> anyhow::Result<App>,
    ) -> anyhow::Result<()> {
        self.app = app(self.film.as_ref().map(|f| &*f.canvas.gl))?;
        self.said = Said::default();
        self.said_until = 0.0;
        for _ in 0..3 {
            self.step(Vec::new(), false);
        }
        Ok(())
    }

    /// Shows the part that is open, called `title`, by itself: turned round
    /// once, in so many `seconds`.
    pub fn show_off(&mut self, seconds: f64, title: String) {
        self.said = Said {
            title,
            doing: "What is made here".to_owned(),
            along: 0.0,
        };
        let pointer = std::mem::replace(&mut self.pointer, egui::pos2(-100.0, -100.0));
        self.bare = true;
        self.settle();
        // (The part alone: no planes, no axes, no sketches.)
        let world = self.app.model.viewport.shown.world.part();
        let aids: Vec<String> = (world.datums.keys().chain(world.profiles.keys()))
            .cloned()
            .collect();
        for name in aids {
            let hide = workpiece_ui::Message::SetVisible {
                name,
                visible: false,
            };
            let _ = self.app.model.update(hide);
        }
        let home = workpiece_ui::Message::Camera(workpiece_ui::CameraMove::Home);
        // (It cannot fail: there is always a view.)
        let _ = self.app.model.update(home);
        self.settle();
        // (Nearer than a view that is worked in, which has room round it.)
        self.app.model.viewport.camera.distance *= 0.7;
        let frames = (seconds * FPS).round().max(1.0) as usize;
        for _ in 0..frames {
            let camera = &mut self.app.model.viewport.camera;
            camera.swivel(-std::f32::consts::TAU / frames as f32);
            self.step(Vec::new(), true);
        }
        self.bare = false;
        self.pointer = pointer;
    }

    /// Says what is done now; what was said before stays as long as it takes
    /// to read, however fast the hand is.
    pub fn tell(&mut self, doing: String) {
        if self.time >= self.said_until {
            self.said_until = self.time + 0.7;
            self.said.doing = doing;
        }
    }

    /// How long the film is, in seconds.
    pub fn filmed(&self) -> f64 {
        self.film.as_ref().map_or(0.0, |f| f.frames as f64 / FPS)
    }

    fn filming(&self) -> bool {
        self.film.is_some()
    }

    /// One frame of the application, with `events` of the pointer and the
    /// keys; `shown` in the film.
    fn step(&mut self, events: Vec<egui::Event>, shown: bool) {
        // (What is not shown takes no time.)
        self.time += if shown { 1.0 / FPS } else { 1e-5 };
        let [w, h] = self.size.map(|s| s as f32 / self.points);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            time: Some(self.time),
            predicted_dt: 1.0 / FPS as f32,
            events: std::iter::once(egui::Event::ModifiersChanged(self.modifiers))
                .chain(events)
                .collect(),
            focused: true,
            viewports: std::iter::once((
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(self.points),
                    focused: Some(true),
                    ..Default::default()
                },
            ))
            .collect(),
            ..Default::default()
        };
        let (filming, bare) = (self.filming(), self.bare);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let hand = Hand {
            at: self.pointer,
            clicked: ((self.time - self.clicked) / 0.35) as f32,
            held: self.held,
            key: (self.time < self.key.1).then(|| self.key.0.clone()),
            said: self.said.clone(),
        };
        let mut output = self.ctx.run_ui(input, |ui| {
            match bare {
                true => app.view_alone(ui),
                false => app.ui(ui, frame),
            }
            if filming {
                hand.show(ui.ctx());
            }
        });
        self.marks = marks::listen();
        let Some(film) = &mut self.film else {
            return;
        };
        for (id, deltas) in std::mem::take(&mut output.textures_delta.set) {
            for delta in deltas {
                film.canvas.painter.set_texture(id, &delta);
            }
        }
        if shown {
            let shapes = self.ctx.tessellate(output.shapes, output.pixels_per_point);
            film.last = film
                .canvas
                .paint(self.size, output.pixels_per_point, &shapes);
            film.write();
        }
        for id in std::mem::take(&mut output.textures_delta.free) {
            film.canvas.painter.free_texture(id);
        }
    }

    /// Lets the application finish what it is at: what it builds beside
    /// the interface, and where the view flies to. Building is not shown.
    pub fn settle(&mut self) {
        self.settle_within(std::time::Duration::from_secs(600));
    }

    fn settle_within(&mut self, most: std::time::Duration) {
        let until = web_time::Instant::now() + most;
        let mut quiet = 0;
        let from = web_time::Instant::now();
        let mut said = false;
        let mut asked = 0;
        while quiet < 3 && web_time::Instant::now() < until {
            if !said
                && from.elapsed().as_secs() > 2
                && std::env::var_os("WORKPIECE_TUTORIAL_LOG").is_some()
            {
                said = true;
                let m = &self.app.model;
                eprintln!(
                    "  waiting: building {} pointing {} beside {}",
                    m.is_building(),
                    m.pointing(),
                    finding(m)
                );
            }
            let model = &self.app.model;
            // (With nothing under the pointer the view goes on asking what
            // is: asked a few times, that is the answer.)
            let asking = model.pointing() && !model.is_building();
            asked = if asking { asked + 1 } else { 0 };
            let busy = model.is_building() || finding(model) && !(asking && asked > 15);
            let flying = model.viewport.transition.is_some();
            if busy {
                self.step(Vec::new(), false);
                std::thread::sleep(std::time::Duration::from_millis(2));
                quiet = 0;
            } else if flying {
                self.step(Vec::new(), true);
                quiet = 0;
            } else {
                self.step(Vec::new(), false);
                quiet += 1;
            }
        }
    }

    /// One frame of the film in which nothing is done.
    pub fn frame(&mut self) {
        self.step(Vec::new(), true);
    }

    /// `seconds` of a person's time in which nothing is done.
    pub fn rest(&mut self, seconds: f64) {
        let frames = (seconds * FPS / self.pace).round() as usize;
        if !self.filming() {
            // (Time goes by for what waits for it: a double click is over.)
            self.time += seconds;
            self.step(Vec::new(), false);
            return;
        }
        for _ in 0..frames {
            self.step(Vec::new(), true);
        }
    }

    /// Where `mark` is, if it was drawn in the last frame.
    pub fn place(&self, mark: &Mark) -> Option<Place> {
        self.marks.get(mark).copied()
    }

    /// Every control drawn in the last frame.
    pub fn marks(&self) -> &BTreeMap<Mark, Place> {
        &self.marks
    }

    /// Moves the pointer to `to`, as a hand does: off slowly, and slowly
    /// there.
    pub fn move_to(&mut self, to: egui::Pos2) {
        let from = self.pointer;
        let far = f64::from(from.distance(to));
        if self.filming() && far > 0.5 {
            // (Farther is faster: a person takes about as long.)
            let seconds = (0.14 + 0.055 * libm::log2(1.0 + far / 12.0)) / self.pace;
            // (A drag has to go somewhere on the way, however fast.)
            let least = if self.held { 6.0 } else { 1.0 };
            let frames = (seconds * FPS).round().max(least) as usize;
            for k in 1..frames {
                let t = k as f32 / frames as f32;
                let t = t * t * (3.0 - 2.0 * t);
                self.pointer = from + (to - from) * t;
                self.step(vec![egui::Event::PointerMoved(self.pointer)], true);
            }
        } else if self.held && far > 0.5 {
            // (A drag has to go somewhere on the way.)
            for t in [0.03, 0.2, 0.4, 0.6, 0.8] {
                self.pointer = from + (to - from) * t;
                self.step(vec![egui::Event::PointerMoved(self.pointer)], true);
            }
        }
        self.pointer = to;
        self.step(vec![egui::Event::PointerMoved(to)], true);
        self.look();
    }

    /// Waits for what is under the pointer to be found.
    pub fn look(&mut self) {
        let until = web_time::Instant::now() + std::time::Duration::from_secs(20);
        self.step(Vec::new(), false);
        let mut asked = 0;
        while finding(&self.app.model) && web_time::Instant::now() < until {
            // (See [`Self::settle`].)
            asked = if self.app.model.pointing() {
                asked + 1
            } else {
                0
            };
            if asked > 15 {
                return;
            }
            self.step(Vec::new(), false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn button(&mut self, button: egui::PointerButton, pressed: bool) {
        self.held = pressed;
        if pressed {
            self.clicked = self.time;
        }
        let event = egui::Event::PointerButton {
            pos: self.pointer,
            button,
            pressed,
            modifiers: self.modifiers,
        };
        self.step(vec![event], true);
    }

    /// Clicks where the pointer is.
    pub fn press(&mut self, button: egui::PointerButton) {
        // (However fast the film: two clicks are not one double click.)
        self.time = self.time.max(self.clicked + 0.5);
        // (Not so soon after the click before that the two are one.)
        self.time += 0.4;
        self.button(button, true);
        self.button(button, false);
        self.step(Vec::new(), false);
    }

    /// Moves to `at` and clicks there.
    pub fn click(&mut self, at: egui::Pos2) {
        self.move_to(at);
        self.press(egui::PointerButton::Primary);
    }

    /// Drags from `from` to `to` with `button`.
    pub fn drag(&mut self, from: egui::Pos2, to: egui::Pos2, button: egui::PointerButton) {
        self.move_to(from);
        self.time += 0.4;
        self.button(button, true);
        self.move_to(to);
        self.button(button, false);
        self.step(Vec::new(), false);
    }

    /// Holds `modifiers` down from now on.
    pub fn hold(&mut self, modifiers: egui::Modifiers) {
        self.modifiers = modifiers;
        self.step(Vec::new(), false);
    }

    /// Presses `key`, with what is held.
    pub fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        let mut said = String::new();
        for (on, name) in [
            (modifiers.command, "Ctrl + "),
            (modifiers.shift, "Shift + "),
            (modifiers.alt, "Alt + "),
        ] {
            if on {
                said.push_str(name);
            }
        }
        said.push_str(key.name());
        self.key = (said, self.time + 1.0);
        let was = std::mem::replace(&mut self.modifiers, modifiers);
        for pressed in [true, false] {
            let event = egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            };
            self.step(vec![event], true);
        }
        self.modifiers = was;
        self.step(Vec::new(), false);
    }

    /// Types `text` over what the focused field holds.
    pub fn type_over(&mut self, text: &str) {
        let all = egui::Modifiers::COMMAND;
        let select = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: all,
        };
        self.modifiers = all;
        self.step(vec![select], false);
        self.modifiers = egui::Modifiers::NONE;
        let shown = self.filming();
        if !shown {
            self.step(vec![egui::Event::Text(text.to_owned())], false);
            return;
        }
        let long = text.chars().count().max(1);
        // (A long text is typed by a quick typist.)
        let each = (0.09f64.min(1.2 / long as f64) * FPS / self.pace).max(0.0);
        let mut due = 0.0;
        let mut waiting = String::new();
        for c in text.chars() {
            waiting.push(c);
            due += each;
            while due >= 1.0 {
                due -= 1.0;
                // (A space goes with the letter after it: one alone is a
                // press of the bar, which types nothing.)
                let typed = match waiting.ends_with(' ') {
                    true => String::new(),
                    false => std::mem::take(&mut waiting),
                };
                let events = match typed.is_empty() {
                    true => Vec::new(),
                    false => vec![egui::Event::Text(typed)],
                };
                self.step(events, true);
            }
        }
        if !waiting.is_empty() {
            self.step(vec![egui::Event::Text(waiting)], true);
        }
    }

    /// Turns the wheel by `by` points where the pointer is.
    pub fn wheel(&mut self, by: f32) {
        let turns = (by.abs() / 50.0).ceil().max(1.0) as usize;
        for _ in 0..turns {
            let event = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                // (A wheel's: whole, straight, and more than a finger's.)
                delta: egui::vec2(0.0, 50.0 * by.signum()),
                phase: egui::TouchPhase::Move,
                modifiers: self.modifiers,
            };
            self.step(vec![event], true);
        }
        // (It runs out over some frames.)
        for _ in 0..8 {
            self.step(Vec::new(), true);
        }
    }

    /// The film is done: written to the end.
    pub fn finish(mut self) -> anyhow::Result<()> {
        let Some(mut film) = self.film.take() else {
            return Ok(());
        };
        drop(film.encoder.stdin.take());
        let status = film.encoder.wait()?;
        anyhow::ensure!(status.success(), "ffmpeg could not write the film");
        film.canvas.painter.destroy();
        Ok(())
    }
}

impl Film {
    fn write(&mut self) {
        if let Some(to) = &mut self.encoder.stdin
            && to.write_all(&self.last).is_ok()
        {
            self.frames += 1;
        }
    }
}

/// What is drawn over the application: the pointer, the key pressed, and
/// what is being done.
struct Hand {
    at: egui::Pos2,
    /// How far along the ring round a click is, from 0 to 1.
    clicked: f32,
    held: bool,
    key: Option<String>,
    said: Said,
}

impl Hand {
    fn show(&self, ctx: &egui::Context) {
        use crate::theme::color;
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Debug,
            egui::Id::new("tutor hand"),
        ));
        let screen = ctx.content_rect();
        let dark = egui::Color32::from_rgba_unmultiplied(18, 22, 30, 232);
        // What is being done, along the bottom of the view.
        if !self.said.title.is_empty() {
            // (Between the tree and the dialog, over neither.)
            let line = |text: &str, size: f32, colour: egui::Color32| {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    text.to_owned(),
                    egui::FontId::proportional(size),
                    colour,
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(760.0);
                painter.layout_job(job)
            };
            let title = line(&self.said.title, 26.0, egui::Color32::WHITE);
            let doing = line(&self.said.doing, 19.0, egui::Color32::from_gray(205));
            let wide = title.size().x.max(doing.size().x).max(420.0) + 40.0;
            let card = egui::Rect::from_min_size(
                egui::pos2(340.0, screen.bottom() - 114.0),
                egui::vec2(wide, 88.0),
            );
            painter.rect_filled(card, 12.0, dark);
            let left = card.left() + 20.0;
            painter.galley(
                egui::pos2(left, card.top() + 10.0),
                title,
                egui::Color32::WHITE,
            );
            painter.galley(
                egui::pos2(left, card.top() + 46.0),
                doing,
                egui::Color32::WHITE,
            );
            let rail = egui::Rect::from_min_max(
                egui::pos2(left, card.bottom() - 7.0),
                egui::pos2(card.right() - 20.0, card.bottom() - 4.0),
            );
            painter.rect_filled(rail, 1.5, egui::Color32::from_gray(80));
            let along =
                rail.with_max_x(rail.left() + rail.width() * self.said.along.clamp(0.0, 1.0));
            painter.rect_filled(along, 1.5, color::ACCENT);
        }
        if let Some(key) = &self.key {
            let text = painter.layout_no_wrap(
                key.clone(),
                egui::FontId::monospace(18.0),
                egui::Color32::WHITE,
            );
            let size = text.size() + egui::vec2(24.0, 14.0);
            let cap = egui::Rect::from_min_size(
                egui::pos2(
                    screen.right() - size.x - 24.0,
                    screen.bottom() - size.y - 30.0,
                ),
                size,
            );
            painter.rect_filled(cap, 8.0, dark);
            painter.galley(cap.min + egui::vec2(12.0, 7.0), text, egui::Color32::WHITE);
        }
        // The click: a ring that opens.
        if (0.0..1.0).contains(&self.clicked) || self.held {
            let t = if self.held { 0.3 } else { self.clicked };
            painter.circle_stroke(
                self.at,
                7.0 + 17.0 * t,
                egui::Stroke::new(3.0, color::ACCENT.gamma_multiply(1.0 - 0.8 * t)),
            );
        }
        // The pointer: an arrow, larger than a system's.
        let shape: Vec<egui::Pos2> = [
            (0.0, 0.0),
            (0.0, 21.0),
            (5.0, 16.5),
            (8.6, 24.6),
            (12.2, 23.0),
            (8.7, 15.2),
            (15.2, 15.0),
        ]
        .map(|(x, y)| self.at + egui::vec2(x, y))
        .to_vec();
        // (The shaft makes it hollow: head and shaft filled apart.)
        let head = vec![shape[0], shape[1], shape[2], shape[5], shape[6]];
        let shaft = vec![shape[2], shape[3], shape[4], shape[5]];
        for part in [head, shaft] {
            painter.add(egui::Shape::convex_polygon(
                part,
                egui::Color32::BLACK,
                egui::Stroke::NONE,
            ));
        }
        painter.add(egui::Shape::closed_line(
            shape,
            egui::Stroke::new(1.6, egui::Color32::WHITE),
        ));
    }
}

/// Whether what is under the pointer is still being found, what the step was
/// asked for worked out, or a sheet laid out. (What else is worked out beside
/// the interface, a mass or what touches what, is nothing to wait for before
/// a click; nor are the pages of instructions, laid out anew at every
/// letter.)
fn finding(model: &workpiece_ui::Model) -> bool {
    let sheet = model
        .edited_step()
        .is_some_and(|step| step.kind() != "Instructions");
    model.pointing() || model.working_out() || sheet && workpiece_ops_drawing::bench::laying_out()
}

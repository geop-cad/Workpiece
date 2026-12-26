//! The workpiece desktop application.
//!
//! Each frame derives a [`View`] from the [`Model`] and draws it: the menu
//! and the ribbon at the top, the timeline and the part's contents on the
//! left, the viewport in the centre, and the edit popup over it while a
//! step is edited. What the user does becomes [`Message`]s, applied to the
//! model once the frame is drawn, so the next frame shows their effect.
//! Files are the host's job: it reads and writes part files in the working
//! directory and tells the model.
//!
//! Every button has a hotkey, shown when the pointer rests on it; the
//! view lists the keys that do something now
//! ([`View::hotkeys`]), and the host presses what they stand for. Besides
//! those: Tab cycles the candidates under the pointer; Ctrl+N makes a new
//! part, Ctrl+O opens, Ctrl+S saves, Ctrl+Shift+S saves under another
//! name, Ctrl+W closes; Ctrl+Y redoes, like Ctrl+Shift+Z; Escape first
//! closes the context menu, stops picking, or clears the selection.
//!
//! With `WORKPIECE_DEMO=1` the app opens a small assembly instead of a new
//! part; with `WORKPIECE_DEMO=edit` it also edits the pin of a placed part,
//! with `WORKPIECE_DEMO=frame` its frame, with `WORKPIECE_DEMO=plane` a new plane
//! on it; with `WORKPIECE_DEMO=sketch` it opens a plate with a sketch on it,
//! being edited; with `WORKPIECE_DEMO=blends` a bracket with rounded and chamfered edges;
//! with `WORKPIECE_DEMO=joints` an assembly with joints, its
//! parts ready to be dragged.

// A Windows release build is a window application: no console opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
mod agent;
#[cfg(target_arch = "wasm32")]
mod assistant;
mod demo;
mod files;
mod foreign;
mod icons;
#[cfg(target_arch = "wasm32")]
mod kernel;
mod render;
mod theme;
#[cfg(target_os = "linux")]
mod tutor;
mod ui;
#[cfg(target_arch = "wasm32")]
mod web;

use eframe::egui;
use workpiece_core::{Placement, Widget};
use workpiece_ui::{Message, Model, View};

use ui::file_dialog::{FileDialog, Purpose};
use ui::viewport::ViewportPanel;

/// What `--version` and `--help` print (on Windows a release build has no
/// console to print to, so the Python launcher answers those itself).
#[cfg(not(target_arch = "wasm32"))]
fn about() -> bool {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => println!("Workpiece {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!(
            "Workpiece {}\n\nusage: workpiece-app [PART.wpc] [--look X,Y,Z,DISTANCE] [--from X,Y,Z] [--perspective]\n\nStarts the desktop application; a part file named is opened.",
            env!("CARGO_PKG_VERSION")
        ),
        _ => return false,
    }
    true
}

/// The window's icon: the picture the Windows executable and the macOS bundle carry too.
#[cfg(not(target_arch = "wasm32"))]
fn icon() -> Option<egui::IconData> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/workpiece.png"
    )))
    .read_info()
    .ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> anyhow::Result<()> {
    // (Started with a command in place of a file, this is the command
    // line: one file is the whole of Workpiece, see `agent`.)
    let args: Vec<String> = std::env::args().skip(1).collect();
    if workpiece_make::program::is_command(&args) {
        std::process::exit(workpiece_make::program::run(&args, true));
    }
    #[cfg(target_os = "linux")]
    if let Some(done) = tutor::run(&args) {
        return done;
    }
    if about() {
        return Ok(());
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Workpiece")
        // (As large as the screen; where nothing makes it so, wide
        // enough for every ribbon to show all its tools — the mesh
        // editor's is the widest, about 1580 — and still within a
        // 1920 × 1080 screen.)
        .with_inner_size([1680.0, 1000.0]);
    // (WORKPIECE_WINDOW=390x844 opens a window of that size instead: a
    // phone's, to see the narrow layout on a desktop.)
    let asked = std::env::var("WORKPIECE_WINDOW").ok().and_then(|size| {
        let (w, h) = size.split_once('x')?;
        Some([w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?])
    });
    if let Some(size) = asked {
        viewport = viewport.with_inner_size(size);
    }
    // (Maximised from the start, but not on Windows: there a window
    // made maximised came up with the size above inside a maximised
    // frame, its title bar off the screen; it is maximised once it
    // shows — see `create`.)
    #[cfg(not(target_os = "windows"))]
    if asked.is_none() {
        viewport = viewport.with_maximized(true);
    }
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        depth_buffer: 24,
        // (WORKPIECE_SAMPLES=0: without antialiasing, where the display
        // has no such surface — a software one, as tests have.)
        multisampling: std::env::var("WORKPIECE_SAMPLES")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(4),
        viewport,
        ..Default::default()
    };
    eframe::run_native("Workpiece", options, Box::new(create)).map_err(|e| anyhow::anyhow!("{e}"))
}

/// In a browser, the application starts in the page (see [`web`]); in
/// a Web Worker (the assistant's, which runs scripts on the [`kernel`])
/// there is no page, and nothing starts.
#[cfg(target_arch = "wasm32")]
fn main() {
    if web_sys::window().is_some() {
        web::start();
    }
}

/// The application, as eframe makes it: on desktop and in a browser.
fn create(
    cc: &eframe::CreationContext<'_>,
) -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
    theme::apply(&cc.egui_ctx);
    #[cfg(target_os = "windows")]
    if std::env::var_os("WORKPIECE_WINDOW").is_none() {
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
    egui_extras::install_image_loaders(&cc.egui_ctx);
    #[cfg_attr(target_arch = "wasm32", expect(unused_mut))]
    let mut app = App::new(
        cc.gl.as_deref(),
        &std::env::args().skip(1).collect::<Vec<_>>(),
    )?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.door = agent::Door::open(&cc.egui_ctx);
    }
    Ok(Box::new(app))
}

/// What the host does with files, after the frame's messages.
enum FileAction {
    /// Make a new part, named after the first free `untitled` file.
    New,
    /// Show the file dialog to open a part.
    Browse,
    /// Read the part at this path (and what it places) and open it.
    Open(String),
    /// Write the active part to its file, or ask for one.
    Save,
    /// Ask where to write the active part from now on.
    SaveAsDialog,
    /// Write the active part to this path from now on.
    SaveAs(String),
    /// Write the bodies shown to this path, for other programs: as STEP,
    /// or (named `.stl`) as STL.
    Export(String),
    /// Open the window for a film of how the active part is made.
    Film,
    /// Have that film made, and written to this path.
    #[cfg(target_os = "linux")]
    WriteFilm(String),
    /// Read the part at this path (and what it places) and put it in the
    /// edit dialog's file field at this widget path.
    Choose(Vec<usize>, String),
    /// Close the active part (asking first, if that loses work).
    Close,
    /// Close the tab of the part at this path: as Close, once it is the
    /// active part.
    CloseTab(String),
    /// Work in this folder from now on (asking first, if the parts open
    /// have work not saved: they are closed, and opened again from there).
    Work(std::path::PathBuf),
}

/// What waits for the user to say what becomes of the work that is not
/// saved: Save all, Discard or Cancel.
struct Asking {
    /// What is done once they have said.
    then: Then,
    /// The parts whose work would be lost.
    unsaved: Vec<String>,
}

/// What closes parts, and so asks first if that loses work.
#[derive(Debug, Clone, PartialEq)]
enum Then {
    /// Close the active part.
    Close,
    /// Close it and open the part at this path.
    Open(String),
    /// Close it and make a new part.
    New,
    /// Quit the application (close the window; in a browser, close every
    /// part).
    Quit,
    /// Make this folder the working folder: every part closes, and the
    /// tabs that have files open again, read from there.
    Enter(std::path::PathBuf),
}

/// What the sheet at the bottom of a narrow window shows: on a phone the
/// view has the upper part of the screen, and below it one of these at a
/// time, chosen by the tabs above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sheet {
    /// The tools (the ribbon's, or the edited sketch's).
    Tools,
    /// The steps and what the part holds.
    History,
    /// The dialog of the step that is edited.
    Edit,
}

/// Why there are no films of how a part is made where there are none.
const NO_FILMS: &str = "Films of how a part is made are made by the desktop application on Linux";

/// Below this width (in points) the window is laid out for a phone held
/// upright: the view above, the [`Sheet`] below.
const COMPACT_WIDTH: f32 = 700.0;

/// The application state handed to eframe.
struct App {
    model: Model,
    viewport: ViewportPanel,
    /// The drawing workbench.
    board: ui::board::BoardPanel,
    /// The picture workbench.
    picture: ui::picture::PicturePanel,
    /// The materials panel.
    materials: ui::materials::MaterialsPanel,
    /// The library of materials as its file has it.
    library: workpiece_part::Library,
    /// The properties panel.
    properties: ui::properties::PropertiesPanel,
    /// The sheet templates panel.
    /// The sheet templates and the properties parts have, as their
    /// files have them.
    kept: (
        std::collections::BTreeMap<String, serde_json::Value>,
        workpiece_part::Schema,
    ),
    /// The settings as their file has them.
    settings: workpiece_ui::model::Settings,
    /// The view a camera view that is edited would be taken from, and
    /// since when the view rests there.
    rested: Option<(workpiece_ui::model::Camera, web_time::Instant)>,
    /// Whether the view is still to be put onto all of the part just
    /// opened, once that is built.
    fit: bool,
    /// `--from x,y,z` after the file: the direction the part is first
    /// looked at from (towards the eye), once it is fitted.
    from: Option<[f32; 3]>,
    /// `--perspective` after the file: the view starts in perspective.
    perspective: bool,
    /// What the sheet at the bottom of a narrow window shows, and
    /// whether a step was being edited when it was last drawn.
    sheet: (Sheet, bool),
    file_dialog: Option<FileDialog>,
    /// The window that has a film made of how the part is made.
    #[cfg(target_os = "linux")]
    film: ui::film::FilmPanel,
    /// The previews of part files, as the file dialog shows them.
    previews: ui::previews::Previews,
    /// The last file error, shown until dismissed.
    error: Option<String>,
    /// What there is to say of the file just opened, until dismissed.
    said: Option<String>,
    /// The file of another program that is being read.
    #[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
    reading: Option<foreign::Reading>,
    title: String,
    /// The question what becomes of the work not saved, while it is
    /// asked.
    asking: Option<Asking>,
    /// What waits for the active part to be saved under a name first.
    after_save: Option<Then>,
    /// Whether the window closes now, the question answered.
    quitting: bool,
    /// The door agents come in by (see [`agent`]), where it is open.
    #[cfg(not(target_arch = "wasm32"))]
    door: Option<agent::Door>,
}

/// Has `model` build its parts beside the interface, on all but one of
/// the machine's threads: the window stays alive while they do. (In a
/// browser the threads are Web Workers, where the page may share its
/// memory with them, see [`web::threads`]; where it may not, parts build
/// as they are asked for.)
fn threaded(model: &mut Model) {
    #[cfg(not(target_arch = "wasm32"))]
    let threads = workpiece_core::HAS_THREADS.then(|| {
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
        threads.saturating_sub(1).max(1)
    });
    #[cfg(target_arch = "wasm32")]
    let threads = web::threads();
    if let Some(threads) = threads {
        model.engine = workpiece_part::Engine::threaded(threads);
        model.background = true;
    }
    // What took a while to build is kept on disk too, in the user's cache
    // that every project shares: opened again, a part is read, not built.
    if !workpiece_core::files::IN_MEMORY {
        model.engine.keep_on_disk(workpiece_part::shared_cache());
    }
}

impl App {
    /// A new part (or the demo).
    fn new(gl: Option<&eframe::glow::Context>, args: &[String]) -> anyhow::Result<Self> {
        #[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
        let mut reading = None;
        let model = match std::env::var("WORKPIECE_DEMO").ok().as_deref() {
            Some("edit") => demo::model(Some("pin"))?,
            Some("frame") => demo::model(Some("top"))?,
            Some("plane") => demo::model(Some("plane"))?,
            Some("sketch") => demo::sketch()?,
            Some("joints") => demo::joints()?,
            Some("blends") => demo::blends()?,
            Some(_) => demo::model(None)?,
            // A file named on the command line is opened.
            None => match args.first() {
                Some(path) => {
                    // (Worked on in its folder, as if started there.)
                    let path = files::enter_folder_of(path)?;
                    let mut model = Model::default();
                    // (Before the part is built: what it looks like is
                    // worked out with it.)
                    model.workspace.library = files::library()?;
                    #[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
                    if foreign::is_foreign(&path) {
                        reading = Some(foreign::Reading::start(&path, &model.workspace)?);
                    }
                    // (One of another program is read beside the window.)
                    let parts = if foreign::is_foreign(&path) {
                        Default::default()
                    } else {
                        files::load(&path, &workpiece_part::Workspace::default())?
                    };
                    let open = (!foreign::is_foreign(&path)).then_some(path);
                    // (Built beside the interface from the start: a part
                    // that takes long to build opens a window at once.)
                    threaded(&mut model);
                    // (Read from their files: they are saved as they are.)
                    model.update(Message::Load { parts, open })?;
                    model
                }
                // (In a browser, the start screen shows first.)
                None if cfg!(target_arch = "wasm32") => Model::default(),
                None => {
                    // Started inside a project: worked on from its root.
                    if let Some(root) = std::env::current_dir()
                        .ok()
                        .and_then(|here| files::project_root(&here))
                    {
                        files::enter(&root)?;
                    }
                    let mut model = Model::default();
                    model.update(Message::New(files::untitled(&model.workspace, "")))?;
                    model
                }
            },
        };
        // `--look x,y,z,distance` after the file: what the camera looks
        // at to begin with, and from how far.
        let mut model = model;
        let look: Vec<f32> = args
            .iter()
            .skip_while(|a| *a != "--look")
            .nth(1)
            .map(|l| l.split(',').filter_map(|v| v.trim().parse().ok()).collect())
            .unwrap_or_default();
        // A part named is looked at whole, unless told where to look.
        let flag = |name: &str| args.iter().any(|a| a == name);
        let from = args
            .iter()
            .skip_while(|a| *a != "--from")
            .nth(1)
            .map(|l| {
                l.split(',')
                    .filter_map(|v| v.trim().parse().ok())
                    .collect::<Vec<f32>>()
            })
            .and_then(|v| <[f32; 3]>::try_from(v).ok());
        let perspective = flag("--perspective");
        let fit = look.len() != 4 && !args.is_empty();
        if let &[x, y, z, distance] = &look[..] {
            model.viewport.camera.target = [x, y, z].into();
            model.viewport.camera.distance = distance;
        }
        let mut model = model;
        if !model.background {
            threaded(&mut model);
        }
        // `--edit step` after the file: the step that is edited to begin
        // with (a drawing opens on its sheet).
        if let Some(step) = args.iter().skip_while(|a| *a != "--edit").nth(1).cloned() {
            // (What it is applied to is built first.)
            while model.poll() {
                std::thread::yield_now();
            }
            model.update(Message::Edit(vec![step]))?;
        }
        // The materials are those of the working directory's library.
        let library = files::library()?;
        model.workspace.library = library.clone();
        // And its sheet templates, and the properties its parts have.
        let kept = (files::shared()?, files::schema()?);
        model.workspace.shared = kept.0.clone();
        model.workspace.schema = kept.1.clone();
        let settings = files::settings();
        model.settings = settings.clone();
        // (The file named on the command line is one opened recently.)
        if std::env::var_os("WORKPIECE_DEMO").is_none()
            && let Some(path) = model.active_part.clone()
            && workpiece_core::files::exists(&path)
        {
            model.settings.remember(&path);
        }
        Ok(Self {
            model,
            settings,
            viewport: ViewportPanel::new(gl),
            board: ui::board::BoardPanel::default(),
            picture: ui::picture::PicturePanel::default(),
            materials: ui::materials::MaterialsPanel::default(),
            library,
            properties: ui::properties::PropertiesPanel::default(),
            kept,
            rested: None,
            sheet: (Sheet::Tools, false),
            fit,
            from,
            perspective,
            file_dialog: None,
            #[cfg(target_os = "linux")]
            film: Default::default(),
            previews: Default::default(),
            error: None,
            said: None,
            #[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
            reading,
            title: String::new(),
            asking: None,
            after_save: None,
            quitting: false,
            #[cfg(not(target_arch = "wasm32"))]
            door: None,
        })
    }

    /// Applies `message`, reporting what fails.
    fn apply(&mut self, message: Message) {
        if let Err(e) = self.model.update(message) {
            self.error = Some(format!("{e:#}"));
        }
    }

    fn file(&mut self, action: FileAction) -> anyhow::Result<()> {
        match action {
            FileAction::New => self.closing(Then::New)?,
            FileAction::Close => self.closing(Then::Close)?,
            FileAction::CloseTab(path) => {
                let was = (self.model.active_part.clone()).filter(|active| *active != path);
                if was.is_some() {
                    self.model.update(Message::Open(path))?;
                }
                self.closing(Then::Close)?;
                // Closed without asking: back to the part worked on.
                if self.asking.is_none()
                    && let Some(was) = was
                    && self.model.workspace.parts.contains_key(&was)
                {
                    self.model.update(Message::Open(was))?;
                }
            }
            FileAction::Browse => self.file_dialog = Some(FileDialog::new(Purpose::Open, "")),
            FileAction::Work(dir) => {
                let dir = dir.canonicalize().unwrap_or(dir);
                let here = std::env::current_dir()
                    .ok()
                    .map(|d| d.canonicalize().unwrap_or(d));
                if here.as_ref() != Some(&dir) {
                    self.closing(Then::Enter(dir))?;
                    // (Its question is not asked under the file dialog.)
                    if self.asking.is_some() {
                        self.file_dialog = None;
                    }
                }
            }
            // A part of the workspace (one placed in the part worked
            // on) is turned to: nothing closes.
            FileAction::Open(path) if self.model.workspace.parts.contains_key(&path) => {
                self.model.update(Message::Open(path))?;
                self.fit = true;
            }
            FileAction::Open(path) => self.closing(Then::Open(path))?,
            FileAction::Save => {
                let Some(path) = self.model.active_part.clone() else {
                    return Ok(());
                };
                if self.model.saved.contains_key(&path) {
                    self.save_all(&path, false)?;
                } else {
                    self.file_dialog = Some(FileDialog::new(Purpose::SaveAs, &path));
                }
            }
            FileAction::SaveAsDialog => {
                let name = self.model.active_part.clone().unwrap_or_default();
                self.file_dialog = Some(FileDialog::new(Purpose::SaveAs, &name));
            }
            FileAction::SaveAs(path) => {
                self.model.update(Message::SaveAs(path.clone()))?;
                self.save_all(&path, true)?;
                // What waited for the part to have a name goes on.
                if let Some(then) = self.after_save.take() {
                    self.closing(then)?;
                }
            }
            FileAction::Export(path) => {
                // (The part alone, without its flat patterns.)
                let world = self.model.viewport.shown.world.part();
                let topo = &world.topo;
                let unit = self.model.unit();
                if path.to_lowercase().ends_with(".png") {
                    // The picture that is edited, traced in full beside
                    // the interface and written once it is.
                    anyhow::ensure!(
                        workpiece_ui::view::View::new(&self.model).picture.is_some(),
                        "a PNG file is a rendered picture: add a Render step (Properties) to save one"
                    );
                    self.picture.save(path);
                } else if let Some(file) =
                    workpiece_rasterize::mesh_files::file(&world, unit, &path)
                {
                    // A mesh file: STL, 3MF, OBJ, PLY, OFF, glTF, AMF,
                    // VRML, X3D, COLLADA or USD, by its ending.
                    anyhow::ensure!(
                        workpiece_rasterize::mesh_files::has_solids(&world),
                        "there is no solid body to export"
                    );
                    files::export(&path, file)?;
                } else if workpiece_ops_step::is_iges(&path) {
                    let mut bodies = Vec::new();
                    for (id, _) in topo.bodies().iter() {
                        if let Ok(solid) = workpiece_boolean::read(topo, id) {
                            bodies.push((topo.name_of(id).unwrap_or("body").to_owned(), solid));
                        }
                    }
                    let name = std::path::Path::new(&path)
                        .file_stem()
                        .map_or_else(|| "part".to_owned(), |n| n.to_string_lossy().into_owned());
                    files::export(
                        &path,
                        workpiece_ops_step::export_iges(&name, &bodies, unit)?,
                    )?;
                } else if path.to_lowercase().ends_with(".tap") {
                    // (With a tool 6 mm across in passes 2 mm deep, in
                    // the part's own unit: what to start from.)
                    let mm = 1.0 / unit.millimetres();
                    let code =
                        workpiece_ui::cam::mill_path(&world, unit, 600.0 * mm, 6.0 * mm, 2.0 * mm)?;
                    files::export(&path, code)?;
                } else if path.to_lowercase().ends_with(".nc") {
                    // (At a feed to start from: a machine's own is set there.)
                    files::export(&path, workpiece_ui::cam::cut_path(&world, unit, 1000.0)?)?;
                } else if let Some(file) = board_export(&self.model, &path) {
                    // The sheet that shows in place of the model, as
                    // its step writes it.
                    files::export(&path, file?)?;
                } else if path.to_lowercase().ends_with(".dxf") {
                    let mut drawing = workpiece_ops_drawing::quick::ThreeViews::of(
                        &world,
                        &stem_of(&path),
                        None,
                    )?;
                    drawing.dimensions = sketch_dimensions(&self.model);
                    files::export(&path, drawing.dxf(unit))?;
                } else if path.to_lowercase().ends_with(".pdf") {
                    let mut drawing = workpiece_ops_drawing::quick::ThreeViews::of(
                        &world,
                        &stem_of(&path),
                        None,
                    )?;
                    drawing.dimensions = sketch_dimensions(&self.model);
                    files::export(&path, drawing.pdf(unit))?;
                } else {
                    let mut bodies = Vec::new();
                    for (id, _) in topo.bodies().iter() {
                        if let Ok(solid) = workpiece_boolean::read(topo, id) {
                            let name = topo.name_of(id).unwrap_or("body").to_owned();
                            bodies.push((name, solid));
                        }
                    }
                    anyhow::ensure!(!bodies.is_empty(), "there is no solid body to export");
                    let name = std::path::Path::new(&path)
                        .file_stem()
                        .map_or_else(|| "part".to_owned(), |n| n.to_string_lossy().into_owned());
                    files::export(&path, workpiece_ops_step::export(&name, &bodies, unit)?)?;
                }
            }
            #[cfg(target_os = "linux")]
            FileAction::Film => self.film.open = true,
            #[cfg(not(target_os = "linux"))]
            FileAction::Film => anyhow::bail!(NO_FILMS),
            #[cfg(target_os = "linux")]
            FileAction::WriteFilm(path) => {
                if let Some(part) = &self.model.active_part {
                    self.film.begin(std::path::Path::new(part), &path);
                }
            }
            FileAction::Choose(field, path) => {
                let parts = files::load(&path, &self.model.workspace)?;
                self.model.update(Message::Load { parts, open: None })?;
                let view = View::new(&self.model);
                let input = view
                    .edit_dialog
                    .as_ref()
                    .and_then(|d| d.fields().at(&field));
                if let Some(Widget::FileInput(input)) = input {
                    self.model.update(input.set(path))?;
                }
            }
        }
        Ok(())
    }

    /// The view of the part that is open, with nothing round it: what a
    /// film opens with.
    #[cfg(target_os = "linux")]
    fn view_alone(&mut self, ui: &mut egui::Ui) {
        self.model.poll();
        let view = View::new(&self.model);
        let mut out = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::color::CANVAS))
            .show(ui, |ui| self.viewport.alone(ui, &view.viewport, &mut out));
        if view.viewport.animating {
            out.push(Message::Tick(ui.input(|i| i.stable_dt).min(0.1)));
        }
        for message in out {
            self.apply(message);
        }
    }

    /// Saves the part at `path` with what it needs (see
    /// [`files::save_all`]): each part written is saved, and a failure
    /// says what was written and what not.
    fn save_all(&mut self, path: &str, replace: bool) -> anyhow::Result<()> {
        self.model.take_preview(path)?;
        let (written, done) = files::save_all(&self.model, path, replace);
        for path in written {
            self.model.update(Message::Saved(path))?;
        }
        done
    }

    /// Does `then`, which closes parts: first asks what becomes of the
    /// work it would lose, if it would lose any.
    fn closing(&mut self, then: Then) -> anyhow::Result<()> {
        let unsaved = match then {
            Then::Quit | Then::Enter(_) => self.model.unsaved_all(),
            _ => {
                let closing = self.model.closing();
                closing
                    .into_iter()
                    .filter(|p| self.model.would_lose(p))
                    .collect()
            }
        };
        if unsaved.is_empty() {
            return self.close(then);
        }
        self.asking = Some(Asking { then, unsaved });
        Ok(())
    }

    /// Makes the folder of `path` the working directory (if it is
    /// another), with what is kept there: its materials, its sheet
    /// templates and properties, the files opened there last. What the
    /// file is called from there.
    fn enter_folder_of(&mut self, path: &str) -> anyhow::Result<String> {
        let before = std::env::current_dir().ok();
        let path = files::enter_folder_of(path)?;
        if std::env::current_dir().ok() != before {
            self.read_folder()?;
        }
        Ok(path)
    }

    /// Reads what the working directory keeps, now that it is another:
    /// its materials, its sheet templates and properties, the files opened
    /// there last.
    fn read_folder(&mut self) -> anyhow::Result<()> {
        self.model.workspace.library = files::library()?;
        let kept = (files::shared()?, files::schema()?);
        self.model.workspace.shared = kept.0;
        self.model.workspace.schema = kept.1;
        self.model.settings.recent = files::settings().recent;
        self.settings = self.model.settings.clone();
        Ok(())
    }

    /// Makes `dir` the working folder (see [`Then::Enter`]); what is not
    /// saved is gone (the user was asked).
    fn enter(&mut self, dir: &std::path::Path) -> anyhow::Result<()> {
        // The parts that have files, by where they are on disk.
        let here = std::env::current_dir()?;
        let model = &self.model;
        let on_disk = |p: &String| model.saved.contains_key(p).then(|| here.join(p));
        let tabs: Vec<std::path::PathBuf> = model.tabs.iter().filter_map(on_disk).collect();
        let active = model.active_part.as_ref().and_then(on_disk);
        // All closed (each Close turns to the next tab), then whatever is
        // left that no tab showed.
        for _ in 0..=self.model.tabs.len() + self.model.workspace.parts.len() {
            if self.model.active_part.is_none() {
                break;
            }
            self.model.update(Message::Close)?;
        }
        self.model.workspace.parts.clear();
        self.model.saved.clear();
        files::enter(dir)?;
        self.read_folder()?;
        // Opened again, named from here.
        for path in &tabs {
            let at = files::path_for(path);
            if self.model.workspace.parts.contains_key(&at) || !workpiece_core::files::exists(&at) {
                continue;
            }
            let parts = files::load(&at, &self.model.workspace)?;
            self.model.update(Message::Load {
                parts,
                open: Some(at),
            })?;
        }
        if let Some(active) = active {
            let at = files::path_for(&active);
            if self.model.workspace.parts.contains_key(&at) {
                self.model.update(Message::Open(at))?;
            }
        }
        if self.model.active_part.is_none() {
            let name = files::untitled(&self.model.workspace, "");
            self.model.update(Message::New(name))?;
        }
        if let Some(dialog) = &mut self.file_dialog {
            dialog.refresh();
        }
        self.fit = true;
        Ok(())
    }

    /// Does `then`, whatever is not saved.
    fn close(&mut self, then: Then) -> anyhow::Result<()> {
        match then {
            Then::Close => self.model.update(Message::Close)?,
            Then::Open(path) => {
                self.model.update(Message::Close)?;
                // A file elsewhere: its folder is worked in from now on.
                let path = self.enter_folder_of(&path)?;
                #[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
                if foreign::is_foreign(&path) {
                    let reading = foreign::Reading::start(&path, &self.model.workspace)?;
                    self.reading = Some(reading);
                    return Ok(());
                }
                let parts = files::load(&path, &self.model.workspace)?;
                self.model.update(Message::Load {
                    parts,
                    open: Some(path),
                })?;
                self.fit = true;
            }
            Then::New => {
                self.model.update(Message::Close)?;
                let name = files::untitled(&self.model.workspace, "");
                self.model.update(Message::New(name))?;
            }
            Then::Quit => self.quitting = true,
            Then::Enter(dir) => self.enter(&dir)?,
        }
        Ok(())
    }

    /// Takes the file of another program that was being read, once it is:
    /// a new part, which has no file yet.
    #[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
    fn take_read(&mut self, ctx: &egui::Context) {
        let Some(reading) = &self.reading else { return };
        let Some(read) = reading.poll() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            egui::Area::new(egui::Id::new("reading"))
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("Reading {}…", reading.path));
                        });
                    });
                });
            return;
        };
        self.reading = None;
        let opened = read.and_then(|read| {
            self.model.update(Message::New(read.name))?;
            self.model.update(Message::ReplacePart {
                part: Box::new(read.part),
                placed: Default::default(),
            })?;
            self.fit = true;
            Ok(read.said)
        });
        match opened {
            Ok(said) => self.said = Some(said),
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    /// Saves what `then` would lose, then does it. A part that has no
    /// file yet is named first (Save as), and `then` waits for that.
    fn save_then(&mut self, then: Then) -> anyhow::Result<()> {
        let tops = match then {
            Then::Quit | Then::Enter(_) => self.model.tops(),
            _ => self.model.active_part.clone().into_iter().collect(),
        };
        for top in tops {
            if !self
                .model
                .unsaved(&top)
                .iter()
                .any(|p| self.model.would_lose(p))
            {
                continue;
            }
            if !self.model.saved.contains_key(&top) {
                if self.model.active_part.as_deref() != Some(&top) {
                    self.model.update(Message::Open(top.clone()))?;
                }
                self.after_save = Some(then);
                self.file_dialog = Some(FileDialog::new(Purpose::SaveAs, &top));
                return Ok(());
            }
            self.save_all(&top, false)?;
        }
        self.closing(then)
    }

    /// Asks what becomes of the work not saved, while that is asked.
    fn ask(&mut self, ctx: &egui::Context) {
        let Some(asking) = &self.asking else {
            return;
        };
        let mut answer = None;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("unsaved")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(match asking.unsaved.len() {
                1 => "A part is not saved",
                _ => "Parts are not saved",
            });
            let these = match asking.unsaved.len() {
                1 => "this part",
                _ => "these parts",
            };
            ui.label(match asking.then {
                Then::Quit => format!("Save the work in {these} before quitting?"),
                Then::Close => format!("Save the work in {these} before closing?"),
                Then::Open(_) | Then::New => {
                    format!("Save the work in {these} before the part worked on closes?")
                }
                Then::Enter(_) => format!(
                    "Save the work in {these} before the working folder changes? (The parts open are opened again from their files.)"
                ),
            });
            ui.add_space(4.0);
            for path in &asking.unsaved {
                let saved = self.model.saved.contains_key(path);
                ui.horizontal(|ui| {
                    ui.label(format!("• {path}"));
                    if !saved {
                        ui.weak("(no file yet)");
                    }
                });
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let button =
                    egui::Button::new(egui::RichText::new("Save all").color(egui::Color32::WHITE))
                        .fill(theme::color::ACCENT);
                if ui
                    .add(button)
                    .on_hover_text("Write each of them to its file, then go on")
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui
                    .button("Discard")
                    .on_hover_text("Go on without saving: what is not saved is lost")
                    .clicked()
                {
                    answer = Some(false);
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if cancel || modal.should_close() {
            self.asking = None;
        }
        if let Some(save) = answer
            && let Some(asking) = self.asking.take()
        {
            let done = match save {
                true => self.save_then(asking.then),
                false => self.close(asking.then),
            };
            if let Err(e) = done {
                self.error = Some(format!("{e:#}"));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        // What a build beside the interface made shows as soon as it is
        // there; until then, look again shortly.
        #[cfg(target_arch = "wasm32")]
        self.web_frame(ui.ctx());
        #[cfg(not(target_arch = "wasm32"))]
        self.agents(ui.ctx());
        #[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
        self.take_read(ui.ctx());
        let building = self.model.poll();
        // (What the user was told goes after a while, moved or not.)
        if let Some(left) = self.model.told_for() {
            ui.ctx().request_repaint_after(left);
        }
        // What is under the pointer is found beside the interface: look
        // again shortly for the answer.
        if self.model.working_beside() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(4));
        }
        let mut stop = false;
        if building {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
            egui::Area::new(egui::Id::new("building"))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-14.0, -12.0))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(theme::color::PANEL)
                        .stroke(egui::Stroke::new(1.0, theme::color::BORDER))
                        .corner_radius(theme::RADIUS)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            building_status(ui, &self.model.build_activity(), &mut stop);
                        });
                });
        }
        ui::note_touch(ui.ctx());
        let screen = ui.ctx().content_rect();
        let compact = screen.width() < COMPACT_WIDTH;
        let view = View::new(&self.model);
        let mut actions = Vec::new();
        let mut out = shortcuts(ui, &view, &mut actions);
        if stop {
            out.push(Message::StopBuild);
        }
        if self.fit && !building {
            self.fit = false;
            out.push(Message::Camera(workpiece_ui::CameraMove::Home));
            if std::mem::take(&mut self.perspective) {
                out.push(Message::Camera(workpiece_ui::CameraMove::ToggleProjection));
            }
            if let Some(back) = self.from.take() {
                out.push(Message::Camera(workpiece_ui::CameraMove::LookFrom(back)));
            }
        }
        let mut choose = None;

        egui::Panel::top("ribbon")
            .frame(
                egui::Frame::new()
                    .fill(theme::color::PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ui, |ui| {
                // (The bar, before the menu bar takes its row: the command
                // search goes at its right end, the menu bar keeps clear.)
                let bar = ui.max_rect();
                let menu_height = ui.spacing().interact_size.y + 4.0;
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.set_max_width(bar.width() - ui::command_search::WIDTH - 12.0);
                    ui.menu_button("File", |ui| {
                        let item = |label: &str, keys: &str| {
                            egui::Button::new(label.to_owned()).shortcut_text(keys.to_owned())
                        };
                        if ui.add(item("New", "Ctrl+N")).clicked() {
                            actions.push(FileAction::New);
                            ui.close();
                        }
                        if ui.add(item("Open…", "Ctrl+O")).clicked() {
                            self.file_dialog = Some(FileDialog::new(Purpose::Open, ""));
                            ui.close();
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        if ui
                            .add(item("Working folder…", ""))
                            .on_hover_text(
                                "Choose the folder to work in: parts are read and saved, and the materials and templates kept, relative to it",
                            )
                            .clicked()
                        {
                            self.file_dialog = Some(FileDialog::new(Purpose::WorkingFolder, ""));
                            ui.close();
                        }
                        // The files opened or saved last here, the latest
                        // first; one that is gone shows greyed.
                        let recent = &self.model.settings.recent;
                        ui.add_enabled_ui(!recent.is_empty(), |ui| {
                            ui.menu_button("Open recent", |ui| {
                                for path in recent {
                                    let there = workpiece_core::files::exists(path);
                                    let button = ui
                                        .add_enabled(there, egui::Button::new(path.as_str()))
                                        .on_disabled_hover_text("The file is not there any more");
                                    if button.clicked() {
                                        actions.push(FileAction::Open(path.clone()));
                                        ui.close();
                                    }
                                }
                            });
                        });
                        #[cfg(target_arch = "wasm32")]
                        web::file_menu(ui);
                        let open = view.document.is_some();
                        if ui.add_enabled(open, item("Save", "Ctrl+S")).clicked() {
                            actions.push(FileAction::Save);
                            ui.close();
                        }
                        if ui
                            .add_enabled(open, item("Save as…", "Ctrl+Shift+S"))
                            .clicked()
                        {
                            let name = view.document.as_ref().map_or("", |d| d.0.as_str());
                            self.file_dialog = Some(FileDialog::new(Purpose::SaveAs, name));
                            ui.close();
                        }
                        if ui.add_enabled(open, item("Export…", "")).clicked() {
                            let name = view.document.as_ref().map_or("part", |d| d.0.as_str());
                            let stem = name.rsplit_once('.').map_or(name, |n| n.0);
                            let dialog = FileDialog::new(Purpose::Export, &format!("{stem}.step"));
                            self.file_dialog = Some(dialog);
                            ui.close();
                        }
                        {
                            use ui::command_search::{FILM, FILM_HINT};
                            let films = cfg!(target_os = "linux");
                            let button = ui
                                .add_enabled(open && films, item(FILM, ""))
                                .on_hover_text(FILM_HINT)
                                .on_disabled_hover_text(if films { FILM_HINT } else { NO_FILMS });
                            if button.clicked() {
                                actions.push(FileAction::Film);
                                ui.close();
                            }
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            ui.separator();
                            agent::menu(ui, self.door.as_ref());
                        }
                        ui.separator();
                        if ui.add_enabled(open, item("Close", "Ctrl+W")).clicked() {
                            actions.push(FileAction::Close);
                            ui.close();
                        }
                    });
                    ui.separator();
                    ui::ribbon::history(ui, &view.ribbon, &mut out);
                    ui.separator();
                    #[cfg(target_arch = "wasm32")]
                    {
                        assistant::button(ui);
                        ui.separator();
                    }
                    // (In a narrow window the open parts and the focus
                    // scroll sideways where they are wider than it.)
                    let mut rest = |ui: &mut egui::Ui| {
                        document_tabs(ui, &view.tabs, &mut actions);
                        if view.document.is_some() {
                            focus_crumbs(ui, &view.timeline.focus, &mut out);
                        }
                    };
                    if compact {
                        egui::ScrollArea::horizontal()
                            .id_salt("open parts")
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| ui.horizontal(|ui| rest(ui)));
                    } else {
                        rest(ui);
                    }
                });
                // The command search, at the bar's right end (what is
                // left of the bar keeps clear of it).
                let searched = {
                    let width = ui::command_search::WIDTH;
                    let row = egui::Rect::from_min_max(
                        egui::pos2(bar.right() - width, bar.top()),
                        egui::pos2(bar.right(), bar.top() + menu_height),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(row)
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        |ui| {
                            ui::command_search::show(
                                ui,
                                &self.model,
                                view.document.is_some(),
                                &mut out,
                            )
                        },
                    )
                    .inner
                };
                {
                    use ui::command_search::FileCommand;
                    match searched {
                        Some(FileCommand::New) => actions.push(FileAction::New),
                        Some(FileCommand::Open) => actions.push(FileAction::Browse),
                        Some(FileCommand::Save) => actions.push(FileAction::Save),
                        Some(FileCommand::SaveAs) => actions.push(FileAction::SaveAsDialog),
                        Some(FileCommand::Export) => {
                            let name = view.document.as_ref().map_or("part", |d| d.0.as_str());
                            let stem = name.rsplit_once('.').map_or(name, |n| n.0);
                            let dialog = FileDialog::new(Purpose::Export, &format!("{stem}.step"));
                            self.file_dialog = Some(dialog);
                        }
                        Some(FileCommand::Film) => actions.push(FileAction::Film),
                        Some(FileCommand::Close) => actions.push(FileAction::Close),
                        None => {}
                    }
                }
                // A step that is a workbench of its own (a sketch) shows
                // its tools in place of the ribbon's. (In a narrow window
                // the tools are in the sheet below the view.)
                match &view.edit_dialog {
                    _ if compact => {}
                    Some(dialog) if dialog.placement != Placement::Popup => {
                        ui::edit_dialog::show_ribbon(ui, dialog, &mut out, &mut choose);
                    }
                    _ => ui::ribbon::show(ui, &view.ribbon, &mut out),
                }
            });
        if !compact {
            egui::Panel::left("timeline")
                .resizable(true)
                .default_size(300.0)
                .max_size(460.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::color::PANEL)
                        .inner_margin(egui::Margin::same(8)),
                )
                .show(ui, |ui| history(ui, &view, &mut out));
        }
        // (The assistant's panel, at the right, in a browser; in a narrow
        // window, in place of the sheet below the view.)
        #[cfg(target_arch = "wasm32")]
        assistant::show(
            ui,
            &mut self.model,
            &mut self.fit,
            compact.then_some(screen.height() * 0.5),
        );
        #[cfg(target_arch = "wasm32")]
        let sheet_shows = compact && !assistant::is_open();
        #[cfg(not(target_arch = "wasm32"))]
        let sheet_shows = compact;
        if sheet_shows {
            // A step that starts being edited shows its dialog (a sketch,
            // its tools); when it ends, the tools are back.
            let editing = view.edit_dialog.as_ref().map(|d| d.placement);
            if editing.is_some() != self.sheet.1 {
                self.sheet = match editing {
                    Some(Placement::Popup) => (Sheet::Edit, true),
                    Some(_) => (Sheet::Tools, true),
                    None => (Sheet::Tools, false),
                };
            }
            sheet(ui, screen, &mut self.sheet.0, &view, &mut out, &mut choose);
        }
        let area = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::color::CANVAS))
            .show(ui, |ui| {
                if view.document.is_none() {
                    #[cfg(target_arch = "wasm32")]
                    web::start_screen(ui);
                    #[cfg(not(target_arch = "wasm32"))]
                    ui.centered_and_justified(|ui| {
                        ui.weak("Make or open a part from the File menu")
                    });
                    return ui.max_rect();
                }
                // (A step edited on a sheet of its own shows that in
                // place of the model.)
                let board = view
                    .edit_dialog
                    .as_ref()
                    .and_then(|dialog| Some((dialog, dialog.board()?)));
                match (board, &view.picture) {
                    (Some((dialog, board)), _) => {
                        self.board.show(ui, &dialog.title, board, &mut out);
                        if let Some(kind) = self.board.export.take() {
                            let name = view.document.as_ref().map_or("part", |d| d.0.as_str());
                            let stem = name.rsplit_once('.').map_or(name, |n| n.0);
                            let name = format!("{stem}.{kind}");
                            self.file_dialog = Some(FileDialog::new(Purpose::Export, &name));
                        }
                    }
                    (None, Some(picture)) => {
                        let navigate = &mut self.viewport;
                        self.picture
                            .show(ui, picture, &view.viewport, navigate, &mut out);
                    }
                    (None, None) => {
                        self.viewport.show(ui, &view.viewport, &mut out);
                        // The files the edited step is written as, where
                        // it shows in the view (instructions played).
                        let exports = view.edit_dialog.as_ref().map(|d| d.exports());
                        if let Some(exports) = exports.filter(|e| !e.is_empty()) {
                            let rect = ui.max_rect();
                            let mut chosen = None;
                            egui::Area::new(egui::Id::new("step export"))
                                .order(egui::Order::Foreground)
                                .pivot(egui::Align2::RIGHT_BOTTOM)
                                .fixed_pos(rect.right_bottom() + egui::vec2(-12.0, -12.0))
                                .show(ui.ctx(), |ui| {
                                    ui.menu_button(
                                        egui::RichText::new("⎙ Export").size(12.0),
                                        |ui| {
                                            for export in exports {
                                                if ui.button(format!("{}…", export.label)).clicked()
                                                {
                                                    chosen = Some(export.extension);
                                                    ui.close();
                                                }
                                            }
                                        },
                                    )
                                    .response
                                    .on_hover_text("Write the step as a file");
                                });
                            if let Some(kind) = chosen {
                                let name = view.document.as_ref().map_or("part", |d| d.0.as_str());
                                let stem = name.rsplit_once('.').map_or(name, |n| n.0);
                                let name = format!("{stem}.{kind}");
                                self.file_dialog = Some(FileDialog::new(Purpose::Export, &name));
                            }
                        }
                    }
                }
                ui.max_rect()
            })
            .inner;
        // (What of the view is on the window: a ribbon wider than the
        // window makes the view wider too, past its right edge — the
        // dialogs stand inside the window all the same.)
        let area = area.intersect(ui.ctx().content_rect());
        // The step's fields that stand in the scene, where they stand.
        if let Some(dialog) = &view.edit_dialog
            && dialog.board().is_none()
            && view.picture.is_none()
        {
            ui::edit_dialog::pinned(ui.ctx(), area, &view.viewport.camera, dialog, &mut out);
        }
        if let Some(dialog) = &view.edit_dialog
            && dialog.placement == Placement::Popup
            && !compact
        {
            ui::edit_dialog::show(ui.ctx(), area, dialog, &mut out, &mut choose);
        }
        // What is selected in a step whose tools are the ribbon (a
        // sketch, also one drawn on a sheet): its panel at the side.
        if let Some(dialog) = &view.edit_dialog
            && dialog.placement != Placement::Popup
            && !compact
        {
            ui::edit_dialog::inspector(ui.ctx(), area, dialog, &mut out, &mut choose);
        }
        // How zebra stripes show, while they do.
        if view.picture.is_none() && !compact {
            ui::viewport::zebra_panel(ui.ctx(), area, &view.viewport, &mut out);
        }
        // Parts dragged, to keep there or put back; what a step that
        // plays in the view says.
        if view.picture.is_none() {
            ui::viewport::move_panel(ui.ctx(), area, &view.viewport, &mut out);
            ui::viewport::caption(ui.ctx(), area, &view.viewport);
        }
        // The panels over the view: the materials, the parameters.
        if let Some(materials) = &view.materials {
            self.materials.show(ui.ctx(), materials, &mut out);
        }
        if let Some(properties) = &view.properties {
            self.properties.show(ui.ctx(), properties, &mut out);
        }
        // A camera view that is edited is as the view is, once it
        // rests.
        let camera = view.viewport.camera;
        if !view.viewport.takes_view
            || view.viewport.animating
            || ui.input(|i| i.pointer.any_down())
        {
            self.rested = None;
        } else {
            let now = web_time::Instant::now();
            let since = match self.rested {
                Some((was, since)) if was == camera => since,
                _ => now,
            };
            self.rested = Some((camera, since));
            let wait = std::time::Duration::from_millis(350);
            if now.duration_since(since) >= wait {
                out.push(Message::TakeView);
                self.rested = None;
            } else {
                ui.ctx().request_repaint_after(wait);
            }
        }
        if view.table_shows
            && let Some(table) = &view.table
        {
            let mut open = true;
            egui::Window::new("Parameters")
                .open(&mut open)
                .collapsible(false)
                .default_pos(egui::pos2(340.0, 150.0))
                .default_size(egui::vec2(420.0, 300.0))
                .show(ui.ctx(), |ui| ui::table::show(ui, table, &mut out));
            if !open {
                out.push(Message::ShowPanel(None));
            }
        }
        // The picture that is edited: saving it asks for a file.
        if view.picture.is_none() {
            self.picture.rest();
        }
        if std::mem::take(&mut self.picture.ask_file) {
            let name = view.document.as_ref().map_or("part", |d| d.0.as_str());
            let stem = name.rsplit_once('.').map_or(name, |n| n.0);
            let id = view.picture.as_ref().map_or("render", |p| p.id.as_str());
            let name = format!("{stem}-{id}.png");
            self.file_dialog = Some(FileDialog::new(Purpose::Export, &name));
        }
        if let Some(error) = self.picture.error.take() {
            self.error = Some(error);
        }
        // While the camera is on its way to a new view, time moves it.
        if view.viewport.animating {
            out.push(Message::Tick(ui.input(|i| i.stable_dt).min(0.1)));
            ui.ctx().request_repaint();
        }
        if let Some(menu) = &view.context_menu {
            context_menu(ui.ctx(), area, menu, &mut out);
        }
        if let Some(field) = choose {
            self.file_dialog = Some(FileDialog::new(Purpose::Field(field), ""));
        }
        #[cfg(target_os = "linux")]
        if let Some(path) = self.model.active_part.clone() {
            let saved =
                self.model.saved.contains_key(&path) && self.model.unsaved(&path).is_empty();
            let part = self.model.workspace.parts.get(&path);
            let places = part.is_some_and(|part| {
                let mut placed = part.program.iter().filter_map(|op| op.placed());
                placed.any(|(file, _)| file.ends_with(".wpc"))
            });
            // (By its file's name alone: the folder it is in says nothing.)
            let name = path.rsplit('/').next().unwrap_or(&path);
            match self.film.show(ui.ctx(), name, saved, places) {
                Some(ui::film::Ask::Save) => actions.push(FileAction::Save),
                Some(ui::film::Ask::File) => {
                    let stem = name.rsplit_once('.').map_or(name, |n| n.0);
                    let name = format!("{stem}-tutorial.mp4");
                    self.file_dialog = Some(FileDialog::new(Purpose::Film, &name));
                }
                None => {}
            }
        }
        if let Some(dialog) = &mut self.file_dialog {
            // (The files of the parts open are not renamed or deleted
            // from under them.)
            dialog.open = self.model.workspace.parts.keys().cloned().collect();
        }
        let shown = self.file_dialog.as_mut().map(|dialog| {
            let result = dialog.show(ui.ctx(), &mut self.previews);
            (result, dialog.working.take(), dialog.purpose.clone())
        });
        if let Some((result, working, purpose)) = shown {
            if let Some(dir) = working {
                actions.push(FileAction::Work(dir));
            }
            if let Some(result) = result {
                self.file_dialog = None;
                match (result, purpose) {
                    (None, _) | (Some(_), Purpose::WorkingFolder) => {}
                    (Some(path), Purpose::Open) => actions.push(FileAction::Open(path)),
                    (Some(path), Purpose::SaveAs) => actions.push(FileAction::SaveAs(path)),
                    (Some(path), Purpose::Export) => actions.push(FileAction::Export(path)),
                    #[cfg(target_os = "linux")]
                    (Some(path), Purpose::Film) => actions.push(FileAction::WriteFilm(path)),
                    (Some(path), Purpose::Field(field)) => {
                        actions.push(FileAction::Choose(field, path));
                    }
                }
            }
        }
        if let Some(error) = self.error.clone() {
            egui::Window::new("Error")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
                .show(ui.ctx(), |ui| {
                    ui.colored_label(theme::color::ERROR, error);
                    if ui.button("OK").clicked() {
                        self.error = None;
                    }
                });
        }

        if let Some(said) = self.said.clone() {
            egui::Window::new("Opened")
                .collapsible(false)
                .resizable(false)
                .default_width(460.0)
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
                .show(ui.ctx(), |ui| {
                    ui.label(said);
                    if ui.button("OK").clicked() {
                        self.said = None;
                    }
                });
        }

        for message in out {
            self.apply(message);
        }
        for action in actions {
            if let Err(e) = self.file(action) {
                self.error = Some(format!("{e:#}"));
            }
        }
        // The library of materials is kept in its file as it changes.
        if self.model.workspace.library != self.library {
            self.library = self.model.workspace.library.clone();
            if let Err(e) = files::save_library(&self.library) {
                self.error = Some(format!("{e:#}"));
            }
        }
        // So are the sheet templates and the properties parts have.
        if self.model.workspace.shared != self.kept.0 {
            self.kept.0 = self.model.workspace.shared.clone();
            if let Err(e) = files::save_shared(&self.kept.0) {
                self.error = Some(format!("{e:#}"));
            }
        }
        if self.model.workspace.schema != self.kept.1 {
            self.kept.1 = self.model.workspace.schema.clone();
            if let Err(e) = files::save_schema(&self.kept.1) {
                self.error = Some(format!("{e:#}"));
            }
        }
        // And the user's settings.
        if self.model.settings != self.settings {
            self.settings = self.model.settings.clone();
            if let Err(e) = files::save_settings(&self.settings) {
                self.error = Some(format!("{e:#}"));
            }
        }
        // Closing the window with work not saved asks first.
        if ui.ctx().input(|i| i.viewport().close_requested()) && !self.quitting {
            let unsaved = self.model.unsaved_all();
            if !unsaved.is_empty() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.asking.is_none() {
                    self.asking = Some(Asking {
                        then: Then::Quit,
                        unsaved,
                    });
                }
            }
        }
        self.ask(ui.ctx());
        if self.quitting {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        #[cfg(target_arch = "wasm32")]
        web::set_unsaved(!self.model.unsaved_all().is_empty());
        let title = match View::new(&self.model).document {
            Some((path, true)) => format!("{path} • — Workpiece"),
            Some((path, false)) => format!("{path} — Workpiece"),
            None => "Workpiece".to_owned(),
        };
        if title != self.title {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

/// The menu at the pointer, open while the right (or middle) button that
/// dragged it open is held: groups of items, apart, the one under the
/// pointer lit. Letting go over an item chooses it; anywhere else, the
/// menu just closes.
fn context_menu(
    ctx: &egui::Context,
    area: egui::Rect,
    menu: &workpiece_ui::view::ContextMenu,
    out: &mut Vec<Message>,
) {
    const ROW: f32 = 28.0;
    const WIDTH: f32 = 210.0;
    const GAP: f32 = 7.0;
    let [x, y] = menu.position;
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    // How it was opened: by a button held (0); by a finger held, which is
    // still down (1); by a finger that has lifted since without choosing
    // — it stays for a tap to choose from (2).
    let by = ui::viewport::touch_menu();
    let phase: u8 = ctx.data(|d| d.get_temp(by)).unwrap_or(0);
    let (finger_down, tapped) =
        ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_released()));
    let held = match phase {
        0 => ctx.input(|i| i.pointer.secondary_down() || i.pointer.middle_down()),
        1 => finger_down,
        _ => !tapped,
    };
    let rows: usize = menu.groups.iter().map(Vec::len).sum();
    let gaps = menu.groups.len().saturating_sub(1) as f32 * GAP;
    let height = (rows.max(1) as f32) * ROW + gaps + 8.0;
    // Beside where the drag started, so that nothing is under the
    // pointer until it is moved there.
    let mut min = area.min + egui::vec2(x + 14.0, y + 10.0);
    min.x = min.x.min(area.right() - WIDTH - 4.0);
    min.y = min.y.min(area.bottom() - height - 4.0);
    let frame = egui::Rect::from_min_size(min, egui::vec2(WIDTH, height));
    let mut chosen = None;
    egui::Area::new(egui::Id::new("context-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(min)
        // (Waiting for a tap, it takes the tap: what is behind it does
        // not.)
        .interactable(phase == 2)
        .show(ctx, |ui| {
            let sense = if phase == 2 {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            ui.allocate_rect(frame, sense);
            let painter = ui.painter();
            let color = theme::color::PANEL;
            painter.rect_filled(frame.expand(1.0), 9.0, theme::color::BORDER);
            painter.rect_filled(frame, 8.0, color);
            let font = egui::FontId::proportional(13.0);
            if menu.groups.is_empty() {
                painter.text(
                    frame.left_center() + egui::vec2(12.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "Nothing fits the selection",
                    font.clone(),
                    theme::color::TEXT_WEAK,
                );
            }
            let mut top = frame.top() + 4.0;
            for (g, group) in menu.groups.iter().enumerate() {
                if g > 0 {
                    let y = top + GAP / 2.0;
                    painter.line_segment(
                        [
                            egui::pos2(frame.left() + 8.0, y),
                            egui::pos2(frame.right() - 8.0, y),
                        ],
                        egui::Stroke::new(1.0, theme::color::BORDER),
                    );
                    top += GAP;
                }
                for item in group {
                    let row = egui::Rect::from_min_size(
                        egui::pos2(frame.left() + 4.0, top),
                        egui::vec2(WIDTH - 8.0, ROW),
                    );
                    top += ROW;
                    let lit = item.enabled && pointer.is_some_and(|p| row.contains(p));
                    let (ink, weak) = if lit {
                        painter.rect_filled(row, 6.0, theme::color::ACCENT);
                        (egui::Color32::WHITE, egui::Color32::WHITE)
                    } else if item.enabled {
                        (theme::color::TEXT, theme::color::TEXT_WEAK)
                    } else {
                        let faint = theme::color::TEXT_WEAK.gamma_multiply(0.5);
                        (faint, faint)
                    };
                    if lit {
                        chosen = Some(item.button.click());
                    }
                    let icon = egui::Rect::from_center_size(
                        row.left_center() + egui::vec2(16.0, 0.0),
                        egui::vec2(16.0, 16.0),
                    );
                    icons::widget(icons::image(item.icon), 16.0, ink).paint_at(ui, icon);
                    painter.text(
                        row.left_center() + egui::vec2(32.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        &item.button.label,
                        font.clone(),
                        ink,
                    );
                    if let Some(hotkey) = item.button.hotkey {
                        painter.text(
                            row.right_center() - egui::vec2(8.0, 0.0),
                            egui::Align2::RIGHT_CENTER,
                            hotkey.to_string(),
                            egui::FontId::proportional(11.5),
                            weak,
                        );
                    }
                }
            }
        });
    if held {
        ctx.request_repaint();
    } else if phase == 1 && chosen.is_none() {
        // A finger lifted where it was held: the menu stays for a tap.
        ctx.data_mut(|d| d.insert_temp(by, 2u8));
    } else {
        // Let go: over an item, that is the choice.
        out.extend(chosen);
        out.push(Message::ContextMenu(None));
        ctx.data_mut(|d| d.insert_temp(by, 0u8));
    }
}

/// The steps above and what the part holds below them: the panel at the
/// left of a wide window, a tab of the sheet below the view in a narrow
/// one.
fn history(ui: &mut egui::Ui, view: &View, out: &mut Vec<Message>) {
    let height = ui.available_height();
    let section = |ui: &mut egui::Ui, share: f32, show: &mut dyn FnMut(&mut egui::Ui)| {
        let size = egui::vec2(ui.available_width(), height * share);
        ui.allocate_ui(size, |ui| {
            ui.set_min_height(size.y);
            show(ui);
        });
    };
    section(ui, 0.56, &mut |ui| {
        ui::timeline::show(ui, &view.timeline, out)
    });
    ui.separator();
    ui::overview::show(ui, &view.overview, out);
}

/// The sheet below the view in a narrow window (a phone held upright):
/// tabs for the tools, the history and the dialog of the step that is
/// edited, and under them the one that `tab` says. It has the lower part
/// of `screen`; the line between it and the view is dragged to give
/// either more room.
fn sheet(
    ui: &mut egui::Ui,
    screen: egui::Rect,
    tab: &mut Sheet,
    view: &View,
    out: &mut Vec<Message>,
    choose: &mut Option<Vec<usize>>,
) {
    use theme::color;
    egui::Panel::bottom("sheet")
        .resizable(true)
        .default_size(screen.height() * 0.46)
        .min_size(150.0)
        .max_size(screen.height() * 0.72)
        .frame(
            egui::Frame::new()
                .fill(color::PANEL)
                .inner_margin(egui::Margin::symmetric(8, 6)),
        )
        .show(ui, |ui| {
            // (As high as it was made, whatever it holds.)
            ui.set_min_height(ui.available_height());
            // (Buttons and rows a finger can hit.)
            ui.spacing_mut().interact_size.y = 30.0;
            let editing = view.edit_dialog.is_some();
            ui.columns(3, |columns| {
                let tabs = [
                    (Sheet::Tools, "Tools", true),
                    (Sheet::History, "History", true),
                    (Sheet::Edit, "Edit", editing),
                ];
                for (column, (which, name, there)) in columns.iter_mut().zip(tabs) {
                    let on = *tab == which;
                    let ink = match (on, there) {
                        (true, _) => egui::Color32::WHITE,
                        (false, true) => color::TEXT,
                        (false, false) => color::TEXT_WEAK,
                    };
                    let fill = if on { color::ACCENT } else { color::CANVAS };
                    let button = egui::Button::new(egui::RichText::new(name).size(13.5).color(ink))
                        .fill(fill)
                        .min_size(egui::vec2(column.available_width(), 32.0));
                    if column.add(button).clicked() {
                        *tab = which;
                    }
                }
            });
            ui.add_space(4.0);
            match (*tab, &view.edit_dialog) {
                // A step that is a workbench of its own (a sketch) shows
                // its tools in place of the ribbon's, as in a wide window.
                (Sheet::Tools, Some(dialog)) if dialog.placement != Placement::Popup => {
                    ui::edit_dialog::show_ribbon(ui, dialog, out, choose);
                }
                (Sheet::Tools, _) => ui::ribbon::show_stacked(ui, &view.ribbon, out),
                (Sheet::History, _) => history(ui, view, out),
                (Sheet::Edit, Some(dialog)) if dialog.placement == Placement::Popup => {
                    let room = (ui.available_height() - 96.0).max(80.0);
                    ui::edit_dialog::body(ui, dialog, room, out, choose);
                }
                (Sheet::Edit, Some(dialog)) => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if !ui::edit_dialog::inspector_body(ui, dialog, out, choose) {
                                ui.weak("Pick something in the sketch to change it here.");
                            }
                        });
                }
                (Sheet::Edit, None) => {
                    ui.add_space(8.0);
                    ui.weak(
                        "Nothing is being edited. Pick a tool, or tap a step in the history twice.",
                    );
                }
            }
        });
}

/// The parts opened, as tabs in the top bar: the one worked on stands
/// out, one not saved has a dot. A click turns to a tab; its ×, or a
/// middle click, closes it (asking first, if that loses work).
fn document_tabs(
    ui: &mut egui::Ui,
    tabs: &[workpiece_ui::view::DocumentTab],
    actions: &mut Vec<FileAction>,
) {
    use theme::color;
    for tab in tabs {
        let (fill, stroke, text) = if tab.active {
            (color::PANEL, color::BORDER, color::TEXT)
        } else {
            (
                egui::Color32::TRANSPARENT,
                egui::Color32::TRANSPARENT,
                color::TEXT_WEAK,
            )
        };
        let frame = egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, stroke))
            .corner_radius(theme::RADIUS)
            .inner_margin(egui::Margin::symmetric(6, 1));
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let name = if tab.dirty {
                format!("{} •", tab.path)
            } else {
                tab.path.clone()
            };
            let label =
                ui.add(egui::Button::new(egui::RichText::new(name).color(text)).frame(false));
            ui::marks::note(ui, label.rect, || {
                ui::marks::Mark::Document(tab.path.clone())
            });
            let close = ui
                .add(
                    egui::Button::new(egui::RichText::new("×").color(color::TEXT_WEAK))
                        .frame(false),
                )
                .on_hover_text(format!("Close {}", tab.path));
            if close.clicked() || label.middle_clicked() {
                actions.push(FileAction::CloseTab(tab.path.clone()));
            } else if label.clicked() && !tab.active {
                actions.push(FileAction::Open(tab.path.clone()));
            }
        });
    }
}

/// Where in the open part the work is, after its name in the top bar:
/// each placed part focused into, the innermost in the accent; a click
/// leads back out to it (the first `›`, to the part itself).
fn focus_crumbs(ui: &mut egui::Ui, focus: &[String], out: &mut Vec<Message>) {
    if focus.is_empty() {
        return;
    }
    let back = ui
        .add(egui::Button::new(egui::RichText::new("›").weak()).frame(false))
        .on_hover_text("Back to the whole part");
    if back.clicked() {
        out.push(Message::Focus(Vec::new()));
    }
    for n in 1..=focus.len() {
        if n > 1 {
            ui.weak("›");
        }
        let current = n == focus.len();
        let text = egui::RichText::new(&focus[n - 1]);
        let text = if current {
            text.color(theme::color::ACCENT)
        } else {
            text
        };
        if ui.add(egui::Button::new(text).frame(false)).clicked() && !current {
            out.push(Message::Focus(focus[..n].to_vec()));
        }
    }
}

/// What a build is at, with a bar for how far: the part (the one that
/// told last of those building side by side), its step, and a Stop.
fn building_status(ui: &mut egui::Ui, activity: &[workpiece_core::Activity], stop: &mut bool) {
    /// The width of what it says: the box keeps its size while the
    /// names of the steps change (a longer one is cut short).
    const WIDTH: f32 = 300.0;
    let weak = |text: String| egui::RichText::new(text).color(theme::color::TEXT_WEAK);
    ui.horizontal(|ui| {
        ui.spinner();
        ui.vertical(|ui| {
            ui.set_width(WIDTH);
            let (text, share) = match activity.last() {
                None => ("Building…".to_owned(), None),
                Some(at) => {
                    let part = std::path::Path::new(&at.part)
                        .file_name()
                        .map_or_else(|| at.part.clone(), |n| n.to_string_lossy().into_owned());
                    let besides = match activity.len() - 1 {
                        0 => String::new(),
                        1 => " (and 1 more part)".to_owned(),
                        n => format!(" (and {n} more parts)"),
                    };
                    let share = (at.done as f32 / at.of.max(1) as f32).clamp(0.0, 1.0);
                    (
                        format!(
                            "Building {part}: {} ({} of {}){besides}",
                            at.step,
                            at.done + 1,
                            at.of
                        ),
                        Some(share),
                    )
                }
            };
            ui.add(egui::Label::new(weak(text.clone())).truncate())
                .on_hover_text(text);
            ui.add(
                egui::ProgressBar::new(share.unwrap_or(0.0))
                    .desired_width(WIDTH)
                    .desired_height(6.0)
                    .fill(theme::color::ACCENT),
            );
        });
        *stop = ui
            .small_button("Stop")
            .on_hover_text("Stop this build; the part stays as it was shown")
            .clicked();
    });
}

/// The messages and file actions of key presses.
fn shortcuts(ui: &mut egui::Ui, view: &View, actions: &mut Vec<FileAction>) -> Vec<Message> {
    use egui::{Key, Modifiers};
    let mut browse = false;
    let mut save_as = false;
    // While a field has the keyboard, plain keys are typed into it.
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    // While something is moved from the keyboard, all keys are for that.
    if view.viewport.transforming && !typing {
        return ui.input_mut(transform_keys);
    }
    let mut hotkeys = view.hotkeys();
    // Shift+R before R: a press with more modifiers also matches fewer.
    hotkeys.sort_by_key(|(key, _)| std::cmp::Reverse(u8::from(key.ctrl) + u8::from(key.shift)));
    let out = ui.input_mut(|i| {
        let mut out = Vec::new();
        if !typing && i.consume_key(Modifiers::NONE, Key::Tab) {
            out.push(Message::Pointer(workpiece_ui::Pointer::Cycle));
        }
        // Escape backs out of the innermost thing first.
        let picking = view
            .edit_dialog
            .as_ref()
            .is_some_and(|d| d.picking.is_some());
        let selected = view.edit_dialog.is_none() && !view.viewport.selected.is_empty();
        if view.context_menu.is_some() && i.consume_key(Modifiers::NONE, Key::Escape) {
            out.push(Message::ContextMenu(None));
        } else if let Some(entry) = &view.viewport.entry
            && i.consume_key(Modifiers::NONE, Key::Escape)
        {
            // A value being typed in the scene is dropped.
            out.push(entry.cancel.clone());
        } else if picking && i.consume_key(Modifiers::NONE, Key::Escape) {
            out.push(Message::Pick(None));
        } else if selected && !typing && i.consume_key(Modifiers::NONE, Key::Escape) {
            out.push(Message::ClearSelection);
        }
        save_as = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
        if i.consume_key(Modifiers::COMMAND, Key::Y) {
            out.push(Message::Redo);
        }
        if i.consume_key(Modifiers::COMMAND, Key::N) {
            actions.push(FileAction::New);
        }
        if i.consume_key(Modifiers::COMMAND, Key::S) {
            actions.push(FileAction::Save);
        }
        if i.consume_key(Modifiers::COMMAND, Key::W) {
            actions.push(FileAction::Close);
        }
        browse = i.consume_key(Modifiers::COMMAND, Key::O);
        if let Some(table) = &view.table {
            if ui::pressed(i, ui::table::ADD_VARIANT) {
                out.push(ui::table::with_variant(table));
            } else if ui::pressed(i, ui::table::ADD_PARAMETER) {
                out.push(ui::table::with_parameter(table));
            }
        }
        for (hotkey, press) in &hotkeys {
            if (typing && !hotkey.ctrl) || !ui::pressed(i, *hotkey) {
                continue;
            }
            out.extend(view.press(press));
        }
        out
    });
    if browse {
        actions.push(FileAction::Browse);
    }
    if save_as && view.document.is_some() {
        actions.push(FileAction::SaveAsDialog);
    }
    out
}

/// What the keys pressed say of what is moved, turned or scaled from the
/// keyboard. All of them are taken: none does anything else meanwhile.
fn transform_keys(i: &mut egui::InputState) -> Vec<Message> {
    use egui::{Event, Key};
    use workpiece_ui::Transform;
    use workpiece_ui::handles::Axis;
    use workpiece_ui::handles::GizmoKind;
    let mut out = Vec::new();
    i.events.retain(|event| {
        let said = match event {
            Event::Text(text) => {
                let far = text
                    .chars()
                    .filter(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ','));
                out.extend(far.map(Transform::Type));
                return false;
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.alt => {
                let bind = |axis| match modifiers.shift {
                    true => Transform::Across(axis),
                    false => Transform::Along(axis),
                };
                match key {
                    Key::X => Some(bind(Axis::X)),
                    Key::Y => Some(bind(Axis::Y)),
                    Key::Z => Some(bind(Axis::Z)),
                    Key::G => Some(Transform::Begin(GizmoKind::Move)),
                    Key::R => Some(Transform::Begin(GizmoKind::Rotate)),
                    Key::S => Some(Transform::Begin(GizmoKind::Scale)),
                    Key::Backspace => Some(Transform::Erase),
                    Key::Enter => Some(Transform::Confirm),
                    Key::Escape => Some(Transform::Cancel),
                    _ => None,
                }
            }
            Event::Key { .. } => None,
            _ => return true,
        };
        out.extend(said);
        false
    });
    out.into_iter().map(Message::Transform).collect()
}

/// The dimensions of the sketches of the part being worked on, as a
/// drawing writes them: of each sketch its name and its dimensions.
fn sketch_dimensions(model: &workpiece_ui::Model) -> Vec<(String, Vec<String>)> {
    let Some(part) = model
        .focused_part()
        .and_then(|p| model.workspace.part(&p).ok())
    else {
        return Vec::new();
    };
    let sketches = part
        .program
        .iter()
        .filter_map(|op| op.downcast_ref::<workpiece_ops_sketch::Sketch>());
    sketches
        .map(|s| (s.id.clone(), s.args.dimensions()))
        .collect()
}

/// The name of the file at `path`, without what it ends in.
fn stem_of(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map_or_else(|| "part".to_owned(), |n| n.to_string_lossy().into_owned())
}

/// The sheet the edited step shows in place of the model, written as
/// the file `path` is by its extension, if the step writes such files.
fn board_export(model: &Model, path: &str) -> Option<anyhow::Result<Vec<u8>>> {
    let view = workpiece_ui::view::View::new(model);
    let exports = view.edit_dialog.as_ref()?.exports();
    let lower = path.to_lowercase();
    let export = exports
        .iter()
        .find(|e| lower.ends_with(&format!(".{}", e.extension)))?;
    Some((export.write)())
}

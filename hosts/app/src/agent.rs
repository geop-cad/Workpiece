//! The door for agents, on the desktop: the running application is a
//! Model Context Protocol server. An agent (Claude Code, Claude Desktop,
//! Codex, Cursor, ...) sees the part that is open and what the window
//! shows, and what it changes shows in the window as it is made.
//!
//! The application listens on this machine alone (`127.0.0.1`, the port
//! [`PORT`] or `WORKPIECE_MCP_PORT`; `WORKPIECE_MCP_PORT=off`: not at
//! all) and answers the protocol's messages posted to it over HTTP, one a
//! request. An agent's program that speaks HTTP is given the address
//! (`http://127.0.0.1:47821/mcp`); one that starts a program and talks to
//! it over standard input and output is given `workpiece mcp`, which
//! starts the application if it does not run and hands the messages on.
//!
//! Requests that come from a web page are turned away (a browser says
//! where a request is from, an agent's program does not), so no page the
//! user visits can reach in.
//!
//! The requests are answered on the interface's thread, between two
//! frames: the tools read and change the model as the user's own actions
//! do. Scripts run beside it, in a Python the machine has (the authoring
//! layer `workpiece` comes with the application).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};
use workpiece_part::Part;
use workpiece_ui::{Message, View};

use crate::{App, files};

/// The port the application listens on where nothing else is said.
pub const PORT: u16 = 47821;

/// The protocol's revisions spoken; the newest first.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// How much of a script's output goes back: the end of it, where the
/// verdict is.
const OUTPUT_LIMIT: usize = 20_000;

/// How much of the part's file goes back at once.
const FILE_LIMIT: usize = 60_000;

const INSTRUCTIONS: &str = "\
This is the Workpiece CAD application running on the user's screen: what you do shows in the \
user's window as you do it, and the user can undo each change. Lengths are millimetres.

A part is a list of steps (sketches, extrudes, holes, fillets, placed parts, ...) and its outputs, made of \
the part whole after the steps (drawings, renderings, assembly instructions: added anywhere, they go \
there). Two ways to build:
- Step by step, with nothing but this application: `kinds` says how steps are said, `add` adds steps, \
`edit` changes one, `delete` removes one, `inspect` says what was built (volumes, and what the faces \
and edges are called, to refer to them), `look` is a picture from any side. For changes to what is \
open and for parts of a handful of steps.
- As a Python script (`run`), for whole products: loops, parameters, standard parts, drawings and \
assembly instructions. Needs a Python on this machine; `help` is its documentation, `examples` its \
worked examples. A script ends with `part.verify(\"name.wpc\", render=True)`.
Start with `part` (what is open). Look after every change that matters, fix what is reported wrong \
before calling a design done, and say plainly what was not checked.";

/// How steps are said: what `kinds` answers without a kind.
const STEPS: &str = r#"Steps are added with `add`, as a list. Each is one of two things.

A sketch (flat curves on a plane):
  {"sketch": {"id": "base", "plane": "XY",
              "points": {"a": [0, 0], "b": [60, 0], "c": [60, 40], "d": [0, 40], "m": [20, 20]},
              "lines": {"ab": ["a", "b"], "bc": ["b", "c"], "cd": ["c", "d"], "da": ["d", "a"]},
              "circles": {"hole": {"center": "m", "radius": 4}}}}
  plane: "XY", "YZ" or "ZX" of the origin, a datum {"Datum": name}, or a flat face
  {"Topology": "body/end"} (what faces are called: `inspect`). Points are in the plane's own
  millimetres. Closed outlines are profiles; a circle inside an outline is a hole in it.

Any other step:
  {"op": "Extrude", "id": "body", "args": {"sketch": {"Profile": "base"}, "distance": 10}}
  {"op": "Extrude", "id": "pocket", "args": {"sketch": {"Profile": "s2"}, "combine": "Cut", "extent": "ThroughAll"}}
  "op" is a kind of step, "id" the step's name (every step its own), "args" its arguments; those not
  said are as by default. kinds(kind="Fillet") shows a kind's arguments with their defaults.
  Arguments that refer to the model do so by name: a sketch's outline {"Profile": sketch}, a face
  or an edge {"Topology": name} (names: `inspect` with a body).

A drawing, a rendering or assembly instructions is an output: it is made of the part as all of its steps
leave it and goes among the outputs, whatever comes after it in `add`.

After `add`, read what the answer says went wrong, `look`, and `inspect` for volumes and names.
The kinds of steps:
"#;

/// One message of the protocol, and where its answer goes (`None`: it
/// asks for none).
struct Ask {
    message: Value,
    answer: Sender<Option<Value>>,
}

/// The door: the requests that came in, and those whose answer waits for
/// something (a build, a picture of the window, a script).
pub struct Door {
    asks: Receiver<Ask>,
    waiting: Vec<Waiting>,
    /// The port listened on.
    pub port: u16,
}

/// A tool's call whose answer is not there yet.
struct Waiting {
    answer: Sender<Option<Value>>,
    id: Value,
    /// What is said so far.
    text: String,
    /// Whether what is said is of something that went wrong.
    wrong: bool,
    stage: Stage,
    since: Instant,
    /// The frames it has waited at this stage.
    frames: u32,
}

/// What a call waits for.
enum Stage {
    /// The build of what it changed, then (`shot`) a picture of the
    /// window.
    Settle { shot: bool },
    /// The picture of the window that was asked for.
    Shot,
    /// A program run beside the interface, and what is done with what
    /// it made.
    Job { done: Receiver<Ran>, then: After },
}

/// What is done once a program has run.
enum After {
    /// What it printed is the answer.
    Say,
    /// A script: the part it built is shown.
    Show {
        folder: PathBuf,
        before: BTreeMap<PathBuf, std::time::SystemTime>,
        show: Option<String>,
        script: String,
        name: String,
    },
}

/// What came of a program that ran.
struct Ran {
    /// Its exit code (`None`: it was stopped, or did not start).
    code: Option<i32>,
    output: String,
    seconds: f32,
    /// Why it did not run, if it did not.
    failed: Option<String>,
}

/// What a tool answers: at once, or once something is there.
enum Outcome {
    Now(Result<String, String>),
    Later(String, Stage),
}

impl Door {
    /// Opens the door: listens for agents on this machine. `None` where
    /// it is switched off, or the port is taken (by another window of the
    /// application: the first one has the door).
    pub fn open(ctx: &egui::Context) -> Option<Self> {
        let port = match std::env::var("WORKPIECE_MCP_PORT") {
            Ok(said) if said.eq_ignore_ascii_case("off") || said == "0" => return None,
            Ok(said) => said.trim().parse().ok()?,
            Err(_) => PORT,
        };
        let listener = std::net::TcpListener::bind(("127.0.0.1", port)).ok()?;
        let (asks_in, asks) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("agents".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (asks_in, ctx) = (asks_in.clone(), ctx.clone());
                    let _ = std::thread::Builder::new()
                        .name("agent".into())
                        .spawn(move || {
                            let _ = connection(stream, &asks_in, &ctx);
                        });
                }
            })
            .ok()?;
        Some(Self {
            asks,
            waiting: Vec::new(),
            port,
        })
    }
}

/// The File menu's entry for agents: how one is connected to this
/// window, each way with its line to copy.
pub fn menu(ui: &mut egui::Ui, door: Option<&Door>) {
    ui.menu_button("Connect an agent", |ui| {
        let Some(door) = door else {
            ui.label("This window does not listen for agents: another Workpiece window does,\nor WORKPIECE_MCP_PORT=off says not to.");
            return;
        };
        let address = format!("http://127.0.0.1:{}/mcp", door.port);
        // (This program itself is what an agent starts: `mcp` makes it
        // the go-between to this window.)
        let program = std::env::current_exe()
            .map_or_else(|_| "workpiece".to_owned(), |p| p.to_string_lossy().into_owned());
        let ways = [
            (
                "Copy for Claude Code",
                format!("claude mcp add --scope user workpiece -- \"{program}\" mcp"),
            ),
            (
                "Copy for Codex",
                format!("codex mcp add workpiece -- \"{program}\" mcp"),
            ),
            (
                "Copy for Claude Desktop, Cursor and others (their settings file)",
                json!({"mcpServers": {"workpiece": {"command": program, "args": ["mcp"]}}}).to_string(),
            ),
            ("Copy the address, for agents that speak HTTP", address.clone()),
        ];
        ui.label("An agent connected here sees the open part and what this window shows,\nand what it builds shows here.");
        ui.separator();
        for (what, line) in ways {
            if ui.button(what).on_hover_text(&line).clicked() {
                ui.ctx().copy_text(line);
                ui.close();
            }
        }
    });
}

/// Reads one HTTP request and answers it: the protocol's message in its
/// body goes to the interface, the answer comes back from there.
fn connection(
    mut stream: std::net::TcpStream,
    asks: &Sender<Ask>,
    ctx: &egui::Context,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if buffer.len() > 64 * 1024 {
            return respond(&mut stream, "431 Request Header Fields Too Large", None);
        }
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let method = lines
        .next()
        .and_then(|l| l.split(' ').next())
        .unwrap_or_default()
        .to_owned();
    let headers: BTreeMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    // A browser says where a request is from; no page may reach in.
    let host = headers.get("host").map_or("", String::as_str);
    let local = ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .any(|name| host == *name || host.starts_with(&format!("{name}:")));
    if headers.contains_key("origin") || !local {
        return respond(&mut stream, "403 Forbidden", None);
    }
    if method != "POST" {
        // (No stream of the server's own messages: it sends none.)
        return respond(&mut stream, "405 Method Not Allowed", None);
    }
    let length: usize = headers
        .get("content-length")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    if length > 32 * 1024 * 1024 {
        return respond(&mut stream, "413 Payload Too Large", None);
    }
    let mut body = buffer[head_end + 4..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let Ok(message) = serde_json::from_slice::<Value>(&body) else {
        let error = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}});
        return respond(&mut stream, "400 Bad Request", Some(&error));
    };
    let many = message.is_array();
    let messages = match message {
        Value::Array(all) => all,
        one => vec![one],
    };
    let mut answers = Vec::new();
    for message in messages {
        // (What asks for no answer is not the interface's to hear.)
        if message.get("id").is_none() || message.get("method").is_none() {
            continue;
        }
        let id = message["id"].clone();
        let (answer, answered) = mpsc::channel();
        let gone = || json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "the application was closed"}});
        if asks.send(Ask { message, answer }).is_err() {
            answers.push(gone());
            continue;
        }
        ctx.request_repaint();
        match answered.recv() {
            Ok(Some(answer)) => answers.push(answer),
            Ok(None) => {}
            Err(_) => answers.push(gone()),
        }
    }
    if answers.is_empty() {
        return respond(&mut stream, "202 Accepted", None);
    }
    let body = if many {
        Value::Array(answers)
    } else {
        answers.swap_remove(0)
    };
    respond(&mut stream, "200 OK", Some(&body))
}

/// Writes an HTTP answer.
fn respond(
    stream: &mut std::net::TcpStream,
    status: &str,
    body: Option<&Value>,
) -> std::io::Result<()> {
    let body = body.map(Value::to_string).unwrap_or_default();
    let kind = if body.is_empty() {
        String::new()
    } else {
        "Content-Type: application/json\r\n".to_owned()
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\n{kind}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

/// An argument of a tool: its name, its JSON Schema type (empty: any
/// JSON), what it is, and whether it must be said.
struct Arg {
    name: &'static str,
    kind: &'static str,
    what: &'static str,
    required: bool,
}

/// An argument that may be left out.
const fn arg(name: &'static str, kind: &'static str, what: &'static str) -> Arg {
    Arg {
        name,
        kind,
        what,
        required: false,
    }
}

/// An argument that must be said.
const fn needs(name: &'static str, kind: &'static str, what: &'static str) -> Arg {
    Arg {
        name,
        kind,
        what,
        required: true,
    }
}

/// A tool: what the protocol lists of it and the work it does, in one
/// place, so that what is listed is what runs. `tools/list` is made of
/// [`TOOLS`], `tools/call` finds the tool there, turns away arguments it
/// does not list, and the work reads its arguments through [`Args`],
/// which knows only those it lists.
struct Tool {
    name: &'static str,
    does: &'static str,
    args: &'static [Arg],
    work: fn(&mut App, &Args) -> Outcome,
}

/// The arguments a tool was called with, as its [`Tool::args`] say them.
struct Args<'a> {
    tool: &'static Tool,
    given: &'a Value,
}

impl Args<'_> {
    /// The value said for `name` (`Null` if none was). Reading one the
    /// tool does not list is the mistake this is for: a test fails on it.
    fn get(&self, name: &str) -> &Value {
        debug_assert!(
            self.tool.args.iter().any(|a| a.name == name),
            "the tool {} reads the argument {name:?}, which it does not list",
            self.tool.name
        );
        &self.given[name]
    }

    /// A string said for `name`, if one that is not empty was.
    fn text(&self, name: &str) -> Option<String> {
        self.get(name)
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    /// What is wrong with the arguments as said: names the tool does not
    /// take, and ones it must have that are not there.
    fn wrong(&self) -> Option<String> {
        let tool = self.tool;
        let unknown: Vec<&str> = self
            .given
            .as_object()
            .map(|given| {
                given
                    .keys()
                    .map(String::as_str)
                    .filter(|k| !tool.args.iter().any(|a| a.name == *k))
                    .collect()
            })
            .unwrap_or_default();
        let missing: Vec<&str> = tool
            .args
            .iter()
            .filter(|a| a.required)
            .filter(|a| matches!(&self.given[a.name], Value::Null) || self.given[a.name] == "")
            .map(|a| a.name)
            .collect();
        if unknown.is_empty() && missing.is_empty() {
            return None;
        }
        let mut said = String::new();
        if !unknown.is_empty() {
            said += &format!("{} has no argument {}. ", tool.name, unknown.join(", "));
        }
        if !missing.is_empty() {
            said += &format!("{} needs {}. ", tool.name, missing.join(", "));
        }
        let all: Vec<&str> = tool.args.iter().map(|a| a.name).collect();
        let all = if all.is_empty() {
            "none".to_owned()
        } else {
            all.join(", ")
        };
        Some(format!("{said}Its arguments: {all}"))
    }
}

/// A tool's answer as it is said at once.
fn now(said: anyhow::Result<String>) -> Outcome {
    Outcome::Now(said.map_err(|e| format!("{e:#}")))
}

/// A change's answer: once the window has settled (with a picture of it
/// if `shot`), or what went wrong, at once.
fn settled(done: anyhow::Result<String>, shot: bool) -> Outcome {
    match done {
        Ok(said) => Outcome::Later(said, Stage::Settle { shot }),
        Err(e) => Outcome::Now(Err(format!("{e:#}"))),
    }
}

/// The tools, in the order they are listed.
const TOOLS: &[Tool] = &[
    Tool {
        name: "part",
        does: "What is open in the Workpiece window: the part's file, its steps in order (with what went wrong), \
               its bodies, and whether it has changes not saved. With `script`: the Python script it was made of. With `pointer`: \
               that piece of the part's file (JSON).",
        args: &[
            arg(
                "script",
                "boolean",
                "The script the part was made of, if a script made it.",
            ),
            arg(
                "pointer",
                "string",
                "A JSON pointer into the part's file: /program is its steps, /program/0 the first; /outputs its outputs (drawings, renderings, instructions).",
            ),
        ],
        work: |app, a| {
            now(app.part_said(
                a.get("script").as_bool().unwrap_or(false),
                a.get("pointer").as_str(),
            ))
        },
    },
    Tool {
        name: "look",
        does: "A picture of the Workpiece window as the user sees it. With `view`, the model is turned first to be seen \
               from that side and fitted to the window (the user sees it turn).",
        args: &[
            arg(
                "view",
                "string",
                "iso, front, back, left, right, top or bottom.",
            ),
            arg(
                "from",
                "array",
                "Or the direction to look from, as [x, y, z] (z is up).",
            ),
        ],
        work: |app, a| {
            settled(
                app.turn(a.text("view").as_deref(), a.get("from"))
                    .map(|()| String::new()),
                true,
            )
        },
    },
    Tool {
        name: "inspect",
        does: "What the open part builds to: each step's result, the bodies with their volumes, mass and extent, lint, \
               and with `body` that body's faces and edges by name (where each is, its normal, area or length): the names steps \
               refer to faces and edges by.",
        args: &[arg(
            "body",
            "string",
            "A body's name: its faces and edges are listed.",
        )],
        work: |app, a| match app.copy_for_command() {
            Ok((copy, remove)) => {
                let body = a.text("body");
                job(move || {
                    let said = inspected(&copy, body.as_deref());
                    for file in remove {
                        let _ = std::fs::remove_file(file);
                    }
                    said
                })
            }
            Err(e) => Outcome::Now(Err(format!("{e:#}"))),
        },
    },
    Tool {
        name: "kinds",
        does: "How steps are said, and the kinds of steps there are. With `kind`: that kind's arguments with their defaults.",
        args: &[arg(
            "kind",
            "string",
            "A kind of step: Extrude, Revolve, Fillet, Chamfer, Hole, Pattern, Mirror, ...",
        )],
        work: |_, a| now(kinds_said(a.text("kind").as_deref())),
    },
    Tool {
        name: "add",
        does: "Adds steps at the end of the open part (see `kinds` for how they are said). The window shows the part rebuilt; \
               the user can undo it as one change. Answers with what went wrong, the steps, and a picture of the window.",
        args: &[needs(
            "steps",
            "array",
            "The steps, in order: {\"sketch\": {...}} or {\"op\": kind, \"id\": name, \"args\": {...}}.",
        )],
        work: |app, a| settled(app.add(a.get("steps")), true),
    },
    Tool {
        name: "edit",
        does: "Changes a step of the open part: `args` are laid over the step's arguments (those not said stay). Or, with \
               `pointer` and `value`, sets one value of the part's file. The window shows the part rebuilt; the user can undo it.",
        args: &[
            arg("step", "string", "The step's name."),
            arg(
                "args",
                "object",
                "The arguments that change, as `kinds` shows them: {\"distance\": 25}.",
            ),
            arg(
                "pointer",
                "string",
                "Or: where in the part's file, as a JSON pointer (see `part` with `pointer`).",
            ),
            arg(
                "value",
                "",
                "What stands at `pointer` from now on (any JSON).",
            ),
        ],
        work: |app, a| {
            let done = match a.text("step") {
                Some(step) => app.edit_step(&step, a.get("args")),
                None => app.edit(
                    a.get("pointer").as_str().unwrap_or_default(),
                    a.get("value"),
                ),
            };
            settled(done, false)
        },
    },
    Tool {
        name: "delete",
        does: "Removes a step from the open part (steps that build on it fail until they are changed too).",
        args: &[needs("step", "string", "The step's name.")],
        work: |app, a| settled(app.delete(&a.text("step").unwrap_or_default()), false),
    },
    Tool {
        name: "undo",
        does: "Takes back the last change to what is open (the agent's or the user's).",
        args: &[],
        work: |app, _| {
            settled(
                app.model.update(Message::Undo).map(|()| "undone".into()),
                false,
            )
        },
    },
    Tool {
        name: "open",
        does: "Opens a .wpc file in the window; one that is open already is read again from its file. A part of another CAD \
               program (SolidWorks, Fusion, NX, Creo, ...) opens as a new part. Without `path`: a new, empty part.",
        args: &[arg(
            "path",
            "string",
            "The file: in the work folder, or with its folder.",
        )],
        work: |app, a| {
            let done = match a.text("path") {
                Some(path) => app.show_file(&path, None),
                None => app.new_part(),
            };
            settled(done, false)
        },
    },
    Tool {
        name: "save",
        does: "Writes the open part to its file; with `path`, to that file (a part that has none yet needs it).",
        args: &[arg(
            "path",
            "string",
            "The file to write: name.wpc in the work folder, or with its folder.",
        )],
        work: |app, a| now(app.save_open(a.text("path").as_deref())),
    },
    Tool {
        name: "export",
        does: "Writes the bodies the window shows as a file for other programs, its kind by the name's ending: STEP \
               (.step) or IGES (.igs), which keep the faces as they are, or a mesh of triangles (.stl, .3mf, .obj, .ply, \
               .off, .glb, .gltf, .amf, .wrl, .x3d, .dae, .usda).",
        args: &[needs(
            "to",
            "string",
            "The file to write, in the work folder or with its folder: name.stl, name.step, ...",
        )],
        work: |app, a| now(app.export(&a.text("to").unwrap_or_default())),
    },
    Tool {
        name: "run",
        does: "Runs a Python script (needs a Python on this machine) and shows the part it builds in the window, as one \
               change the user can undo. For whole products; see `help` and `examples`. A script imports `workpiece`, builds \
               parts and ends with `part.verify('name.wpc', render=True)`. Answers with what the script printed, the files it \
               wrote, and a picture of the window. Say `code` to write and run; `file` alone runs a script that is there.",
        args: &[
            arg(
                "code",
                "string",
                "The script's whole text. Written to `file` (design.py if not said), replacing what was there.",
            ),
            arg(
                "file",
                "string",
                "The script's name in the work folder, ending in .py.",
            ),
            arg(
                "show",
                "string",
                "Which of the .wpc files it builds to show (if not said: the one it wrote last).",
            ),
            arg("timeout", "number", "Seconds it may run (600 if not said)."),
        ],
        work: |app, a| match app.run(
            a.text("code"),
            a.text("file"),
            a.text("show"),
            a.get("timeout").as_f64(),
        ) {
            Ok(later) => later,
            Err(e) => Outcome::Now(Err(format!("{e:#}"))),
        },
    },
    Tool {
        name: "help",
        does: "The documentation of the Python layer scripts are written with. Without `topic`: the list of topics; read \
               `quick-reference` and `how-to-work` before the first script.",
        args: &[arg(
            "topic",
            "string",
            "A topic from the list, or the start of one.",
        )],
        work: |_, a| now(help(a.text("topic").as_deref())),
    },
    Tool {
        name: "examples",
        does: "The worked examples (Python scripts: parts and whole products). Without arguments: the list. With \
               `name`: that example's files. With `name` and `file`: the file's text. Needs a Python on this machine.",
        args: &[
            arg("name", "string", "An example's name from the list."),
            arg(
                "file",
                "string",
                "One of that example's files, for its text.",
            ),
        ],
        work: |app, a| match (a.text("name"), a.text("file")) {
            (Some(name), Some(file)) => now(example_file(&name, &file)),
            (name, _) => {
                let mut command = vec![
                    "-m".to_owned(),
                    "workpiece.tools".to_owned(),
                    "examples".to_owned(),
                ];
                command.extend(name);
                app.python(command, 60.0, After::Say)
            }
        },
    },
];

/// The tools, as the protocol lists them: made of [`TOOLS`].
fn tools() -> Value {
    TOOLS
        .iter()
        .map(|tool| {
            let properties: serde_json::Map<String, Value> = tool
                .args
                .iter()
                .map(|a| {
                    let mut said = json!({"description": a.what});
                    if !a.kind.is_empty() {
                        said["type"] = json!(a.kind);
                    }
                    (a.name.to_owned(), said)
                })
                .collect();
            let required: Vec<&str> = tool.args.iter().filter(|a| a.required).map(|a| a.name).collect();
            json!({"name": tool.name, "description": tool.does,
                   "inputSchema": {"type": "object", "properties": properties, "required": required}})
        })
        .collect()
}

impl App {
    /// Answers what agents asked since the last frame, and what waited
    /// for this one.
    pub(crate) fn agents(&mut self, ctx: &egui::Context) {
        let Some(mut door) = self.door.take() else {
            return;
        };
        while let Ok(ask) = door.asks.try_recv() {
            self.asked(&mut door, ask);
        }
        let waiting = std::mem::take(&mut door.waiting);
        door.waiting = waiting
            .into_iter()
            .filter_map(|w| self.waited(w, ctx))
            .collect();
        if !door.waiting.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        self.door = Some(door);
    }

    /// Answers one message, or keeps it until its answer is there.
    fn asked(&mut self, door: &mut Door, ask: Ask) {
        let id = ask.message["id"].clone();
        let method = ask.message["method"].as_str().unwrap_or_default();
        let params = &ask.message["params"];
        let result = match method {
            "initialize" => {
                let asked = params["protocolVersion"].as_str().unwrap_or_default();
                let version = if PROTOCOLS.contains(&asked) {
                    asked
                } else {
                    PROTOCOLS[0]
                };
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "workpiece-app", "title": "Workpiece CAD (the open window)",
                                   "version": env!("CARGO_PKG_VERSION")},
                    "instructions": format!("{INSTRUCTIONS}\nThe work folder is {}.", work_folder(&self.model).display()),
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "prompts/list" => Ok(json!({"prompts": []})),
            "resources/list" => Ok(json!({"resources": []})),
            "resources/templates/list" => Ok(json!({"resourceTemplates": []})),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default();
                match TOOLS.iter().find(|t| t.name == name) {
                    None => Err((-32602, format!("unknown tool {name:?}"))),
                    Some(tool) => {
                        let args = Args {
                            tool,
                            given: &params["arguments"],
                        };
                        let outcome = match args.wrong() {
                            Some(wrong) => Outcome::Now(Err(wrong)),
                            None => (tool.work)(self, &args),
                        };
                        match outcome {
                            Outcome::Now(said) => Ok(content(
                                said.as_deref().unwrap_or_else(|e| e),
                                said.is_err(),
                                None,
                            )),
                            Outcome::Later(text, stage) => {
                                door.waiting.push(Waiting {
                                    answer: ask.answer,
                                    id,
                                    text,
                                    wrong: false,
                                    stage,
                                    since: Instant::now(),
                                    frames: 0,
                                });
                                return;
                            }
                        }
                    }
                }
            }
            other => Err((-32601, format!("method not found: {other}"))),
        };
        let answer = match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
            }
        };
        let _ = ask.answer.send(Some(answer));
    }

    /// Looks at a call that waits: answers it if what it waited for is
    /// there, else hands it back.
    fn waited(&mut self, mut w: Waiting, ctx: &egui::Context) -> Option<Waiting> {
        w.frames += 1;
        match &w.stage {
            Stage::Settle { shot } => {
                let shot = *shot;
                // (A change starts its build with the frame after it.)
                // (And a view that was asked for is flown to: the picture
                // is of where it lands.)
                let building = self.model.is_building()
                    || w.frames < 3
                    || self.fit
                    || self.model.viewport.transition.is_some();
                if building && w.since.elapsed() < Duration::from_secs(900) {
                    return Some(w);
                }
                if building {
                    push(&mut w.text, "(it is still building)");
                }
                if let Some(error) = self.model.error() {
                    push(&mut w.text, &format!("the window shows an error: {error}"));
                    w.wrong = true;
                }
                if !shot {
                    push(&mut w.text, &self.summary());
                    reply(&w, None);
                    return None;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                w.stage = Stage::Shot;
                w.since = Instant::now();
                w.frames = 0;
                Some(w)
            }
            Stage::Shot => {
                let image = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                match image {
                    Some(image) => {
                        push(&mut w.text, &self.summary());
                        reply(&w, picture(&image).as_deref());
                        None
                    }
                    None if w.since.elapsed() > Duration::from_secs(10) => {
                        push(
                            &mut w.text,
                            "(the window gave no picture: is it minimised?)",
                        );
                        push(&mut w.text, &self.summary());
                        reply(&w, None);
                        None
                    }
                    None => Some(w),
                }
            }
            Stage::Job { done, .. } => {
                let ran = match done.try_recv() {
                    Ok(ran) => ran,
                    Err(mpsc::TryRecvError::Empty) => return Some(w),
                    Err(mpsc::TryRecvError::Disconnected) => Ran {
                        code: None,
                        output: String::new(),
                        seconds: 0.0,
                        failed: Some("the program's thread ended without an answer".into()),
                    },
                };
                let Stage::Job { then, .. } = std::mem::replace(&mut w.stage, Stage::Shot) else {
                    return None;
                };
                if let Some(why) = &ran.failed {
                    push(&mut w.text, why);
                    w.wrong = true;
                    reply(&w, None);
                    return None;
                }
                match then {
                    After::Say => {
                        w.wrong = ran.code != Some(0);
                        push(&mut w.text, ran.output.trim_end());
                        reply(&w, None);
                        None
                    }
                    After::Show {
                        folder,
                        before,
                        show,
                        script,
                        name,
                    } => {
                        w.wrong = ran.code != Some(0);
                        let head = match ran.code {
                            Some(0) => format!("{name} ran in {:.1} s", ran.seconds),
                            Some(code) => format!(
                                "{name} ran in {:.1} s and ended with an error (exit code {code})",
                                ran.seconds
                            ),
                            None => format!("{name} took too long and was stopped"),
                        };
                        push(&mut w.text, &head);
                        let output = ran.output.trim_end();
                        push(
                            &mut w.text,
                            if output.is_empty() {
                                "(it printed nothing)"
                            } else {
                                output
                            },
                        );
                        let after = stamps(&folder);
                        let mut written: Vec<(&PathBuf, &std::time::SystemTime)> = after
                            .iter()
                            .filter(|(path, stamp)| before.get(*path) != Some(*stamp))
                            .collect();
                        written.sort_by_key(|(_, stamp)| **stamp);
                        if !written.is_empty() {
                            let names: Vec<String> = written
                                .iter()
                                .map(|(p, _)| format!("  {}", shown(p, &folder)))
                                .collect();
                            push(&mut w.text, &format!("written:\n{}", names.join("\n")));
                        }
                        let built = show.map(|s| folder.join(s)).or_else(|| {
                            written
                                .iter()
                                .rev()
                                .map(|(p, _)| (*p).clone())
                                .find(|p| p.extension().is_some_and(|e| e == "wpc"))
                        });
                        let Some(built) = built else {
                            push(
                                &mut w.text,
                                "It wrote no .wpc file, so the window shows what it showed before.",
                            );
                            reply(&w, None);
                            return None;
                        };
                        match self.show_file(&built.to_string_lossy(), Some(script)) {
                            Ok(said) => push(&mut w.text, &said),
                            Err(e) => {
                                push(
                                    &mut w.text,
                                    &format!(
                                        "{} could not be shown: {e:#}",
                                        shown(&built, &folder)
                                    ),
                                );
                                w.wrong = true;
                                reply(&w, None);
                                return None;
                            }
                        }
                        w.stage = Stage::Settle { shot: true };
                        w.since = Instant::now();
                        w.frames = 0;
                        Some(w)
                    }
                }
            }
        }
    }

    /// What is open, in a few lines.
    fn summary(&self) -> String {
        let view = View::new(&self.model);
        let Some((path, dirty)) = &view.document else {
            return "Nothing is open in the window.".into();
        };
        let mut lines = vec![format!(
            "open: {path}{} (work folder {})",
            if *dirty {
                ", with changes not saved"
            } else {
                ""
            },
            work_folder(&self.model).display()
        )];
        if self.model.is_building() {
            lines.push("it is building".into());
        }
        let outputs = view.timeline.steps.iter().filter(|s| s.output).count();
        lines.push(format!("steps ({}):", view.timeline.steps.len() - outputs));
        for step in view.timeline.steps.iter().take(200) {
            if step.output && step.index == 0 {
                lines.push(format!(
                    "outputs ({outputs}; of the part whole, after its steps: drawings, renderings, instructions):"
                ));
            }
            let mut line = format!("  {}. {}", step.index, step.title);
            if !step.description.is_empty() {
                line += &format!(" — {}", step.description);
            }
            if let Some((placed, _)) = &step.placed {
                line += &format!(" [places {placed}]");
            }
            for warning in &step.warnings {
                line += &format!("\n     warning: {warning}");
            }
            lines.push(line);
        }
        let names = |items: &[workpiece_ui::view::Item]| {
            items
                .iter()
                .map(|i| i.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        };
        if !view.overview.bodies.is_empty() {
            lines.push(format!("bodies: {}", names(&view.overview.bodies)));
        }
        if !view.overview.measured.is_empty() {
            lines.push(format!(
                "selected: {} thing(s)",
                view.overview.measured.len()
            ));
        }
        if let Some(error) = self.model.error() {
            lines.push(format!("error: {error}"));
        }
        if self.model.active_part().is_some_and(|p| p.script.is_some()) {
            lines.push("It was made of a script: part(script=true) says it.".into());
        }
        lines.join("\n")
    }

    /// The `part` tool: the summary, the script, or a piece of the file.
    fn part_said(&self, script: bool, pointer: Option<&str>) -> anyhow::Result<String> {
        let Some(part) = self.model.active_part() else {
            return Ok(self.summary());
        };
        if script {
            return Ok(part.script.clone().unwrap_or_else(|| {
                "This part was not made of a script (or has been changed by hand since): `part` with `pointer` reads its file."
                    .into()
            }));
        }
        let Some(pointer) = pointer else {
            return Ok(self.summary());
        };
        let mut part = part.clone();
        // (Without the picture lists show and what the solver starts
        // from: nothing an agent reads or sets.)
        part.preview = Default::default();
        part.cache = Default::default();
        let whole = serde_json::to_value(&part)?;
        let pointer = if pointer == "/" { "" } else { pointer };
        let at = whole.pointer(pointer).ok_or_else(|| {
            anyhow::anyhow!(
                "the part's file has nothing at {pointer:?}; at its top are: {}",
                keys(&whole)
            )
        })?;
        let said = serde_json::to_string_pretty(at)?;
        if said.len() > FILE_LIMIT {
            let end = (0..=FILE_LIMIT)
                .rev()
                .find(|&n| said.is_char_boundary(n))
                .unwrap_or(0);
            return Ok(format!(
                "{}\n... ({} characters more: say a pointer further in; here are: {})",
                &said[..end],
                said.len() - end,
                keys(at)
            ));
        }
        Ok(said)
    }

    /// The `edit` tool: one value of the open part's file becomes
    /// another, as one change.
    fn edit(&mut self, pointer: &str, value: &Value) -> anyhow::Result<String> {
        let part = self
            .model
            .active_part()
            .ok_or_else(|| anyhow::anyhow!("nothing is open in the window"))?;
        anyhow::ensure!(
            pointer.starts_with('/'),
            "say where as a JSON pointer, like /program/1/Extrude/args/distance (see `part` with `pointer`)"
        );
        let mut whole = serde_json::to_value(part)?;
        let was = match whole.pointer_mut(pointer) {
            Some(at) => std::mem::replace(at, value.clone()),
            None => {
                // (A key an object does not have yet, or the end of a list.)
                let (parent, key) = pointer.rsplit_once('/').unwrap_or(("", pointer));
                let key = key.replace("~1", "/").replace("~0", "~");
                match whole.pointer_mut(parent) {
                    Some(Value::Object(map)) => {
                        map.insert(key, value.clone());
                    }
                    Some(Value::Array(list)) if key == "-" => list.push(value.clone()),
                    _ => anyhow::bail!(
                        "the part's file has nothing at {pointer:?} (see `part` with `pointer`)"
                    ),
                }
                Value::Null
            }
        };
        let changed = Part::from_text(&whole.to_string())
            .map_err(|e| anyhow::anyhow!("with that value the part's file does not read: {e:#}"))?;
        self.model.update(Message::ReplacePart {
            part: Box::new(changed),
            placed: BTreeMap::new(),
        })?;
        let brief = |v: &Value| {
            let said = v.to_string();
            if said.len() > 80 {
                format!("{}…", said.chars().take(80).collect::<String>())
            } else {
                said
            }
        };
        Ok(format!("{pointer}: {} -> {}", brief(&was), brief(value)))
    }

    /// Shows the part file at `path` in the window: read (again) from
    /// its file with what it places. `script`: the script that made it,
    /// kept in it.
    fn show_file(&mut self, path: &str, script: Option<String>) -> anyhow::Result<String> {
        anyhow::ensure!(!path.is_empty(), "say which file");
        let full = work_folder(&self.model).join(path);
        anyhow::ensure!(full.is_file(), "there is no file {}", full.display());
        let full = full.canonicalize()?;
        let folder = full.parent().map(Path::to_path_buf).unwrap_or_default();
        let here = std::env::current_dir()
            .ok()
            .and_then(|d| d.canonicalize().ok());
        if here.as_deref() != Some(folder.as_path()) {
            // (The application works in one folder at a time.)
            let unsaved = self.model.unsaved_all();
            anyhow::ensure!(
                unsaved.is_empty(),
                "the window has changes not saved ({}) in another folder than {}: ask the user to save or discard them first",
                unsaved.join(", "),
                folder.display()
            );
            while self.model.active_part.is_some() {
                self.model.update(Message::Close)?;
            }
        }
        let path = self.enter_folder_of(&full.to_string_lossy())?;
        #[cfg(feature = "foreign")]
        if crate::foreign::is_foreign(&path) {
            self.reading = Some(crate::foreign::Reading::start(
                &path,
                &self.model.workspace,
            )?);
            return Ok(format!(
                "{path} is being read: it shows as a new part once it is (see `part`; `look` shows what is said of it)"
            ));
        }
        let mut parts = workpiece_part::file_set::read(&path, &|_| false)?;
        if let Some(script) = script
            && let Some(part) = parts.get_mut(&path)
        {
            part.script = Some(script);
        }
        let again = self.model.workspace.parts.contains_key(&path);
        if again {
            // (Read again: what a script wrote takes the place of what
            // was open, as one change.)
            let part = parts
                .remove(&path)
                .ok_or_else(|| anyhow::anyhow!("{path} was not read"))?;
            if self.model.active_part.as_deref() != Some(path.as_str()) {
                self.model.update(Message::Open(path.clone()))?;
            }
            self.model.update(Message::ReplacePart {
                part: Box::new(part),
                placed: parts,
            })?;
            self.model.update(Message::Saved(path.clone()))?;
        } else {
            self.model.update(Message::Load {
                parts,
                open: Some(path.clone()),
            })?;
            self.fit = true;
        }
        Ok(format!(
            "the window shows {path}{}",
            if again {
                " (read again from its file)"
            } else {
                ""
            }
        ))
    }

    /// The `save` tool.
    fn save_open(&mut self, to: Option<&str>) -> anyhow::Result<String> {
        let path = self
            .model
            .active_part
            .clone()
            .ok_or_else(|| anyhow::anyhow!("nothing is open in the window"))?;
        if let Some(to) = to {
            anyhow::ensure!(
                to.ends_with(".wpc"),
                "a part's file ends in .wpc, not {to:?}"
            );
            let full = work_folder(&self.model).join(to);
            if let Some(folder) = full.parent() {
                std::fs::create_dir_all(folder)?;
            }
            // (The application works in the folder of what is open.)
            let here = std::env::current_dir().ok();
            let name = match (full.parent(), full.file_name()) {
                (Some(folder), Some(name)) if here.as_deref() != Some(folder) => {
                    anyhow::ensure!(
                        self.model.workspace.parts.len() <= 1,
                        "other parts are open in {}: save beside them, as {:?}",
                        here.unwrap_or_default().display(),
                        name
                    );
                    std::env::set_current_dir(folder)?;
                    name.to_string_lossy().into_owned()
                }
                _ => to.to_owned(),
            };
            self.file(crate::FileAction::SaveAs(name.clone()))?;
            return Ok(format!(
                "saved as {name} in {}",
                work_folder(&self.model).display()
            ));
        }
        anyhow::ensure!(
            self.model.saved.contains_key(&path),
            "{path} has no file yet: say `path` (name.wpc) to give it one"
        );
        self.save_all(&path, false)?;
        Ok(format!(
            "saved {path} in {}",
            work_folder(&self.model).display()
        ))
    }

    /// The `export` tool.
    fn export(&mut self, to: &str) -> anyhow::Result<String> {
        let lower = to.to_lowercase();
        let known = [".step", ".stp", ".igs", ".iges"]
            .iter()
            .chain(&workpiece_rasterize::mesh_files::ENDINGS)
            .any(|ending| lower.ends_with(ending));
        anyhow::ensure!(
            known,
            "say the file to write, its kind by its ending: .step, .igs, {}",
            workpiece_rasterize::mesh_files::ENDINGS.join(", ")
        );
        let full = work_folder(&self.model).join(to);
        if let Some(folder) = full.parent() {
            std::fs::create_dir_all(folder)?;
        }
        self.file(crate::FileAction::Export(
            full.to_string_lossy().into_owned(),
        ))?;
        let size = std::fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
        Ok(format!("wrote {} ({size} bytes)", full.display()))
    }

    /// A new, empty part in the window.
    fn new_part(&mut self) -> anyhow::Result<String> {
        let name = files::untitled(&self.model.workspace, "");
        self.model.update(Message::New(name.clone()))?;
        self.fit = true;
        Ok(format!(
            "the window shows a new, empty part ({name}, not saved yet)"
        ))
    }

    /// Turns the view for `look`: to a side by name, or to be seen from
    /// a direction.
    fn turn(&mut self, view: Option<&str>, from: &Value) -> anyhow::Result<()> {
        let direction = match (view, from.as_array()) {
            (None, None) => return Ok(()),
            (_, Some(xyz)) => {
                let xyz: Vec<f32> = xyz
                    .iter()
                    .filter_map(Value::as_f64)
                    .map(|v| v as f32)
                    .collect();
                anyhow::ensure!(
                    xyz.len() == 3 && xyz.iter().any(|v| v.abs() > 1e-6),
                    "`from` is a direction [x, y, z]"
                );
                [xyz[0], xyz[1], xyz[2]]
            }
            (Some(view), None) => match view.to_lowercase().as_str() {
                "iso" | "home" => {
                    self.from = None;
                    self.fit = true;
                    return Ok(());
                }
                // (As the cube in the window's corner names the sides.)
                "front" => [1.0, 0.0, 0.0],
                "back" => [-1.0, 0.0, 0.0],
                "right" => [0.0, 1.0, 0.0],
                "left" => [0.0, -1.0, 0.0],
                "top" => [0.0, 0.0, 1.0],
                "bottom" => [0.0, 0.0, -1.0],
                other => anyhow::bail!(
                    "there is no view {other:?}: iso, front, back, left, right, top or bottom"
                ),
            },
        };
        // (Fitted to the window and seen from there, once what is
        // building is built: as a part opened with `--from` is.)
        self.from = Some(direction);
        self.fit = true;
        Ok(())
    }

    /// The `add` tool: steps, said as a recipe says them, at the end of
    /// the open part.
    fn add(&mut self, steps: &Value) -> anyhow::Result<String> {
        let path = self.model.active_part.clone().ok_or_else(|| {
            anyhow::anyhow!("nothing is open in the window: `open` without a path makes a new part")
        })?;
        let part = self
            .model
            .active_part()
            .ok_or_else(|| anyhow::anyhow!("nothing is open in the window"))?;
        // (A list, or one step by itself; a list said as text, as some
        // agents' programs hand it on.)
        let parsed;
        let steps = match steps {
            Value::String(text) => {
                parsed = serde_json::from_str::<Value>(text)
                    .map_err(|e| anyhow::anyhow!("`steps` is a list of steps (JSON): {e}"))?;
                &parsed
            }
            other => other,
        };
        let steps = match steps {
            Value::Array(_) => steps.clone(),
            Value::Object(_) => json!([steps]),
            _ => anyhow::bail!("`steps` is a list of steps: see `kinds`"),
        };
        let count = steps.as_array().map_or(0, Vec::len);
        anyhow::ensure!(count > 0, "`steps` is empty");
        let was_empty = part.program.is_empty();
        let extended = workpiece_make::extended(part, &steps, &path)?;
        // (The steps new to the part: outputs among them go to its
        // outputs, the others to the end of its program.)
        let names: Vec<String> = extended
            .steps()
            .filter(|op| part.operation(op.id()).is_none())
            .map(|op| match op.output() {
                true => format!("{} (an output)", op.id()),
                false => op.id().to_owned(),
            })
            .collect();
        self.model.update(Message::ReplacePart {
            part: Box::new(extended),
            placed: BTreeMap::new(),
        })?;
        if was_empty {
            self.fit = true;
        }
        Ok(format!("added {}", names.join(", ")))
    }

    /// The `delete` tool: a step out of the open part.
    fn delete(&mut self, step: &str) -> anyhow::Result<String> {
        let mut whole = self.part_value()?;
        let mut found = false;
        for list in ["program", "outputs"] {
            if let Some(steps) = whole[list].as_array_mut() {
                let before = steps.len();
                steps.retain(|op| step_id(op) != Some(step));
                found |= steps.len() < before;
            }
        }
        anyhow::ensure!(found, "there is no step {step:?} (see `part`)");
        self.replace_with(&whole)?;
        Ok(format!("deleted {step}"))
    }

    /// The `edit` tool by a step's name: `args` laid over its arguments.
    fn edit_step(&mut self, step: &str, args: &Value) -> anyhow::Result<String> {
        anyhow::ensure!(
            args.is_object(),
            "say `args`: the arguments that change, like {{\"distance\": 25}}"
        );
        let mut whole = self.part_value()?;
        let (program, outputs) = match whole.as_object_mut() {
            Some(whole) => {
                let mut lists = whole
                    .iter_mut()
                    .filter(|(key, _)| *key == "program" || *key == "outputs");
                (lists.next().map(|l| l.1), lists.next().map(|l| l.1))
            }
            None => (None, None),
        };
        let op = program
            .into_iter()
            .chain(outputs)
            .filter_map(Value::as_array_mut)
            .flatten()
            .find(|op| step_id(op) == Some(step))
            .ok_or_else(|| anyhow::anyhow!("there is no step {step:?} (see `part`)"))?;
        let inner = op
            .as_object_mut()
            .and_then(|kinds| kinds.values_mut().next())
            .ok_or_else(|| anyhow::anyhow!("the step {step:?} has no arguments"))?;
        let known = inner["args"].clone();
        for key in args.as_object().into_iter().flatten().map(|(key, _)| key) {
            anyhow::ensure!(
                known.get(key).is_some(),
                "the step {step} has no argument {key:?}; it has: {}",
                keys(&known)
            );
        }
        overlay(&mut inner["args"], args);
        self.replace_with(&whole)?;
        Ok(format!("changed {step}: {args}"))
    }

    /// The open part as its file's JSON.
    fn part_value(&self) -> anyhow::Result<Value> {
        let part = self
            .model
            .active_part()
            .ok_or_else(|| anyhow::anyhow!("nothing is open in the window"))?;
        Ok(serde_json::to_value(part)?)
    }

    /// The open part becomes what `whole` says, as one change.
    fn replace_with(&mut self, whole: &Value) -> anyhow::Result<()> {
        let changed = Part::from_text(&whole.to_string())
            .map_err(|e| anyhow::anyhow!("with that the part's file does not read: {e:#}"))?;
        self.model.update(Message::ReplacePart {
            part: Box::new(changed),
            placed: BTreeMap::new(),
        })
    }

    /// The open part as a file a command can read: its own file if it
    /// is saved as it is, else a copy beside it (so that what it places
    /// is found), to be removed after.
    fn copy_for_command(&self) -> anyhow::Result<(PathBuf, Vec<PathBuf>)> {
        let path = self
            .model
            .active_part
            .clone()
            .ok_or_else(|| anyhow::anyhow!("nothing is open in the window"))?;
        let part = self
            .model
            .active_part()
            .ok_or_else(|| anyhow::anyhow!("nothing is open in the window"))?;
        let here = std::env::current_dir()?;
        let saved = self.model.saved.contains_key(&path) && here.join(&path).is_file();
        if saved && !self.model.is_dirty(&path) {
            return Ok((here.join(&path), Vec::new()));
        }
        let folder = if saved { here } else { std::env::temp_dir() };
        let copy = folder.join(format!(".workpiece-agent-{}.wpc", std::process::id()));
        std::fs::write(&copy, part.to_text()?)?;
        Ok((copy.clone(), vec![copy]))
    }

    /// The `run` tool: writes the script and starts it.
    fn run(
        &mut self,
        code: Option<String>,
        file: Option<String>,
        show: Option<String>,
        timeout: Option<f64>,
    ) -> anyhow::Result<Outcome> {
        anyhow::ensure!(
            code.is_some() || file.is_some(),
            "say `code` (the script's text) or `file` (a script that is in the work folder)"
        );
        let folder = work_folder(&self.model);
        std::fs::create_dir_all(&folder)?;
        let name = file.unwrap_or_else(|| "design.py".into());
        anyhow::ensure!(
            name.ends_with(".py"),
            "a script's name ends in .py, not {name:?}"
        );
        let full = folder.join(&name);
        let script = match code {
            Some(code) => {
                if let Some(parent) = full.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&full, &code)?;
                code
            }
            None => std::fs::read_to_string(&full).map_err(|_| {
                anyhow::anyhow!(
                    "there is no script {name:?} in {}: say its text as `code`",
                    folder.display()
                )
            })?,
        };
        let run_in = full
            .parent()
            .map_or_else(|| folder.clone(), Path::to_path_buf);
        let before = stamps(&run_in);
        let then = After::Show {
            folder: run_in.clone(),
            before,
            show,
            script,
            name,
        };
        Ok(start(
            vec![full.to_string_lossy().into_owned()],
            run_in,
            timeout.unwrap_or(600.0),
            then,
        ))
    }

    /// Runs Python with `args` in the work folder, for a tool whose
    /// answer is what it prints.
    fn python(&self, args: Vec<String>, seconds: f64, then: After) -> Outcome {
        let folder = work_folder(&self.model);
        let _ = std::fs::create_dir_all(&folder);
        start(args, folder, seconds, then)
    }
}

/// Starts Python beside the interface.
fn start(args: Vec<String>, folder: PathBuf, seconds: f64, then: After) -> Outcome {
    let (done_in, done) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("script".into())
        .spawn(move || {
            let _ = done_in.send(python(
                &args,
                &folder,
                Duration::from_secs_f64(seconds.clamp(1.0, 7200.0)),
            ));
        });
    match spawned {
        Ok(_) => Outcome::Later(String::new(), Stage::Job { done, then }),
        Err(e) => Outcome::Now(Err(format!("no thread to run it on: {e}"))),
    }
}

/// Where scripts run and what paths without a folder are in: the folder
/// the application works in if the open part's file is there, else
/// `workpiece-designs` in the user's home folder (the application may
/// have been started anywhere: from a menu, in a system folder).
fn work_folder(model: &workpiece_ui::Model) -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    if model.saved.keys().any(|path| here.join(path).is_file()) {
        return here;
    }
    home().map_or(here, |home| home.join("workpiece-designs"))
}

/// The user's home folder.
fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// The Python package `workpiece` (the authoring layer scripts import)
/// with its documentation, as this program carries it: one file is the
/// whole of Workpiece.
const LAYER: [(&str, &str); 11] = [
    (
        "__init__.py",
        include_str!("../../python/workpiece/__init__.py"),
    ),
    (
        "__main__.py",
        include_str!("../../python/workpiece/__main__.py"),
    ),
    (
        "_backend.py",
        include_str!("../../python/workpiece/_backend.py"),
    ),
    ("_bin.py", include_str!("../../python/workpiece/_bin.py")),
    (
        "_check.py",
        include_str!("../../python/workpiece/_check.py"),
    ),
    (
        "_images.py",
        include_str!("../../python/workpiece/_images.py"),
    ),
    ("cli.py", include_str!("../../python/workpiece/cli.py")),
    ("mcp.py", include_str!("../../python/workpiece/mcp.py")),
    ("shop.py", include_str!("../../python/workpiece/shop.py")),
    ("tools.py", include_str!("../../python/workpiece/tools.py")),
    ("README.md", README),
];

/// The layer's documentation: what `help` reads.
const README: &str = include_str!("../../python/agent/README.md");

/// The folder that holds the Python package `workpiece` for the scripts
/// run here: the repository's in a source checkout, the package the
/// program is installed in (pip puts it in the package's `bin/`), and
/// else the copy this program carries, written where the machine keeps
/// what programs can make again.
fn layer() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let dir = exe.parent()?;
    let installed = [dir.join("../../hosts/python"), dir.join("../..")]
        .into_iter()
        .find(|at| at.join("workpiece/__init__.py").is_file())
        .and_then(|at| at.canonicalize().ok());
    if installed.is_some() {
        return installed;
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Caches"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|home| home.join(".cache")))
    };
    let at = base
        .unwrap_or_else(std::env::temp_dir)
        .join("workpiece")
        .join(concat!("layer-", env!("CARGO_PKG_VERSION")));
    let package = at.join("workpiece");
    std::fs::create_dir_all(&package).ok()?;
    for (name, text) in LAYER {
        let file = package.join(name);
        // (Written again where it is not what this program carries: a
        // build of the same version with other files.)
        if std::fs::read_to_string(&file).ok().as_deref() != Some(text) {
            std::fs::write(&file, text).ok()?;
        }
    }
    Some(at)
}

/// The `help` tool: the layer's documentation by topic (a heading, by
/// its name with dashes or the start of it), or the list of topics.
fn help(topic: Option<&str>) -> anyhow::Result<String> {
    let slug = |title: &str| {
        let mut out = String::new();
        for c in title.to_lowercase().chars() {
            if c.is_alphanumeric() {
                out.push(c);
            } else if !out.ends_with('-') && !out.is_empty() {
                out.push('-');
            }
        }
        out.trim_end_matches('-').to_owned()
    };
    let lines: Vec<&str> = README.lines().collect();
    // (Level, title, slug, the line it starts at.)
    let mut sections: Vec<(usize, &str, String, usize)> = Vec::new();
    let mut fenced = false;
    for (n, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        if !fenced && (2..=3).contains(&level) && line[level..].starts_with(' ') {
            let title = line[level..].trim();
            sections.push((level, title, slug(title), n));
        }
    }
    let listed = || {
        let mut said = vec![
            "topics (the Python layer's documentation; `kinds` is the steps' own):".to_owned(),
        ];
        for (level, title, slug, _) in &sections {
            said.push(format!("{}{slug}  - {title}", "  ".repeat(level - 2)));
        }
        said.join("\n")
    };
    let Some(topic) = topic else {
        return Ok(listed());
    };
    let want = slug(topic);
    let hit = sections
        .iter()
        .position(|s| s.2 == want)
        .or_else(|| sections.iter().position(|s| s.2.starts_with(&want)))
        .or_else(|| sections.iter().position(|s| s.2.contains(&want)))
        .ok_or_else(|| anyhow::anyhow!("no topic {topic:?}\n{}", listed()))?;
    let (level, _, _, from) = sections[hit];
    let to = sections[hit + 1..]
        .iter()
        .find(|s| s.0 <= level)
        .map_or(lines.len(), |s| s.3);
    Ok(lines[from..to].join("\n").trim_end().to_owned())
}

/// The `kinds` tool: how steps are said and which kinds there are, or
/// one kind's arguments as by default.
fn kinds_said(kind: Option<&str>) -> anyhow::Result<String> {
    let kinds = workpiece_make::kinds();
    let Some(kind) = kind else {
        let names: Vec<&str> = kinds.keys().map(String::as_str).collect();
        return Ok(format!(
            "{STEPS}{}\n(\"Sketch\" is said as a sketch, above.)",
            names.join(", ")
        ));
    };
    let found = kinds
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(kind))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "there is no kind of step {kind:?}; there are: {}",
                kinds.keys().cloned().collect::<Vec<_>>().join(", ")
            )
        })?;
    Ok(format!(
        "{{\"op\": \"{}\", \"id\": \"a name\", \"args\": {{...}}}} with these arguments (as by default; say those that differ):\n{}",
        found.0,
        serde_json::to_string_pretty(&found.1["args"])?
    ))
}

/// The name of a step as the part's file has it (`{"Kind": {"id": ...}}`).
fn step_id(op: &Value) -> Option<&str> {
    op.as_object()?.values().next()?.get("id")?.as_str()
}

/// Lays `over` on `under`: objects key by key, anything else whole.
fn overlay(under: &mut Value, over: &Value) {
    match (under, over) {
        (Value::Object(under), Value::Object(over)) => {
            for (key, value) in over {
                match under.get_mut(key) {
                    Some(inner) if inner.is_object() && value.is_object() => overlay(inner, value),
                    _ => {
                        under.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (under, over) => *under = over.clone(),
    }
}

/// Runs `work` beside the interface, for a tool whose answer it is.
fn job(work: impl FnOnce() -> anyhow::Result<String> + Send + 'static) -> Outcome {
    let (done_in, done) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("tool".into())
        .spawn(move || {
            let started = Instant::now();
            let (code, output) = match work() {
                Ok(said) => (0, said),
                Err(e) => (1, format!("{e:#}")),
            };
            let _ = done_in.send(Ran {
                code: Some(code),
                output,
                seconds: started.elapsed().as_secs_f32(),
                failed: None,
            });
        });
    match spawned {
        Ok(_) => Outcome::Later(
            String::new(),
            Stage::Job {
                done,
                then: After::Say,
            },
        ),
        Err(e) => Outcome::Now(Err(format!("no thread to run it on: {e}"))),
    }
}

/// The `inspect` tool's answer of the part file at `path`: what the
/// command line reports of it, and of `body` its faces and edges.
fn inspected(path: &Path, body: Option<&str>) -> anyhow::Result<String> {
    let report = path.with_extension("report.json");
    let said = std::sync::Mutex::new(Vec::new());
    let args = [
        "report".to_owned(),
        path.to_string_lossy().into_owned(),
        "--report".to_owned(),
        report.to_string_lossy().into_owned(),
    ];
    let done = workpiece_make::command(&args, &|line| {
        if let Ok(mut said) = said.lock() {
            said.push(line.to_owned());
        }
    });
    let read = std::fs::read_to_string(&report);
    let _ = std::fs::remove_file(&report);
    done?;
    let r: Value = serde_json::from_str(&read?)?;
    let three = |v: &Value| {
        let n: Vec<String> = v
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                format!("{:.4}", c.as_f64().unwrap_or(0.0))
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            })
            .map(|c| if c == "-0" { "0".to_owned() } else { c })
            .collect();
        format!("[{}]", n.join(", "))
    };
    let mut lines: Vec<String> = said.into_inner().unwrap_or_default();
    // (The copy's name is none the agent knows.)
    let own = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    lines.retain(|line| !line.contains(&own));
    let bodies = r["bodies"].as_array().cloned().unwrap_or_default();
    if !r["extent"].is_null() {
        lines.push(format!(
            "extent  {} to {}",
            three(&r["extent"][0]),
            three(&r["extent"][1])
        ));
    }
    let Some(body) = body else {
        if !bodies.is_empty() {
            lines.push("bodies (inspect with `body` lists one's faces and edges by name):".into());
        }
        for b in &bodies {
            lines.push(format!(
                "  {}: volume {:.3}, centre {}, {} faces, {} edges",
                b["name"].as_str().unwrap_or("?"),
                b["volume"].as_f64().unwrap_or(0.0),
                three(&b["centre"]),
                b["faces"].as_array().map_or(0, Vec::len),
                b["edges"].as_array().map_or(0, Vec::len)
            ));
        }
        return Ok(lines.join("\n"));
    };
    let found = bodies.iter().find(|b| b["name"] == body).ok_or_else(|| {
        let names: Vec<&str> = bodies.iter().filter_map(|b| b["name"].as_str()).collect();
        anyhow::anyhow!(
            "there is no body {body:?}; the bodies are: {}",
            names.join(", ")
        )
    })?;
    let mut said = vec![format!(
        "{body}: volume {:.3}, centre {}",
        found["volume"].as_f64().unwrap_or(0.0),
        three(&found["centre"])
    )];
    said.push("faces (refer to one as {\"Topology\": name}):".into());
    for f in found["faces"].as_array().into_iter().flatten().take(300) {
        let mut line = format!(
            "  {}  {} area {:.2} at {}",
            f["name"].as_str().unwrap_or("?"),
            f["surface"].as_str().unwrap_or("surface"),
            f["area"].as_f64().unwrap_or(0.0),
            three(&f["middle"])
        );
        if !f["normal"].is_null() {
            line += &format!(" normal {}", three(&f["normal"]));
        }
        said.push(line);
    }
    said.push("edges:".into());
    for e in found["edges"].as_array().into_iter().flatten().take(400) {
        said.push(format!(
            "  {}  {} length {:.2} from {} to {}",
            e["name"].as_str().unwrap_or("?"),
            if e["straight"] == true {
                "line"
            } else {
                "curve"
            },
            e["length"].as_f64().unwrap_or(0.0),
            three(&e["from"]),
            three(&e["to"])
        ));
    }
    Ok(said.join("\n"))
}

/// The text of a file of a worked example.
fn example_file(name: &str, file: &str) -> anyhow::Result<String> {
    let plain = |s: &str| {
        !s.is_empty() && !s.contains("..") && !s.starts_with(['/', '\\']) && !s.contains(':')
    };
    anyhow::ensure!(
        plain(name) && plain(file),
        "say the example's name and one of its files"
    );
    let layer = layer();
    let exe = std::env::current_exe()
        .ok()
        .and_then(|e| e.canonicalize().ok());
    let dir = exe.as_deref().and_then(Path::parent);
    let roots = [
        layer.as_ref().map(|l| l.join("workpiece/examples")),
        dir.map(|d| d.join("examples")),
        dir.map(|d| d.join("../Resources/examples")),
        dir.map(|d| d.join("../../examples")),
    ];
    for root in roots.into_iter().flatten() {
        let at = root.join(name).join(file);
        if at.is_file() {
            return Ok(std::fs::read_to_string(at)?);
        }
    }
    anyhow::bail!("the example {name} has no file {file:?}: `examples` with `name` lists its files")
}

/// Runs the machine's Python with `args` in `folder`, the authoring
/// layer and the command line that come with the application in reach.
fn python(args: &[String], folder: &Path, limit: Duration) -> Ran {
    let failed = |why: String| Ran {
        code: None,
        output: String::new(),
        seconds: 0.0,
        failed: Some(why),
    };
    let named = std::env::var("WORKPIECE_PYTHON")
        .ok()
        .filter(|p| !p.is_empty());
    let candidates: Vec<Vec<String>> = match named {
        Some(named) => vec![vec![named]],
        None if cfg!(windows) => vec![
            vec!["python".into()],
            vec!["py".into(), "-3".into()],
            vec!["python3".into()],
        ],
        None => vec![vec!["python3".into()], vec!["python".into()]],
    };
    let started = Instant::now();
    let mut child = None;
    for candidate in &candidates {
        let mut command = std::process::Command::new(&candidate[0]);
        command
            .args(&candidate[1..])
            .args(args)
            .current_dir(folder)
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some(layer) = layer() {
            let mut paths = vec![layer];
            if let Some(more) = std::env::var_os("PYTHONPATH") {
                paths.extend(std::env::split_paths(&more));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                command.env("PYTHONPATH", joined);
            }
        }
        if std::env::var_os("WORKPIECE_BIN").is_none()
            && let Ok(exe) = std::env::current_exe()
        {
            // (The command line beside this program, or this program
            // itself, which is the command line too.)
            let beside = exe.with_file_name(if cfg!(windows) {
                "workpiece.exe"
            } else {
                "workpiece"
            });
            command.env("WORKPIECE_BIN", if beside.is_file() { beside } else { exe });
        }
        #[cfg(windows)]
        {
            // (No console window flashes up.)
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        if let Ok(spawned) = command.spawn() {
            child = Some(spawned);
            break;
        }
    }
    let Some(mut child) = child else {
        return failed(
            "No Python was found on this machine: scripts need Python 3.9 or newer (python.org, or on Windows \
             `winget install Python.Python.3.13`; WORKPIECE_PYTHON names one that is not on the PATH). Without it, \
             `part`, `look`, `edit`, `undo`, `open` and `save` still work."
                .into(),
        );
    };
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut said);
            }
            said
        })
    };
    let out = reader(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let err = reader(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break None,
        }
    };
    let mut output = String::from_utf8_lossy(&out.join().unwrap_or_default()).into_owned();
    output += &String::from_utf8_lossy(&err.join().unwrap_or_default());
    if output.contains("No module named 'workpiece'") {
        output += "\n(This Python does not have the `workpiece` package and the application found no copy beside itself: \
                   pip install workpiece)";
    }
    if cfg!(windows) && code == Some(9009) {
        output += "\n(`python` here is Windows' placeholder for the Store, not Python: install Python from python.org)";
    }
    if output.len() > OUTPUT_LIMIT {
        let from = (output.len() - OUTPUT_LIMIT..output.len())
            .find(|&n| output.is_char_boundary(n))
            .unwrap_or(0);
        output = format!(
            "... ({from} characters before this left out)\n{}",
            &output[from..]
        );
    }
    Ran {
        code,
        output,
        seconds: started.elapsed().as_secs_f32(),
        failed: None,
    }
}

/// The files of `folder` (and one folder further in) with when they
/// were written.
fn stamps(folder: &Path) -> BTreeMap<PathBuf, std::time::SystemTime> {
    let mut found = BTreeMap::new();
    let mut look = |dir: &Path, deeper: &mut Vec<PathBuf>| {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "__pycache__" {
                continue;
            }
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => deeper.push(path),
                Ok(meta) => {
                    if let Ok(at) = meta.modified() {
                        found.insert(path, at);
                    }
                }
                Err(_) => {}
            }
        }
    };
    let mut inner = Vec::new();
    look(folder, &mut inner);
    for dir in inner {
        look(&dir, &mut Vec::new());
    }
    found
}

/// A path as it is said: within `folder`, without it.
fn shown(path: &Path, folder: &Path) -> String {
    path.strip_prefix(folder)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The keys of an object (or how long a list is), to say what there is.
fn keys(value: &Value) -> String {
    match value {
        Value::Object(map) => map.keys().cloned().collect::<Vec<_>>().join(", "),
        Value::Array(list) => format!("a list of {}", list.len()),
        _ => "a single value".into(),
    }
}

/// Adds a paragraph to what is said.
fn push(text: &mut String, more: &str) {
    if more.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push_str("\n\n");
    }
    text.push_str(more);
}

/// A tool's answer as the protocol has it: text, and a picture (PNG, in
/// base64) if there is one.
fn content(text: &str, wrong: bool, picture: Option<&str>) -> Value {
    let mut content = vec![
        json!({"type": "text", "text": if text.is_empty() { "(nothing to say)" } else { text }}),
    ];
    if let Some(picture) = picture {
        content.push(json!({"type": "image", "data": picture, "mimeType": "image/png"}));
    }
    json!({"content": content, "isError": wrong})
}

/// Sends a waiting call's answer.
fn reply(w: &Waiting, picture: Option<&str>) {
    let result = content(&w.text, w.wrong, picture);
    let _ = w.answer.send(Some(
        json!({"jsonrpc": "2.0", "id": w.id, "result": result}),
    ));
}

/// The window's picture as a PNG in base64: at most 1600 pixels wide
/// (a picture of every second pixel where the window has more).
fn picture(image: &egui::ColorImage) -> Option<String> {
    let [width, height] = image.size;
    let step = width.div_ceil(1600).max(1);
    let (w, h) = (width / step, height / step);
    if w == 0 || h == 0 {
        return None;
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let p = image.pixels[y * step * width + x * step];
            rgb.extend_from_slice(&[p.r(), p.g(), p.b()]);
        }
    }
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(
            &mut png_bytes,
            u32::try_from(w).ok()?,
            u32::try_from(h).ok()?,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&rgb).ok()?;
    }
    Some(base64(&png_bytes))
}

/// `bytes` in base64.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (k, b)| n | u32::from(*b) << (16 - 8 * k));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(char::from(LETTERS[(n >> (18 - 6 * k) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_pads() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn the_tools_are_listed_as_they_are_said() {
        let listed = super::tools();
        let listed = listed.as_array().unwrap();
        assert_eq!(listed.len(), super::TOOLS.len());
        let mut names = std::collections::BTreeSet::new();
        for (tool, said) in super::TOOLS.iter().zip(listed) {
            assert!(
                names.insert(tool.name),
                "two tools are called {}",
                tool.name
            );
            assert_eq!(said["name"], tool.name);
            assert!(
                !tool.does.is_empty(),
                "{} says nothing of what it does",
                tool.name
            );
            let mut args = std::collections::BTreeSet::new();
            for a in tool.args {
                assert!(args.insert(a.name), "{} lists {} twice", tool.name, a.name);
                assert!(
                    !a.what.is_empty(),
                    "{} says nothing of {}",
                    tool.name,
                    a.name
                );
                assert!(
                    [
                        "", "string", "number", "integer", "boolean", "array", "object"
                    ]
                    .contains(&a.kind),
                    "{}'s {} is of no JSON Schema type: {:?}",
                    tool.name,
                    a.name,
                    a.kind
                );
                assert_eq!(
                    said["inputSchema"]["properties"][a.name]["description"],
                    a.what
                );
            }
        }
    }

    /// Each tool's work reads only the arguments it lists (read from this
    /// file: the work is a function, which says nothing of itself).
    #[test]
    fn a_tool_reads_only_the_arguments_it_lists() {
        let source = include_str!("agent.rs");
        let table = &source[source.find("const TOOLS: &[Tool] = &[").unwrap()..];
        let table = &table[..table.find("\n];").unwrap()];
        let blocks: Vec<&str> = table.split("    Tool {").skip(1).collect();
        assert_eq!(blocks.len(), super::TOOLS.len());
        for (tool, block) in super::TOOLS.iter().zip(blocks) {
            assert!(block.contains(&format!("name: \"{}\"", tool.name)));
            let work = &block[block.find("work:").unwrap()..];
            for reader in ["a.get(\"", "a.text(\""] {
                for (at, _) in work.match_indices(reader) {
                    let rest = &work[at + reader.len()..];
                    let read = &rest[..rest.find('"').unwrap()];
                    assert!(
                        tool.args.iter().any(|a| a.name == read),
                        "the tool {} reads the argument {read:?}, which it does not list",
                        tool.name
                    );
                }
            }
        }
    }

    #[test]
    fn arguments_a_tool_does_not_take_or_needs_are_said() {
        let add = super::TOOLS.iter().find(|t| t.name == "add").unwrap();
        let given = serde_json::json!({"stpes": []});
        let wrong = super::Args {
            tool: add,
            given: &given,
        }
        .wrong()
        .unwrap();
        assert!(wrong.contains("add has no argument stpes"), "{wrong}");
        assert!(wrong.contains("add needs steps"), "{wrong}");
        let given = serde_json::json!({"steps": []});
        assert_eq!(
            super::Args {
                tool: add,
                given: &given
            }
            .wrong(),
            None
        );
        let undo = super::TOOLS.iter().find(|t| t.name == "undo").unwrap();
        assert_eq!(
            super::Args {
                tool: undo,
                given: &serde_json::Value::Null
            }
            .wrong(),
            None
        );
    }
}

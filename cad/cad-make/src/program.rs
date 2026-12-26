//! The program around the library, on the disk: what `workpiece` (the
//! command line) is, and what the desktop application is too when it is
//! started with a command in place of a file — so that one file can be
//! the whole of Workpiece.

/// The words a command starts with: an argument that is one of them is
/// a command, any other a file for the application to open.
const COMMANDS: [&str; 12] = [
    "make",
    "report",
    "step",
    "export",
    "check",
    "overlaps",
    "touching",
    "kinds",
    "library",
    "materials",
    "serve",
    "mcp",
];

/// Whether `args` are a command of the command line (and not, say, a
/// part's file for the application to open).
pub fn is_command(args: &[String]) -> bool {
    args.first()
        .is_some_and(|first| COMMANDS.contains(&first.as_str()))
}

/// Runs the command line with `args` and returns the code to exit with.
/// `own_app`: the program that runs this is the application itself (so
/// `mcp` starts this same program for the window).
pub fn run(args: &[String], own_app: bool) -> i32 {
    match args.first().map(String::as_str) {
        Some("serve") => serve(),
        Some("mcp") => mcp(own_app),
        _ => {
            if let Err(error) = crate::command(args, &|line| println!("{line}")) {
                eprintln!("error: {error:#}");
                return 1;
            }
        }
    }
    0
}

/// `workpiece serve`: commands read from standard input, one a line
/// (`{"args": [...], "cwd": "..."}`), each answered with
/// one line (`{"code": 0, "stdout": "...", "stderr": "..."}`). One
/// engine builds them all and keeps what it built, so a script that
/// builds a part again and again as it adds steps — to look at what it
/// has made so far — pays for each step once. What a script's layer
/// (`workpiece` for Python) runs its commands through.
fn serve() {
    use std::io::{BufRead, Write};
    crate::keep_engine();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(asked) => answer(&asked),
            Err(error) => {
                serde_json::json!({"code": 2, "stdout": "", "stderr": format!("error: {error}\n")})
            }
        };
        if writeln!(out, "{answer}")
            .and_then(|()| out.flush())
            .is_err()
        {
            break;
        }
    }
}

/// One command of [`serve`], run where and as the line says.
fn answer(asked: &serde_json::Value) -> serde_json::Value {
    let args: Vec<String> = asked["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();
    if let Some(cwd) = asked["cwd"].as_str()
        && let Err(error) = std::env::set_current_dir(cwd)
    {
        return serde_json::json!({"code": 2, "stdout": "", "stderr": format!("error: {cwd}: {error}\n")});
    }
    let said = std::cell::RefCell::new(String::new());
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::command(&args, &|line| {
            let mut said = said.borrow_mut();
            said.push_str(line);
            said.push('\n');
        })
    }));
    let (code, stderr) = match done {
        Ok(Ok(())) => (0, String::new()),
        Ok(Err(error)) => (1, format!("error: {error:#}\n")),
        Err(_) => (101, "error: the command stopped unexpectedly\n".to_owned()),
    };
    serde_json::json!({"code": code, "stdout": said.into_inner(), "stderr": stderr})
}

/// The port the application listens on for agents (see the
/// application's `agent` module), where `WORKPIECE_MCP_PORT` names no
/// other.
const AGENT_PORT: u16 = 47821;

/// `workpiece mcp`: the Model Context Protocol on standard input and
/// output, for an agent's program that starts a program and talks to it
/// so. The server is the Workpiece application's window: this starts it
/// if it does not run, and hands each message on to it (posted over
/// HTTP to this machine) and its answer back.
fn mcp(own_app: bool) {
    use std::io::{BufRead, Write};
    let port = std::env::var("WORKPIECE_MCP_PORT")
        .ok()
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or(AGENT_PORT);
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut started = false;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let answer = match post(port, &line) {
            Ok(answer) => answer,
            Err(_) => {
                // (Not running, or closed since: started, and asked again
                // once it listens.)
                let why = start_app(&mut started, own_app);
                let mut answer = Err(std::io::Error::other("the application does not answer"));
                for _ in 0..240 {
                    answer = post(port, &line);
                    if answer.is_ok() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                match answer {
                    Ok(answer) => answer,
                    Err(e) => {
                        let id = serde_json::from_str::<serde_json::Value>(&line)
                            .ok()
                            .and_then(|m| m.get("id").cloned());
                        let Some(id) = id else { continue };
                        let message = format!(
                            "the Workpiece application does not answer on 127.0.0.1:{port} ({e}){}",
                            why.map(|w| format!("; starting it failed: {w}"))
                                .unwrap_or_default()
                        );
                        serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": message}})
                            .to_string()
                    }
                }
            }
        };
        if !answer.is_empty() && (writeln!(out, "{answer}").is_err() || out.flush().is_err()) {
            break;
        }
    }
}

/// Starts the application (the program beside this one), once; why it
/// did not start, if it did not.
fn start_app(started: &mut bool, own_app: bool) -> Option<String> {
    if std::mem::replace(started, true) {
        return None;
    }
    let name = if cfg!(windows) {
        "workpiece-app.exe"
    } else {
        "workpiece-app"
    };
    let beside = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(name));
    // (The program that runs this is the application itself, where it is
    // the one file that is everything.)
    let own = std::env::current_exe().ok().filter(|_| own_app);
    let program = match std::env::var_os("WORKPIECE_APP_BIN") {
        Some(named) => std::path::PathBuf::from(named),
        None => own
            .or_else(|| beside.filter(|p| p.is_file()))
            .unwrap_or_else(|| name.into()),
    };
    std::process::Command::new(&program)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .err()
        .map(|e| format!("{}: {e}", program.display()))
}

/// Posts one message to the application and returns its answer (empty:
/// it had none to give).
fn post(port: u16, message: &str) -> std::io::Result<String> {
    use std::io::{Read, Write};
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream =
        std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(2))?;
    write!(
        stream,
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    )?;
    stream.flush()?;
    // (A script may run for long before its answer comes.)
    stream.set_read_timeout(Some(std::time::Duration::from_secs(7500)))?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let text = String::from_utf8_lossy(&answer);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| std::io::Error::other("no answer"))?;
    if !head.starts_with("HTTP/1.1 2") && body.trim().is_empty() {
        return Err(std::io::Error::other(
            head.lines().next().unwrap_or_default().to_owned(),
        ));
    }
    Ok(body.trim().to_owned())
}

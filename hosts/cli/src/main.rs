//! `workpiece`: the command line scripts and agents build parts with.
//! What each command does is the library [`workpiece_make`], which the
//! application in a browser runs too; this is the program around it, on
//! the disk.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("serve") {
        return serve();
    }
    if let Err(error) = workpiece_make::command(&args, &|line| println!("{line}")) {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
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
    workpiece_make::keep_engine();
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
        workpiece_make::command(&args, &|line| {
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

"""The one place the layer runs the `workpiece` command line.

`run(["make", "recipe.json", "-o", "part.wpc", ...])` runs a command and returns what it did:
`returncode`, `stdout`, `stderr` (as `subprocess.CompletedProcess`). On a desktop that is the
compiled program (`_bin.command_line()`) in a subprocess. In a browser (Pyodide, where there are
no subprocesses) it is the same command run by the WebAssembly kernel of the page: the page puts
the function `workpieceCommand` on the worker the script runs in, which runs the command on the
files it is handed and hands back the files it wrote. Both run the same code (the crate
`workpiece-make`), so a script builds the same part and reads the same report either way.
"""

from __future__ import annotations

import os
import subprocess
import sys

IN_BROWSER = sys.platform == "emscripten"

# The arguments that name a file or a folder (besides a command's first argument).
_PATH_FLAGS = ("-o", "--report", "--render", "--picture", "--in")


def run(args: list) -> "subprocess.CompletedProcess":
    """Runs the command line with `args` (without the program's name). On a desktop the
    commands of one script go to one `workpiece serve` process, which keeps what it built: a
    part built again with a step more (to look at it so far) pays for that step only.
    `WORKPIECE_SERVER=off` runs each command by itself, as before."""
    if IN_BROWSER:
        return _in_browser([str(a) for a in args])
    args = [str(a) for a in args]
    if os.environ.get("WORKPIECE_SERVER", "") != "off":
        done = _served(args)
        if done is not None:
            return done
    from . import _bin
    return subprocess.run([_bin.command_line(), *args], capture_output=True, text=True)


_server = {"process": None, "env": None, "binary": None, "off": False}


def _environment() -> dict:
    """What of the environment the command line reads: a server started under another is not
    this script's."""
    return {k: v for k, v in os.environ.items() if k.startswith(("WORKPIECE_", "PICTURE_"))}


def _stop() -> None:
    process = _server["process"]
    _server["process"] = None
    if process is not None:
        try:
            process.stdin.close()
            process.wait(timeout=5)
        except Exception:
            process.kill()


def _served(args: list):
    """The command run by the script's server (started when first needed, again when the
    environment or the program changed); None if there is none to be had."""
    import atexit
    import json
    from . import _bin
    if _server["off"]:
        return None
    try:
        binary = _bin.command_line()
    except Exception:
        return None
    env = _environment()
    process = _server["process"]
    if process is not None and (process.poll() is not None or _server["env"] != env or _server["binary"] != binary):
        _stop()
        process = None
    if process is None:
        try:
            process = subprocess.Popen([binary, "serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                       stderr=subprocess.DEVNULL, text=True, encoding="utf-8")
        except OSError:
            return None
        if _server["env"] is None:
            atexit.register(_stop)
        _server.update(process=process, env=env, binary=binary)
    try:
        process.stdin.write(json.dumps({"args": args, "cwd": os.getcwd()}) + "\n")
        process.stdin.flush()
        line = process.stdout.readline()
        if not line:
            raise OSError("the server stopped")
        done = json.loads(line)
    except (OSError, ValueError):
        # (A program without `serve`, or one that stopped: each command by itself from now on.)
        _stop()
        _server["off"] = True
        return None
    return subprocess.CompletedProcess(args, int(done["code"]), done["stdout"], done["stderr"])


def _in_browser(args: list) -> "subprocess.CompletedProcess":
    import js  # noqa: F401  (Pyodide's bridge to the worker's JavaScript)
    from pyodide.ffi import to_js

    # Paths as the kernel sees them: absolute, the same as here.
    args = list(args)
    folders = set()
    for i, a in enumerate(args):
        if (i == 1 and args[0] in ("make", "report")) or (i > 0 and args[i - 1] in _PATH_FLAGS):
            args[i] = os.path.abspath(a)
    # What the command reads: the file it is of, and the folder the part is in (the parts it
    # places, its materials).
    given = {}
    if args[0] in ("make", "report") and len(args) > 1:
        given[args[1]] = None
        out = args[args.index("-o") + 1] if "-o" in args[:-1] else args[1]
        folders.add(os.path.dirname(out))
    if "--in" in args[:-1]:
        folders.add(args[args.index("--in") + 1])
    for folder in folders:
        if os.path.isdir(folder):
            for name in os.listdir(folder):
                path = os.path.join(folder, name)
                if os.path.isfile(path) and name.lower().endswith((".wpc", ".json", ".step", ".stp", ".igs", ".iges", ".stl", ".3mf", ".obj", ".ply", ".off", ".amf", ".glb", ".gltf")):
                    given[path] = None
    files = {}
    for path in given:
        if os.path.isfile(path):
            with open(path, "rb") as f:
                files[path] = f.read()
    done = js.workpieceCommand(to_js(args), to_js(files, dict_converter=js.Object.fromEntries))
    written = done.written.to_py()
    for path, data in written.items():
        os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
        with open(path, "wb") as f:
            f.write(bytes(data))
    return subprocess.CompletedProcess(args, int(done.code), str(done.stdout), str(done.stderr))

"""Workpiece as a Model Context Protocol server: `python -m workpiece.mcp` (or the console
script `workpiece-mcp`).

An agent's program (Claude Code, Claude Desktop, Codex, Cursor, ...) starts it and talks to it
over standard input and output. It gives the agent what a design takes: the layer's README by
topic, the worked examples, running a script, pictures of what was built, the checks, STEP and
film export, and the desktop app.

    python -m workpiece.mcp [--dir FOLDER]

`FOLDER` (or `WORKPIECE_MCP_DIR`) is where scripts are written and run, and what paths without
a folder are in. Without it: the folder the server was started in, or `~/workpiece-designs`
where that is no place for files (the file system's root, the home folder itself, read-only).

Registering it:

    claude mcp add workpiece -- workpiece-mcp                      Claude Code
    codex mcp add workpiece -- workpiece-mcp                       Codex
    {"mcpServers": {"workpiece": {"command": "workpiece-mcp"}}}    Claude Desktop, Cursor, ...

This server needs no window: it is the one for a machine without a screen (a server, a cloud
agent). On a desktop there is a second one, `workpiece mcp`: there the Workpiece window itself
is the server, the agent sees what is open in it and what it builds shows there as it is built
(File, Connect an agent in the window has the lines to copy).

The protocol is spoken here itself (JSON-RPC 2.0, a line of JSON each way): the package stays
without dependencies.
"""

from __future__ import annotations

import base64
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import typing

from . import _bin, tools

# The protocol's revisions this server speaks; the newest first.
PROTOCOLS = ("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")

INSTRUCTIONS = """\
Workpiece is a parametric CAD: a part or an assembly is a Python script (`import workpiece as wp`) \
that builds a .wpc file, with ISO drawings, a bill of materials and assembly instructions from the \
same script.

How to work:
1. `help` without a topic lists the README's sections; read `quick-reference` and `how-to-work` first.
2. `examples` lists worked examples; read the script of one near what is asked for before writing.
3. `run` writes and runs a script in the work folder. A script ends with \
`part.verify("name.wpc", render=True)`, which builds the file and prints everything wrong with it.
4. `look` shows pictures of the built file (and its drawing sheets). Look after every change that matters.
5. `check` says what a built file holds and, of an assembly, which parts overlap or cannot be put in.
6. `export` writes STEP or the assembly film; `open` shows the file in the desktop app.
Lengths are millimetres. Fix what `verify` and `check` report before calling a design done, and say \
plainly what was not checked."""

DESIGN_PROMPT = """\
Design something buildable for me in CAD with the Workpiece tools you have. Read `help` \
(`quick-reference`, `how-to-work`) and one or two `examples` near it first, and ask me up to three \
questions if something that decides the design is open. Write the design as scripts with `run`, \
`look` at what you build, and `check` it until nothing is wrong. Deliver in the work folder: the \
.wpc files, a drawing per made part (PDF), STEP, a bill of materials (BOM.md), assembly \
instructions and their film where it is an assembly, and a README.md that says what is and is \
not checked. Then `open` the result in the app. Ask me before fixing anything in Workpiece itself.

What I want: {what}"""

# How much of a script's output goes back (the end of it: where the verdict is).
OUTPUT_LIMIT = 20000
# The most a picture may weigh to go back as it is (base64 makes it a third more).
IMAGE_LIMIT = 900_000
# The files of the solids `export` writes, by their endings: the faces as they are (STEP, IGES)
# or a mesh of triangles.
MODEL_FILES = (".step", ".stp", ".igs", ".iges", ".stl", ".3mf", ".obj", ".ply", ".off", ".glb", ".gltf",
               ".amf", ".wrl", ".x3d", ".dae", ".usda")
SKIPPED = {".workpiece-built", "__pycache__", ".git", "node_modules", ".venv"}


class Failed(Exception):
    """What a tool says when it cannot do what was asked: goes back as the tool's error."""


def _text(text: str) -> dict:
    return {"type": "text", "text": text}


def _image(path: str) -> dict:
    with open(path, "rb") as f:
        data = f.read()
    kind = "image/jpeg" if path.lower().endswith((".jpg", ".jpeg")) else "image/png"
    if len(data) > IMAGE_LIMIT:
        data, kind = _smaller(path), "image/jpeg"
    return {"type": "image", "data": base64.b64encode(data).decode("ascii"), "mimeType": kind}


def _smaller(path: str) -> bytes:
    """The picture at `path` small enough to send (needs Pillow)."""
    try:
        from PIL import Image
    except ImportError:
        raise Failed(f"{path} is too large to show ({os.path.getsize(path)} bytes): "
                     "pip install 'workpiece[images]' lets the server send it smaller") from None
    import io
    with Image.open(path) as im:
        im = im.convert("RGB")
        im.thumbnail((2000, 2000))
        for quality in (85, 70, 50):
            out = io.BytesIO()
            im.save(out, "JPEG", quality=quality)
            if out.tell() <= IMAGE_LIMIT:
                break
        return out.getvalue()


class Server:
    def __init__(self, folder: str | None = None):
        self.folder = _work_folder(folder)
        self._write_lock = threading.Lock()
        self._out = None

    # ----- the tools ----------------------------------------------------------------------

    def path(self, said: str) -> str:
        """A path as a tool was given it: in the work folder unless it names its own."""
        return os.path.normpath(os.path.join(self.folder, os.path.expanduser(said)))

    def shown(self, full: str) -> str:
        """A path as it is said back: within the work folder, without it."""
        rel = os.path.relpath(full, self.folder)
        return full if rel.startswith("..") else rel.replace(os.sep, "/")

    def command(self, args: list, timeout: float = 900.0) -> "subprocess.CompletedProcess":
        try:
            return subprocess.run([_bin.command_line(), *args], capture_output=True, text=True,
                                  cwd=self.folder, timeout=timeout, stdin=subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            raise Failed(f"workpiece {args[0]} took longer than {timeout:.0f} s") from None

    def built(self, said: str) -> str:
        full = self.path(said)
        if not os.path.isfile(full):
            near = [f for f in self._listing() if f.endswith(".wpc")]
            raise Failed(f"there is no file {said!r} in {self.folder}"
                         + (f"; the built files there: {', '.join(near[:20])}" if near else
                            "; `run` a script that builds one first"))
        return full

    # Each `tool_<name>` method is a tool, in the order they stand here: its docstring's first
    # paragraph is what it does, then a paragraph `argument: what it is` for each argument; its
    # signature says the arguments' types and which must be said. `tools/list` is made of them
    # (see `_tool_specs`), so what is listed is what runs.

    def tool_help(self, topic: str | None = None) -> list:
        """Workpiece's documentation for writing parts as Python scripts. Without `topic`: the list of
        topics. Read `quick-reference` and `how-to-work` before the first script; the others when their
        subject comes up (drawings, assemblies, tolerances, standard parts).

        topic: A topic from the list, or the start of one: quick-reference, how-to-work, the-drawing,
        several-parts-and-assemblies, ...
        """
        try:
            return [_text(tools.help_topic(topic or None))]
        except SystemExit as e:
            raise Failed(str(e)) from None

    def tool_examples(self, name: str | None = None, file: str | None = None) -> list:
        """The worked examples that come with Workpiece: parts and whole products (an RC aeroplane, a
        steam engine, an espresso machine) as scripts, with drawings, bills of materials and assembly
        instructions. Without arguments: the list. With `name`: that example's files. With `name` and
        `file`: the file's text.

        name: An example's name from the list.

        file: One of that example's files, for its text.
        """
        root = _bin.examples()
        try:
            if not name:
                return [_text(tools.examples() + "\n\nexamples(name) lists one's files; "
                              "examples(name, file) is a file's text.")]
            listing = tools.examples(name)
        except SystemExit as e:
            raise Failed(str(e)) from None
        if not file:
            return [_text(listing)]
        full = os.path.normpath(os.path.join(root, name, file))
        if not full.startswith(os.path.join(root, name) + os.sep) or not os.path.isfile(full):
            raise Failed(f"the example {name} has no file {file!r}\n{listing}")
        with open(full, encoding="utf-8", errors="replace") as f:
            return [_text(f.read())]

    def tool_run(self, code: str | None = None, file: str | None = None, timeout: float = 600.0) -> list:
        """Writes a Python script into the work folder and runs it. A Workpiece script imports
        `workpiece`, builds parts and ends with `part.verify('name.wpc', render=True)`, which writes the
        .wpc file (and its drawings into `name.wpc.views/`) and prints everything that is wrong with it.
        Returns what the script printed and the files it wrote. Say `code` to write and run; `file`
        alone runs a script that is already there.

        code: The script's whole text. Written to `file` (design.py if not said), replacing what was there.

        file: The script's name in the work folder, ending in .py.

        timeout: Seconds it may run (600 if not said).
        """
        if not code and not file:
            raise Failed("say `code` (the script's text) or `file` (a script that is in the work folder)")
        full = self.path(file or "design.py")
        if not full.endswith(".py"):
            raise Failed(f"a script's name ends in .py, not {os.path.basename(full)!r}")
        if code:
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "w", encoding="utf-8") as f:
                f.write(code if code.endswith("\n") else code + "\n")
        elif not os.path.isfile(full):
            raise Failed(f"there is no script {file!r} in {self.folder}: say its text as `code`")
        before = self._stamps()
        env = dict(os.environ)
        # (A source checkout that is not installed: the script finds the package this server is of.)
        package = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        env["PYTHONPATH"] = os.pathsep.join(p for p in (package, env.get("PYTHONPATH")) if p)
        env["PYTHONUNBUFFERED"] = "1"
        started = time.time()
        try:
            done = subprocess.run([sys.executable, full], capture_output=True, text=True, env=env,
                                  cwd=os.path.dirname(full), timeout=float(timeout), stdin=subprocess.DEVNULL,
                                  encoding="utf-8", errors="replace")
            output, code_ = done.stdout + done.stderr, done.returncode
        except subprocess.TimeoutExpired as e:
            def said(b):
                return b.decode("utf-8", "replace") if isinstance(b, bytes) else (b or "")
            output, code_ = said(e.stdout) + said(e.stderr), None
        took = time.time() - started
        if len(output) > OUTPUT_LIMIT:
            output = f"... ({len(output) - OUTPUT_LIMIT} characters before this left out)\n" + output[-OUTPUT_LIMIT:]
        after = self._stamps()
        changed = sorted(f for f, stamp in after.items() if before.get(f) != stamp and f != self.shown(full))
        head = (f"{self.shown(full)} took longer than {float(timeout):.0f} s and was stopped" if code_ is None
                else f"{self.shown(full)} ran in {took:.1f} s" + ("" if code_ == 0 else f" and ended with an error (exit code {code_})"))
        lines = [head, "", output.rstrip() or "(it printed nothing)"]
        if changed:
            lines += ["", "written:"] + [f"  {f}" for f in changed[:80]]
            if len(changed) > 80:
                lines.append(f"  ... and {len(changed) - 80} more")
        return [_text("\n".join(lines))], code_ != 0

    def tool_look(self, path: str, what: typing.Literal["pictures", "sheets", "all"] = "pictures") -> list:
        """A picture of a built .wpc file from the corner, or (`what`: 'sheets') its drawing sheets, or
        ('all') the views from the corner, front, top and right and the sheets. Sheets are there only
        where the part has a drawing (`p.drawing(...)`) and was built with `render=True`. Also shows a
        .png or the pages of a .pdf from the work folder. Look after every change that matters: a script that runs
        without errors can still build the wrong shape.

        path: A .wpc file a script built, or a .png / .pdf, in the work folder.

        what: 'pictures' (the default: from the corner), 'sheets' (the drawings), or 'all' (four views
        and the sheets, if it has any).
        """
        full = self.path(path)
        if full.lower().endswith((".png", ".jpg", ".jpeg")):
            if not os.path.isfile(full):
                raise Failed(f"there is no file {path!r} in {self.folder}")
            return [_text(self.shown(full)), _image(full)]
        if full.lower().endswith(".pdf"):
            return self._pdf_pages(full)
        full = self.built(path)
        if what not in ("pictures", "sheets", "all"):
            raise Failed(f"what is 'pictures', 'sheets' or 'all', not {what!r}")
        with tempfile.TemporaryDirectory() as tmp:
            report = os.path.join(tmp, "r.json")
            done = self.command(["report", full, "--report", report, "--render", os.path.join(tmp, "out")])
            if not os.path.isfile(report):
                raise Failed(done.stderr.strip() or done.stdout.strip() or "the report was not written")
            with open(report, encoding="utf-8") as f:
                r = json.load(f)
            pictures = [p for p in r.get("pictures", []) if os.path.isfile(p)]
            sheets = [(d["id"], d["png"]) for d in r.get("drawings", []) if d.get("png") and os.path.isfile(d["png"])]
            # (The three views from the sides say little more than the one from the corner, four
            # pictures at once cost the reader: all of them where asked for by name.)
            content = []
            if what in ("pictures", "all"):
                for p in pictures if what == "all" else pictures[:1]:
                    name = os.path.splitext(os.path.basename(p))[0]
                    content += [_text(f"{self.shown(full)}: {name}"), _image(p)]
            if what in ("sheets", "all"):
                for id_, p in sheets:
                    content += [_text(f"{self.shown(full)}: drawing {id_}"), _image(p)]
            if not content:
                has = f"{len(pictures)} pictures, {len(sheets)} drawing sheets"
                raise Failed(f"{self.shown(full)} has no {what} to show ({has})"
                             + ("" if r.get("failed_steps", 0) == 0 else f"; {r['failed_steps']} of its steps failed: see `check`"))
            if what == "pictures" and sheets:
                content.append(_text(f"It has {len(sheets)} drawing sheet(s): look(path, what='sheets') shows them."))
            if what == "all" and not sheets:
                content.append(_text("It has no drawing sheets: p.drawing(...) in the script, built with render=True, makes them."))
            return content

    def _pdf_pages(self, full: str) -> list:
        from . import _images
        if not os.path.isfile(full):
            raise Failed(f"there is no file {self.shown(full)!r} in {self.folder}")
        if not _images.poppler_available():
            raise Failed("showing a PDF needs poppler's pdftoppm on the PATH (apt install poppler-utils, "
                         "brew install poppler); a built .wpc file's sheets show without it: look(part.wpc, what='sheets')")
        with tempfile.TemporaryDirectory() as tmp:
            done = subprocess.run(["pdftoppm", "-png", "-r", "100", "-l", "6", full, os.path.join(tmp, "page")],
                                  capture_output=True, text=True)
            pages = sorted(os.listdir(tmp))
            if not pages:
                raise Failed(done.stderr.strip() or f"{self.shown(full)} has no pages")
            content = []
            for n, page in enumerate(pages, 1):
                content += [_text(f"{self.shown(full)}: page {n}"), _image(os.path.join(tmp, page))]
            return content

    def tool_check(self, path: str, margin: float = 0.05) -> list:
        """What a built .wpc file holds and what is wrong with it: its steps (failed ones with the
        reason), bodies with their volumes, mass, lint, the drawings' problems, and of an assembly the
        placed parts that stand in one another and the parts that cannot be put in by its instructions.

        path: A .wpc file in the work folder.

        margin: Overlaps shallower than this many millimetres are let pass (0.05 if not said).
        """
        full = self.built(path)
        with tempfile.TemporaryDirectory() as tmp:
            report = os.path.join(tmp, "r.json")
            done = self.command(["report", full, "--report", report])
            lines = [(done.stdout + done.stderr).rstrip()]
            if not os.path.isfile(report):
                raise Failed(lines[0] or "the report was not written")
            with open(report, encoding="utf-8") as f:
                r = json.load(f)
            wrong = r.get("failed_steps", 0) > 0
            for d in r.get("drawings", []):
                for p in d.get("problems", []):
                    lines.append(f"drawing {d['id']}: {p}")
            if r.get("placed") and not wrong:
                out = os.path.join(tmp, "overlaps.json")
                done = self.command(["overlaps", full, "--margin", str(float(margin)), "--json", out])
                if os.path.isfile(out):
                    with open(out, encoding="utf-8") as f:
                        found = json.load(f)
                    lines.append(f"\noverlaps (deeper than {margin} mm): " + ("none" if not found else str(len(found))))
                    for o in found:
                        at = [round(c, 1) for c in o["at"]]
                        lines.append(f"  {o['a']} stands in {o['b']} ({o['points']} points, at {at})")
                    wrong = wrong or bool(found)
                else:
                    lines.append("\noverlaps: " + (done.stderr.strip() or done.stdout.strip()))
                if r.get("instructions"):
                    out = os.path.join(tmp, "ways.json")
                    done = self.command(["check", full, "--json", out])
                    if os.path.isfile(out):
                        with open(out, encoding="utf-8") as f:
                            ways = json.load(f)
                        clashes = [(s["step"], p["part"], c) for s in ways for p in s["parts"] for c in p["clashes"]]
                        lines.append(f"\nassembly ({len(ways)} steps): "
                                     + ("every part goes in freely" if not clashes else f"{len(clashes)} part(s) do not go in freely"))
                        for step, part, c in clashes:
                            lines.append(f"  step {step!r}: {part} goes through {c['with'] or 'the assembly itself'} "
                                         f"on its way in ({c['points']} points)")
                        wrong = wrong or bool(clashes)
                    else:
                        lines.append("\nassembly: " + (done.stderr.strip() or done.stdout.strip()))
                else:
                    lines.append("\nassembly: no instructions in the file (asm.instructions(...) in the script), "
                                 "so whether the parts can be put in was not checked")
            return [_text("\n".join(lines))], wrong

    def tool_export(self, path: str, to: str) -> list:
        """Writes a built .wpc file's solids as a file for other programs, its kind by the ending of
        `to`: STEP (.step) or IGES (.igs), or a mesh (.stl, .3mf, .obj, .ply, .off, .glb, .gltf, .amf,
        .wrl, .x3d, .dae, .usda; of an assembly with the parts placed in it). Or, with `to` ending in
        .mp4, its assembly instructions as a film (needs ffmpeg and takes minutes).

        path: A .wpc file in the work folder.

        to: The file to write: name.step, name.stl, ..., or name.mp4.
        """
        full, out = self.built(path), self.path(to)
        kind = os.path.splitext(out)[1].lower()
        os.makedirs(os.path.dirname(out), exist_ok=True)
        if kind in MODEL_FILES:
            done = self.command(["export", full, "-o", out])
        elif kind == ".mp4":
            import shutil
            if not shutil.which("ffmpeg"):
                raise Failed("the assembly film needs ffmpeg on the PATH")
            done = self.command(["report", full, "--video", out], timeout=3600.0)
        else:
            raise Failed(f"`to` ends in one of {', '.join(MODEL_FILES)} (the solids) or in .mp4 (the assembly "
                         f"instructions as a film), not {kind!r}. Drawings and instruction pages are PDFs a build with "
                         "render=True writes into <file>.views/")
        if done.returncode != 0 or not os.path.isfile(out):
            raise Failed((done.stderr.strip() or done.stdout.strip() or "nothing was written"))
        return [_text(f"wrote {self.shown(out)} ({os.path.getsize(out)} bytes)")]

    def tool_open(self, path: str | None = None) -> list:
        """Starts the Workpiece desktop app on the user's screen, with a built .wpc file if `path` is
        said, so they can turn it, read its drawings and change it by hand.

        path: A .wpc file in the work folder.
        """
        args = [self.built(path)] if path else []
        # (A window that is open already shows it: no second one.)
        if args and _app_asked("open", {"path": args[0]}):
            return [_text(f"the open Workpiece window shows {self.shown(args[0])}")]
        try:
            app = _bin.app()
        except RuntimeError as e:
            raise Failed(str(e)) from None
        if sys.platform not in ("win32", "darwin") and not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
            raise Failed("there is no display here to show the app on; the file is at " + (args[0] if args else self.folder))
        flags = {"creationflags": 0x00000008 | 0x00000200} if sys.platform == "win32" else {"start_new_session": True}
        subprocess.Popen([app, *args], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, cwd=self.folder, **flags)
        return [_text("the Workpiece app is starting" + (f" with {self.shown(args[0])}" if args else ""))]

    def tool_files(self) -> list:
        """The files in the work folder (where scripts run and what paths without a folder are in)."""
        found = self._listing()
        lines = [f"work folder: {self.folder}"] + [f"  {f}" for f in found[:300]]
        if len(found) > 300:
            lines.append(f"  ... and {len(found) - 300} more")
        if not found:
            lines.append("  (empty)")
        return [_text("\n".join(lines))]

    def _stamps(self) -> dict:
        """The work folder's files with when they were written and how long they are."""
        found = {}
        for at, folders, files in os.walk(self.folder):
            folders[:] = [d for d in folders if d not in SKIPPED]
            if at[len(self.folder):].count(os.sep) >= 4:
                folders[:] = []
            for f in files:
                full = os.path.join(at, f)
                try:
                    st = os.stat(full)
                except OSError:
                    continue
                found[self.shown(full)] = (st.st_mtime_ns, st.st_size)
                if len(found) >= 5000:
                    return found
        return found

    def _listing(self) -> list:
        return sorted(self._stamps())

    # ----- what the tools are, as the protocol lists them -----------------------------------

    def tools_list(self) -> list:
        return [{"name": t["name"], "description": t["description"], "inputSchema": t["inputSchema"]}
                for t in _tool_specs(type(self))]

    def call(self, name: str, arguments: dict) -> dict:
        spec = next((t for t in _tool_specs(type(self)) if t["name"] == name), None)
        if spec is None:
            raise KeyError(name)
        try:
            known = spec["inputSchema"]["properties"]
            unknown = [a for a in arguments if a not in known]
            missing = [a for a in spec["inputSchema"]["required"] if arguments.get(a) in (None, "")]
            if unknown or missing:
                raise Failed((f"{name} has no argument {', '.join(unknown)}. " if unknown else "")
                             + (f"{name} needs {', '.join(missing)}. " if missing else "")
                             + f"Its arguments: {', '.join(known) or 'none'}")
            made = getattr(self, spec["method"])(**{k: v for k, v in arguments.items() if v is not None})
            content, wrong = made if isinstance(made, tuple) else (made, False)
            return {"content": content, "isError": bool(wrong)}
        except Failed as e:
            return {"content": [_text(str(e))], "isError": True}
        except Exception as e:  # a tool's own fault: said to the agent, the server goes on
            return {"content": [_text(f"{name} failed: {type(e).__name__}: {e}")], "isError": True}

    # ----- the protocol ---------------------------------------------------------------------

    def answer(self, message: dict):
        """What goes back for one message: a result, or None for what asks for none."""
        method, params = message.get("method"), message.get("params") or {}
        if method == "initialize":
            asked = params.get("protocolVersion")
            return {"protocolVersion": asked if asked in PROTOCOLS else PROTOCOLS[0],
                    "capabilities": {"tools": {}, "prompts": {}},
                    "serverInfo": {"name": "workpiece", "title": "Workpiece CAD", "version": _bin.__version__},
                    "instructions": INSTRUCTIONS + f"\nThe work folder is {self.folder}."}
        if method == "ping":
            return {}
        if method == "tools/list":
            return {"tools": self.tools_list()}
        if method == "tools/call":
            return self.call(params.get("name"), params.get("arguments") or {})
        if method == "prompts/list":
            return {"prompts": [{"name": "design", "title": "Design something buildable",
                                 "description": "Designs a part or a product with drawings, bill of materials and assembly instructions.",
                                 "arguments": [{"name": "what", "description": "What to design.", "required": True}]}]}
        if method == "prompts/get":
            if params.get("name") != "design":
                raise KeyError(params.get("name"))
            what = (params.get("arguments") or {}).get("what", "")
            return {"description": "Design something buildable with Workpiece",
                    "messages": [{"role": "user", "content": _text(DESIGN_PROMPT.format(what=what))}]}
        if method in ("resources/list", "resources/templates/list"):
            return {"resources": []} if method == "resources/list" else {"resourceTemplates": []}
        raise LookupError(method)

    def handle(self, message) -> None:
        if not isinstance(message, dict) or "method" not in message:
            return  # (An answer to something this server never asks, or not a message.)
        asked = "id" in message
        try:
            result = self.answer(message)
            if asked:
                self.send({"jsonrpc": "2.0", "id": message["id"], "result": result})
        except LookupError as e:
            if asked:
                unknown_name = isinstance(e, KeyError)
                self.send({"jsonrpc": "2.0", "id": message["id"], "error": {
                    "code": -32602 if unknown_name else -32601,
                    "message": f"unknown name {e}" if unknown_name else f"method not found: {message['method']}"}})
        except Exception as e:
            if asked:
                self.send({"jsonrpc": "2.0", "id": message["id"],
                           "error": {"code": -32603, "message": f"{type(e).__name__}: {e}"}})

    def send(self, message: dict) -> None:
        line = (json.dumps(message, ensure_ascii=False, separators=(",", ":")) + "\n").encode("utf-8")
        with self._write_lock:
            self._out.write(line)
            self._out.flush()

    def serve(self, inp=None, out=None) -> None:
        """Answers messages until the input ends. A tool call runs beside the reading, so a ping
        is answered while a script runs."""
        inp = inp or sys.stdin.buffer
        self._out = out or sys.stdout.buffer
        # (Whatever prints by mistake goes to the log, not into the protocol's stream.)
        sys.stdout = sys.stderr
        running = []
        for raw in inp:
            raw = raw.strip()
            if not raw:
                continue
            try:
                message = json.loads(raw.decode("utf-8"))
            except (ValueError, UnicodeDecodeError):
                self.send({"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "parse error"}})
                continue
            for one in message if isinstance(message, list) else [message]:
                if isinstance(one, dict) and one.get("method") == "tools/call":
                    worker = threading.Thread(target=self.handle, args=(one,), daemon=True)
                    worker.start()
                    running.append(worker)
                else:
                    self.handle(one)
        for worker in running:
            worker.join(timeout=30)


# The JSON Schema types of the Python types the tools' arguments are annotated with.
_JSON_TYPES = {str: "string", float: "number", int: "integer", bool: "boolean", list: "array", dict: "object"}


def _tool_specs(cls) -> list:
    """The tools `cls` has, as the protocol lists them (with the method's name): made of its
    `tool_<name>` methods, so a tool, its arguments and what they are said to be cannot drift
    apart from what runs. A method without a description of itself or of an argument, or with an
    argument of a type that has no JSON Schema type, is a mistake that shows the first time the
    tools are listed (and in the tests)."""
    made = _SPECS.get(cls)
    if made is not None:
        return made
    import inspect
    made = []
    for attr, method in vars(cls).items():
        if not attr.startswith("tool_") or not callable(method):
            continue
        name = attr[len("tool_"):]
        doc = inspect.getdoc(method)
        if not doc:
            raise TypeError(f"the tool {name} ({cls.__name__}.{attr}) says nothing of what it does: give it a docstring")
        params = [p for p in inspect.signature(method).parameters.values() if p.name != "self"]
        does, said = _doc_parts(doc)
        properties, required = {}, []
        for p in params:
            if p.name not in said:
                raise TypeError(f"the tool {name} says nothing of its argument {p.name!r}: "
                                f"a paragraph `{p.name}: what it is` in its docstring")
            properties[p.name] = {**_json_type(p.annotation, name, p.name), "description": said[p.name]}
            if p.default is inspect.Parameter.empty:
                required.append(p.name)
        stray = sorted(set(said) - set(properties))
        if stray:
            raise TypeError(f"the tool {name}'s docstring speaks of {', '.join(stray)}, which it does not take")
        made.append({"name": name, "method": attr, "description": does,
                     "inputSchema": {"type": "object", "properties": properties, "required": required}})
    _SPECS[cls] = made
    return made


_SPECS: dict = {}


def _doc_parts(doc: str) -> tuple:
    """A tool's docstring as what the tool does (its first paragraph) and, by argument, what that
    argument is (each paragraph after it: `name: what it is`)."""
    import re
    first, *rest = [" ".join(line.strip() for line in p.strip().splitlines()) for p in doc.split("\n\n") if p.strip()]
    said = {}
    for text in rest:
        m = re.match(r"([A-Za-z_]\w*): (.+)", text)
        if not m:
            raise TypeError(f"{text[:60]!r}: after what a tool does, its docstring has a paragraph "
                            "`argument: what it is` for each argument, and nothing else")
        said[m.group(1)] = m.group(2)
    return first, said


def _json_type(annotation, tool: str, arg: str) -> dict:
    """The JSON Schema type of an argument annotated `annotation`: a type of `_JSON_TYPES`, or a
    `typing.Literal` of values (an `enum`), optional ones with `| None`. (Annotations are strings
    here, `from __future__ import annotations`: read without `typing.get_type_hints`, which cannot
    read `X | None` before Python 3.10.)"""
    said = [part.strip() for part in str(annotation).split("|")] if isinstance(annotation, str) else [annotation]
    said = [part for part in said if part not in ("None", type(None))]
    if len(said) == 1:
        hint = eval(said[0], globals()) if isinstance(said[0], str) else said[0]
        if typing.get_origin(hint) is typing.Literal:
            values = list(typing.get_args(hint))
            return {"type": _JSON_TYPES[type(values[0])], "enum": values}
        if hint in _JSON_TYPES:
            return {"type": _JSON_TYPES[hint]}
    raise TypeError(f"the tool {tool}'s argument {arg} is annotated {annotation!r}, which has no JSON Schema type here")


def _app_asked(tool: str, arguments: dict) -> bool:
    """Has the Workpiece window that is open (it listens on this machine, see `workpiece mcp`)
    do `tool`; whether there is one and it did."""
    import urllib.request
    port = os.environ.get("WORKPIECE_MCP_PORT", "47821")
    if not port.isdigit():
        return False
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": {"name": tool, "arguments": arguments}}).encode("utf-8")
    request = urllib.request.Request(f"http://127.0.0.1:{port}/mcp", data=body,
                                     headers={"Content-Type": "application/json"})
    try:
        # (Past any proxy the environment names: the window is on this machine.)
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with opener.open(request, timeout=120) as answer:
            said = json.loads(answer.read().decode("utf-8"))
        return not said.get("result", {}).get("isError", True)
    except (OSError, ValueError):
        return False


def _work_folder(said: str | None) -> str:
    said = said or os.environ.get("WORKPIECE_MCP_DIR")
    if said:
        folder = os.path.abspath(os.path.expanduser(said))
    else:
        folder, home = os.path.abspath(os.getcwd()), os.path.abspath(os.path.expanduser("~"))
        root = os.path.dirname(folder) == folder
        if root or folder == home or not os.access(folder, os.W_OK):
            folder = os.path.join(home, "workpiece-designs")
    os.makedirs(folder, exist_ok=True)
    return folder


def main(argv: list | None = None) -> int:
    import argparse
    ap = argparse.ArgumentParser(prog="workpiece-mcp", description="Workpiece as a Model Context Protocol server "
                                 "(standard input and output). Register it with your agent: "
                                 "claude mcp add workpiece -- workpiece-mcp")
    ap.add_argument("--dir", help="the work folder: where scripts are written and run (default: the folder it is started in)")
    ap.add_argument("--version", action="version", version=f"workpiece-mcp {_bin.__version__}")
    a = ap.parse_args(sys.argv[1:] if argv is None else argv)
    if sys.stdin.isatty():
        print("workpiece-mcp speaks the Model Context Protocol on standard input and output: an agent's program "
              "starts it.\n  claude mcp add workpiece -- workpiece-mcp\n  codex mcp add workpiece -- workpiece-mcp\n"
              '  {"mcpServers": {"workpiece": {"command": "workpiece-mcp"}}}', file=sys.stderr)
    try:
        Server(a.dir).serve()
    except (BrokenPipeError, KeyboardInterrupt):
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())

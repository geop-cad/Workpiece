# Workpiece

**Open-source CAD, remixed for the age of agents.**

The best ideas from the CAD programs you know, in one open app. Your AI agent designs the part, and Workpiece checks the work.

[![CI](https://github.com/geop-cad/Workpiece/actions/workflows/ci.yml/badge.svg)](https://github.com/geop-cad/Workpiece/actions/workflows/ci.yml)
[![PyPI](https://img.shields.io/pypi/v/workpiece)](https://pypi.org/project/workpiece/)
[![Licence: MIT or Apache-2.0](https://img.shields.io/badge/licence-MIT%20or%20Apache--2.0-blue)](#licence)
[![Discord](https://img.shields.io/badge/chat-Discord-5865F2)](https://discord.gg/btRDgrcwJ5)

[![An RC car, a drone, a tug and an aeroplane, designed by AI agents in Workpiece](hosts/website/frontend/assets/blog/four-rc-vehicles/four.jpg)](https://workpiece.dev/blog/four-rc-vehicles)

**[Try it in your browser](https://workpiece.dev/app/)** · [Website](https://workpiece.dev/) · [Documentation](https://workpiece.dev/docs/) · [Examples](https://workpiece.dev/examples/) · [Learn](https://workpiece.dev/learn) · [For teams](https://workpiece.dev/teams) · [Blog](https://workpiece.dev/blog/) · [Discord](https://discord.gg/btRDgrcwJ5)

A part is a list of steps (sketches with constraints, extrudes, fillets, holes, patterns, drawings) that Workpiece applies in order to build solids on NURBS geometry. Change an early step and the ones after it are rebuilt. The same part can be edited in the app, written as a Python script, placed in an assembly and drawn on an ISO sheet.

The four vehicles above were designed by AI agents: [the post](https://workpiece.dev/blog/four-rc-vehicles) has their films, and [an earlier one](https://workpiece.dev/blog/three-machines-in-an-evening) has three machines with their drawings and parts lists.

## The agent designs, Workpiece checks

AI agents make plausible mistakes. The first draft of the drone had 33 clashes, wires through its canopy among them; the finished one has none.

| First draft: `33 pair(s)` | Now: `0 pair(s)` |
|---|---|
| ![Wires come out through the side of the canopy](hosts/website/frontend/assets/check-before.webp) | ![The wires leave the canopy through its openings](hosts/website/frontend/assets/check-after.webp) |

- **Does it build?** Every step says whether it worked, and why if it did not.
- **Is it fully defined?** Each sketch says what is still free to move.
- **Does it fit?** Parts that stand in one another are found, and wires that run through them.
- **Can it be put together?** A part with no way in at its step of the assembly is named.
- **Is the drawing right?** Problems on a sheet are listed.
- **What does it look like?** The agent gets pictures to look at, and what it does in the app can be undone.

These checks are about geometry, fit and drawings. They do not say whether a part is strong enough or a design does its job.

> **Status: early.** A working prototype. The `.wpc` file format and the APIs are not stable yet. [`Ribbon.md`](Ribbon.md) lists per feature what is built and what is not.

## Get started

```bash
pip install workpiece
python -m workpiece          # the desktop app
```

The wheel brings the desktop app and the `workpiece` command line for Linux, Windows and macOS. Archives of the programs alone are on the [releases page](https://github.com/geop-cad/Workpiece/releases).

A part from Python:

```python
from workpiece import Part

p = Part()
s = p.sketch("XY")
r = s.rect("a", 0, 0, 60, 40)
s.coincident(r.points[0], s.origin)
s.distance_u(r.points[0], r.points[1], 60)
s.distance_v(r.points[1], r.points[2], 40)
p.extrude(s, 10)
p.build("plate.wpc").show()
```

`python -m workpiece.tools help` is the guide to the Python layer, by topic, and `python -m workpiece.tools examples` lists worked examples, from single parts to whole products.

**Or let your agent do it.** Copy [the prompt](https://workpiece.dev/download#agent), paste it into Claude Code, Codex or another coding agent, and type what you want built after it. It installs Workpiece, reads the examples, and leaves you a folder with the drawings, the bill of materials and the assembly video.

**Or connect your agent to the app.** The running Workpiece window is an [MCP](https://modelcontextprotocol.io) server: the agent sees the part that is open, adds and changes steps, asks what faces and edges are called, looks at the model from any side, and everything it does shows in the window and can be undone. File → Connect an agent has the line to copy for your agent, or:

```sh
claude mcp add workpiece -- workpiece-app mcp     # Claude Code; starts the app if it is not running
```

The app is one file that is everything: the window, the command line (`Workpiece.exe make ...`), the server (`Workpiece.exe mcp`) and the Python layer for scripts. Building step by step needs nothing else; running whole scripts through it needs a Python on the machine. On a machine without a screen, `workpiece-mcp` (from `pip install workpiece`) is a server without the window.

## What it does

- **Parametric modelling.** Extrude, revolve, sweep, loft, shell, draft, rib; fillets and chamfers on any NURBS edge; holes and threads to the standards; booleans that are refused with a reason when they cannot be done exactly.
- **A constraint sketcher** with driving dimensions, tolerances, and a count of the degrees of freedom left.
- **Assemblies** with mates, joints that move, standard parts, cables, and a check for parts that stand in one another.
- **ISO drawings from the same script**: projected, section and detail views, dimensions with tolerances, datums, balloons and parts lists, exported as PDF and DXF.
- **Assembly instructions and their video**, worked out from the assembly's history.
- **Tutorial films**, worked out from a part file: the app made to click through how it is modelled, and a check that it can be ([how](docs/book/src/tutorial-films.md)).
- **Sheet metal**: flange, bend, unfold, flat pattern.
- **Exchange**: STEP and IGES in and out; meshes out as STL, 3MF, OBJ, PLY, OFF, glTF/GLB, AMF, VRML, X3D, COLLADA and USD, and in from STL, 3MF, OBJ, PLY, OFF, AMF and glTF/GLB. `workpiece export part.wpc -o part.stl` picks the format by the file's ending.
- **Parts of other CAD programs** (desktop application only): File, Open reads SolidWorks, Fusion, Inventor, NX, Creo, CATIA, Solid Edge, FreeCAD and Onshape parts, with their history where all of it can be made again, else as a fixed shape. No assemblies yet, and nothing is written back to these formats.
- **Its own kernel** in Rust: B-reps on NURBS, [measured with other people's test suites](https://workpiece.dev/benchmarks).

The full list is on [the features page](https://workpiece.dev/docs/features.html).

| The aeroplane | The steam engine, cut open | The espresso machine |
|---|---|---|
| ![The aeroplane in Workpiece](hosts/website/frontend/assets/blog/three-machines/plane-app.webp) | ![The steam engine in section](hosts/website/frontend/assets/blog/three-machines/steam-app.webp) | ![The espresso machine with its cover lifted](hosts/website/frontend/assets/blog/three-machines/espresso-app.webp) |

## Build from source

You need Rust 1.95 or newer ([rustup](https://rustup.rs/)) and a C compiler.

```bash
git clone https://github.com/geop-cad/Workpiece.git
cd Workpiece
cargo run --release -p workpiece-app               # the desktop app
cargo build --release -p workpiece-cli             # the command line, target/release/workpiece
```

[The install page](https://workpiece.dev/docs/install.html) has the system libraries the app needs on Linux, and how to run the command line and the Python layer from a checkout.

## Repository

<details>
<summary>What is in each folder</summary>

| Folder | What is in it |
|---|---|
| `core/` | The modelling core: the world (topology, datums, profiles), references, the operation trait, the builder, the registry. `core/derive` has its derive macros. |
| `lib/` | Geometry libraries without operations: `boolean` (booleans on NURBS B-reps), `shape` (sweeps, blends, offsets, shells), `solver` (the constraint solver), `render` (a small path tracer). |
| `ops/` | One crate per family of operations (sketch, sweep, blend, faces, bodies, features, datum, drawing, annotate, mesh, sheet metal, surface, instances, standard parts, STEP/IGES/STL/3MF import and export, appearance); `ops/testing` holds what their tests share. |
| `cad/` | Parts and the workspace that builds them (`cad-part`), the application state and view (`cad-ui`), and buffers for drawing and picking (`cad-rasterize`). |
| `hosts/` | What runs the kernel: `app` (desktop application, egui with OpenGL), `cli` (the `workpiece` command), `python` (the Python layer over the command line, with its guide and examples in `python/agent/` and the release and wheel scripts in `python/scripts/`), and `website` (the site: `frontend/` its pages and the browser build, `cloud/` what runs on Cloudflare). |
| `bench/` | Benchmarks: `boolean`, `conformance`, and `cad-vs-cad` (worked cases of the cad-vs-cad-bench data set: a drawing in, a mass out). |
| `docs/` | Documentation: [`ARCHITECTURE.md`](docs/ARCHITECTURE.md), screenshots, and the book sources (`docs/book/`). |

</details>

How the pieces fit together is in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

The kernel is also measured with other people's test suites (booleans, fillets, chamfers, STEP import): the results and how to reproduce them are in [`docs/benchmarks`](docs/benchmarks/README.md).

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Questions are welcome on [Discord](https://discord.gg/btRDgrcwJ5). Please also read the [Code of Conduct](CODE_OF_CONDUCT.md); security problems go through [`SECURITY.md`](SECURITY.md).

Workpiece is free and stays free. If it is useful to you, you can [sponsor its development on Ko-fi](https://ko-fi.com/tobiasjacob).

## Licence

Licensed under either of the Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE)) or the MIT license ([`LICENSE-MIT`](LICENSE-MIT)), at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Workpiece by you, as defined in the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or conditions.

The icons, the application icon and the example models in this repository are original to the project and are covered by the same licence. Open CASCADE, KiCad, FreeCAD, STEP and other names belong to their owners; they are named only to identify them.

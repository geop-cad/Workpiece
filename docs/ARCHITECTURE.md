# Architecture

A map of the crates and of how a part is built, for someone who wants to find their way in the code. Everything here was read from the code; the crate-level doc comments (`//!` at the top of each `lib.rs`) say more, and `cargo doc --workspace --no-deps --open` shows them.

## The idea

A **part** is a program: an ordered list of **operations** (also called steps) with arguments. Applying the operations in order to an empty **world** gives the part's geometry. The program, the parameters and a cache of solved values are what is saved in a `.wpc` file (JSON); geometry is never saved, it is rebuilt.

Beside the program a part has its **outputs** (`Part::outputs`): the steps made *of* the part that change nothing of it — drawings, renderings, assembly instructions, and in time the results of simulations (`Operation::output`). They are kept apart from the program so that none can stand between steps that build: however a part is said (a file of an older program, a script, a step added while scrubbed back), a step that is an output goes among the outputs (`Part::new`, `Part::migrated`, `Part::insert`). Each is made of the world the whole program leaves, by itself and side by side with the others (`workpiece_part::outputs::make`, through a builder that only reads), and a change to one builds nothing of the program again. The timeline shows them after the program, below a line.

A **step never depends on a later step**: a step sees only what the steps before it made. Across parts, a part never contains itself; building a part that is already being built fails.

## Crates

Dependencies point downwards in this list.

| Layer | Crate | Role |
|---|---|---|
| core | `core` (`workpiece-core`) | The world, references, the `Operation` trait, the `Builder` trait, the `Cache`, the `Registry`, widgets and handles (what a dialog and the viewport show while a step is edited), units, measures with formulas, rigid poses. |
| core | `core/derive` | `#[derive(Arguments)]`: from the fields of an operation's arguments it finds what they refer to and makes the default dialog. |
| lib | `lib/boolean` | Booleans of solids over tolerant NURBS B-reps: finds where boundaries meet, cuts the faces, keeps the pieces. A boolean it cannot do exactly is a `Refusal` with a reason. |
| lib | `lib/shape` | Geometry that several operations share: sweeps and lofts, blends (fillet, chamfer), thickening, shelling, drafting, healing, surfaces, splitting, threads. |
| lib | `lib/solver` | The geometric constraint solver of sketches: Newton iteration with exact derivatives, least-motion solutions, diagnosis of degrees of freedom, redundant and conflicting constraints. |
| lib | `lib/render` | A small path tracer for the Render step. |
| ops | `ops/*` | One crate per family of operations. Each has a `register` function that tells the registry its operations. An operation that is a workbench of its own (a drawing) has its whole editor here. See below. |
| cad | `cad/cad-part` | `Part`, `Workspace` (parts by path), `Engine` (builds parts, with caching), the thread pool, naming fallback, material library, properties. |
| cad | `cad/cad-ui` | The application as data: `Model` (all state), `View` (derived from the model each frame), `Message` (what the view asks for). No window. |
| cad | `cad/cad-rasterize` | Turns built worlds and edit handles into triangle, line and point buffers for drawing and picking. |
| host | `hosts/app` | The desktop application: egui for the interface, OpenGL (`glow`) for the viewport. Reads and writes files; the model does not. The same crate compiled for `wasm32-unknown-unknown` is the application in the browser (`src/web.rs`, built by `hosts/website/frontend/app/build.sh`). |
| host | `hosts/cli` | The `workpiece` command: `make`, `report`, `kinds`, `library`, `materials`. |
| bench | `bench/boolean`, `bench/conformance` | Benchmarks, outside `cargo test`. |

The operation crates (`ops/`): `sketch`, `sweep`, `features` (holes, threads), `blend`, `faces`, `bodies`, `datum`, `surface`, `sheet-metal`, `annotate`, `drawing`, `appearance`, `mesh`, `step` (STEP, IGES, STL and 3MF in, STEP, IGES, STL and 3MF out), `instances` (placing parts, joints), `fasten` (screws through a stack of placed parts, with their holes), `standard` (screws, nuts, washers, bearings). `ops/testing` is only for their tests.

## The world

`core/src/world` holds everything a part is made of:

- `topo`: one boundary representation, a coedge-based B-rep (Body, Lump, Shell, Face, Loop, Coedge, Edge, Vertex) in arenas with typed ids, with NURBS geometry only (no analytic surface types), one scalar tolerance per vertex, edge and face, and persistent names.
- Datums (planes, axes, frames), profiles (a sketch's solved curves and the regions they bound), annotations (dimensions, tolerances, notes), looks (materials and colours), threads, views and visibility.
- Instances of other parts, joints and couplings (assemblies).

## Operations, builder, outputs

A step of a part's program is a `Step<Args>` (`core/src/operation.rs`): an id, and the arguments of an operation. An operation is its arguments type: it derives `Arguments` (what the fields refer to, the default dialog, and the check that what has to be picked is picked) and implements the `Operation` trait, which is

- `KIND`: what a part's file calls steps of this kind (`"Extrude"`); it stays when the type is renamed.
- `make(&self, id, builder) -> Made`: what a step with these arguments makes. `Made` lists it: bodies (by name), datums, profiles, annotations, looks, instances, joints, what to keep in the cache, and which bodies are removed. The builder puts it into the world (`Made::put`). **An operation changes nothing itself**: `make` is a function of the arguments and of what it reads through the builder.
- optionally `summary`, `visualize_edit` with an `EditState` (the tool in use while editing, not saved), and what the step depends on outside its part (`placed`, `files`).

What a step shows while it is edited is an `EditVisualization`: a dialog of widgets, handles in the 3D view, and where the dialog stands (`Placement`): in a popup, in the ribbon (a sketch), or — a **workbench** — in the ribbon with a `Board` in place of the model: a flat sheet the step draws true to size and takes every pointer event of (`core/src/handles/board.rs`). A drawing is edited on one, and all of its editor is in `ops/drawing/src/bench`: the sheet's tools, what the pointer picks and drags, the panel of what is selected, the sheet templates. The interface and the host know none of it; they show boards and send what the pointer does on them.

A step's edit can also say what the part says of itself (`Edit::properties`: a cell of a title block) and what all steps of its kind share across the workspace (`Edit::shared`, read back as `Facts::shared`: the sheet templates). The workspace keeps the latter by kind, without knowing what it is.

A step can carry out what another step says (`Operation::carries_out`): a wire harness is said once, in the diagram of a Harness step (`core/src/world/harness.rs`, `ops/cable/src/harness`), and the steps after it that place a component, designate a part as one or route a wire name it and what of it they do. The world a step is edited in has nothing of the steps after it; the diagram learns what is placed and routed from `Facts::carried_out`. A step that names others other than by a reference follows their renaming in `Operation::follow`. What goes together is data: the known connectors are a table (`core/src/world/wiring.rs`), and a harness has `Rules` over it — connectors of its own, and pairs that go together or do not — by which every connector in it is read. A part whose port has a connector of its own carries that with the port; the harness takes it up with the component.

The `Builder` trait is what an operation sees: the world, the cache, the part's parameters, the other parts (`build(path)`), and the earlier steps — all to read. Reads go through the builder, which can note them in a `Trace` (what the step read). Its one way of changing the world is `put`, which takes what a step made. Two implementations: the engine's (in `cad-part`), and `Standalone`, which applies operations to a lone world for tests.

**References** (`core/src/reference.rs`) point into the world by name, never by arena id, and are typed by what they must resolve to (`Reference<DatumPlane>` accepts a datum plane, a frame's plane or a planar face). Faces and edges are named after the operation that made them (`extrude2/side/e7`). Renaming a step follows through its references.

**Naming fallback** (`cad/cad-part/src/naming.rs`): when the history upstream changes so that a named piece comes about another way, the part's cache remembers where each referred piece was, and the nearest piece of the same kind is taken in its place if it is clearly the one. Otherwise the step fails.

## The cache

`Cache` (`core/src/builder.rs`) is a map from names (`sketch1/p3`) to numbers: what an operation solved the last time (a sketch's points, an assembly's poses). It is **an input of the build**, saved in the part file: constraints often have several solutions, and the one a build finds depends on where it starts. Once it holds a solution, that solution stays the starting point. It is not a disposable memo table.

## The engine

`cad/cad-part/src/engine.rs` builds parts and no more than it must.

- Everything is keyed by what it is made from: the steps so far (their arguments), the parameters, the cache entries the steps start from, the placed parts (recursively) and the files read. These are hashed into a key, step after step, and the world after every step is kept under its key. A build finds the longest kept prefix of its steps and applies only what comes after.
- A step is skipped even inside that when what it read (from the `Trace`) is unchanged; `effect.rs` keeps what a step did so it need not be applied again.
- Parts that a part places are built side by side on a work-stealing `Pool`. A `Cancel` stops a build at the next checkpoint a step passes; a step that panics is a step that failed.
- Poses of an assembly (worked out from joints) are computed after the last step on a copy, so dragging a part does not invalidate what is drawn.

## Assembly features

A step of an assembly may edit placed parts: a cut whose target is a placed part's body, a fillet of its edge, fasteners through several. Nothing marks it as such: it is an *assembly feature* when one of the things it changes (`Arguments::edits`, the fields marked `#[arg(edits)]`) is a `Source::Placed`. Each part it edits has a step of its own for it, `AssemblyFeature { assembly, feature }`: the assembly's file (relative to the part's, as placed parts are) and the feature's id. That step says *when* in the part's program the edit comes; what the edit is, only the assembly says. The two are kept together by `Workspace::follow` (`cad/cad-part/src/features.rs`) with every change; where they do not match, as after a merge of one file only, the step that lacks its counterpart fails and says which.

- **Stages.** `features::Plan` says which version of each part an assembly needs before each of its steps: a part is placed as it is before its first step for that assembly, stands before the feature in question when that is made, and is whole after the last. So the poses of an assembly depend on nothing its features do, and a reference to something made later is refused with that reason.
- **The combined step.** The feature is made once for each part, in the assembly's world with the bodies it edits moved in (`borrow.rs`, under names like `cover:body`), and what it did to a part's bodies is moved back into that part, named after the part's step. Its other results (screws, bodies of its own) are the assembly's. It is made in all the parts and the assembly or in none: a part's step also fails, with the same reason, where the feature cannot be made in another part or in the assembly (`Run::made_whole`, worked out once and kept).
- **Building.** To build a part with such a step, the engine builds the assembly up to the feature, which builds the other parts up to theirs. Each of these is a build of its own with its own key, kept like any other: a change after the feature in a part builds neither the assembly nor the other parts again.
- **Circles.** The order of features in every part and assembly involved is a graph; `features::check` looks for a circle in it before anything is built, and the error names the features and the parts that order them so (`WorkspaceError::Deadlock`), on the first step that cannot be made of whichever part is built. The model refuses a change that would make one. So no build ever waits for itself.
- **Refused**, with a message: editing a part of a sub-assembly (open that, and edit it there), a pattern's copy or a mirror image (they follow the part they are of), a standard part, a STEP file.

## The registry

`core/src/registry.rs`: each operations crate has `register(&mut Registry)`, which says, for each operation, its kind (the name steps have in the file), the tools that add it (label, icon, hotkey, ribbon tab and place) and the icons it draws. `cad/cad-part/src/any_operation.rs` calls every crate's `register` once and installs the result. Nothing else lists the operations: a part holds its steps as `AnyOperation`, which is any registered operation. Adding an operation means writing it in a crate and registering it there (and adding the crate to that list if it is new).

## From click to picture

In the app, each frame `cad-ui` derives a `View` from the `Model`; `hosts/app` draws it with egui. What the user does becomes `Message`s that are applied to the model after the frame. The model edits the part's program, asks the workspace to build it (`Workspace::build`, via the engine), and `cad-rasterize` turns the world into buffers that the host draws. Previews of a step being edited are built the same way on a copy.

Three things keep the interaction state small. What is true only while a step's dialog is open is one value, `EditSession` (`cad-ui/src/model/session.rs`): it starts and ends with the edit, and an edit that waits while another is made for it (a sketch drawn for an extrusion) waits whole, on a stack. What the pointer does with its button down is one `Gesture` (idle, pressed, dragging a handle, moving a part), never two. And every change is an undo step of its own, unless it says it continues the one before it (`Message::Continuing`: a value dragged or typed) or is made by a drag in the view.

## In the browser

`hosts/app` compiled for `wasm32-unknown-unknown` runs in a page (eframe's web runner, WebGL 2 through the same `glow` renderer). What differs is said in a few places, not spread through the code: `workpiece_core::files` reads and writes the files the user names, on disk or (in a browser) in memory, which is what the kernel's own reads (a placed or imported STEP file) go through too; `workpiece_core::HAS_THREADS` says whether the standard library can start threads (the drawing's views, the previews, the path tracer go to threads where it can, and are done on the page's thread where it cannot); and `hosts/app/src/web.rs` has the page: opening by `?open=`, picking local files, downloads, the start screen with the examples, the settings in local storage, and the build engine's threads. Those are Web Workers that run the same program on the page's memory (`hosts/website/frontend/app/build.sh` builds it with atomics and a shared memory, `hosts/website/frontend/app/thread.js` starts each): the host hands the engine's `Pool` a spawner (`workpiece_part::pool::set_spawner`), and the engine, its jobs, their `Cancel` and what a build hands back are the desktop's — builds run beside the interface, and the model polls for them, on both. That needs a page that is cross-origin isolated (`hosts/website/frontend/_headers`); where it is not, a build runs as it is asked for, on the page's thread. The page's thread may never wait: what it shares with the build threads it locks by spinning (`workpiece_part::pool::lock`), and it never sleeps. The standard library for this target is built with `panic=abort`, so a step that panics ends the page (it says so, from a build thread too) instead of failing as a step, and a cancelled build cannot be unwound from the middle of a step: it stops at its next step and what it made is dropped.

## The command line and Python

`hosts/cli` reads a JSON recipe (steps compactly, sketches by named points with constraints), builds the part through the same workspace, and prints a report: failed steps with reasons, each sketch's degrees of freedom, volumes after every step, and the named faces and edges. `hosts/python/workpiece/` (the `workpiece` package) writes recipes from Python and reads the report back.

## Where to start

| To | Read |
|---|---|
| add a modelling operation | `ops/appearance` (small), `core/src/operation.rs`, then register it in the crate's `lib.rs` |
| change the geometry | `lib/shape`, `lib/boolean` (`lib.rs` explains the method) |
| understand a sketch | `ops/sketch`, `lib/solver` |
| change what the app shows | `cad/cad-ui` (state and view), `hosts/app/src/ui` (drawing) |
| see how builds are reused | `cad/cad-part/src/engine.rs`, `effect.rs` |

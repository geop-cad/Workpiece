# Changelog

All notable changes to Workpiece are written here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [Semantic Versioning](https://semver.org/); before 1.0 the part file format and the APIs are not stable.

## [Unreleased]

### Added
- `workpiece_shape::knitted`: faces sewn into a solid, refused where they do not close. `workpiece_shape::whole` takes surfaces that close on themselves or come to a point: a seam is one edge walked both ways, a pole no edge at all, so the whole NURBS sphere is one face that closes, and a cone's side and the disk under it sew into the cone.
- The sweep of a solid under a slide, a turn or a screw (`workpiece_shape::moved`): everything a tool passes through as it moves, its faces' contour traced and swept, flat-faced tools exactly.
- Chamfers by a distance and an angle (the Chamfer tool's second size: Distance or Angle), on curved faces too; rounds and chamfers that grow along an edge by its length, or come to nothing at an end.
- Rounds where a curved face is one of three at a corner, and where four or more flat faces meet at an apex (a short ridge round with a ball at each end); full rounds whose two sides use up the face between them. A round along a chain of edges is one face per edge.
- Offsets past a face's bend: a face shrunk past its radius drops out, tubes round arcs narrower than the offset, a round grown by exactly its radius; offsets of curved surfaces fitted at a higher degree when their own does not fit closely, so a hollowed spheroid takes seconds, not minutes.
- Deleting faces closes over rounds and bevels about an axis, rounds that meet at a corner, flats and grooves of a shaft, and faces whose neighbours wrap past a seam.
- Sweeps of a solid under any rigid motion: turns and slides at rates that vary, nested one in another's frame (a tumble, a planet carrier, a rack rolling a gear blank); flat-faced solids exactly, curved solids by tracking their contour as it moves across them. Sweeps that fold or come back over themselves are trimmed (`passed_trimmed`), and programs of moves are swept and cut in one go (`cut_in_turn`).
- Rounds whose radius is given at places along the edge (`workpiece_shape::blend_varying`), growing evenly between them.
- Rounds of two distances (the Fillet tool's "Distances: Two"): an elliptic section across the edge.
- Sketcher: selected geometry is drawn wider on a pale band, hovered geometry wider.
- Recipes and the Python layer draw ellipses: a sketch's `ellipses` (`s.ellipse(centre, major, minor, along=)`), placed by their numbers, as the app's ellipse tool draws them (a wave generator's cam).
- The bearing catalogue has the thin-section 618 series, 61804 to 61810 (ISO 15).
- Bearings of the catalogue in full detail (the Standard part tool's Detail, `detail="Full"`): both rings with their raceways, the balls, and a rubber seal at each side in a recess of the outer ring.
- Spiral retaining rings in the catalogue: Smalley DNS for shafts (8 to 50) and DNH for bores (22 to 72), with the groove each sits in (DIN 471 and 472, `ring_groove`).
- Seals in the catalogue: O-rings (ISO 3601-1, metric 10 × 1.5 to 120 × 3, with the groove for a face seal, `o_ring_groove`) and radial shaft seals with a dust lip (DIN 3760 form AS, 20 × 32 × 7 to 100 × 120 × 12, and the 84 × 94 × 5 Harmonic Drive asks for on an SHD-25): the rubber with its lips, and in full detail the garter spring. M2.5 socket head cap screws (6 to 25 long).
- `cargo run --release -p workpiece-part --example interference -- folder assembly.wpc` says which placed parts of an assembly overlap, by how much, and which only touch.

- Curves from equations: in space (Curve → Curve from equations: x, y and z as formulas of t, in a frame) and in the sketcher (Curve from formulas: x and y of t, placed by a click, its formulas changed where it is selected; a spline through its points, closed where it ends where it starts).
- While a part builds, the corner says what it is at: the part, its step, how many of its steps are done (a bar), and how many parts build beside it (`Cancel::report`, `Model::build_activity`).
- The file dialog shows a folder: its folders first, then its part files; the folder's path above (each folder of it a step back up, Backspace goes up) and the system's places at the side (the working folder, home, desktop, documents, downloads, the drives or the root and mounted disks). A part opened in another folder makes that the working directory, as if the program had been started there (its materials and templates with it); a file named on the command line does too.
- What is selected in the view is marked in the timeline: the step that made it, or — collapsed — the step that places its part, scrolled to. The step under the pointer in the timeline shows what it made (or the part it places) highlighted in the view.

- What took a while to build is kept on disk, in `.workpiece/cache` of the working directory: a part opened again is read, not built (the first harmonic drive actuator of the robot arm: 91 s, then 2 s). Kept by the program that wrote it only (another build of it clears it away), the oldest files going past 2000 (`Engine::keep_on_disk`, `workpiece_core::world::store`: a world and the worlds placed in it as text, each once, what an operation keeps for itself written where it says how — a sketch's dimensions keep it). JSON numbers are read back exactly (`float_roundtrip`).
- Assembly instructions (Annotate → Instructions, `Part.instructions` in Python): the assembly after each step that puts parts in, what it puts in shaded blue and captioned (a standard part by its designation), 1, 4 or 9 pictures a page, shaded, as lines or as a wireframe, a camera for all and one for any step; shown page by page while edited, written as one multi-page PDF (`lay::pdf_pages`).
- ISO 286 classes u and U (a stator pressed into its housing: U6), by their own finer ranges.
- Measure (the view's Analysis menu): one or two faces, edges or points clicked, their distance (with Δx, Δy, Δz), angle, diameter, radius or length, as a Dimension step would measure them, without adding one (`workpiece_ops_annotate::measure`).
- The Python layer's `material()` takes how a material looks — `metallic`, `roughness`, `texture`, or `like=` a material of the library — not only its colour.
- Warnings: what goes wrong without failing a step is kept in the world by the step (`Made::warnings`, `World::warnings`), marked ⚠ on the step's row of the timeline (and on the row placing a part that has some), said on hover, and written by the command line (`warning <step>: …`, `warnings` in the report) and the Python layer.
- What an operation works out while it is edited and takes long can be kept on disk as well, beside what is built (`workpiece_core::kept`, by a key naming what it is made from). A drawing's views keep what they see of the model there: a drawing opened again after the program was closed is laid out from it (the harmonic drive actuator's assembly sheet: 15 s, then 2 s).
- Turntable orbit, a setting (the button under the orientation cube): dragging the view turns it about z and tilts it no further than straight down or up, keeping it upright, instead of turning it freely like a trackball.

### Changed
- A body's vertices show only while they are hovered or selected.
- The explode and motion sliders look like sliders. What an assembly measures as a whole moved from the contents panel to the Mass properties button's tip (worked out only while the Properties tab shows). The part's name above the timeline is gone; the focus inside an assembly is in the top bar, beside the file's name.
- A STEP file with solids that cannot be read is read without them, each left out with a warning that says why; only a file with none that can be read is refused.
- A step dragged near the top or the bottom of the timeline scrolls it that way, faster the nearer the edge.
- The focus button of the part that is focused releases the focus (back to the whole), and says so.
- The box that says what is building keeps its width while the names of the steps change.
- Dimensions of a sketch made by a recipe or the Python layer have their texts laid where they keep clear of the curves and of each other (`workpiece_ops_sketch::layout::spread`), not each in the middle of what it measures.
- A drawing's sheet is moved and zoomed without being laid out and tessellated again: its lines are one mesh, made again once the zoom rests; the pointer moving over it no longer lays out the whole sheet again.

### Removed
- The box, cylinder, sphere, cone and torus operations (`ops/basic-shapes`). They had no tool; a part that still holds one of them no longer opens. Sketch and extrude or revolve instead. The tests, the demo and the benchmarks build their shapes that way, or as the kernel's block (`workpiece_boolean::block`).

### Fixed
- STEP import takes each solid's tolerance from the context of the representation it is in, not the least the file declares anywhere (a model put together of parts from many places declares one for each); an edge's point is on a face's surface within it, and a loop's ends meet within it (Synapticon's Circulo 7: 57 of its 58 solids read, against 56).
- The file dialog grew taller every frame (the separator beside its places took the row's height, and the dialog grew to hold it): the row is as high as three rows of cards now.
- A joint driven to a place (a Drive step, the Motion slider) took only its own part along: what is fastened to it, and the joints a mechanism ties to it, stayed where they were (the solve started too far from them). They start moved with it now: an input turned 90° turns a 1 : 51 output 1.76°.
- The section shown in the view cut neither the ghost of the later steps (scrubbed back, or a step edited) nor, before the Section step, the model itself; and the parts around a focused part only by a section of their own. All are cut by it now, wherever the scrubber is.
- With a section shown in the view, the pointer on a cut face went through it to what is behind: the face the cut leaves on a body is that body's, and in front.
- A build pool dropped on one of its own threads waited for that thread to end, which aborted the program.
- A thread was drawn whole in a section shown in the view, on the side the section takes away too (`World::cut_away`).
- A chamfer's or round's size was said at every corner of a closed edge but the one where the edge starts and ends, where its curve on the face was walked past its end.
- An extrusion that makes a body of its own, a distance long, read every other body: it was made again whenever any of them changed.
- Volumes and areas of faces parametrised with their poles along u (a ball revolved from a half circle) were measured only to a part in a billion or so; now to about a part in 10¹⁴.
- A union of two cylinders crossing a hair deep kept only one of them; a union now never loses what is inside either solid.
- Rounds ending at a sharp inside edge ran on into each other instead of turning about its end.
- STEP export wrote a surface as a torus (or other simple surface) where it is one only over part of its span.
- A shell whose walls leave no hollow is the body as it was, not a refusal; an inward offset past a prism side's curvature meets itself in a sharp edge.
- Thicken with sharp creases: at creases that are not square each face's slab stuck out past its neighbour's.
- Deleting a flat from a ball left it short of closed.
- An assembly's section stays on while one of its parts or subassemblies is edited.
- STEP export of a sphere whose pole lies on an edge of its face (a ball bored so its rims pass through its poles, a cylinder tangent inside a ball): the file gave the sphere its own axis, and readers following the face's loops through the pole read the wrong region. The sphere is now written with an axis whose poles are off the face's edges.
- Offsetting a face beside a slanted or curved one (a cone's top, a ball's flat) stacked a straight-sided slab on it; the faces beside it now run on, or are cut back, along their own surfaces. Offsets that would change how the body is made up (a hole breaking through, a round tangent to the face) are refused.
- Drafting a cone so its side closes to a point short of its far edge returned a broken body; it is refused. A draft's result is checked to be sound before it is returned.
- Booleans could keep an edge, or two corners, closer together than their tolerances tell apart, beside walls a millionth thick; such results are merged at wider tolerances or refused. An edge left a hair off a face taken as one plane far from the origin is no longer reported off it.
- Shells far from the origin, of long thin parts with small holes at the far end, ran for minutes: surface derivatives far from the origin lost precision and the offset fit never closed. Booleans now pass over patches whose boxes do not meet, and a closed shell is not built twice.

## [0.1.0] - 2026-11-29

### Added
- The first release (0.1.0) contains: the NURBS B-rep kernel with booleans, fillets and chamfers, sweeps and lofts, shells and drafts; the sketcher with its constraint solver; the Modeling, Surfacing, Assembly, Sheet metal, Annotate and Properties tabs of the desktop app; ISO drawings with PDF and DXF export; STEP, IGES, STL and 3MF exchange; the `workpiece` command line; and the Python layer.
- Release builds for Linux x86_64, macOS (arm64 and x86_64, a `.app` in a `.dmg`) and Windows x86_64 (a zip), each with the licences and a third-party notice. They are not signed.
- The Python package `workpiece` (import name `workpiece`): wheels carry the command line and the desktop app, so `pip install workpiece` and `python -m workpiece part.wpc` need no Rust. Helpers are at `python -m workpiece.tools`.
- `--version` and `--help` on the command line and the app; the Windows app has an icon and a version resource and opens no console window.
- The first public preparation of the repository: licences (MIT or Apache-2.0), README, contribution and security documents, continuous integration, the documentation book and the website.

### Changed
- Saving a part saves everything it needs to be opened again: each part it places, in turn, that is changed or has no file is written too, a part after those it places; nothing is written over a file that is not the part's own or that changed on disk since it was read, and a failure says what was written and what not. A new part made in an assembly (Assembly → New part) is written to its file at once, beside the assembly, and the assembly must have a file first. Files are written whole or not at all.
- A part file names the parts it places relative to its own folder; the app and the command line read them so, whatever the working directory.
- What is not saved shows: a dot on the title and on each placed part in the timeline that is not saved as it is. Closing a part, opening another over it and closing the window ask first (Save all, Discard, Cancel) when work would be lost; in the browser, leaving the page asks too. A placed part opens on its own from its row in the timeline.
- A part opened from the command line counts as saved as it was read.

# Features

What works today. Grouped as the tabs of the app are (see [`Ribbon.md`](https://github.com/geop-cad/Workpiece/blob/main/Ribbon.md) for the full list, including what is not done yet).

**Modelling** (Modeling and Surfacing tabs)
- Extrude, revolve, sweep and loft (with twist and scale, coils), thicken, close surfaces into solids.
- Fillet (constant or variable radius) and chamfer on edges of any NURBS shape, shell, draft, rib, emboss and engrave.
- Holes to the sizes of the standards (clearance, counterbore, countersink, tapped) and threads, cosmetic or modelled.
- Booleans (join, cut, intersect) on tolerant B-reps; a boolean that cannot be done exactly is refused with a reason.
- Split, delete body, transform, linear, circular, path, sketch and feature patterns.
- Direct edits: move, offset, delete and replace faces.
- Datums: planes, axes and frames in several constructions; curves (projected, intersection, helix, 3D spline).
- Surfaces: boundary (fills holes too), ruled, offset (and copy), extend (and untrim), split by a sketch, curves or a plane, surface fillet.
- Polygon meshes and subdivision surfaces edited in the scene.
- Inspection: measure, mass properties, section analysis, interference and clearance, zebra and curvature display, draft analysis.
- Parameters and formulas, variants (a table of parameter values), materials with density, colour and a path-traced render step.

**Sketcher**
- Lines, arcs, circles, rectangles, slots, polygons, ellipses, splines, points and text.
- Constraints (coincident, horizontal, vertical, parallel, perpendicular, tangent, curvature, equal, midpoint, symmetric, fix, and more) and driving dimensions with tolerances, solved by the geometric solver in `lib/solver`; the sketch says how many degrees of freedom are left. Dimensions lay themselves out on asking, and one command dimensions all that is still free.
- Trim, extend, split, offset, mirror, move, copy, rotate, scale, patterns, fillets and chamfers; projection of edges and faces of the model into the sketch.

**Assemblies**
- Insert part files, STEP files and a catalogue of standard parts (ISO 4017, 4762 and 10642 screws, nuts, washers, ball bearings).
- The same catalogue has over two hundred components for planes, cars, drones, boats and robots, with their electrical ports: motors, servos, speed controllers, batteries, converters, Arduino and Raspberry Pi boards, radios, sensors, propellers, wheels, linkages.
- Wire harnesses: a diagram says the components, the types of wire and what is wired to what, and warns of plugs, voltages and currents that do not go together; connectors, types of wire and rules of one's own can be added; the assembly then places its components and routes its wires, by hand over surfaces and through holes or by finding a way round the parts, and gives their lengths. A cable that goes through a part is reported.
- Joints (rigid, revolute, slider, cylindrical, planar, ball), limits and drives, gear, rack and screw mechanisms, dragging parts within what the joints allow.
- Assembly features: extrusions, holes, booleans, fillets and other steps of an assembly that change the parts placed in it, each part having its step for them in its own history.
- Fasteners through a stack of parts: the holes in each, the screws, washers and nuts placed, as long as the stack needs.
- Parts placed by clicking a pair of faces, edges or points and choosing the joint between them, with a gizmo to move and turn the part; or with classic mates, as many as it takes: coincident, concentric, parallel, perpendicular, tangent, distance and angle.
- Pattern and mirror parts, cut and weld features across parts, interference, bill of materials, exploded view.
- Assembly instructions with their wires, as pages, played in the view and as a film; and [films of how a part is made by hand](tutorial-films.md), worked out from its file.

**Sheet metal**
- Flange, bend, unfold and flat pattern.

**Drawings to ISO**
- A drawing is a step of the part: views (projected, section, detail, pictorial), dimensions with ISO 129-1 tolerances, datums (ISO 5459), centre lines, notes, balloons, parts lists, title block templates, third-angle or first-angle projection, cosmetic threads drawn as ISO 6410 has them.
- Export as PDF and DXF.

**Exchange**
- Import: STEP (AP203, AP214 and AP242 boundary representations), IGES (trimmed surfaces and the faces of its solids), and meshes read as solids of flat faces: STL (binary and text), 3MF, OBJ, PLY (text and binary), OFF, AMF and glTF (`.glb` or `.gltf`; read as millimetres with z up; not packed with Draco). A 3MF file is what it says to build, in millimetres. The readers are held against other projects' test files: `docs/benchmarks/mesh-files`.
- Open, in the desktop application: parts of SolidWorks, Fusion, Inventor, NX, Creo, CATIA, Solid Edge, FreeCAD and Onshape. Where the sketches, extrusions, revolutions, fillets and chamfers can all be made again and come to the shape the file has, the part opens with its history; else as a fixed shape, and it says why. Assemblies are not opened, and nothing is written back to these formats.
- Export: STEP (AP214) and IGES, which keep the faces as they are; meshes of triangles as STL, 3MF, OBJ, PLY, OFF, glTF (`.glb`, `.gltf`; in metres with y up, as the format has it), AMF, VRML (`.wrl`), X3D, COLLADA (`.dae`) and USD (`.usda`), of a part's solids and of the parts placed in an assembly, each where it stands; a part's outline as G-code (`.nc`). From the window (File, Export, the kind by the name's ending), from the command line (`workpiece export part.wpc -o part.stl`) and by an agent's `export` tool.
- A mesh is made of the samples the window draws the faces with. It is closed along the edges where faces meet for most parts, and not yet for all: a part with many blends or twisted faces can come out with slits a slicer has to mend.

**Python layer and command line**
- `workpiece` (the command line) makes a part from a JSON recipe, builds it and reports what happened: which steps failed, the degrees of freedom of each sketch, the volumes after each step, the named faces and edges of the result.
- `hosts/python/workpiece/` is a small Python library over it for writing parts as scripts (`pip install workpiece` brings it with both programs). See [`hosts/python/agent/README.md`](https://github.com/geop-cad/Workpiece/blob/main/hosts/python/agent/README.md) and the four scripts in [`hosts/python/agent/examples/`](https://github.com/geop-cad/Workpiece/tree/main/hosts/python/agent/examples).

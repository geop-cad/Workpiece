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
- Constraints (coincident, horizontal, vertical, parallel, perpendicular, tangent, curvature, equal, midpoint, symmetric, fix, and more) and driving dimensions with tolerances, solved by the geometric solver in `lib/solver`; the sketch says how many degrees of freedom are left.
- Trim, extend, split, offset, mirror, move, copy, rotate, scale, patterns, fillets and chamfers; projection of edges and faces of the model into the sketch.

**Assemblies**
- Insert part files, STEP files and a catalogue of standard parts (ISO 4017 and 4762 screws, nuts, washers, ball bearings).
- Joints (rigid, revolute, slider, cylindrical, planar, ball), limits and drives, gear, rack and screw mechanisms, dragging parts within what the joints allow.
- Pattern and mirror parts, cut and weld features across parts, interference, bill of materials, exploded view.

**Sheet metal**
- Flange, bend, unfold and flat pattern.

**Drawings to ISO**
- A drawing is a step of the part: views (projected, section, detail, pictorial), dimensions with ISO 129-1 tolerances, datums (ISO 5459), centre lines, notes, balloons, parts lists, title block templates, third-angle or first-angle projection, cosmetic threads drawn as ISO 6410 has them.
- Export as PDF and DXF.

**Exchange**
- Import: STEP (AP203, AP214 and AP242 boundary representations), IGES (trimmed surfaces and the faces of its solids), STL and 3MF.
- Export: STEP (AP214), IGES, STL, 3MF; a part's outline as G-code (`.nc`).

**Python layer and command line**
- `workpiece` (the command line) makes a part from a JSON recipe, builds it and reports what happened: which steps failed, the degrees of freedom of each sketch, the volumes after each step, the named faces and edges of the result.
- `hosts/python/workpiece/` is a small Python library over it for writing parts as scripts (`pip install workpiece` brings it with both programs). See [`hosts/python/agent/README.md`](https://github.com/geop-cad/Workpiece/blob/main/hosts/python/agent/README.md) and the four scripts in [`hosts/python/agent/examples/`](https://github.com/geop-cad/Workpiece/tree/main/hosts/python/agent/examples).

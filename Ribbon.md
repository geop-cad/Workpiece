# Ribbon

What each tab of the ribbon holds. ✓ marks what is implemented. Anything noted as "not implemented" is not there.
A feature with several ways of working is one button with a mode in its dialog (a fillet's
radius / width / distance, a pattern along a line / around an axis / along a path), not one
button a way.

## Sketch
(shown while a sketch is edited)

### Sketch
- Plane ✓
- Status (degrees of freedom) ✓
- Grid ✓
- Finish sketch ✓ (the Done button, or Enter)

### Draw
- Select ✓
- Line (chains into tangent arcs) ✓
- Rectangle (corner, centre) ✓
- Circle (centre, 2-point, 3-point) ✓
- Arc (3-point, centre) ✓
- Slot ✓
- Polygon ✓
- Ellipse ✓ (an exact closed curve by its hull; no ellipse constraints)
- Spline (control points, through points) ✓
- Point ✓
- Text ✓ (the letters' outlines as lines and curves, written from a point at a height; one font; held where written, not text that can be edited afterwards)

### Constrain
- Coincident / Concentric ✓
- Horizontal, Vertical ✓
- Parallel, Perpendicular ✓
- Collinear ✓
- Tangent ✓
- Curvature (G2) ✓ (a plain spline running on from the line, arc or spline it ends on)
- Equal ✓
- Midpoint ✓
- Symmetric ✓
- Fix ✓

### Dimension
- Dimension (length, distance, angle, radius, diameter; tolerances) ✓

### Modify
- Trim ✓
- Extend ✓ (a line on to a line or circle)
- Split ✓ (a line or an arc at a point)
- Sketch fillet, Sketch chamfer ✓
- Offset ✓
- Mirror ✓
- Move (drag) / Copy / Rotate / Scale ✓
- Linear pattern, Circular pattern ✓ (free copies: not tied to their original)
- Construction ✓
- Delete ✓

### Reference
- Project (edges, faces, vertices) ✓
- Intersect ✓ (the solid bodies cut by the sketch plane, drawn once as curves of the sketch's own)
- Convert a projection into free geometry ✓

## Solid

### Construct
- Sketch ✓
- Plane ✓ (offset, midplane, at an angle, through 3 points, through an axis and a point, normal to an axis, parallel through a point, tangent to a face at a point)
- Axis ✓
- Point ✓ (a frame at a picked point: Frame's "At point")
- Datum (frame) ✓
- Curve (project onto a face) ✓ (a curve body thrown onto a face along an axis)
- Curve (intersection of two faces) ✓ (where two picked faces cross, as far as both reach)
- Curve (helix / spiral) ✓ (a helix about an axis, or a spiral whose radius grows each turn — flat, without a pitch)
- Curve (3D spline through points) ✓ (a smooth cubic spline through picked vertices, frames and places on faces; each end free, tangent (G1) or curvature (G2) continuous to an edge or axis, lying in or normal to a face or plane — a held end flipped by a button, its tangent length (fullness, 1 natural) set by a number or by dragging the arrow at the end (through the end: flipped), lying in a face turned within it by a knob in its tangent plane; Sweep can follow any curve body)

### Create
- Extrude ✓
- Revolve ✓
- SweptLoft ✓ (sections as a list — sketches, faces' outlines; curves as a list, each a path or a guide: sweep one section along a path, mitered at its corners, with twist and scale; coil around an axis: springs; loft through sections, following guide rails, leaving its first and arriving at its last section free, normal to it, or tangent (G1) / curvature (G2) continuous to a face)
- Thicken Surface ✓ (faces or a whole surface, to one side or both; rounded or sharp corners)
- Solidify Surface Patch ✓ (no step of its own: a Boundary that closes the last hole of a surface makes it a solid; Offset by 0 of surfaces that close all around copies them into a solid)
- Primitives: none on the ribbon (box, cylinder, sphere, cone and torus steps of older parts still build)
- Import (STEP ✓; IGES ✓ — trimmed surfaces (144) and the faces of IGES's own solids (186 / 514 / 510 / 508 / 504 / 502), on NURBS surfaces (128), planes (108, 190), cylinders, cones, balls and tori (192 to 198), surfaces of revolution (120), tabulated cylinders (122) and ruled surfaces between like curves (118), bounded by 126 / 110 / 100 / 102 curves, sewn into solids where they close; offset surfaces are told of and left out; STL ✓ and 3MF ✓ — a closed mesh as a solid with flat faces, up to 20 000 triangles)

### Modify
- Fillet (constant, variable; rounded / mitered corners) ✓
- Chamfer ✓
- Shell ✓ (inward; open at picked faces, or closed)
- Draft ✓ (about a neutral plane; one way or both)
- Hole ✓ (simple, counterbore, countersink, tapped; for a screw size of the standards — M1 to M64: the clearance hole fine, medium or coarse (ISO 273), the counterbore for a socket head cap screw (ISO 4762, DIN 974-1) or a hexagon head (DIN 974-2), the countersink for a socket (ISO 10642, DIN 74) or slotted/cross recessed (ISO 2009, ISO 15065) countersunk screw, the tap drill for the coarse or a fine thread (ISO 261/262) — or to sizes of its own, a plain bore with its ISO 286 class (H7, F8, …); a tapped hole's thread cosmetic by default, or modelled; a deburring chamfer where it goes in, where it comes out, or both; at the points of a sketch, on a face a distance from each of two planes, or on a face a distance from an axis at an angle around it; to a depth or through)
- Thread ✓ (on a rod or in a hole, right- or left-handed; cosmetic by default — the face stays a cylinder, the thread shows as a helix on the model and is drawn as ISO 6410 has it: narrow lines along the roots and a wide one across its end from the side, three quarters of a narrow circle along its axis, dashed where hidden, the hatching of a section running to the crests — or modelled as a V groove; the ISO metric coarse thread for the face's diameter, or a pitch and depth of its own. Not implemented: cosmetic threads of placed parts in an assembly's drawing, a thread callout (M6) as a dimension, a thread shorter than its face)
- Rib ✓ (in the plane of its sketch, to the body)
- Emboss / Engrave ✓ (the areas of a sketch onto faces, flat or curved; text once sketches have it)

- Split ✓ (a body by a plane, a flat face, or faces of any shape that go all the way through it — a surface or some of its faces; not implemented: a face by a curve)
- Delete Body ✓ (solids, surfaces, meshes)
- Boolean (join, cut, intersect) ✓
- Transform (Move, Copy, Rotate, Scale, Mirror) ✓

- Linear Pattern ✓ (of bodies: as bodies, joined, or cut out of another)
- Circular Pattern ✓
- Path Pattern ✓ (along the curves of a sketch; turned with it or upright)
- Sketch Pattern ✓ (at the points of a sketch)
- Feature Pattern ✓ (the count a whole number; what steps did to a body — holes, bosses, pockets, fillets, several at once — done again along a line, around an axis, along a path or at points; the features are told by a face of each)

### Direct Edit
- Move / Offset Face ✓ (press-pull: off themselves or along an axis; neighbours that lie along the move run on, others are left with a step)
- Delete Face ✓ (Delete on the Surfacing tab: a hole, pocket or boss whose rims each lie in one face; not implemented: rounds, or what runs into a face's edge)
- Replace Face ✓ (by a plane: a way of Move Face; not implemented: by another surface)

### Inspect
- Measure ✓ (select one thing or two: its length, area or place, their distance and angle, read in Contents)
- Mass Properties ✓ (a step on the Properties tab: mass, volume, centre of gravity, the inertia tensor and principal moments of bodies taken together, each body by its own material; shown in the view as the ellipsoid that weighs and turns alike)
- Section Analysis ✓ (the bar over the view: the model drawn cut open as a Section step of the part cuts it, chosen from a list; the step's offset is dragged by an arrow while it is edited, the model shown cut)
- Interference ✓ (select two bodies: what they have in common, or their clearance)
- Curvature / Zebra ✓ (Contents → Display → Analysis: zebra stripes mirrored in the faces, or colours by how tightly they bend; and a selected face's tightest bend radius as a reading)
- Draft Analysis ✓ (Contents → Display → Analysis → Draft: faces coloured by their draft from a pull along z; and a selected face's draft, least and most, as a reading; not implemented: other pull directions)

## Surface

### Construct
(same as Solid; Curve through points is a large button of its own here as well)

### Create
- Extrude ✓ (a sketch, or any edges and curves of the model — in space too, several at once, connected ones giving connected faces — along a picked direction: an axis, a straight edge, a plane's or flat face's normal; without one, the normal of the plane the curves lie in. As a solid only curves closed in a plane)
- Revolve ✓ (a sketch, or edges and curves as for Extrude, about the picked axis)
- SweptLoft ✓ (as the solid's, without its flat ends; also through edges and curves left open — a loft between two curves is a ruled surface; a held end can be flipped, made fuller (tangent length) and, running on from a face, turned within it: numbers, and a knob in the face's tangent plane)
- BoundarySurface ✓ (over a hole of any number of sides — edges or curves end to end, one closed edge too — each side free, tangent (G1) or curvature (G2) to the face beside it, a held side flipped, made fuller and turned within the face's tangent plane by numbers or a knob at its middle; all free and in one plane: a flat face; four free sides: the Coons patch through them exactly; others fitted, within a stated tolerance of the sides. Sewn to the surfaces whose free edges it runs along; closed all around by that, a solid — this is also Fill hole)
- SubD ✓ (a subdivision surface from a patch: a surface body, not a solid, even when it closes)
- FromSolid (copy faces) ✓ (Offset by a distance of 0)

- OffsetSurface ✓ (each face its offset, sewn where they still meet; they do not run on to each other; to the side the faces' normals point, or flipped; by 0, a copy of the faces — closed all around, a solid)

### Modify
- Split ✓ (as Emboss takes its outlines: Sketch — the areas of a sketch thrown onto the faces along its normal, only the first face they meet — or Curves on face — closed curves already on them (a projection, edges); the faces of a surface or a solid are split in place. Or Plane: a surface in two. Not implemented: by another surface)
- Trim ✓ (no step of its own: Split, then Delete what is not wanted)
- Extend ✓ (past its free edges, by a distance; or To the whole surface — Untrim: every face back to all of its surface)
- Fillet, Chamfer ✓ (the solid's steps: edges of a surface between two of its faces too; not implemented: between surfaces that do not meet in an edge)
- Delete ✓ (faces of a surface or whole surfaces; faces of a solid — a hole, a pocket, a boss — taken off and closed over: Delete Face is this button)

- Transform (Move, Copy, Rotate, Scale, Mirror) ✓ (the solid tab's Transform takes surfaces too)

### Inspect
- Measure ✓ (as for solids: a surface's area, a face's area, an edge's length, distances and angles)
- Curvature / Zebra ✓ (Contents → Display → Analysis: zebra stripes mirrored in the faces, or colours by how tightly they bend; and a selected face's tightest bend radius as a reading)
- Open Edges ✓ (select a surface: how many of its edges are open, and how long they are together; not implemented: shown on the model)

## Assembly

### Part
- Insert part (a part file or a STEP file) ✓ (its dialog: the part, its variant, which of its bodies come along — a table, a tick and a "solo" button a row, the body under the pointer shown in the view, "Show all" bringing them all again — and how it is held)
- New part (made in place) ✓
- Standard part ✓ (one catalogue searched by typing, each part with a small 3D picture, larger under the pointer — hexagon head screws ISO 4017, socket head cap screws ISO 4762 and socket countersunk head screws ISO 10642 in their lengths (M2.5–M16), nuts and washers M3–M16, dowel pins ISO 8734, deep groove ball bearings of the 60, 62 and 618 series (as two rings, or in full: raceways, balls and rubber seals), Smalley DNS and DNH spiral retaining rings in DIN 471 and 472 grooves, O-rings ISO 3601-1 and radial shaft seals DIN 3760 AS (the rubber and its lips, or in full with the garter spring) — with filters for the kind of part and the size; each kind has a seat — a screw's ring under its head, a nut's or a washer's face, a pin's end, a bearing's or a ring's side face, a shaft seal's back — that its first mate starts at, so one pick of a face or a hole's rim stands it there, revolute (concentric, coincident); more mates as for any placed part; threads and sockets drawn plain; in millimetres)
- Standard components ✓ (in the same catalogue, searched by what they are or what they are used in — plane, car, drone, boat, submarine, robot, Arduino: brushless, CAN, gear and stepper motors, servos and actuators; speed controllers and motor drivers; LiPo packs, cells and holders; converters, switches, terminals and plugs; Arduino, Raspberry Pi and other controller boards, flight controllers; receivers and other radio modules, sensors, displays, lights and sounders; propellers, wheels, linkages, gears and shafts, boat and submarine parts, standoffs and mounts. Each says its ports, with their connectors and pins, and has frames at its shafts and holes to mate by; most sizes are typical of what is sold, and the catalogue says which are a maker's)
- Replace part ✓ (edit the step that places it and choose another file)
- Pattern part ✓ (each a step — a move, a turn — from the one before; fastened to the first)
- Mirror part ✓ (the part's bodies mirrored in a plane; fastened to the part; not implemented: sub-assemblies)

### Position
- Connector (a frame on a part to join by) ✓
- Joint (rigid, revolute, slider, cylindrical, planar, ball) ✓ — a placed part (Add part, Standard part, a component of a harness) is held "By its mates", "Classic" or "Fixed". By its mates: one pair of references clicked in the view, one on what is there (Onto) and one on the part (With), each with a button that turns it over, and the joint between them, of those that fit the two (two axes or rims turn in each other by default, anything else is fastened); then how far off it is held, by a gizmo or an arrow in the view or typed, and what it lets go; no more is asked for. A part not yet held is dragged where it goes. Fixed: its pose typed or moved by a gizmo; its mates are kept, hidden, and hold nothing till it is held by them again
- Mates ✓ ("Classic": as many pairs as it takes, each of a vertex, an edge or a face as it is, wherever on it the pointer is, and each holding one thing between the two: Coincident, Concentric, Parallel, Perpendicular, Tangent, Distance or Angle, of those that fit; the part goes there the shortest way, what the others hold kept. A click starts the next up to the third, then Add a mate. Each is a row of a table, with a button that turns the part over and a cross that deletes it; a distance and an angle are typed under the table or set in the view by an arrow or a ring. It says when they cannot all hold. Files with several mates open so. Not implemented: mates to spheres and free-form faces, symmetric and width mates, limits on classic mates)
- Ground (fix a part where it is) ✓ (a part's "Fixed" way of moving)
- Move (drag within what the joints allow) ✓ (the left button drags a placed part, while nothing is edited and while a step is — a part being placed too: the innermost part that its mates leave free to move, in the assembly that places it, which keeps where it went — in a placed sub-assembly too; one they hold, the assembly around it; Shift+drag moves the assembly around it instead (a screw that only turns in its hole looks as if nothing moved, and the status line says so). A fixed part stays, and the status line says why nothing moves: fixed, held by its mates, or driven)
- Mechanism (gear, rack and pinion, screw: one joint driving another) ✓ (its joints are pointed at in the view: while a joint field picks, the joints it takes are drawn where they are, highlighted under the pointer and named beside it)
- Joint limits ✓ and drives ✓ (Drive, for files and Python that have it; no button of its own, holds a joint at an angle or a distance; with a parameter there, the variants run it through its range; and Contents → Display → Motion runs a joint that has limits from one to the other by a slider, the parts drawn where that leaves them)

### Wiring
(a tab of its own, after Assembly)
- Harness ✓ (a workbench: the wiring diagram, on a sheet A4 to A0. Component puts one of the library on it, a part of the project with its ports, or one that is any part with the ports said; a wire is dragged from port to port, or from pin to pin, and gets the pins that go together and a type that fits what they carry — gauge, thickness, bend radius, the colour of each conductor, a stripe, spiral or rings, a jacket, the plugs — all to change at the side, or a type of one's own to draw with, with a shield, how much current and voltage it carries and how short and how long it may be. Draw wires has them clicked, one port or pin and then the other; the selected wire's ends have a handle for each conductor, dragged to another pin or port. Connector makes a connector of one's own — contacts, pitch, plug, what it goes together with, current, voltage, gauge, whether it asks for a shield — and Rule, by clicking two ports or two pins, says that these go together or do not. It says what does not go together: plugs that do not mate, voltages that do harm, two supplies or two outputs joined, a pin used twice. What is placed is green, what is to place amber, a wire not yet routed dashed, a routed one with its length. Exports: the cut list as CSV, the diagram as SVG)
- Place component ✓ (a click on a component of the diagram places the part it is, already designated; those placed are greyed)
- Designate ✓ (says that a part that is there is a component of the diagram; one that is another part, or lacks its ports, is refused with why; it holds through rebuilds, moves and renames)
- Place wire ✓ (a click on a wire of the diagram, or in the view on a port that it goes to, routes it between the parts its ends are on. Any stretch of it is dragged onto a surface, where it lies its own radius off it, or onto a round edge, through whose centre it then goes; a point is dragged on, deleted, or placed by up to two distances to edges, faces and datums, as a hole is. It leaves each port the way that faces, runs along the surfaces, keeps its bend radius, and says where it cannot. Cut to length with its slack, it keeps that length as the parts move; Cut it again cuts it for where they are now)
- Port ✓ (on a part of one's own: where a wire plugs in, which way, the connector — one that is known or one of the part's own, which every harness the part is in then knows —, a table of its pins with what they are, their voltages and currents, each in a row or pointed at on the part, a lead of its own)
- Cable ✓ (one that is in no diagram, from port to port, routed the same way; its ports are clicked in the view, where every one is drawn, those it cannot end at grey with the reason)

### Assembly Features
(what is done to the parts once they are put together)
- Cut / Hole through several parts ✓ (Cut parts, for files and Python that have it; no button of its own: bodies of the assembly cut out of every placed part they run into; the parts' own files stay as they are)
- Any modelling step on placed parts ✓ (Extrude, Revolve, Sweep, Loft, Rib, Hole, Combine, Split, Fillet, Chamfer, Shell, Draft, Move face, Thicken …: with a step of the assembly in work, the bodies, faces and edges of placed parts can be picked for what it changes; nothing picked, it changes the assembly's own bodies only. Each part picked gets a step for it in its own file, after which its own steps go on; editing that step in the part opens the assembly there. Features that would wait for each other are refused, naming them. Not implemented: parts of sub-assemblies, copies of a pattern, mirror images, standard parts and STEP files as what is edited)
- Fasteners ✓ (screws through a stack of parts: at holes there are, where a face is clicked, or at the points of a sketch; the parts there are found, and can be corrected. Socket head, hexagon head or countersunk screws M3–M16, their length by what they go through or chosen, washers, a nut or a tapped hole in the last part, the head sunk in or not; the holes are made in the parts, the fasteners placed from the standards. Not implemented: inch threads, lock washers, slots)
- Weld bead between parts ✓ (Weld, for files and Python that have it; no button of its own: a round bead along picked edges of placed parts, less what the parts take up — a quarter round in a corner; a body of the assembly)

### Inspect
- Measure ✓ (select things of placed parts as of the part itself: one is measured in its part's own coordinates, two across the parts as they are placed)
- Interference / Clearance (between parts) (which placed parts run into each other, and by how much, and the least clearance between parts whose boxes are apart (from points along their edges), in Contents ✓)
- Section Analysis ✓ (as for parts: cut through every placed part)
- Mass Properties (of the assembly) ✓ (volume and centre of gravity of all that is placed, in Contents; not implemented: mass, inertia)
- Exploded View ✓ (Contents → Display: the placed parts drawn apart from their middle; view only, no steps or trails)
- Bill of Materials ✓ (the parts placed, counted, in Contents)

## Manage
(the same in every tab: beside the ribbon, or a tab of its own)
- Parameters ✓
- Variants ✓
- Material ✓ (what a part is made of: chosen in Contents or in the Materials panel of the Properties tab, Ctrl+7; its bodies show as it and weigh by its density)
- Materials ✓ (the library every part chooses from: `materials.json` beside the parts, written as it is changed in the Materials panel; each material has a density, a colour, a texture drawn over it, and how it takes light — roughness, metal, clear. Textures are patterns worked out where the face is, not pictures)
- Appearance ✓ (a step: bodies or single faces get a material or a colour of their own, over what the part is made of; it stands in the timeline like any step)
- Render ✓ (a step that is a picture of the model as it is there: traced with light, shadows, reflections and glass, shown as it adds up while the view is turned as ever; studio, outdoor or dark-room light, a floor that catches the shadow, a backdrop colour; saved as PNG. Not implemented: pictures as textures, lights of one's own, depth of field)
- Units ✓ (a part's unit of length — mm, cm, m, in — chosen in Contents; STEP and 3MF exports say it; not implemented: converting numbers, mixed units in one field)
- Show / Hide ✓, Isolate ✓ (double-click a body in Contents)
- Pick ✓ (pointing at the model, in every field and for selecting: what is in front comes first — an edge or a vertex behind a face never before that face; of what lies at about the same depth (within two pick radii), a vertex before an edge before a face, so an edge of the face under the pointer still comes first; what a section cuts away and hidden bodies are not picked; the right button goes on to the next under the pointer, drawn over everything so one behind others shows, its name beside the pointer)
- Export (STEP ✓, IGES ✓, STL ✓ and 3MF ✓ from File → Export…; a drawing as DXF ✓ or PDF ✓ — see Drawing below)

## Further tabs and workbenches
Features that sit outside the tabs above, as implemented (✓) and not implemented:
- Annotate (Ctrl+4) ✓: what is said of the model on it — Datum (a face named A, B, C: ISO 5459), Dimension (as picked: of a round face its diameter, of an edge its length, of two things their distance or angle; with its tolerance: ISO 129-1) and Tolerance (a geometric tolerance of a face, of its form or from datums: ISO 1101). Each is made as a sketch's dimension is: pick what it is of, then click beside the model where it stands — the tool goes on to the next. A sketch's dimensions are said of the model too, and so are the sizes steps hold it to (an extrude's distance, a revolve's angle, a hole's diameter and depth, the distance of a thicken, an offset, a moved face, a shell's wall, an emboss's height). Every measure of a step takes a tolerance, typed after the number (`10 ±0.1`, `10 +0.2/-0.1`, `10 +0.2/-0.1 limits` for the two limits of size, `10 H7`) or chosen from the ± beside its field. With the Annotate tab open all of them show on the model as a drawing has them (ISO 16792): dimensions with extension lines, dimension line, arrowheads and the value over the line, in the plane they lie in (a sketch's, in the sketch); datum boxes with their triangle on the face and tolerance frames with the characteristic's symbol, facing who looks. Each is dragged by its text.
- Hide, Show all, Save view, Views ✓ (Annotate → Views: Hide (Ctrl+H, also in the right-click menu) hides what is selected or under the pointer — a face, edge or vertex its body, a cable the cable, a placed part as a whole, where it is placed; Show all (Ctrl+Shift+H) shows everything again; Save view keeps what is hidden and where the camera stands under a name in the part's properties, and the Views menu goes back to it or forgets it)
- Camera view ✓ (Annotate → Camera view: a step that is a named way of looking at the model — as the view is turned while it is edited, from a side, or square onto a plane, a frame's plane or a flat face, turned by an angle; the bar over the view sends the camera to it, and drawings draw the model from it)
- Section ✓ (Annotate → Section: a step that says where the model is cut open — along a plane with an offset, or along the lines of a sketch, one or several end to end (an offset section), square to the sketch's plane. The view shows the model cut so, and the section views of drawings are of it: they follow the part)
- Properties ✓ (Properties → Properties: what the part says of itself — part number, revision, author, date, status — and, under Define properties, which properties the parts of the workspace have and what each is: text, whole number, number, date, yes/no or one of a list, with a default and whether it is required; kept in `properties.json` beside the parts. Title blocks read them)
- Sheet templates ✓ (Annotate → Templates: what new drawings start from — the sheet's size and projection, the views it starts with (sides, camera views of the part, projected views), and the title block cell by cell: where it is, its label, and whether it says text of its own or a property of the part or the sheet (Name, Material, Mass, Scale, Format, Sheet, Projection, or any property of the workspace); kept in `sheets.json` beside the parts; ISO 7200 blocks on A3 and A4 to start with)
- Assembly instructions ✓ (Assembly → Instructions: a step that is the assembly's instructions — a picture of the assembly after each step that puts parts in, a part's pattern and its numbered copies going with it, one, four or nine to a page of A4 to A0 lying, each captioned with what goes in (how many of each, by what the parts list calls them); drawn shaded, as the edges in view, or as a wireframe with hidden edges dashed; looking from any side, and each step from a side of its own; edited, its pages show in place of the model a page at a time, and Export writes all of them as one PDF; the command line writes it on a render, `Part.instructions(...)` in Python)
- Drawing ✓ (Annotate → Drawing asks what the sheet starts with — nothing, or the views of a sheet template — and adds a step that is a drawing of the model as it is there — in the timeline like any step, edited like a sketch in a workbench of its own; the code is the `ops/drawing` plugin. A sheet A4 to A0 with frame, centring marks and grid (ISO 5457) and title block (ISO 7200); views of the model from any side, projected views in line with them in first or third angle, auxiliary views along any direction of a view, views as the part's camera views look at it, sections of the part's Section steps with hatching, their cutting line with arrows and letters in a view that looks along the cut, nothing drawn where an offset section steps aside (ISO 128-3) — a cutting line drawn corner by corner in a view makes the part a sketch of it on the plane that view looks onto and a Section step along it, and dragging its corners draws that sketch anew — details at a larger scale, whose middle and reach are dragged afterwards; beside the sheet the timeline stays as everywhere, and the dialog at the right says what is selected on the sheet: with nothing selected the sheet itself (size, how it lies, scale, projection, template), a view (what it shows — a side or one of the part's camera views, changed at any time — its section, lines, scale, letter), or the title block (a click on a cell selects it and goes to that cell's field): text of the sheet's own, or the part's properties; each view with hidden lines removed or dashed, as a wireframe, or shaded; centre lines of what is round. "Show missing" draws what is said of the model and is not on the sheet in blue as what it would be — in the selected view, or in every view that sees it true, stacked 10 and 7 mm off the outline — and a double click puts it on the sheet. No line runs through a dimension's value: lines that would are interrupted. Dimensions of the sheet's own as in a sketch: click two points, a line or a circle, then beside it. Draw puts the tools of the sketcher on the sheet (lines, circles, arcs, splines, lettering, constraints, dimensions), snapping to the views. Export as PDF, DXF (a layer per kind of line) or SVG, true to size. Not implemented: several sheets of one drawing numbered together, broken views and broken-out sections, sections turned into the plane (aligned sections), a parts list with balloons, surface texture and welding symbols, thread and hole callouts, ordinate and chained dimensions. File → Export… as .dxf or .pdf without a drawing open still writes the three views and a section by itself)
- Sheet Metal (flange ✓ and bend ✓: Flange, on the Sheet metal tab (Ctrl+3), bends a flange up along a straight edge of a plate; unfold ✓ and flat pattern ✓: Unfold lays the bent sheet out flat from a picked face as a body of its own that is drawn and dimensioned but no part of what is weighed, exported or placed, each bend as long as its neutral layer by the K-factor; a tab of its own ✓ with sketch, datums, extrude, flange, unfold, hole and fillet; not implemented: reliefs at corners, hems and jogs)
- Mesh / SubD ✓ (no tab of their own: SubD is on Modeling, Mesh on Surfacing): SubD and Mesh add a step that is a control mesh — points, and faces of any number of corners — edited in the scene in a workbench of its own; the code is the `ops/mesh` plugin. The body it makes is the mesh's flat faces (Mesh), or the subdivision surface it controls (SubD: Catmull–Clark) as bicubic NURBS faces that share their edge curves — a solid if the mesh is closed, a sheet if not — on which every other tool works. Where four quads meet at each corner of a face the face is one NURBS face and the very surface; a face with another corner is four faces of the mesh one step finer, and only the quarter at that corner comes close to the surface. A face keeps its name for good (`{step}/f26`, its mirror image `{step}/f26y`, its quarters `{step}/f26.0` …), whatever is done to the others; one that is gone is missed by the steps that pick it, and nothing takes its place. Creased edges and the rim of an open mesh stay sharp. Lines — free edges, of no face — make curves the same way: each run of them a wire body `{step}/curves` whose edges (`{step}/curves/e0` …) later steps take as any curve (sweep path, loft rail …): smooth, the limit curve of its subdivision (a uniform cubic B-spline over its points, through its open ends, closed round a loop, sharp at a point made a corner by Crease); flat, the run itself.
  - Select: a click picks the point the pointer is at, else the edge, else the face (no modes; on small faces the points and edges reach less far, so that the face can still be clicked); a right click goes on to the next under the pointer, past the gizmo and to what is behind; Ctrl-click, of any kinds together; a frame dragged open takes the faces, edges and points inside it; double-click an edge for its loop, a face for all that hangs together; in the context menu (and by their keys): All (Ctrl+A), Invert (Ctrl+I), Linked (Ctrl+L), Loop (L), Ring (Shift+L), Grow (Ctrl+G), Shrink (Ctrl+Shift+G), and the select tool back (Esc).
  - Move, Rotate, Scale: a gizmo in the middle of what is picked does one of them at a time, chosen above the view (as for frames and placed parts, which do not scale): arrows, squares and a middle that moves freely; the near halves of three rings, and a middle that rolls it freely; bars, squares and a middle that scales it all at once (the middle is a small ring for each). It stands along the world's axes or the normal; what shows end on is left out, and while it is dragged the axis and how far it went show in its place. From the keyboard, as in Blender: G, R or S and it follows the pointer, X, Y or Z binds it to an axis (Shift: to the plane across it; again: to none), a number is how far, a click or Enter keeps it, a right click or Esc puts it back. What is dragged, by the gizmo or itself, goes with the pointer, and snaps to what comes close to it (points, edges and the grid; turns to 5°, factors to 0.05): as set under Snaps, and not while Alt is held. Esc puts back what is being dragged. What is picked can be dragged itself; moves and factors can be typed afterwards (X, Y, Z, All); Falloff takes the mesh around along.
  - Snap (as Rhino's object snaps, with a toggle each and one for all, kept in the settings; Alt held moves freely): points (of the mesh, of other bodies, of sketches, datums' origins), middles of edges, centres (circles, arcs, flat faces, the mesh's faces), quadrant points of circles, crossings of edges as seen, the perpendicular from where a drag started, onto an edge, and the grid — not drawn, its spacing following the zoom as the sketcher's does; along a gizmo arrow the snap target is seen along the axis, and the grid gives whole steps of that axis. The target shows with the sketcher's dot and badge.
  - Add: Box, Plane, Cylinder, Cone, Sphere (of quads), Torus — 100 mm across (a box's edge, a plane's side, the diameter of the others) — with size and pieces; Draw face, corner by corner; Line, point by point (one click: a point by itself).
  - Edit: Extrude (faces; edges; lines: a face along each; points: a new point joined by a line, on along the line it ends — a line drawn by extruding again and again), Inset (with depth; together or each face), Bevel (edges, one segment), Loop cut (cuts and slide), Knife (from point to point on edges and corners), Subdivide, Connect, Bridge (two runs of edges, two faces), Fill.
  - SubD: Crease (edges stay sharp; points of lines become corners of their curve); and, with edges or faces picked, Sharpness: a slider from 0 (no crease) through ever tighter rounds to 1 (sharp). The smooth surface looks like one: of the edges between its patches only those along creases show, whatever later steps make of it. A sharp crease may end in the middle of the surface: it runs out into it there.
  - Remove: Delete, Dissolve (points, edges, faces: no hole left), Merge, Collapse, Weld by distance.
  - Shape: Relax, Flatten, Duplicate, Split off, Inflate, Thicken, Flip, Outwards, Triangles, Quads, Poke.
  - Surface: Smooth (the subdivision surface, or the flat faces), Mirror X/Y/Z (the mesh is cut to its upper half and mirrored; points in the plane stay in it), Apply mirror.
  - What was done last keeps its numbers in the ribbon (distance, width, cuts …), to be typed anew.
  - Not implemented: a mesh made of a body or read from a file into the step (OBJ, STL as a mesh to edit), bevels of several segments and of points, edge and point slide, spin, sculpting, edge weights between smooth and sharp, hiding parts of the mesh, tangent snaps, a grid fill, UVs.
- Mesh (import ✓ and convert to solid ✓: STL and 3MF read as solids with flat faces; repair ✓ as far as it is plain — doubled triangles dropped, all turned one way, holes closed from a corner; not implemented: editing a mesh, smoothing, self-intersections)
- Simulation, CAM (CAM: File → Export… as .nc ✓ — the part's outline halfway up it as G-code for a laser, plasma or water-jet cutter, holes first; nothing allowed for the width of the cut. Simulation: motion ✓ — a joint run through its range by a slider, see Assembly. Milling ✓, a first kind: File → Export… as .tap — the same outlines milled from the part's top to its bottom in passes, with cutter compensation, for a tool 6 mm across in passes 2 mm deep. Not implemented: pockets and faces, turning, a choice of tools and feeds, stress or flow simulation)

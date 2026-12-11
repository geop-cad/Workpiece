# Model horizontal mill engine, bore 16 × stroke 24

A single-cylinder, double-acting horizontal mill engine with a slide valve worked by an eccentric,
sized for a hobby machinist with a small lathe and a mill (no castings needed: every part comes from
bar, flat or plate). It runs on compressed air at 2–3 bar or on low-pressure steam. 31 made parts
(36 pieces), 30 standard parts and 2 set screws, 1.75 kg, 230 × 90 × 95 mm over all.

![render](render.png)

Files: `steam_engine.py` (build one part, all, or the assembly), `dims.py` (every number, derived),
`valve.py` (valve events), `crank_parts.py`, `frame_parts.py`, `cyl_parts.py`, `motion_parts.py`
(the parts), `assembly.py` (assembly, instructions, BOM), `common.py` (helpers), `bom.json`,
`<part>.wpc` with its sheet in `<part>.wpc.views/`, `steam_engine.wpc` (the engine, its sheet, its
instructions), `assembly.mp4`, `NOTES.md` (friction log).

    python steam_engine.py crank_web      one part, built and checked with its drawing
    python steam_engine.py                every part, then the assembly
    python assembly.py final              the assembly with render.png and assembly.mp4

## Layout

World frame: x along the cylinder (+x towards the crank), y along the crankshaft (+y towards the
flywheel), z up from the bedplate's top. Crankshaft and cylinder axes both at H = 40: the Ø90
flywheel hangs 5 below the bedplate's top, outboard of its +y edge, and the 10 thick bedplate keeps
it 5 clear of the table. Overhung crank (disc web) at y = 0..9, main bearing 1, eccentric between
the bearings, bearing 2, flywheel outboard. The steam chest is on the +y side of the cylinder so that
the valve rod lies in the eccentric's plane (y = 23.5) at the shaft's height: the eccentric rod is
horizontal (no angularity beyond ±2.4°).

## Numbers (dims.py)

| | |
|---|---|
| bore × stroke | 16 × 24, swept volume 4.83 cm³ per side |
| connecting rod | 60 centres = 5 × throw (guide load ≤ 0.2 × piston force) |
| piston | 12 long, piston faces stop 3 from the cylinder end faces (the steam notches are 3 deep) |
| cylinder | 42 = 24 + 12 + 2 × 3 long; ports in the middle, passages drilled straight from both ends |
| clearance volume | 1.5 mm of bore beyond the spigot + notch + passage + port ≈ 0.48 cm³ per end ≈ 10 % of the swept volume |
| piston rod | Ø4 h8 × 73, M3 both ends |
| crosshead | Ø12 f7 × 18 in a Ø12 H7 cast-iron guide 44 long |

Loads at 3 bar (0.3 N/mm²): piston force 0.3 × 201 = 60 N (56 N on the rod side). Big end Ø6 × 5:
60 / 30 = 2 N/mm² — fine for bronze at these speeds; main bushes Ø8 × 10 carry the same load and
the flywheel's weight (2.8 N), < 1 N/mm². Crank pin bending 60 N × 2.7 = 162 N·mm on Ø6 (W = 21 mm³)
= 8 MPa. Crosshead side load ≤ 60 × tan(11.5°) = 12 N on 12 × 18. Indicated work at a mean effective
pressure of about 0.2 N/mm² (cut-off 85 %, some expansion): 0.2 × 201 × 24 = 0.97 J per stroke, two
strokes a turn: at 600 rpm about 19 W indicated, of which a model gives back perhaps a quarter.
Flywheel: rim 158 g at r = 41.5, I ≈ 2.9·10⁻⁴ kg·m², at 600 rpm 0.57 J — half a stroke's work, so
the speed swings by about ±10 % a turn: smooth enough for a single double-acting cylinder.

## Valve gear (valve.py)

Port face (from the middle): exhaust port 4.5 wide, bridges 1.5, steam ports 2.5 (each one Ø2.5
drilled passage, ports 6 long). Valve 15 long, cavity 7.5 (exhaust lap 0), steam lap 1.25, lead
0.15, eccentric throw 3.5 (travel 7). The rules used:

- exhaust port ≥ half travel + port − bridge = 3.5 + 2.5 − 1.5 = 4.5
- valve length = 2 × (exhaust/2 + bridge + port + lap) = 15
- angle of advance δ = asin((lap + lead) / throw) = asin(1.4 / 3.5) = 23.6°: the eccentric is set
  90 + 23.6 = 113.6° ahead of the crank in the direction of rotation (the engine runs *over*:
  the top of the flywheel moves away from the cylinder)
- max port opening = throw − lap = 2.25 (90 % of the port)
- textbook cut-off: crank 180 − asin(lap/throw) − δ = 135.5° from dead centre

`valve.py` steps the real linkage (60 connecting rod, 85 eccentric rod) round in 0.05° steps, with
the valve set for equal lead at both dead centres (which is how the valve rod is adjusted in its fork):

| | head end | crank end |
|---|---|---|
| lead at dead centre (mm) | 0.15 | 0.15 |
| admission begins before dead centre (deg) | 2.7 | 2.7 |
| max port opening (mm, port 2.5) | 2.19 | 2.31 |
| cut-off (crank deg) | 135.6 | 135.5 |
| cut-off (share of stroke) | 88% | 83% |
| release (crank deg) | 156.7 | 156.2 |
| release (share of stroke) | 97% | 95% |
| compression begins (crank deg) | 336.2 | 336.7 |
| compression: share of the return stroke left | 5% | 3% |

The unequal cut-off (88 / 83 %) is the connecting rod's angularity; at this size it is not worth
unequal laps. The assembly is checked against this: at 60° crank angle the solved crosshead pin is at
x = −53.09 (analytic −53.09), the eccentric's centre at −53.6° (= 60 − 113.6), the valve 2.12 off
mid travel (valve.py 2.06; the 0.06 is the equal-lead setting done with the valve rod's thread).

## Set screws

The flywheel and the eccentric sheave are each held on the Ø8 shaft by a hexagon socket set screw
with cup point (ISO 4029; `bought_parts.py` models them from the catalogue: thread, socket, cup).
Each is fastened to its part at the bottom of its tapped radial hole, its cup point on the shaft
(4 off the axis): the M4 × 6 in the flywheel's hub, 17 from its inner face (outboard of the rim, so
the key can reach it), its socket end flush with the hub's Ø20; the M3 × 3 in the sheave's hub, flush
with its Ø14. They turn with the flywheel and the sheave. The flywheel's screw sits on a small flat
filed on the shaft at assembly (not modelled); the sheave's bites on the round, as the eccentric's
angle is set on the engine.

## Fits (ISO 286) and why

| joint | fit | clearance (+) / interference (−), mm |
|---|---|---|
| piston in bore | Ø16 H7 / g6, lapped | +0.006 … +0.035 |
| crosshead in guide | Ø12 H7 / f7 | +0.016 … +0.052 |
| shaft in main bushes | Ø8 H7 / f7 | +0.013 … +0.043 |
| crank pin in big-end bush | Ø6 H7 / f7 | +0.010 … +0.034 |
| sheave in strap | Ø20 H7 / f7 | +0.020 … +0.062 |
| small end on Ø4 m6 dowel | Ø4 E8 | +0.008 … +0.034 |
| rods in gland necks | Ø4 E9 / h8, Ø3 E9 / h8 | +0.020 … +0.068 |
| main bush in pedestal | Ø12 H7 / r6 | −0.005 … −0.034 (bore reamed after pressing) |
| big-end bush in rod | Ø9 H7 / r6 | −0.004 … −0.028 (reamed after pressing) |
| shaft end in web | Ø10 H7 / s6 | −0.008 … −0.032, shoulder on the web |
| crank pin in web | Ø5 H7 / s6 | −0.007 … −0.031, pressed through the big end |
| crosshead / fork dowels | Ø4, Ø3 H7 / m6 | transition, pressed |

Bore-defining heights are toleranced on the drawings: cylinder axis to port face 17.5 ± 0.05, guide
and pedestal axis heights 40 ± 0.02 (the support's 24 is faced to ± 0.02), eccentric throw 3.5 ± 0.02.

## How the parts are made

Every part's sheet names its stock and process (ISO 2768-mK, edges broken 0.3 milled / 0.5 turned,
inside corners as the tool leaves them). Holes are standard drill sizes, threads metric coarse with
tap drill and depth on the drawing. Points that are not obvious:

- **Cylinder** (cast-iron bar): no angled drilling. Each steam passage is a Ø3 hole drilled 16 deep
  from the end face, 11 from the bore's axis (1.5 wall); a Ø2.5 hole down from its port meets it; a
  3 wide notch milled 3 deep in the end face lets it into the bore beyond the cover's spigot. The
  exhaust goes down Ø4 from the exhaust port to a Ø3.3 cross hole drilled from the top, tapped M5 for
  the exhaust union.
- **Steam chest**: frame milled through (corners R3), the valve rod's stuffing box in its 9 thick end
  wall (neck Ø3 E9, packing Ø4.8, M6 for the gland nut).
- **Eccentric sheave**: hub and bore turned true, then the disc and flanges on a 3.5 offset in a
  four-jaw chuck. **Strap** and **cap**: faced, screwed together, bored Ø20 H7 as one.
- **Guide**: bored Ø12 H7 in place on the bedplate, in line with the cylinder's bore; the side hole is
  how the crosshead's pin is pressed in and out.
- **Connecting rod**: outline milled on a rotary table, bores by DRO.
- **Gaskets**: 0.5 compressed fibre; the cover gaskets' hole is Ø16.5 (clear of the spigot).

## Assembly

`asm.instructions(...)` in `steam_engine.wpc` (pages in `steam_engine.wpc.views/`), and
`assembly.mp4`. The order, which the way-in check proves buildable (every part has a way in that goes
through nothing):

1. Bedplate; cylinder support and cylinder (two M4 × 35 from below); guide (four M3); pedestal 1 with
   its bush (pressed, reamed).
2. Crankshaft through bush 1 from the crank side, the web pressed on; sheave on from the other end;
   pedestal 2 slid over the shaft end and screwed down; flywheel, its set screw M4 × 6 (ISO 4029 cup
   point) tightened on a small flat filed on the shaft through the hole.
3. Crosshead dropped into the room between cylinder and guide, slid into the guide; connecting rod
   lowered in from above (small end through the guide's slot into the crosshead), big-end bush
   pressed in; crank pin pressed through the big end into the web (its head keeps the rod on);
   crosshead dowel pressed in through the guide's access hole (crank at 60°); the rod's lock nut.
4. Front cover on its gasket (4 × M3), the piston rod's gland nut; piston rod in from the back through
   the bore and the cover's neck into the crosshead, piston screwed on; rear cover (4 × M3). Set 3
   clearance at both ends by turning the crosshead on the rod, lock.
5. Steam chest on its gasket; valve and its nuts dropped in; valve rod in through the gland wall and
   the nuts and valve; cover on its gasket, four M2.5 × 20 through cover and chest into the cylinder;
   gland nut; inlet and exhaust unions (PTFE tape).
6. Fork and lock nut on the valve rod; strap on the sheave, cap, 2 × M2.5; eccentric rod's eye into
   the fork 6.5 short of its place, then screwed home into the strap's boss; fork dowel. Set the
   eccentric 113.6° ahead of the crank (running over), then put in and tighten its set screw M3 × 3
   (ISO 4029 cup point) onto the shaft; set equal lead (0.15) by
   turning the valve rod in its fork.

The mechanism: the crankshaft turns in bush 1 (revolute), web, pin, sheave and flywheel are fastened
to it; the connecting rod is revolute on the crosshead pin and on the crank pin; the crosshead slides
in the guide; the strap is revolute on the sheave, the eccentric rod fastened to it and revolute in
the fork; the valve slides on the port face with the valve rod fastened to it. A `Drive` on the
crankshaft's joint holds it at 60° while it is put together, checked and drawn (the sheet shows 60°);
the saved `steam_engine.wpc` has that Drive taken out, so the flywheel can be dragged round in the app
and rod, crosshead and valve follow.

## What was checked

- every part: `verify` clean (sketches fully constrained, drawing complete, no overlapping texts);
- the assembly: the way-in check — nothing goes through anything on its way in (68 placements);
- the kinematics against `valve.py` and the crank formula (above);
- `workpiece overlaps`: the real interferences it found were fixed (every socket screw had been placed
  upside down; the crosshead dowel stood 0.3 into the guide's bore; the strap had 0.05 side play).
  37 pairs remain in its list which are not interference: male threads made as a cosmetic thread on
  my own turned parts sitting in tapped holes (rods in crosshead, piston, fork, strap; unions; gland
  nuts), equal-nominal running fits (Ø8 shaft in sheave and flywheel, rods in their necks), and
  1-point hits at screw seats and flange faces. They are listed in NOTES.md for the maintainer.

## Not done / known limits

- Packing yarn and tube are in the BOM only (consumables).
- Port area: one Ø2.5 passage per port (4.9 mm²) limits speed on steam; for more, drill two Ø2 side
  by side.
- No drain cocks, no lubricator.

# rc_plane — a 1.18 m electric trainer, built from a laser cutter, a 3D printer and bought parts

A high-wing, four-channel (aileron, elevator, rudder, throttle) tail-dragger trainer of the kind clubs
teach on: a one-piece Clark Y wing of laser-cut balsa ribs on a carbon tube spar, a lite-ply box fuselage
with tab-and-slot formers, a flat balsa tail, a bent music-wire main gear, a 2212 outrunner on a printed
mount, a 3S 2200 battery. Everything is in the scripts; running them rebuilds every part, its drawing, the
sub-assemblies and the aeroplane.

    python3 rc_plane.py                  # every part (verify), the wing, the fuselage, the aeroplane
    python3 rc_plane.py rib side         # only these parts
    python3 rc_plane.py wing             # a sub-assembly
    FAST=1 python3 rc_plane.py plane     # the aeroplane without its sheets (seconds)
    python3 calc.py; python3 bom.py      # the numbers (calc.json) and the bill of materials (bom.json)

| file | what |
|---|---|
| `design.py` | every number, each from the one before it (aerofoil table, stations, taper, tail outlines, areas, volumes) |
| `parts_wing.py`, `parts_fuse.py`, `parts_tail.py`, `parts_print.py`, `parts_gear.py` | the made parts and their drawings |
| `bought.py` | bought parts as bodies of their datasheet size and mass, with ports |
| `linkage.py` | servos, arms, horns, ball links, pushrods placed from the numbers; throws |
| `wiring.py` | the nine cables and their routes |
| `assemblies.py` | wing, fuselage (in build order), control-surface sub-assemblies, the aeroplane |
| `calc.py` | mass properties, CG, loading, tail volumes, T/W, gear angles, throws -> `calc.json` |
| `common.py`, `shop_ext.py` | materials, checks, helpers the library lacks (see NOTES.md) |

Axes: x aft from the firewall's front face, y to starboard, z up; z = 0 is the wing saddle (the Clark Y's
flat underside).

## The numbers (from `calc.py`, on the built model)

| | |
|---|---|
| span / chord / area | 1180 / 210 (rectangular: MAC = chord) / **24.8 dm²**, aspect ratio 5.6 |
| aerofoil | Clark Y 11.7 %, from its ordinate table (no spline in the script layer: straight between stations) |
| all-up mass | **1124 g** = 1031 g modelled (every part weighed by its material; bought parts at datasheet mass) + 93 g not modelled (film 60 g/m², glue, CA hinges, strap) |
| wing loading | **45 g/dm²**; stall at C_L 1.2 about 7.8 m/s |
| CG | **x 249 = 30.1 % MAC** (trainer range 25-33 %), z -44; with the battery's front 40 behind the firewall, the back of its bay (4..40: ±0.5 % MAC per 5 mm of battery). It was at 28 % with the battery at 15, until the flow simulation below put the neutral point at 51 % |
| horizontal tail | 5.21 dm², arm 482 → **V_h 0.48** (trainers 0.45-0.6) |
| vertical tail | 2.70 dm², arm 539 → **V_v 0.050** (0.03-0.05: generous, steady on the ground and in a crosswind) |
| power | 2212 1000 KV, 10x4.7 SF on 3S: ~880 g static (makers' tables) → **T/W 0.78**; 30 A ESC (the motor draws ~17 A) |
| gear | mains 15 ahead of the wing's leading edge: tip-back angle **14°** (CG behind the wheels' contact, level), three-point attitude 16°, prop tip 36 above the ground level |
| throws (servo ±40°, arm hole 10) | aileron **±17°** (15 mm at the TE; lever 21.6), elevator **±21°** (16 mm), rudder **±21°** (20 mm); at ±25° servo: about 11° / 14° / 14° (low rate) |
| spar | carbon tube 10x8: at 5 g and 1.12 kg the root moment is about 1.12 x 9.81 x 5 / 2 x 0.25 m ≈ 6.9 N·m: σ = M / (π(10⁴-8⁴)/(32·10)) ≈ 6900 / 58 ≈ **119 MPa** (pultruded carbon > 1000 MPa); the 8x6 joiner inside it takes the same moment at 200 MPa |

## In the wind

A flow simulation of the covered aeroplane (`cfd/`: OpenFOAM, steady, 12 m/s; coarse, so the slopes are
worth more than the drag and the stall) says:

| | |
|---|---|
| pitch | stable: lift slope 4.0 / rad, neutral point at **51 % MAC**; with the CG at 28 % the margin was 22 % of the chord, more than a trainer needs |
| trim | elevator neutral trims 18 m/s; level at 12 m/s takes 5° up, at 8 m/s 18° of the 21° there are |
| yaw and roll | stable both ways: a 6° sideslip turns the nose into the wind (C_n 0.0020 / °) and rolls away from it (C_l -0.0017 / °) |
| controls | elevator C_m -0.013 / °; rudder holds 0.55° of sideslip a degree; full aileron about 180 °/s at 12 m/s |
| performance | C_D0 0.047, best glide **8.3 : 1** at 9.6 m/s, least power 12 W at 9.2 m/s, 1.5 N and 17 W at 12 m/s (no propeller, no gear) |
| stall | lift tops out at 0.87 in the simulation (9.2 m/s), early for want of boundary-layer cells; the aerofoil's data (C_L 1.2) give 7.8 m/s |

What was changed for it: the battery went to the back of its bay (15 → 40 behind the firewall), the CG from
28 to 30 % MAC. The margin is still 20 %, level flight at 12 m/s takes 4.5° of up elevator in place of 5.3°,
and at 8 m/s 16° in place of 18°: more left for the flare. What would do more, and is not done: 2° more
incidence on the wing (or 2° less on the tail), so that cruise trims with the elevator in line.

The first build put the CG at 45 % MAC (tail heavy): the wing was moved 36 aft (X_LE 150 → 186), the tail
cut from light balsa, the sides lightened between the rear formers and the printed parts weighed at 60 % of
solid PETG (4 perimeters + 40 % infill). That brought it to 28 % with the battery well inside its bay.

## How it is made

Made parts (34 kinds, 60 pieces; each `.wpc` with its drawing `<part>.wpc.views/drawing.pdf`):

| part | qty | material | process | stock | g each |
|---|---|---|---|---|---|
| rib | 18 | balsa 3 | laser cut | 3 x 100 x 1000 | 1.4 |
| leading_edge | 2 | balsa | planed/sanded to the nose template | 12 x 18 strip | 9.4 |
| web (rear spar, hinge line) | 2 | balsa 3 | laser cut strip | 3 x 100 x 1000 | 3.6 |
| trailing_edge | 2 | balsa | cut | aileron stock 12.7 x 50 | 17.0 |
| aileron | 2 | balsa | cut, V nose planed | aileron stock 12.7 x 50 | 16.0 |
| spar | 2 | carbon | cut | tube 10 x 8 | 25.9 |
| joiner | 1 | carbon | cut, sanded to fit | tube 8 x 6 | 6.8 |
| bolt_plate, dowel | 1, 1 | birch ply 3, beech | laser cut, cut | | 4.3, 0.7 |
| side_r, side_l (alike but for their pushrod exit) | 1 each | lite-ply 3 | laser cut | 3 x 300 x 900 | ~72 |
| f1 (firewall), f5 (tail post) | 1, 1 | birch ply 3 | laser cut | | 12.3, 1.3 |
| f2, f3, f4 | 1 each | lite-ply 3 | laser cut | | 7.2, 2.6, 1.7 |
| bottom_front / bottom_rear | 1, 1 | birch ply / lite-ply 3 | laser cut | | 55.6, 20.9 |
| nose_deck / top_deck | 1, 1 | lite-ply 3 | laser cut | | 19.3, 19.6 |
| stab, elevator, fin, rudder | 1 each | light balsa 5 | laser cut | edge-glued 5 x 100 | 21.3, 9.9, 9.1, 7.2 |
| gear_wire | 1 | music wire Ø3 | bent cold | cut 345 | 18.8 |
| motor_mount, servo_tray, bolt_block | 1 each | PETG | FDM printed | | 14.1, 9.6, 23.9 |
| aileron_mount, gear_strap | 2 each | PETG | FDM printed | | 6.7, 0.8 |
| horn (3), horn_tall (rudder, 1) | | PETG | FDM printed | | 0.4, 0.5 |
| dowel_block, tail_skid | 1 each | PETG | FDM printed | | 3.3, 2.1 |

- **Laser-cut parts** have cutting drawings: the outline dimensioned (symmetric parts across, from their
  lower corner), or referenced to the aerofoil table (the rib carries the Clark Y ordinates as a table; the
  side's saddle refers to it); slots and lightening holes of the side in a slot table (S1..S6 former tabs, E1/E2
  pushrod exits, L1/L2 lightening), material, sheet, grain direction, ±0.2 laser tolerance, kerf compensated.
- **Formers' tabs**: the sides are drawn in 2.17° each toward the tail, so each slot is as long as the tab
  where it crosses the slanted sheet (3.32 for a 3.0 tab: (3 + 3 sin t)/cos t + 0.2).
- **Printed parts**: PETG, 0.2 layers, 4 perimeters, 40 % gyroid; print orientation on each drawing; holes
  printed to size and cleaned with the named drill; M5 heat-set inserts in the bolt block.
- **The wire**: bent cold, set out to where the centre lines meet, R6 on the centre line.

Bought parts (bodies of datasheet size, each weighing its datasheet mass, ports where leads come out):
motor 2212 (56 g), propeller 10x4.7 (14 g), ESC 30 A (32 g), LiPo 3S 2200 (188 g), receiver 6 ch (15 g), four
9 g servos with their arms, two 65 mm foam wheels, two collars, four M2 ball links with ball studs; standard parts: wing bolts
M5x30 (nylon), M3 screws, washers, nyloc nuts; pushrods of Ø1.6 music wire cut to length (aileron 30,
elevator 427, rudder 472 with the Z-bend). Full list in `bom.json`.

## Wiring (cut lengths from the model's cable routes)

| cable | from → to | kind | length |
|---|---|---|---|
| W1 | battery XT60 → ESC | 12 AWG silicone pair | 73 |
| W2A-C | ESC → motor phases, through the firewall's Ø14 and the mount | 16 AWG silicone | 84-86 |
| W3 | ESC BEC → receiver CH3 | servo wire | 111 |
| W4 | elevator servo → CH2 (looped to the side, through F2) | servo wire | 321 (servo's 250 lead + 100 extension) |
| W5 | rudder servo → CH4 | servo wire | 310 (+ 100 extension) |
| W6 / W7 | aileron servos → CH1 / CH5, through the ribs' Ø10 holes, down the saddle, through F2 | servo wire | 614 / 606 (250 lead + 400 extension) |

The ailerons use two channels mixed in the transmitter (no Y-lead), which also allows flaperons later.

## How it is assembled

The instructions (`fuselage.wpc`, `wing.wpc`, `rc_plane.wpc`: `asm.instructions`) follow the build: the
firewall with the motor unit (the motor screwed to its mount from inside the tube first) and the four mount
screws, washers and nuts; the right side; formers F2-F5 into its slots from the left; the left side onto the
tabs; bottoms, top deck, bolt block, servo tray; ESC and receiver on the nose bay's walls, nose deck; servos,
arms and pushrods (in through the exits from the tail); stab, fin through it, elevator and rudder on their
hinges, the pushrods' ball links on their studs; gear wire, straps, nuts, wheels and collars, tail skid; the battery last (lowered behind F2,
slid forward through its opening over the gear nuts). The wing: ribs on the spars and joiner, leading edges,
webs, trailing edges, ailerons on their hinges, the dowel and bolt holes drilled through the glued-up centre
(`CutParts`), the dowel, aileron servo trays, servos, rods with their ball links. The aeroplane: the wing lowered onto
the saddle 14 behind its place and slid forward onto its dowel, the two nylon bolts. The film:
`assembly.mp4`.

## What moves (`motion.json`)

Every Drive is at 0 (neutral) in the saved files; set its `at` to move it:

| file | Drive | joint | range (deg) | + is | moves |
|---|---|---|---|---|---|
| wing.wpc | move_aileron_r / move_aileron_l | aileron_r / aileron_l | ±17.3 | trailing edge up | the aileron; its horn, ball link, pushrod and servo arm follow |
| fuselage.wpc | move_elevator | elevator | ±21.4 | trailing edge down | the elevator; the same linkage follows |
| fuselage.wpc | move_rudder | rudder | ±15.8 | trailing edge right | the rudder; the same linkage follows |
| fuselage.wpc | prop | propeller | any | | the propeller on the motor's shaft |

Each linkage is a real four-bar: the servo arm on a revolute joint on its servo's output shaft, the pushrod
(with its ball link screwed on) between a ball joint over the arm's hole (the Z-bend) and a ball joint on the
horn's M2 ball stud; the Drive sits on the surface's hinge and the arm turns with it (about ±41° of servo for
the ailerons and the elevator, 24-34° for the rudder at its limits). The joint limits are the surfaces' throws.
At neutral and at both ends of every throw (and the four elevator x rudder corners, the propeller at 0, 45,
90 and 135°) `workpiece overlaps` reports nothing.

What the motion needed: the elevator got a V-bevelled nose and a notch over the fuselage's end (joined by a
4 mm bridge at the hinge), the rear top deck now ends under the stab's trailing edge, the rudder a V nose,
its horn the tall one (hole 22 up) 18.5 behind its leading edge and higher (z -18), its rod on the arm's
13 mm hole; the fin's cut-away clears 24° of up elevator; F4 moved to x 545 with a ±13 opening; each side
carries only its own pushrod exit (the rudder's 123 long, as the rod's crossing travels along the slanted
side), so the sides are now two parts; ball links and studs replaced the clevises (a clevis on a pin cannot
follow an arm that swings across it).

## What was checked

- `verify` on every part: steps, sketches fully constrained, drawings' problems and missing dimensions, lint:
  **clean on all 32 made parts and the bought bodies**.
- Assemblies: `overlaps` (static interference) and the way-in check of the instructions. Real interferences it
  found were fixed (side cap vs leading edge nose, F3 vs rear bottom, pushrods inside the clevis barrels,
  slot and channel clearances, the saddle 0.2 under the wing). What remains (listed in NOTES.md as BLOCKED,
  with repro scripts) is, as far as I can tell, false reports: every one is a part *through an opening* of
  another (fin tab through the stab slot, servos in their tray openings, wire in the strap channel, dowel in its
  bore, nuts and washers on screws, prop hub on the adapter), and one way-in report of a servo dropped into its
  opening (its mirror image passes).
- Cables: every bend at or above its least radius (servo wire 3, phases 7, power 6.6 = 1.5 x OD of
  fine-strand silicone).
- Masses: the bought parts weigh their datasheet masses (each a material of the density that makes it so).

Not done / simplified: no dihedral (a flat wing, ailerons carry the roll); the wing has no sheeting or
cap strips (open structure under film); no spinner or cowl; the servo leads' extensions are in the cable
lengths, not modelled as plugs; the Z-bends are not drawn (the rod starts 3 above the arm, on its ball joint); downthrust/side-thrust are 0
(shim the mount if it needs it); the CA hinges are listed, not modelled.

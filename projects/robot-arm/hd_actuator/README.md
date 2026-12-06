# Harmonic drive actuator from bought parts (SHD-25 / ILM70x10 / Circulo 7)

A second robot-arm joint actuator. The first one, in `../harmonic_actuator`, designs its own gear and motor. This one is built around catalogue parts from named makers. Only the parts that tie them together are designed here.

Run `python3 actuator.py` to write every `.wpc` file next to the script and to render the A3 assembly sheet (`actuator.wpc.views/drawing.pdf`). The build needs the `workpiece` CLI from main at `d0f2b30` or later (STEP files with solids that cannot be read, which Synapticon's has one of, are read without them, with a warning): `cargo build --release -p workpiece-cli`. A full build takes about 2 minutes.

**The makers' files** are not in the repository (they are theirs to give out, and TQ's drawing forbids passing it on): put them beside the script before running it — Harmonic Drive's `SHD-25-50-2SH-MHC.stp` (CADENAS, harmonicdrive.net), Synapticon's `SOMANET_Circulo_7.STEP` and TQ-RoboDrive's `ILM-E70X10 SERVO KIT PCB INFO REV.0100.step` (from the makers, on request). Everything else the script writes.

## What it is

| | |
|---|---|
| Ratio | 51:1 (flexspline fixed, circular spline as output, output turns the same way as the motor) |
| Output torque | 27 Nm rated, 69 Nm repeated peak, 127 Nm momentary peak (gear limits) |
| Output speed | 69 rpm at the gear's 3500 rpm average input; the motor runs to 3650 rpm at 48 V |
| Motor torque × 51 | 33.7 Nm rated (0.66 Nm), 109 Nm peak (2.13 Nm). The drive limits the peak to the gear's 69 Nm, i.e. 1.35 Nm or 12.4 A at the motor. |
| Supply | 48 V DC (Circulo 7: 8 A rms continuous, 24 A rms peak; motor rated 4.3 A rms, star-serial) |
| Feedback | Two absolute magnetic encoders on the Circulo: the motor ring (19 bit) and the output ring through the hollow shaft |
| Hollow bore | Ø9 through the output tube, for the next joint's cables |
| Mounting | Both links from the front: the static one on the seal carrier's face at z 32 (8 × M5 on PCD 117, 2 dowels Ø4, centred on its Ø124 h7), the output one on the output flange's face at z 40 (8 × M5 on PCD 52, Ø66 h7). The 8 between the two faces take the static link's flange (up to 6 thick) and 2 of running clearance |
| Size | Ø124 seal carrier at the front, Ø118 over the gear's pilot and Ø111 behind it, Ø84 / Ø78 body, Ø85 rear cover; 130.6 long from the rear cover to the output face (the 8 between the mounting faces included) |
| Mass | 2.63 kg, all of it modelled with its materials (the gear unit set to Harmonic Drive's 0.91 kg, the Circulo to Synapticon's 92 g + 13.3 g + 19.6 g, the motor to TQ's 183 g + 37 g) |

## Bought parts and where their numbers come from

| Part | Maker, part number | Source of the geometry |
|---|---|---|
| Gear unit | Harmonic Drive SHD-25-50-2SH | Harmonic Drive's STEP `SHD-25-50-2SH-MHC.stp` (CADENAS, placed as delivered). It was checked against catalogue table 271-1: Ø110 h7 (J), 22 long (D), 12 × Ø4.5 on PCD 102 (O), 12 × M4 × 6 on PCD 76 (T), wave generator bore Ø24 H7 (C), I = 21.6, circular spline Ø84 h6 (A). Ratings come from harmonicdrive.net, SHD-25-50-2SH. |
| Motor | TQ-RoboDrive ILM-E70x10 servo kit with PCB (stator + rotor) | TQ's STEP `ILM-E70X10 SERVO KIT PCB INFO REV.0100.step` and its drawing 329468.0100: stack Ø69 js8 (pressed into U6, as TQ's sheet 2 asks), 11.4 long, winding heads Ø67.2 for 4.5 each side, PCB inside Ø67.4 behind the B side; rotor Ø42 H8 / Ø48.53, 12.2 long, 0.4 past the stack each side. Two solids of SMD parts on its PCB cannot be read and are left out, with a warning |
| Servo drive with 2 encoders | Synapticon SOMANET Circulo 7 with its two magnetic rings | Synapticon's STEP `SOMANET_Circulo_7.STEP` (Onshape export: heatsink, boards and their parts, both rings, placed as Synapticon put them together). Placed three times, each with its own bodies: the drive fixed, the inner ring with the output, the outer ring with the motor. One solid of a board part (a 5 µm sliver face) cannot be read and is left out, with a warning |
| Bearings | SKF 61808-2RS1 (40 × 52 × 7), SKF 61804-2RS1 (20 × 32 × 7) | ISO 15 (catalogue, drawn in full) |
| Retaining rings | Smalley DNS-40, DNS-20 (shaft), DNH-52 (bore) | DIN 471 / 472 grooves (catalogue) |
| Shaft seal | 84 × 94 × 5, which Harmonic Drive specifies for the SHD-25 ("g", D84945; the NOK seal Harmonic Drive supplies) | catalogue, DIN 3760 AS profile, garter spring drawn |
| O-rings | 2 × 75 × 2 (bulkhead spigot, and the rear cover on the bulkhead; radial), FKM 75 | ISO 3601-1 (catalogue) |
| O-rings of the gear unit | 88.62 × 1.78 rear (f) and 66.5 × 1.3 front (e), supplied with the unit | in the STEP |
| Screws | ISO 4762, 8.8, Loctite 243 (the gear unit's screws Loctite 242, as Harmonic Drive asks) | catalogue |

The motor is modelled as an envelope: the outside, the seats and the space that must stay free are TQ's numbers; the inside is not modelled. Its masses are TQ's: stator 183 g and rotor 37 g of the 220 g kit (the rotor's share from its 0.196 kg cm²).

## Materials and finishes

| Part | Material | Finish |
|---|---|---|
| Housing, rear bulkhead, rear cover | EN AW-6082 T6 | black anodized |
| Seal carrier, encoder carrier, encoder hub | EN AW-7075 T6 | clear anodized |
| Output flange | EN AW-7075 T6 | hard anodized (the seal runs on it) |
| Input shaft | 42CrMo4 +QT | bright |
| Output tube | 1.4301 | bright |

The bought parts look as their makers make them: the Circulo's heatsink anodized pink-red, its boards black solder mask, its rings black (from Synapticon's photos); the gear unit steel. The STEP files are read by parts of their own (`shd25_50_2sh.wpc`, `circulo7*.wpc`) that give their bodies materials. Harmonic Drive's model is solid where the unit is not, so its outer unit gets the density that makes the whole 0.91 kg; the Circulo's boards are heavy-copper FR4 and the parts on them get the density that makes the drive 92 g.

## Edge breaks

Every designed part has its edges broken where it is turned: each outside corner a chamfer 0.5 × 45° (0.3 where a side is short) to deburr it, each inside corner the R0.2 a turning tool leaves. R0.2 is below the edge of the bearings, seals and rings that sit in those corners, and below the 0.3 chamfer of what fits into one. The grooves of the spiral rings keep sharp edges, and so do the seal's seat and the stator's shoulder. Corners with a side under 0.8 are left as they are. The rules are in `edge_breaks` in `actuator.py`; holes are drilled after the edges are broken.

## Layout

One frame: the axis is Z, the output faces +Z, and z = 0 is the gear unit's rear mounting face.

From the front:

1. **Output flange** (EN AW-7075 T6, hard anodized)
   - Sits on the circular spline's face at z 22, held by 12 × M4 × 12 into the spline's own threads. The unit's front O-ring seals this joint.
   - The next link centres on its Ø66 h7 boss and bolts to 8 × M5 on PCD 52, on a face at z 40, 8 in front of the static link's. The boss is a ring round an open pocket, to keep it light.
   - The seal's lip runs on its Ø84. Output speed is at most 69 rpm, so the lip sees at most 0.3 m/s.
   - Carries the 61804's floating seat. A recess at its back clears what the unit has inside Ø66.
2. **Seal carrier** (7075 T6)
   - Clamped on the outer ring's front face at z 20 by the same 12 screws that hold the unit to the housing: M4 × 40 through the carrier and the outer ring into the housing, their heads in counterbores.
   - Uses flange sealant on that face, which is what Harmonic Drive asks for mating faces without an O-ring.
   - Holds the 84 × 94 × 5 seal, its lip facing the gear, pressed in from behind against a lip.
   - **The static link's mount**: 8 × M5 through its 8-thick rim on PCD 117, 2 dowel holes Ø4 H7, centred on its Ø124 h7, front face at z 32. The gear unit's outer ring is its static member, so the reaction torque goes from the outer ring into the link without passing the housing. The output link bolts to the output flange 8 further forward: both links are fitted from the front.
3. **Gear unit**
   - Centred in the housing's Ø110 H7 pilot (6 long), its rear face on the housing's front face.
   - The housing's front face is relieved for the unit's own four M3 bolt heads, which stand 3 out at 15° + 90°k.
   - Inside the front face, the Ø68 recess leaves Harmonic Drive's minimum housing clearance behind the flexspline (Ø66 × 1.5).
4. **Motor** (TQ's STEP and drawing 329468.0100)
   - The stator is pressed into Ø69 U6 from behind, its A side's stack face (its mounting edge) against the shoulder at z −6. The Ø68 recess, 6 deep, takes its A-side winding heads (Ø67.2, 4.5).
   - The rotor is glued on the shaft's Ø42 f7 (its bore H8) against a Ø44 shoulder, 0.4 in front of the stack's face, as TQ places it.
   - Its PCB is behind the B side; 3.6 free behind it for the wires to the Circulo.
5. **Input shaft** (42CrMo4 +QT)
   - Carries the wave generator on Ø24 against a flange, with 4 × M3 × 10 into the generator's own threads (PCD 30, Harmonic Drive's Q). A Ø24 neck behind the flange leaves room for the heads and an L-key.
   - Bore: Ø15 from the front, for the output tube; Ø32 from the back. A 2-long land in front of the DNS-20's groove (DIN 471 asks 1.5 at least: it was 0.3).
   - The Ø42 the rotor is glued on runs on to the 61808, its end the bearing's shoulder: the rotor slides on from behind.
6. **Bearings** (locating at the rear, floating at the front, straddling the motor and the wave generator)
   - Rear 61808 (locating): its inner ring sits between the shaft's Ø42 shoulder and a DNS-40 behind it. Its outer ring sits between the bulkhead's lip and a DNH-52. The encoder carrier, glued on behind, stops against the shaft's end with a 0.6 notch clear of the DNS-40, so the bearing never loads the glue.
   - Front 61804 (floating): its inner ring sits between the shaft's shoulder and a DNS-20, and its outer ring floats in the output flange.
7. **Encoders**
   - Where Synapticon's STEP puts them against its mounting face: the inner ring (output, Ø20/33) 1.4 in front of the board's underside, the outer ring (motor, Ø35/48) 1.7.
   - The outer ring sits in the encoder carrier's Ø48 H7 pocket (glued).
   - The inner ring sits on the encoder hub's Ø20 against its shoulder, the hub on the output tube's Ø12 against the tube's shoulder: both glued (Loctite 638).
   - The tube goes in from behind with the hub on its end, before the Circulo is on. Its front end is glued into the output flange against the flange's lip as the flange goes on.
8. **Rear bulkhead** (6082), 17.5 long, Ø81
   - Its spigot sits in the housing's Ø80 H7 recess against the step at z −28.5, with an O-ring 75 × 2; 4 × M2.5 × 20 counterbored in its rear face, at 90°, 130°, 225° and 250°, where the heatsink leaves room over their heads for a key (checked with rods in their place: from 70° to 150° and from 210° to 265°).
   - The Circulo 7's heatsink lies on its rear face at z −46, which is the board's thermal interface and functional earth, as Synapticon asks. Its three holes are blind (Ø3 × 6 in the STEP, read as tapped M3): 3 × M3 × 16 from the bulkhead's front, counterbored.
   - Three Ø3 passages on R31.4 carry the stator's phase and sensor wires up to the board's phase terminals.
9. **Rear cover** (6082), Ø85, 2 thick
   - Its skirt goes over the bulkhead to the housing, sealed by an O-ring 75 × 2 in a groove of the bulkhead, held by 3 radial M3 screws.
   - It leaves 6 mm over the Circulo's connectors (36.1 high with plugs).
   - The hollow exits in the middle.

## Subassemblies, and the order it goes together in

The assembly's steps are its assembly instructions, in order: each part, then its screws; a bearing, then its ring. What turns together is one subassembly or held by its origin on one; what turns about the axis is held by a revolute joint on the bulkhead or the housing, and the gear ties them: the output follows the input shaft 1 : 51, the same way (`reduction`), and the output tube follows the output (`tube_glued`, 1 : 1). The input shaft's joint has limits (0 to 360°), so the Motion slider turns it one turn and the output 7.06°.

| Subassembly | File | What |
|---|---|---|
| Housing assembly | `housing_asm.wpc` | the housing, the stator pressed in from behind against its shoulder |
| Input shaft assembly | `input_shaft_asm.wpc` | the shaft, the rotor glued on, the 61808 pressed on against the Ø42's end, its DNS-40 |
| Rear bulkhead assembly | `bulkhead_asm.wpc` | the bulkhead and its two O-rings |
| Output tube assembly | `output_tube_asm.wpc` | the tube, the encoder hub and the inner encoder ring glued on its end |
| Seal carrier assembly | `seal_carrier_asm.wpc` | the carrier and the seal pressed in |

The actuator, step by step (`actuator.wpc`). The Circulo can only be screwed on from the bulkhead's front, so the rear goes together as a module, outside the housing, before it goes in: the actuator starts from the bulkhead.

1. The rear module: the bulkhead assembly; the input shaft assembly in it, its 61808 against the bulkhead's lip, then the DNH-52 behind the bearing; the encoder carrier with the motor ring glued on (Loctite 638), against the shaft's end; the output tube assembly slid into the shaft from behind; the Circulo, then its 3 × M3 × 16 from the bulkhead's front; the wave generator, then its 4 × M3 × 10 (Loctite 242; grease 4B No. 2).
2. The module into the housing assembly's recess, the rotor through the stator; the 4 × M2.5 × 20 through the heatsink's gaps.
3. The gear unit into its pilot (its wave generator slips into the flexspline as it goes on).
4. The seal carrier assembly on it, then the 12 × M4 × 40 through both (Loctite 242).
5. The 61804, then its DNS-20, on the shaft; the output flange on the circular spline, Loctite 638 on the tube's front end (the tube seats against the flange's lip), then its 12 × M4 × 12.
6. The rear cover (O-ring on the bulkhead), then its 3 × M3 × 6.

Everything is placed onto what is there already, by its origin on the part that holds it or by its seat (a standard part), so each step can be put in in turn; the bulkhead assembly stands where it is put. Checked: with the input shaft driven to 90°, the output and the output tube stand at 1.765° (90/51), and what is fastened to the shaft (the wave generator, the encoder carrier, the motor ring, the 61804) turned with it.

**Assembly instructions**: the step `instructions` (Annotate → Instructions) draws the assembly after each of these steps, four to an A4 page, what the step puts in shaded blue and captioned with what and how many; the steps at the back seen from below. `actuator.wpc.views/instructions.pdf`, each page as a PNG beside it.

## Dimensions, fits and drawings

Every made part has a manufacturing drawing (its `drawing` step; `<part>.wpc.views/drawing.pdf`): its section through the axis with the profile's dimensions, and its end view with the holes, their callouts and pitch circles; ISO 2768-mK for what has no tolerance of its own. The profiles are dimensioned from each part's datum face, the face it is located by (the sketch's own origin holds nothing; the datum face is pinned by a fixed construction line), and where a feature belongs to another face, from that one: a spiral ring's groove from its bearing's face (7 +0.1, the bearing's width) and its width from its flank (H13). Holes are dimensioned by their pitch circle about the axis and their angle.

| Part | Datum | Functional dimensions and fits |
|---|---|---|
| Housing | front face (the gear unit's seat) | pilot Ø110 H7 (6 +0.1 deep); stator Ø69 U6, its shoulder 6 ±0.05; recess Ø80 H7, its stop 28.5 ±0.05 |
| Seal carrier | back face (on the gear unit) | seal bore Ø94 H8 (DIN 3760), its lip 7.5 +0.1; centring Ø124 h7; front face 12 ±0.05; dowel holes Ø4 H7 |
| Input shaft | the 61808's shoulder | 61808 seat Ø40 k5, 61804 seat Ø20 k5; wave generator's seat Ø24 h6, its face 45.25 ±0.03 from the datum; rotor Ø42 f7, its shoulder 24.4 ±0.1; grooves Ø37.5 h12, Ø19 h11 |
| Output flange | back face (on the circular spline) | seal track Ø84 h11; 61804's floating seat Ø32 H7; pilot Ø66 h7; output face 18 ±0.05; tube bore Ø13 H8 |
| Output tube | front end (on the flange's lip) | Ø13 f7 and Ø12 f7 (glued); the hub's shoulder ±0.1 |
| Encoder hub | front face | ring seat Ø20 f7, its shoulder 1 ±0.05; bore Ø12 H8 |
| Encoder carrier | inner shoulder (on the shaft's end) | bore Ø40 F8 (glued on k5); ring pocket Ø48 H8, its floor 0.66 ±0.05 |
| Rear bulkhead | front face (on the housing's stop) | 61808 seat Ø52 J7, its lip 1.5 ±0.05, DNH groove Ø55 H12; spigot Ø80 f7; Ø81 h9 under the cover; rear face (the Circulo) 17.5 ±0.05 |
| Rear cover | front face | bore Ø81 H9 |

The functional chain that places the wave generator in the flexspline: housing front face → its stop (28.5 ±0.05) → bulkhead front face → its bearing lip (1.5 ±0.05) → the 61808 → the shaft's shoulder → the wave generator's face (45.25 ±0.03).

**Thin walls**: the build reports any wall of a profile thinner than 2 between faces that face away from each other. The housing's lip round the bulkhead's recess was 2 thick (Ø84 over Ø80): it is 4 now (Ø88), and Ø113 behind the gear's pilot leaves 2 round the pockets for the unit's bolt heads (it was 1). The bulkhead's land between its spigot and the cover's O-ring groove was 1.1: 2 now. The shaft's land in front of the DNS-20's groove was 0.3: 2 now.

## Weight and size

From the version before this one (with the static link's mount already moved to the front), by part, in g:

| Part | Before | Now | What changed |
|---|---|---|---|
| Rear cover | 266 | 114 | 2 thick instead of 3.5; 6 over the connectors instead of 10 |
| Housing | 384 | 309 | Ø111 behind the gear's pilot instead of Ø118; the motor section Ø78 where it can be |
| Input shaft | 294 | 255 | Ø32 bore from the back instead of Ø28 |
| Bulkhead | 142 | 129 | |
| Seal carrier | (12 thick all over) | 142 | the rim with the link's taps 8 thick |
| Output flange | 119 | 156 | +37 for the 8 between the mounting faces |

All in all, 2.63 kg against about 2.75 kg (2.60 before the walls the drawings asked for were thickened: the housing round the bulkhead's recess and behind the gear's pilot). The cover is Ø85 instead of Ø88. The actuator is 2.5 longer: the 8 between the mounting faces, and 2 for the notch between the bearing's ring and the glued encoder carrier, are partly made up by a shorter cover.

## Checked

- **Build:** all 22 parts (the subassemblies and the STEP wrappers included) and the assembly build without failed steps (the Circulo's and TQ's STEP files warn of the solids left out); every chamfer and fillet builds; every sketch is fully defined. The assembly sheet has a section, an isometric view, detail E at 2:1, balloons and the parts list. Each made part's drawing shows every dimension of its model.
- **Hole directions:** every hole is checked after it is drilled for the side it went (`check_z`). A hole sketched on a datum plane goes into whichever side has material: two were sketched on the wrong face and caught.
- **Interference** (`cargo run --release -p workpiece-part --example interference -- . actuator.wpc`). What remains is expected:
  - screw threads in tapped holes: the M4s in the housing and in the circular spline, the M3s in the wave generator, the Circulo's heatsink and the bulkhead (the cover's), the M2.5s in the housing;
  - the gear unit's rear O-ring, drawn uncompressed in the STEP (941 mm³ against the housing face);
  - the two 75 × 2 O-rings, drawn round and unstretched: at their free size they also touch the bulkhead's screws (0.2 mm³); stretched onto their grooves' floors they are clear of them;
  - the R0.2 fillets in the bearings' seats and the rotor's: the catalogue's bearing rings and TQ's rotor are drawn with sharp corners (0.5 to 1.4 mm³). Real 618 rings have an edge of at least 0.3 there, which a R0.2 fillet clears; ask TQ for the rotor bore's edge.

  Running gaps: rotor to stator 0.53 (air gap, Ø48.53 in Ø49.6); inner ring to the board 1.4 and outer ring 1.7 (Synapticon's own placement); the rings sit on their seats without play; encoder carrier to bulkhead 0.5; output flange to the unit's front part 0.2.

## Open

- **Harmonic Drive confirmation drawing:** ask for it. The CADENAS model is simplified (the circular spline and the outer ring are one body), and table 271-1 leaves the axial positions to it.
- **Wave generator fixing:** the 4 × M3 on PCD 30 are taken to fix the wave generator; confirm against the confirmation drawing. Otherwise order the generator with a keyed Ø24 bore, which is a standard modification of C.
- **Circulo mounting thread:** the STEP has three blind holes Ø3 × 6 in the heatsink, taken as tapped M3 (CAD draws a tapped hole at its nominal size). Confirm with Synapticon; for thread-forming screws the holes would be for a smaller size. The connectors' keep-out (36.1 high with plugs) is still from the dimension drawing.
- **Circulo masses:** its STEP has no materials. Synapticon's figures (92 g, rings 13.3 g and 19.6 g) are in the mass above, not in the model.
- **Parts list:** the Circulo's three placements are listed by the STEP's name each: the drive, the inner ring and the outer ring.
- **Output flange seal track:** the seal runs on hard-anodized aluminium. That is fine at the output's speed; for a longer life, use a steel output flange or an 84 mm wear sleeve.
- **Not done:** no FE analysis, and no tolerance stack worked out for I = 21.6 ± 0.2 (the chain is dimensioned for it: see "Dimensions, fits and drawings"). The parts are drawn at nominal size, the fits on the drawings. The drawings' lint still asks for a few dimensions' texts to stand nearer what they measure.

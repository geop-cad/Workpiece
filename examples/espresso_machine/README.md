# Single-boiler espresso machine

![render](render.png)

A home espresso machine a small workshop can build: a turned brass boiler (311 ml) with a screwed,
O-ring-sealed lid, a 1000 W screw-in element, a turned brass group head with a 58 mm bayonet,
shower screen and gasket, a turned portafilter with a POM handle, an Ulka EP5 vibratory pump, an
over-pressure valve, a 3-way solenoid, a 1,9 l stainless tank, a drip tray with grate, all in a
bent stainless case; PID temperature control through a solid-state relay, a 125 °C thermal
cut-out, protective earth to case and boiler. 18 made parts with drawings, 17 kinds of bought
parts, 49 standard fasteners, 19 wires and 7 tubes routed in the case. 14,9 kg.

| file | what |
|---|---|
| `espresso_machine.py` | builds everything (`python3 espresso_machine.py [part \| parts \| asm \| final]`) |
| `design.py` | every number, where it comes from, and the calculations (`python3 design.py`) |
| `turned.py`, `sheetmetal.py`, `bought.py` | the made and bought parts |
| `assembly.py` | the assembly, fasteners, portafilter joint, wires and tubes, instructions |
| `common.py` | helpers (pipe-thread callouts, notes blocks, materials) |
| `*.wpc` + `*.wpc.views/drawing.pdf` | each part and its manufacturing drawing; `espresso_machine.wpc` the assembly (A1 sheet, parts list) |
| `bom.json`, `wiring.md` | bill of materials; wiring and tube list with cut lengths |
| `render.png`, `assembly.mp4` | the picture; the assembly instructions as a film |
| `NOTES.md` | the friction log |

## Layout

x towards the user, y to the right, z up, z = 0 the underside of the base. The case is
230 × 300 × 380 (+15 feet). The front 130 mm below z = 228 is the open brew bay: the frame's Z
(2 mm stainless: foot on the base, the bay's back wall, the shelf) carries the boiler on its
shelf and the group under it, clamped together through the shelf by four M5 from the boiler's
floor flange into the group (heads beside the boiler body, reachable from above). The rear
compartment holds the tank (lifts out through the cover's top), the pump on its bracket, the
over-pressure valve, the SSR and the two Wago buses on the frame wall's back (the wall is the
SSR's heat sink), the mains inlet on the back panel; the PID and two rocker switches are in the
front panel above the bay.

Water: tank → T1 silicone → pump → T2 PTFE → over-pressure valve (10 bar, return T4 to the tank)
→ T3 copper → lid inlet elbow → dip tube to 10 mm over the boiler floor; boiler top (lid outlet
banjo) → T5 copper → 3-way solenoid → T6 copper down through the shelf → group side port →
dispersion chamber → shower screen. The solenoid's exhaust spigot goes straight down through the
shelf into the drip tray (T7).

## Calculations (design.py)

Boiler test pressure 15 bar (1,5 × the valve's 10 bar), CW614N taken at Rp0,2 = 160 MPa (soft,
at 125 °C: conservative), safety factor 4 at the test pressure: S = 40 MPa.

| what | result | how |
|---|---|---|
| boiler wall needed | 1.31 mm | t = p·D/(2·S) = 1.5·70/(2·40) |
| boiler wall (thinnest, at the thread) | 4.0 mm, hoop stress 13.1 MPa, SF 12 on Rp0,2 |  |
| boiler floor needed | 5.6 mm (have 12) | t = d·√(C·p/S), C = 0,17 integral |
| lid plate needed | 7.4 mm (have 16) | t = d·√(C·p/S), C = 0,30 |
| lid force at 15 bar | 5.77 kN | F = p·π/4·D² |
| lid thread shear | 2.5 MPa (τ allow 24) | A = π·d3·L·0,75 |
| portafilter thrust at 15 bar | 3.96 kN | on the Ø58 basket |
| group screws 4 x M5 A2-70 | 70 MPa, SF 6.4 on Rp0,2 | σ = F/(4·As), As = 14,2 mm² |
| O-ring 66x2 gland | root Ø67 h9, width 2.7 +0,2, bore Ø70 H8 | squeeze 25 %, stretch 1.5 %, fill 78 % |
| boiler water | 311 ml | bore × column + lid pocket − element and dip tube (12 ml) |
| heat to set point | 285 kJ | (m_w·4186 + m_brass·380)·85 K |
| warm-up, boiler | 5.0 min at 1000 W | boiler at set point; the group follows over ~10 min by conduction |
| heater current | 4.35 A | R = U²/P = 52.9 Ω |
| pump + solenoid | 0.24 A |  |
| total | 4.61 A | fuse T 6,3 A 5x20 in the inlet (1,4 × I) |
| wires | mains in and heater circuit 1,0 mm² (H05V-K; SiF silicone 180 °C at the boiler); pump, solenoid, PID 0,75 mm² H05V-K; SSR control 0,5 mm²; PE 1,0 mm² green/yellow | IEC 60335-1: ≥ 0,75 mm² for mains; PE ≥ phase |
| thermal cut-out | KSD301 125 °C NC, manual reset, 250 V 16 A, on the lid | 20 K over the set point; opens a dry or runaway boiler long before the brass/O-ring limit (EPDM 150 °C) |
| SSR dissipation | 7.0 W | 25 A SSR, 1,6 V drop, on the 2 mm stainless frame wall with a thermal pad (≈ 0,03 m² of sheet: ~25 K rise) |

**O-ring gland** (ISO 3601-2 practice, radial static, cord 2): bore Ø70 H8, groove root Ø67 h9,
width 2,7 +0,2: 25 % squeeze, 78 % fill, ring stretched 1,5 %. The library's O-rings are metric
stock sizes (66 × 2 EPDM 70: hot water, food contact; FKM is not for steam/hot water).

**Lid**: M76 × 1,5 (ISO 261 fine), 12 engaged: thread shear 2,5 MPa at 15 bar; the plate over
the pocket 16 thick against 7,4 needed (the G 1/2 element boss and the ports weaken it; the
margin covers that). The flat-end formula is ASME VIII UG-34's, C = 0,17 integral floor, 0,30
for the screwed plate.

**Heating**: 1000 W, 4,35 A; 311 ml water and 5,4 kg brass to 105 °C in about 5 minutes for the
boiler, ~10 min more until the group (clamped to the boiler through the shelf, a Ø58 spigot
almost touching the group's top) is at temperature. The PID (K thermocouple in an M4 in the
lid) switches the element through a 25 A SSR (7 W loss on the frame wall).

**Safety**: T 6,3 A fuse in the C14 inlet (4,6 A total); KSD301 125 °C manual-reset cut-out in
series with the element, screwed to the lid (20 K over the set point, far under the EPDM's
150 °C); PE from the inlet to an earth stud on the base and on to the boiler's flange (M4 in
it); the cover, panels and frame are screwed metal to metal (stainless screws, rivet nuts).
Wires: mains and heater 1,0 mm² (silicone SiF near the boiler), 230 V signals 0,75 mm², SSR
drive 0,5 mm², PE 1,0 mm² green/yellow. Every pressure part tested to 15 bar.

**Fits**: Ø70 H8 / f7 lid spigot in the boiler (it must slide past its O-ring), Ø58 h11 boiler
spigot in the shelf's Ø60, gasket bore Ø72,5 +0,1 for the 73 mm gasket (0,5 squeeze), shower
screen recess Ø60 +0,2, portafilter bore Ø58,6 +0,2 for the 58 mm basket, ear tops ± 0,05 from
the rim (they set how the rim meets the gasket), dip tube 6 h9 in Ø6 H7 with Loctite 638.

## How each part is made

Turned (CW614N brass, POM): boiler body (Ø110 bar: flange, Ø84 body, Ø70 H8 bore, M76 × 1,5),
lid (Ø90 bar: ports on a mill), group head (Ø110 bar; the bayonet's two 66° entry notches and
the port's flat milled, Ø8 end mill), portafilter body (Ø95 bar; ears and handle flat milled,
chrome plated), spout, handle, feet; the dip tube is a cut tube. Every turned drawing gives the
section through the axis with all diameters and lengths from the datum face, fits, surface
texture where something seals, threads (metric callouts; G pipe threads as words, ISO 228-1),
edge breaks and stock.

Sheet metal (1.4301, laser cut, press-brake bent, inside radius = thickness, K 0,44): base pan,
frame, cover (top and both sides from one sheet), front and back panels, tank and drip tray
(bent as boxes, corners TIG welded), grate, tank lid, pump bracket. Each sheet has the bent part
and its flat pattern with the bend lines; holes are listed in a hole table from the sheet's
corner O (tags on the views).

## Assembly

The order is the instructions' (`espresso_machine.wpc.views/instructions*.pdf`, the film
`assembly.mp4`): base, feet (from below), group with its elbow, frame lowered over it and
screwed to the base, boiler on the shelf and its four M5 into the group, gasket and shower
screen into the group from the bay, O-ring and dip tube, lid screwed in (pin spanner), element,
thermocouple, cut-out, lid fittings; SSR on the frame wall, tank, rivet nuts' pump bracket,
pump in its grommets, valve on the wall, solenoid on the shelf; buses and earth stud; back panel
with the inlet, front panel with PID and switches; wires and tubes as the list says; cover from
above and its 16 side screws; tank lid, drip tray and grate from the front; the portafilter in
from the front under the group, ears in the notches, turned 45° to lock (a revolute joint:
`Drive` "lock", -135° going in, -90° locked).

### Wiring and tube list (cut = laid + 20 mm, rounded)

| label | from | to | kind | laid (mm) | cut (mm) | ends |
|---|---|---|---|---|---|---|
| T1 | tank.suction | pump.inlet | silicone 5 x 9, food grade | 541 | 570 | filter / barb 8 |
| T2 | pump.outlet | opv.in | PTFE 6 x 4 | 230 | 250 | compression 6 / compression 6 |
| T3 | opv.out | fit_lid.tube | copper 6 x 0,8, annealed | 278 | 300 | compression 6 / compression 6 |
| T4 | opv.return | tank.return | silicone 4 x 7, food grade | 305 | 330 | barb 6 / loose |
| T5 | fit_out.tube | solenoid.in | copper 6 x 0,8, annealed | 247 | 270 | compression 6 / compression 6 |
| T6 | solenoid.out | fit_group.tube | copper 6 x 0,8, annealed | 153 | 180 | compression 6 / compression 6 |
| T7 | solenoid.exhaust | tray.drain | silicone 6 x 9, food grade | 199 | 220 | barb 6 / loose |
| W1 | inlet.L | switch_power.in | H05V-K 1,0 mm² brown | 406 | 430 | 6.3 receptacle / 6.3 receptacle |
| W2 | switch_power.out | bus_L.p1 | H05V-K 1,0 mm² brown | 151 | 180 | 6.3 receptacle / ferrule |
| W3 | inlet.N | bus_N.p1 | H05V-K 1,0 mm² blue | 334 | 360 | 6.3 receptacle / ferrule |
| W4 | bus_L.p2 | pid.L | H05V-K 0,75 mm² brown | 203 | 230 | ferrule / ferrule |
| W5 | bus_N.p2 | pid.N | H05V-K 0,75 mm² blue | 166 | 190 | ferrule / ferrule |
| W6 | bus_L.p3 | ssr.1 | SiF 1,0 mm² brown | 246 | 270 | ferrule / ring M4 |
| W7 | ssr.2 | cutout.a | SiF 1,0 mm² brown | 349 | 370 | ring M4 / 6.3 flag receptacle |
| W8 | cutout.b | heater.a | SiF 1,0 mm² brown | 113 | 140 | 6.3 flag receptacle / ring M4 |
| W9 | heater.b | bus_N.p3 | SiF 1,0 mm² blue | 202 | 230 | ring M4 / ferrule |
| W10 | bus_L.p4 | switch_brew.in | H05V-K 0,75 mm² brown | 201 | 230 | ferrule / 6.3 receptacle |
| W11 | switch_brew.out | pump.L | H05V-K 0,75 mm² brown | 354 | 380 | 6.3 piggy-back / 6.3 receptacle |
| W12 | pump.N | bus_N.p4 | H05V-K 0,75 mm² blue | 276 | 300 | 6.3 receptacle / ferrule |
| W13 | switch_brew.out | solenoid.L | H05V-K 0,75 mm² brown | 110 | 130 | 6.3 piggy-back / 6.3 receptacle |
| W14 | solenoid.N | bus_N.p5 | H05V-K 0,75 mm² blue | 222 | 250 | 6.3 receptacle / ferrule |
| W15 | pid.SSR+ | ssr.3 | LiY 0,5 mm² red | 262 | 290 | ferrule / ferrule |
| W16 | pid.SSR- | ssr.4 | LiY 0,5 mm² black | 269 | 290 | ferrule / ferrule |
| W17 | thermocouple.lead | pid.TC+ | thermocouple K 2 x 0,22, glass/silicone | 211 | 240 | probe lead / ferrules |
| W18 | inlet.PE | earth.pe2 | H07V-K 1,0 mm² green/yellow | 193 | 220 | 6.3 receptacle / ring M4 |
| W19 | earth.pe1 | boiler.pe | H07V-K 1,0 mm² green/yellow | 384 | 410 | ring M4 / ring M4 |

Circuit: inlet L → power switch → L bus → (PID L; SSR 1 → SSR 2 → cut-out → element → N bus;
brew switch → pump and solenoid → N bus); inlet N → N bus → PID N; PID SSR+/- → SSR 3/4;
thermocouple → PID TC; inlet PE → earth stud → boiler.

## What was checked

- every part: `verify` clean (sketches fully constrained, drawings without problems, lint);
  the assembly: `verify` clean — no part stands in another (`overlaps`), every part has a way in
  in the instructions' order (`check`), no cable or tube bends tighter than it may (wires 4 × Ø,
  silicone 12-15, PTFE 15, annealed copper 10), and the routes were tuned against keep-out
  boxes around the parts (the library does not check a cable against the parts: NOTES.md);
- the masses (14,9 kg) from the model;
- the drawings looked at sheet by sheet.

## Not done / not right

- The bayonet's ramps are flat (the lip is level; a real group has 2-3° ramps so the handle
  tightens the rim into the gasket). The shower screen's holes, the basket's holes, the
  element's and pump's insides are not modelled.
- Bought parts' outlines are from typical datasheets (EP5, KSD301, REX-C100, KCD3, C14 inlet);
  check against the actual parts before cutting the panels.
- The thermocouple and the cut-out sit on the lid, not in the water: the PID's tuning has to
  take the lid's lag.
- The tank's hoses hang in from the top; there is no water-level switch.
- No steam wand (brew only).

"""The espresso machine's numbers: every size the model is built from, each derived from the ones
before it or from where it comes from (a standard, a bought part's datasheet, a calculation).

    python3 design.py           prints the design calculations (the README's numbers)

Coordinates of the assembly: x towards the user (the machine's front looks along +x), y to the
user's right, z up; z = 0 the underside of the base sheet, x = 0 the middle of the case's depth.
"""
import math

# ---------------------------------------------------------------- what the machine has to do
P_BREW = 0.9        # MPa: 9 bar brew pressure at the puck (espresso practice)
P_OPV = 1.0         # MPa: the over-pressure valve opens at 10 bar (set on the valve)
P_TEST = 1.5        # MPa: 15 bar hydrostatic test of the boiler (brief: 1.5 x the valve's setting)
T_BOILER = 105.0    # °C: boiler set point, ~93 °C at the puck through the group (single boiler, brew only)
T_AMBIENT = 20.0    # °C
V_BOILER = 300.0    # ml: boiler water (brief)
U_MAINS = 230.0     # V, 50 Hz
P_HEATER = 1000.0   # W: screw-in element, G 1/2 boss (bought; 230 V 1000 W, the common size)
P_PUMP = 48.0       # W: Ulka EP5 230 V 50 Hz (datasheet: 48 W, 15 bar max)
P_SOLENOID = 8.0    # W: 3-way solenoid valve coil 230 V AC (datasheet 8 W)
P_PID = 5.0         # W: 48 x 48 PID controller (REX-C100 class: < 5 VA)

# ---------------------------------------------------------------- materials (strength)
# CW614N (CuZn39Pb3) brass bar, EN 12164, drawn R430: Rp0,2 >= 250 MPa; taken as the annealed
# value 160 MPa at the boiler's 105-125 °C (brass loses ~10 % by 150 °C): conservative.
BRASS_RP = 160.0          # MPa
SF_TEST = 4.0             # safety factor on yield at the TEST pressure (pressure-vessel practice: 1.5 x 2.7)
S_ALLOW = BRASS_RP / SF_TEST   # MPa allowable stress at 15 bar
A2_70_RP = 450.0          # MPa: stainless screws ISO 3506 A2-70, Rp0,2

# ---------------------------------------------------------------- sheet metal
T_CASE = 1.0        # mm: cover and panels, stainless 1.4301 (2B) 1,0
T_BASE = 1.5        # mm: base pan, stainless 1.4301 1,5
T_FRAME = 2.0       # mm: the brew-bay frame that carries boiler and group, 1.4301 2,0
T_SMALL = 1.5       # mm: brackets
T_TRAY = 1.0        # mm: drip tray, tank (corners TIG welded)
R_BEND = lambda t: t     # inside bend radius = sheet thickness (air bending, V-die 8 x t)
K_FACTOR = 0.44     # neutral layer (the library's default for air bending)

# ---------------------------------------------------------------- the case
CASE_W = 230.0      # y: across
CASE_D = 300.0      # x: deep
CASE_H = 380.0      # z: base underside to the top of the cover
X_BACK, X_FRONT = -CASE_D / 2, CASE_D / 2
Y_SIDE = CASE_W / 2                     # outside of the cover's sides
Y_IN = Y_SIDE - T_CASE                  # inside of the cover's sides: what fits in between
Z_TOP = CASE_H                          # top of the cover
BASE_FLANGE = 30.0                      # base pan's side and back flanges, up (to z = 30)
FOOT_H = 15.0                           # feet under the base
FOOT_D = 30.0
FOOT_AT = [(sx * 128.0, sy * 98.0) for sx in (1, -1) for sy in (1, -1)]

# ---------------------------------------------------------------- the brew bay and its frame
BAY_X = 20.0                            # back of the frame's wall (the bay is in front of it)
SHELF_Z = 228.0                         # top face of the shelf that carries boiler and group
SHELF_FLANGE = 30.0                     # the shelf's side flanges, down
BX = (BAY_X + T_FRAME + R_BEND(T_FRAME) + X_FRONT) / 2   # boiler and group axis: middle of the shelf
GROUP_PCD = 96.0                        # 4 x M5 through boiler flange, shelf, into the group
GROUP_SCREW = "M5"

# ---------------------------------------------------------------- boiler (turned brass)
B_BORE = 70.0          # water bore, H8: the lid's O-ring seals in it
B_OD = 84.0            # body outside
B_FLANGE_D = 108.0     # bottom flange (turned from Ø110 bar)
B_FLANGE_T = 12.0      # bottom flange = floor thickness
B_SPIGOT_D = 58.0      # spigot through the shelf onto the group (heat path, centring)
B_SPIGOT_H = T_FRAME - 0.05   # 0,05 short of the shelf: the flange clamps the shelf, not the spigot
B_THREAD = 76.0        # M76 x 1,5 (ISO 261 fine series) for the screwed lid
B_PITCH = 1.5
B_THREAD_L = 15.0      # thread length in the body from its top face
B_RELIEF_D = 77.0      # thread undercut (DIN 76 internal, ≥ major + 0,5)
B_RELIEF_L = 3.0
B_SEAL_LEN = 10.0      # the lid's seal spigot below the thread
LID_FLANGE_T = 6.0
LID_POCKET_D = 60.0
LID_PLATE = 16.0       # the lid's plate over the pocket (from calculation below: ≥ 7,6)
# The water column: from the floor to the lid's spigot, for 300 ml with the pocket, less the
# element and dip tube.
LID_IN = B_THREAD_L + B_SEAL_LEN        # how far the lid reaches into the body below its top
B_WATER_L = 73.0
B_H = B_FLANGE_T + B_WATER_L + LID_IN   # body height, bottom face of the flange to top face

# O-ring: metric 66 x 2 EPDM 70 (hot water, food contact; the library's sizes) in a radial static
# (piston) gland, ISO 3601-2 practice for cord 2: depth t = 1,5 (25 % squeeze), width b = 2,7.
ORING = "66x2"
ORING_ID, ORING_CORD = 66.0, 2.0
GLAND_DEPTH = 1.5
GLAND_W = 2.7
GLAND_ROOT = B_BORE - 2 * GLAND_DEPTH  # Ø67 h9: the ring is stretched 1,5 % onto it
GLAND_FROM_TOP = B_THREAD_L + 4.5     # groove's upper side below the body's top face

# Lid ports, (x, y) on the lid's top: heater G 1/2 centre; inlet (dip tube) and outlet G 1/8 on x
# (one section shows all three); thermocouple M4 and the cut-out's two M3 on y; two pin-spanner holes on the diagonal.
PORT_R = 24.0
LID_PORTS = dict(heater=(0.0, 0.0), inlet=(-PORT_R, 0.0), outlet=(PORT_R, 0.0))
TC_AT = (0.0, -26.0)
KSD_AT = (0.0, 26.0)          # cut-out's middle; its screws 24 apart along x (datasheet)
KSD_PITCH = 24.0
SPANNER_XY = 24.0    # pin-spanner holes at (-24, 24) and (24, -24)
G18 = dict(d=9.728, pitch=0.907, drill=8.8, name="G 1/8")    # ISO 228-1
G12 = dict(d=20.955, pitch=1.814, drill=18.6, name="G 1/2")  # ISO 228-1

# ---------------------------------------------------------------- group head (turned brass)
# Local z = 0 at its mouth, up. 58 mm basket, E61-size gasket 73 x 57 x 8 (bought).
GASKET = (73.0, 57.0, 8.0)
G_SKIRT_D = 100.0
G_FLANGE_D = B_FLANGE_D
G_FLANGE_T = 13.0      # (the M5 go 13 down into it; the side port's fitting clears its underside)
G_H = 52.0
G_LIP = 5.0            # the lip the portafilter's ears ride on
G_GROOVE = 6.0         # the groove they turn in
G_BORE = 74.0          # the cup's way in (cup Ø72)
G_GROOVE_D = 91.0
G_NOTCH_R = 45.5       # entry notches through the lip, out to R45,5
G_NOTCH_DEG = 66.0     # (the ears are 40°: room for the R4 the end mill leaves)
G_NOTCH_AT = 45.0      # notches at 45° and 225° (handle at -45° to go in, turn 45° to lock at +x)
G_GASKET_Z = 19.0      # gasket's lower face above the mouth
G_GASKET_BORE = 72.5   # 0,5 squeeze on the gasket's Ø73
SCREEN_D, SCREEN_T = 60.0, 1.5   # shower screen (bought, E61 size Ø60, flat 1,5)
G_DISP_D, G_DISP_H = 50.0, 3.0   # dispersion chamber over the screen
G_PORT_Z = 30.5       # side inlet G 1/8 (-y) through the skirt straight into the dispersion chamber

# ---------------------------------------------------------------- portafilter
PF_CUP_D = 72.0
PF_BORE = 58.6          # 58 mm basket's body
PF_RIM_Z = G_GASKET_Z - 1.0   # cup rim under the basket's 1 mm flange, which meets the gasket
PF_EAR_R = 44.0
PF_EAR_T = 5.0
PF_EAR_DEG = 40.0
PF_DEPTH = 27.0         # basket seat depth below the rim
PF_FLOOR = 14.0
PF_HANDLE_Z = PF_DEPTH + PF_FLOOR / 2   # handle's M8 below the rim

# ---------------------------------------------------------------- tank, tray
TANK = dict(x0=-132.0, x1=-72.0, y0=-88.0, y1=50.0, h=240.0)
TRAY = dict(x0=30.0, x1=148.0, y0=-92.0, y1=92.0, h=20.0)

# ---------------------------------------------------------------- derived numbers, shown
def calc():
    """The design calculations: [(what, value, how)]."""
    out = []
    add = lambda what, value, how: out.append((what, value, how))
    p = P_TEST
    # Boiler wall (thin cylinder, hoop stress): t >= p D / (2 S)
    t_req = p * B_BORE / (2 * S_ALLOW)
    wall = (B_OD - B_THREAD) / 2       # thinnest: under the lid's thread
    hoop = p * B_BORE / (2 * wall)
    add("boiler wall needed", f"{t_req:.2f} mm", f"t = p·D/(2·S) = {p}·{B_BORE:g}/(2·{S_ALLOW:g})")
    add("boiler wall (thinnest, at the thread)", f"{wall:.1f} mm, hoop stress {hoop:.1f} MPa, SF {BRASS_RP / hoop:.0f} on Rp0,2", "")
    # Floor (flat end, integral: C = 0.17, ASME VIII UG-34): t = d sqrt(C p / S)
    t_floor = B_BORE * math.sqrt(0.17 * p / S_ALLOW)
    add("boiler floor needed", f"{t_floor:.1f} mm (have {B_FLANGE_T:g})", "t = d·√(C·p/S), C = 0,17 integral")
    # Lid (screwed plate on its thread, simply supported: C = 0.30)
    t_lid = B_BORE * math.sqrt(0.30 * p / S_ALLOW)
    add("lid plate needed", f"{t_lid:.1f} mm (have {LID_PLATE:g})", "t = d·√(C·p/S), C = 0,30")
    # Lid thread M76x1,5 in shear (brass), the load on the seal's diameter
    F = p * math.pi / 4 * B_BORE ** 2
    d_minor = B_THREAD - 1.0825 * B_PITCH
    a_shear = math.pi * d_minor * (B_THREAD_L - 2) * 0.75
    add("lid force at 15 bar", f"{F / 1000:.2f} kN", "F = p·π/4·D²")
    add("lid thread shear", f"{F / a_shear:.1f} MPa (τ allow {0.6 * S_ALLOW:.0f})", "A = π·d3·L·0,75")
    # Group screws: 4 x M5 A2-70 carry the portafilter's thrust at 15 bar on the 58 basket
    F_pf = p * math.pi / 4 * 58.0 ** 2
    a_s = 14.2  # M5 stress area
    s = F_pf / (4 * a_s)
    add("portafilter thrust at 15 bar", f"{F_pf / 1000:.2f} kN", "on the Ø58 basket")
    add("group screws 4 x M5 A2-70", f"{s:.0f} MPa, SF {A2_70_RP / s:.1f} on Rp0,2", "σ = F/(4·As), As = 14,2 mm²")
    # O-ring gland
    squeeze = (ORING_CORD - GLAND_DEPTH) / ORING_CORD
    stretch = (GLAND_ROOT - ORING_ID) / ORING_ID
    fill = (math.pi / 4 * ORING_CORD ** 2) / (GLAND_DEPTH * GLAND_W)
    add("O-ring 66x2 gland", f"root Ø{GLAND_ROOT:g} h9, width {GLAND_W} +0,2, bore Ø{B_BORE:g} H8",
        f"squeeze {squeeze * 100:.0f} %, stretch {stretch * 100:.1f} %, fill {fill * 100:.0f} %")
    # Heating
    lid_vol = math.pi / 4 * LID_POCKET_D ** 2 * (LID_IN - (LID_PLATE - LID_FLANGE_T))
    water = (math.pi / 4 * B_BORE ** 2 * B_WATER_L + lid_vol) / 1000 - 12.0   # less element + dip tube
    add("boiler water", f"{water:.0f} ml", "bore × column + lid pocket − element and dip tube (12 ml)")
    m_water = water / 1000
    m_brass = 5.4     # kg: boiler 2,26 + lid 0,75 + group 2,38 (the model's masses)
    dT = T_BOILER - T_AMBIENT
    E = (m_water * 4186 + m_brass * 380) * dT
    loss = 40.0        # W: mean loss while heating (bare brass, ~0,08 m², h ≈ 10 W/m²K)
    add("heat to set point", f"{E / 1000:.0f} kJ", f"(m_w·4186 + m_brass·380)·{dT:g} K")
    add("warm-up, boiler", f"{E / (P_HEATER - loss) / 60:.1f} min at {P_HEATER:g} W",
        "boiler at set point; the group follows over ~10 min by conduction")
    # Currents and wires
    I_h = P_HEATER / U_MAINS
    I_p = P_PUMP / U_MAINS
    I_s = P_SOLENOID / U_MAINS
    I_c = P_PID / U_MAINS
    I_all = I_h + I_p + I_s + I_c
    add("heater current", f"{I_h:.2f} A", f"R = U²/P = {U_MAINS ** 2 / P_HEATER:.1f} Ω")
    add("pump + solenoid", f"{I_p + I_s:.2f} A", "")
    add("total", f"{I_all:.2f} A", "fuse T 6,3 A 5x20 in the inlet (1,4 × I)")
    add("wires", "mains in and heater circuit 1,0 mm² (H05V-K; SiF silicone 180 °C at the boiler); pump, solenoid, PID 0,75 mm² H05V-K;"
        " SSR control 0,5 mm²; PE 1,0 mm² green/yellow", "IEC 60335-1: ≥ 0,75 mm² for mains; PE ≥ phase")
    add("thermal cut-out", "KSD301 125 °C NC, manual reset, 250 V 16 A, on the lid",
        f"{125 - T_BOILER:.0f} K over the set point; opens a dry or runaway boiler long before the brass/O-ring limit (EPDM 150 °C)")
    add("SSR dissipation", f"{I_h * 1.6:.1f} W", "25 A SSR, 1,6 V drop, on the 2 mm stainless frame wall with a thermal pad (≈ 0,03 m² of sheet: ~25 K rise)")
    return out


def table():
    return "\n".join(f"| {a} | {b} | {c} |" for a, b, c in calc())


if __name__ == "__main__":
    for a, b, c in calc():
        print(f"{a:38s} {b:45s} {c}")
    print("boiler height", B_H, "BX", BX)

# ---------------------------------------------------------------- small turned parts
HANDLE_L = 110.0
HANDLE_SCREW = 80.0      # M8 x 80 ISO 4762 A2, through the handle into the body's M8 (12 engaged)
HANDLE_CB = HANDLE_L - (HANDLE_SCREW - 12.0)   # counterbore depth from the handle's end
DIP_L = 86.0             # dip tube: from its seat in the lid to 10 above the boiler's floor

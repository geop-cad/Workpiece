"""The numbers of the rc_plane trainer, each derived from the ones before it, with where it comes from.

Aircraft axes (the assembly's): x aft from the firewall's front face, y to starboard (right), z up;
z = 0 is the wing saddle, where the flat underside of the Clark Y wing sits. Lengths in mm, masses in g.
"""
import math

# --- The aerofoil: Clark Y (11.7 %), the classic table (NACA / Lilienthal ordinates, % chord), y measured
# from the flat lower reference line; the lower surface is flat from 30 % aft.
CLARK_Y_UPPER = [(0, 3.50), (1.25, 5.45), (2.5, 6.50), (5, 7.90), (7.5, 8.85), (10, 9.60), (15, 10.68),
                 (20, 11.36), (30, 11.70), (40, 11.40), (50, 10.52), (60, 9.15), (70, 7.35), (80, 5.22),
                 (90, 2.80), (95, 1.49), (100, 0.12)]
CLARK_Y_LOWER = [(0, 3.50), (1.25, 1.93), (2.5, 1.47), (5, 0.93), (7.5, 0.63), (10, 0.42), (15, 0.15),
                 (20, 0.03), (30, 0.00), (100, 0.00)]


def upper(xc):
    """Upper surface height (% chord) at xc (% chord), linear between table stations."""
    return _interp(CLARK_Y_UPPER, xc)


def lower(xc):
    return _interp(CLARK_Y_LOWER, xc)


def _interp(table, xc):
    for (x0, y0), (x1, y1) in zip(table, table[1:]):
        if x0 <= xc <= x1:
            return y0 + (y1 - y0) * (xc - x0) / (x1 - x0)
    raise ValueError(xc)


# --- Wing: rectangular planform (a trainer's: forgiving, easy to build, MAC = chord), one piece, no dihedral
# (the high wing's pendulum stability is enough for a 4-channel trainer flown on ailerons).
CHORD = 210.0                      # chord; 210 gives Re ~ 1.5e5 at 10 m/s, Clark Y works well there
HALF_SPAN = 590.0                  # root (centre line) to tip: span 1180 ("about 1.2 m")
SPAN = 2 * HALF_SPAN
X_LE = 186.0                       # wing leading edge, aft of the firewall face (F2 is there); set by the CG: see README
RIB_T = 3.0                        # balsa 3 mm sheet ribs
RIB_PITCH = 72.0                   # rib spacing; 9 ribs a side
RIB_Y0 = 12.0                      # the first rib's middle from the centre line (clear of the joiner's ends)
N_RIBS = 9                         # per side: ribs at 12, 84, ..., 588
RIB_Y = [RIB_Y0 + RIB_PITCH * k for k in range(N_RIBS)]
LE_DEPTH = 0.05 * CHORD            # the shaped balsa leading edge takes the first 5 % (10.5): ribs start there
X_WEB = 157.0                      # rear spar web's front face (from the aerofoil nose); ribs end there
WEB_T = 3.0                        # balsa 3 mm sheet web
X_HINGE = X_WEB + WEB_T            # 160: back face of the web = the hinge line of the ailerons (76 % chord)
HINGE_GAP = 1.0                    # hinge gap (CA hinges), the aileron's V nose 1 behind the web
TE_T = 1.5                         # the trailing edge's thickness (balsa aileron stock, not knife-sharp)
WEB_H = round(upper(100 * X_HINGE / CHORD) * CHORD / 100, 1)   # 12.7: aerofoil height at the hinge line
SPAR_X = 0.25 * CHORD              # 52.5: main spar at the quarter chord, near the deepest section
SPAR_Z = round((upper(25) + lower(25)) * CHORD / 200, 1)      # 12.1: halfway up the section there
SPAR_OD, SPAR_ID = 10.0, 8.0       # pultruded carbon tube 10 x 8 (bought by the metre)
SPAR_HOLE = 10.2                   # laser-cut hole: slip fit on the tube (kerf 0.1 taken), glued with epoxy
JOINER_OD, JOINER_ID, JOINER_L = 8.0, 6.0, 200.0   # carbon tube 8 x 6 inside both spars, 100 each side
WIRE_HOLE = 10.0                   # lightening hole that passes a servo plug (JR 3-pin, 15 x 8)
WIRE_X, WIRE_Z = 105.0, 9.0        # 50 % chord, low in the section
AILERON_Y0 = RIB_Y[4]              # ailerons from rib 5 (y = 300) to the tip: 290 long
AILERON_GAP = 1.0                  # spanwise gap at its inner end

AIL_SERVO = (120.0, 332.0)         # aileron servo's shaft in the wing (x from the nose, y): bay between ribs 5 and 6
AIL_TRAY_Z = 2.5                   # its tray's underside: the servo's tabs flush with the wing's bottom
BOLT_X = 170.0                     # wing bolts through the trailing edge stock, from the nose (x = 320 aircraft)
BOLT_Y = 15.0                      # either side of the middle

# --- Fuselage: a lite-ply box, sides flat and drawn in toward the tail (a straight taper in plan), the
# formers with tabs through slots in the sides.
SKIN_T = 3.0                       # lite-ply 3 mm (poplar, 0.45 g/cm3)
FW_T = 3.0                         # firewall: birch aircraft ply 3 mm
FUSE_L = 790.0                     # firewall face to tail post
HALF_W0 = 42.0                     # outside half-width at the firewall (84 wide: motor mount Ø44 flange fits)
HALF_W1 = 12.0                     # outside half-width at the tail post
TAPER = math.degrees(math.atan((HALF_W0 - HALF_W1) / FUSE_L))   # each side drawn in 2.17 deg
Z_BOTTOM = -95.0                   # flat bottom under the wing and nose
X_BOTTOM_KINK = X_LE + CHORD       # 360: bottom turns up toward the tail at the wing's trailing edge
Z_TAIL_BOTTOM = -35.0              # tail post 35 deep
Z_NOSE_TOP = -15.0                 # top of the firewall
X_F = {"F1": 0.0, "F2": X_LE - 3.0, "F3": X_LE + CHORD, "F4": 545.0, "F5": FUSE_L - 3.0}   # formers' front faces
THRUST_Z = -52.0                   # thrust line: middle of the firewall
SADDLE_GAP = 0.2                   # the side's saddle under the wing's lower surface (film)
SLOT_CLEAR = 0.2                   # a slot is the tab plus 0.2 (lite-ply 3.0 +0.1 / kerf)


def half_width(x):
    """Outside half-width of the fuselage at x."""
    return HALF_W0 - (HALF_W0 - HALF_W1) * x / FUSE_L


T_RAD = math.atan((HALF_W0 - HALF_W1) / FUSE_L)
COS_T, SIN_T, TAN_T = math.cos(T_RAD), math.sin(T_RAD), math.tan(T_RAD)


def inner_half_width(x):
    """Inside half-width (the sides' inner faces) at x: the outer face less the sheet across the slant."""
    return half_width(x) - SKIN_T / COS_T


def u_side(x):
    """Where the station x lies along a side, in the side's own (true) length: the side's midplane, from
    its front edge (cut square to the side, its middle at x = 0)."""
    return x / COS_T


def slot_span(x0, x1, clear=None):
    """A side's slot for a tab between the stations x0 and x1 (a former's faces): its start and length along
    the side (u), wide enough for the tab where it crosses the slanted sheet, plus the clearance."""
    clear = SLOT_CLEAR / 2 if clear is None else clear
    a = (x0 - SKIN_T / 2 * SIN_T) / COS_T - clear
    b = (x1 + SKIN_T / 2 * SIN_T) / COS_T + clear
    return a, b - a


def floor_to(v, step=0.1):
    return math.floor(v / step + 1e-9) * step


def bottom_z(x):
    if x <= X_BOTTOM_KINK:
        return Z_BOTTOM
    return Z_BOTTOM + (Z_TAIL_BOTTOM - Z_BOTTOM) * (x - X_BOTTOM_KINK) / (FUSE_L - X_BOTTOM_KINK)


# Decks: lite-ply laid on the sides' edges (outer width), the bottoms under them.
Z_DECK = 0.0                       # rear top deck's underside: on the sides' top edges
X_DECK = X_F["F3"] + 3.0 + 12.0    # it starts 12 behind F3: the wing slides 13 forward onto its dowel
X_DECK_END = 745.0                 # and ends under the stab's trailing edge: the elevator goes down behind it
F2_TOP = 16.0                      # F2 stands up ahead of the wing's leading edge: the wing dowel's hole
DOWEL_D, DOWEL_Z = 6.0, 7.35       # beech dowel Ø6 at the aerofoil's nose height (3.5 % chord)

SLOPE_REAR = math.degrees(math.atan((Z_TAIL_BOTTOM - Z_BOTTOM) / (FUSE_L - X_BOTTOM_KINK)))   # rear bottom
SLOPE_NOSE = math.degrees(math.atan((F2_TOP - Z_NOSE_TOP) / X_F["F2"]))                         # nose deck

# --- Landing gear (tail-dragger): one bent music wire under the bottom, clamped by two printed straps.
X_GEAR = X_LE + 15.0               # the wire's axis: ahead of the CG (see the tip-back angle in the report)
GEAR_WIRE = 3.0                    # music wire Ø3 (a 1 kg model's: 3 mm, as kits use)
GEAR_STRAP_Y = 8.0                 # straps either side of the middle (screws on a 16 square)
GEAR_SCREW_DX = 8.0                # each strap's two M3 screws, ahead of and behind the wire
GEAR_TRACK = 220.0                 # between the wheels' middles
WHEEL_D, WHEEL_W = 65.0, 22.0      # foam wheels 65 x 22, Ø3,2 bore (Du-Bro / generic "2.5 in")
Z_GROUND = -215.0                  # ground line in the three-point attitude's mains (wheel bottoms)

X_BATT = 40.0                      # the battery's front end aft of the firewall: at the back of its bay, for the CG
                                   # (was 15: the flow simulation put the neutral point at 51 % MAC, so 28 % was
                                   # further forward than a trainer needs; see README, "In the wind")

# --- Tail: flat balsa 5 mm sheet surfaces (stiff enough at this size, no ribs). The stab lies on the rear top
# deck; the fin stands on the stab (tab through a slot); the rudder hangs on the fin's trailing edge and the
# tail post, behind the elevator's trailing edge (so the elevator is one piece).
TAIL_T = 5.0
STAB_SPAN = 380.0
STAB_X_LE = 650.0
STAB_CHORD = 95.0                  # fixed part: 650 - 745
ELEV_CHORD = 45.0                  # elevator 746 - 791, 32 % of the tail chord
X_ELEV_HINGE = STAB_X_LE + STAB_CHORD + 0.5
Z_STAB = Z_DECK + SKIN_T           # stab's underside
ELEV_UP = 24.0                     # elevator travel the fin's cut-away clears: its throw (21.3) + 2.7
FIN_X_LE = 665.0
FIN_H = 180.0                      # above the stab
FIN_TIP = 45.0                     # tip chord of the fixed fin
X_RUDDER_HINGE = FUSE_L + 1.5      # rudder hinge line: tail post's back face + half the gap
RUDDER_CHORD = 55.0

# Outlines of the tail surfaces (aircraft x, and y for the stab/elevator, z for the fin/rudder).
H = STAB_SPAN / 2
STAB_PLAN = [(STAB_X_LE, -H + 20), (STAB_X_LE, H - 20), (STAB_X_LE + 20, H), (STAB_X_LE + STAB_CHORD, H),
             (STAB_X_LE + STAB_CHORD, -H), (STAB_X_LE + 20, -H)]
X_ELEV = X_ELEV_HINGE + 0.5
# The elevator is one piece with a notch over the fuselage's end (it goes down past the sides there), the
# halves joined by a 4 wide bridge along the hinge line (and a Ø1,5 wire U-joiner let into it).
ELEV_NOTCH = 17.0                  # half-width of the notch: the sides' outside at the hinge (14,4) + 2,6
ELEV_BRIDGE = 4.0
ELEV_PLAN = [(X_ELEV, -H), (X_ELEV, H), (X_ELEV + ELEV_CHORD, H - 15), (X_ELEV + ELEV_CHORD, ELEV_NOTCH),
             (X_ELEV + ELEV_BRIDGE, ELEV_NOTCH), (X_ELEV + ELEV_BRIDGE, -ELEV_NOTCH), (X_ELEV + ELEV_CHORD, -ELEV_NOTCH),
             (X_ELEV + ELEV_CHORD, -H + 15)]
Z_FIN = Z_STAB + TAIL_T            # fin's foot: on the stab
FIN_CUT_Z = round(Z_FIN + (FUSE_L - X_ELEV_HINGE) * math.tan(math.radians(ELEV_UP)) + 2.0, 1)
FIN_SIDE = [(FIN_X_LE, Z_FIN), (STAB_X_LE + STAB_CHORD, Z_FIN), (FUSE_L, FIN_CUT_Z), (FUSE_L, Z_FIN + FIN_H),
            (FUSE_L - FIN_TIP, Z_FIN + FIN_H)]
X_RUD = X_RUDDER_HINGE + 0.5
RUDDER_SIDE = [(X_RUD, Z_TAIL_BOTTOM), (X_RUD + RUDDER_CHORD - 12, Z_TAIL_BOTTOM),
               (X_RUD + RUDDER_CHORD, Z_TAIL_BOTTOM + 12), (X_RUD + RUDDER_CHORD, Z_FIN + FIN_H - 16),
               (X_RUD + RUDDER_CHORD - 16, Z_FIN + FIN_H), (X_RUD, Z_FIN + FIN_H)]


def area(poly):
    """Shoelace area of a polygon (mm2)."""
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(poly, poly[1:] + poly[:1]))) / 2


def centroid_x(poly):
    a = sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(poly, poly[1:] + poly[:1])) / 2
    return sum((p[0] + q[0]) * (p[0] * q[1] - q[0] * p[1]) for p, q in zip(poly, poly[1:] + poly[:1])) / (6 * a)


# --- Areas and volumes (each from the outlines above).
S_WING = SPAN * CHORD / 1e4        # dm2 (gross, through the fuselage, as model practice quotes it)
MAC = CHORD                        # rectangular wing
ASPECT = SPAN ** 2 / (SPAN * CHORD)
X_MAC_25 = X_LE + 0.25 * MAC
S_STAB = (area(STAB_PLAN) + area(ELEV_PLAN)) / 1e4
S_FIN = (area(FIN_SIDE) + area(RUDDER_SIDE)) / 1e4
# Tail arms: from the wing's quarter chord to the surfaces' centroids (a fair stand-in for their quarter chord).
X_STAB_C = (centroid_x(STAB_PLAN) * area(STAB_PLAN) + centroid_x(ELEV_PLAN) * area(ELEV_PLAN)) / (S_STAB * 1e4)
X_FIN_C = (centroid_x(FIN_SIDE) * area(FIN_SIDE) + centroid_x(RUDDER_SIDE) * area(RUDDER_SIDE)) / (S_FIN * 1e4)
L_H = X_STAB_C - X_MAC_25
L_V = X_FIN_C - X_MAC_25
V_H = S_STAB * L_H / (S_WING * MAC)        # horizontal tail volume (trainers 0.45 - 0.6)
V_V = S_FIN * L_V / (S_WING * SPAN)        # vertical tail volume (0.03 - 0.05)
CG_TARGET = 0.305                          # CG at 30.5 % MAC (trainer range 25 - 33 %; neutral point 51 % by simulation)
X_CG_TARGET = X_LE + CG_TARGET * MAC

if __name__ == "__main__":
    print(f"web height {WEB_H}, spar z {SPAR_Z}, taper {TAPER:.3f} deg")
    print(f"S {S_WING:.2f} dm2, AR {ASPECT:.2f}, Sh {S_STAB:.2f}, Sv {S_FIN:.2f}, lh {L_H:.0f}, lv {L_V:.0f}")
    print(f"Vh {V_H:.3f}  Vv {V_V:.4f}  CG target x {X_CG_TARGET:.1f}")

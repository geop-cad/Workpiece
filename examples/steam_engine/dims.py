"""The numbers of the steam engine, each derived from the ones before it, with where it comes from.

World frame of the assembly (all in mm):
    x  along the cylinder axis, +x towards the crankshaft (the cylinder is at -x)
    y  along the crankshaft, +y towards the flywheel (the connecting rod runs in the plane y = 0)
    z  up; z = 0 is the top face of the bedplate
The crankshaft axis is the line x = 0, z = H; the cylinder axis the line y = 0, z = H.

Crank angle THETA (degrees): 0 with the crank pin pointing at +x (the piston at the crank end of its
stroke), increasing from +x towards +z (the crank pin goes over the top while the piston moves
towards the crank: the engine "runs over").
"""
import math

# ---------------------------------------------------------------------------------------------
# The brief: a model horizontal mill engine, bore 16, stroke 24, flywheel about 90.
BORE = 16.0                       # cylinder bore, H7 (reamed / honed)
STROKE = 24.0                     # piston stroke
R_CRANK = STROKE / 2              # crank throw: 12
ROD_RATIO = 5.0                   # connecting rod centres / crank throw; 4.5-5 keeps the guide load low
L_ROD = ROD_RATIO * R_CRANK       # connecting rod centres: 60
FLYWHEEL_D = 90.0                 # flywheel outside diameter
H = 40.0                          # height of crankshaft and cylinder axis above the bedplate top:
                                  # flywheel radius 45 hangs 5 below the bedplate top, outboard of it,
                                  # and the 10 thick bedplate keeps it 5 clear of the table
BED_T = 10.0                      # bedplate thickness (aluminium plate 10)

# ---------------------------------------------------------------------------------------------
# Piston, cylinder (along x)
PISTON_L = 12.0                   # piston length: 0.75 x bore
CLEAR_END = 3.0                   # piston face to cylinder end face at each dead centre: the steam
                                  # notch (below) is 3 deep, the piston must not cover it
CYL_L = STROKE + PISTON_L + 2 * CLEAR_END    # cylinder block length = bore length: 42
SPIGOT = 1.5                      # cover spigot entering the bore (locates the cover on the bore)
GASKET = 0.5                      # fibre gasket thickness (cover and steam chest joints)
CYL_Y0, CYL_Y1 = -16.0, 17.5      # cylinder block across y: plain side / port face (steam chest side)
CYL_Z = 16.0                      # cylinder block half height: 32 high (cast iron bar 40 x 40)
COVER_D = 32.0                    # cylinder cover outside diameter = block height
COVER_PCD = 25.0                  # cover screws M3 on this pitch circle, at 45 deg (clear of the ports)
COVER_T = 4.0                     # cover flange thickness

# Crank / crosshead kinematics: crosshead pin x at crank angle THETA
def crosshead_x(theta_deg):
    t = math.radians(theta_deg)
    return R_CRANK * math.cos(t) - math.sqrt(L_ROD ** 2 - (R_CRANK * math.sin(t)) ** 2)

XC_IN = crosshead_x(0.0)          # crosshead pin at the crank-end dead centre: -48
XC_OUT = crosshead_x(180.0)       # at the head-end dead centre: -72

# Crosshead: a Ø12 f7 slipper turned all over, 18 long; the pin 11 from its head-end face
XH_D = 12.0
XH_L = 18.0
XH_PIN = 11.0                     # pin centre from the head-end face
XH_PIN_D = 4.0                    # crosshead pin: ISO 8734 dowel Ø4 m6, pressed in the crosshead
# Guide: a cast-iron block bored Ø12 H7; long enough to hold the crosshead at both dead centres
GUIDE_X0 = XC_OUT - XH_PIN - 1.0  # head-end face of the guide: -84
GUIDE_X1 = XC_IN + (XH_L - XH_PIN) + 1.0   # crank-end face: -40
GUIDE_W = 20.0                    # across y
GUIDE_TOP = H + 10.0              # top of the guide block: 50

# Piston rod gland and front cover along x
GLAND_GAP = 10.0                  # gland nut to guide: room for a spanner, and for the gland nut (8 long)
                                  # and the crosshead to be put in from above before the front cover
PRG_HEAD = 3.0                    # piston rod gland: hex head thickness
PRG_SPIGOT = 5.0                  # piston rod gland: M8 thread length
BOX_L = 10.0                      # stuffing box boss length beyond the cover flange
X_GLAND_END = GUIDE_X0 - GLAND_GAP                        # outer end of the gland: -90
X_CYL_FRONT = X_GLAND_END - PRG_HEAD - 1.0 - BOX_L - COVER_T - GASKET   # front end face of the cylinder: -108.5
X_CYL_REAR = X_CYL_FRONT - CYL_L                          # rear end face: -150.5
X_CYL_MID = (X_CYL_FRONT + X_CYL_REAR) / 2                # middle of the cylinder (ports): -129.5

# Piston rod: Ø4 h8, M3 at both ends; its Ø4 shoulder bears on the piston's crank-side face
ROD_D = 4.0
X_PISTON_FRONT_IN = X_CYL_FRONT - CLEAR_END               # piston crank-side face at the crank-end dead centre
ROD_IN_XH = 4.5                   # M3 thread engaged in the crosshead
ROD_NUT = 2.4                     # M3 lock nut (ISO 4032: m = 2.4)
ROD_THREAD_XH = 9.0               # M3 thread length at the crosshead end
X_XH_HEAD_IN = XC_IN - XH_PIN     # crosshead head-end face at the crank-end dead centre: -59
PISTON_ROD_L = (ROD_IN_XH + (X_XH_HEAD_IN - X_PISTON_FRONT_IN) + PISTON_L)  # 69

# ---------------------------------------------------------------------------------------------
# Crankshaft line (along y), from the connecting rod plane y = 0 outwards
ROD_T = 5.0                       # connecting rod thickness (steel flat 5)
CRANKPIN_D = 6.0                  # crank pin running diameter, f7 in the bronze big-end bush H7
CRANKPIN_PRESS_D = 5.0            # crank pin pressed in the web: s6 in H7
END_PLAY = 0.2                    # big end side play
Y_WEB0 = ROD_T / 2 + END_PLAY     # web inner face: 2.7
WEB_T = 6.0
WEB_D = 36.0                      # crank web (disc crank), Ø36: the pin boss 12 + 6
Y_WEB1 = Y_WEB0 + WEB_T           # web outer face: 8.7
SHAFT_D = 8.0                     # crankshaft journal: Ø8 f7 in bronze bushes Ø8 H7
SHAFT_PRESS_D = 10.0              # its end pressed in the web: Ø10 s6 in H7, the shoulder on the web
BUSH_OD = 12.0                    # main bush: Ø12 r6 pressed in the pedestal's Ø12 H7
BUSH_L = 10.0
Y_BUSH1 = 9.5                     # main bush 1 (crank side) inner face: 0.8 clear of the web
Y_SHEAVE = Y_BUSH1 + BUSH_L + 0.5  # eccentric sheave starts 0.5 clear of the bush: 20
SHEAVE_FLANGE = 1.0               # sheave flanges that keep the strap on
STRAP_W = 5.0                     # eccentric strap width (groove 5, strap 4.9)
SHEAVE_HUB_L = 5.0                # sheave hub with its M3 grub screw
Y_VALVE = Y_SHEAVE + SHEAVE_FLANGE + STRAP_W / 2          # the valve gear's plane: 23.5
Y_BUSH2 = Y_SHEAVE + 2 * SHEAVE_FLANGE + STRAP_W + SHEAVE_HUB_L + 1.0   # bush 2 inner face: 33
Y_FLY = Y_BUSH2 + BUSH_L + 0.5    # flywheel hub inner face: 43.5
FLY_HUB_L = 20.0
SHAFT_END = Y_FLY + FLY_HUB_L     # crankshaft outer end: 63.5
PED_W = BUSH_L                    # pedestal width = bush length
PED_L = 24.0                      # pedestal length along x
PED_TOP = H + BUSH_OD / 2 + 3.0   # pedestal crown radius 9 about the shaft: top at 49

# Bedplate outline
BED_X0, BED_X1 = X_CYL_REAR - 9.5, 25.0                  # -160 ... 25
BED_Y0, BED_Y1 = -27.0, Y_BUSH2 + BUSH_L                  # -27 ... 43 (flywheel overhangs the +y edge)

# ---------------------------------------------------------------------------------------------
# Valve gear: see valve.py for the events. Port face (y = CYL_Y1), lengths along x about X_CYL_MID.
PORT_W = 2.5                      # steam port width (along x); one Ø2.5 drilled passage per port
BRIDGE = 1.5                      # bridge between steam port and exhaust port
LAP = 1.25                        # steam lap (outside lap)
LEAD = 0.15                       # lead at dead centre
THROW = 3.5                       # eccentric throw (half valve travel)
EXH_W = THROW + PORT_W - BRIDGE            # exhaust port width >= half travel + port - bridge: 4.5
EXH_LAP = 0.0                     # exhaust (inside) lap
ADVANCE = math.degrees(math.asin((LAP + LEAD) / THROW))  # angle of advance: 23.6 deg
PORT_LEN = 6.0                    # port length (along z)
X_STEAM_PORT = EXH_W / 2 + BRIDGE + PORT_W / 2            # port centre from the middle: 5.0
VALVE_L = 2 * (EXH_W / 2 + BRIDGE + PORT_W + LAP)         # valve length: 15
VALVE_CAVITY = 2 * (EXH_W / 2 + BRIDGE - EXH_LAP)         # exhaust cavity length: 7.5
VALVE_W = PORT_LEN + 4.0          # valve width (along z): 10, laps 2 beyond the port ends
VALVE_H = 9.0                     # valve height above the port face
VALVE_ROD_UP = Y_VALVE - CYL_Y1   # valve rod axis above the port face: 6
VALVE_ROD_D = 3.0
CHEST_IN_X = VALVE_L + 2 * THROW + 2 * 2.0 + 2 * 1.0      # chest inside: valve + travel + M2.5 nuts + 1: 28
CHEST_IN_Z = 12.0                 # chest inside height: valve 10 + 2
CHEST_WALL = 5.0                  # chest walls
CHEST_GLAND_WALL = 9.0            # the end wall the valve rod gland screws into
CHEST_T = 11.0                    # chest depth (along y): valve 9 + 2
CHEST_COVER_T = 3.0
Y_CHEST0 = CYL_Y1 + GASKET        # steam chest on the port face, over a gasket: 18
Y_CHEST1 = Y_CHEST0 + CHEST_T     # 29
Y_CHEST_COVER = Y_CHEST1 + GASKET # 29.5

# Eccentric (the sheave on the shaft; the strap around it; the rod to the valve rod fork)
SHEAVE_D = 20.0                   # sheave diameter: shaft 8 + throw 3.5 x 2 + wall
STRAP_OD = 28.0
X_FORK_PIN = -85.0                # valve rod fork pin at mid travel (clear of the guide, gland nut)
ECC_ROD_L = -X_FORK_PIN           # eccentric centres: 85

# ---------------------------------------------------------------------------------------------
# Fits (ISO 286). The drawings carry them; README explains each.
FITS = {
    "bore/piston": ("H7", "g6"),          # lapped cast iron in cast iron, 0.006-0.035 clearance
    "main bush in pedestal": ("H7", "r6"),
    "shaft in main bush": ("H7", "f7"),
    "crank pin in web": ("H7", "s6"),
    "shaft in web": ("H7", "s6"),
    "crank pin in big end bush": ("H7", "f7"),
    "big end bush in rod": ("H7", "r6"),
    "crosshead in guide": ("H7", "f7"),
    "sheave in strap": ("H7", "f7"),
}


def check():
    """Print the derived numbers (and fail on what does not fit)."""
    rows = [(k, v) for k, v in globals().items() if k.isupper() and isinstance(v, (int, float))]
    for k, v in rows:
        print(f"{k:22s} {v:10.3f}")
    assert abs(PISTON_ROD_L - 73.0) < 1e-9, PISTON_ROD_L
    assert abs(VALVE_L - 15.0) < 1e-9 and abs(EXH_W - 4.5) < 1e-9


if __name__ == "__main__":
    check()

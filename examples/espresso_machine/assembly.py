"""The assembly: every part where it goes, the fasteners that hold them, the wires and tubes, and
the assembly instructions. Coordinates as design.py says (x to the user, y right, z up)."""
import math

from common import *  # noqa: F401,F403
import turned
import sheetmetal as sm
import bought as bo


def euler_of(x, z):
    """Fixed-axis x, y, z angles (degrees, as add_part takes them) of the turn that takes the
    part's x and z axes to `x` and `z`."""
    y = (z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0])
    R = [[x[i], y[i], z[i]] for i in range(3)]          # columns: the part's axes
    b = -math.asin(max(-1.0, min(1.0, R[2][0])))
    if abs(R[2][0]) > 1 - 1e-9:          # (straight up or down: the x and z turns are one)
        a, c = math.atan2(-R[1][2], R[1][1]), 0.0
    else:
        a = math.atan2(R[2][1], R[2][2])
        c = math.atan2(R[1][0], R[0][0])
    return tuple(round(math.degrees(v), 9) for v in (a, b, c))


def rot_of(euler):
    """The rotation matrix (rows) of fixed-axis x, y, z angles."""
    a, b, c = (math.radians(v) for v in euler)
    rx = [[1, 0, 0], [0, math.cos(a), -math.sin(a)], [0, math.sin(a), math.cos(a)]]
    ry = [[math.cos(b), 0, math.sin(b)], [0, 1, 0], [-math.sin(b), 0, math.cos(b)]]
    rz = [[math.cos(c), -math.sin(c), 0], [math.sin(c), math.cos(c), 0], [0, 0, 1]]
    mul = lambda m, n: [[sum(m[i][k] * n[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    return mul(rz, mul(ry, rx))


UP = (0.0, 0.0, 0.0)              # a standard screw: its shank along its -z, its head up (from above)
DOWN = (180.0, 0.0, 0.0)          # head down: a screw put in from below          # a screw from above (its seat's z down)
LID_Z = SHELF_Z + B_H             # the boiler's top face = the lid's underside
LID_TOP = LID_Z + LID_FLANGE_T
MOUTH = SHELF_Z - T_FRAME - G_H   # the group's mouth
RIM = MOUTH + PF_RIM_Z            # the portafilter's rim (locked)
BACK_FOOT_TOP = T_BASE + 1.0      # the back panel's foot on the base


class Asm:
    """The assembly being built, and the cables (wires and tubes) said for the wiring list."""

    def __init__(self):
        self.a = Part(title="ESPRESSO MACHINE")
        self.made, self.parts = {}, {}
        self.cables = []
        self.where = {}

    def part(self, fn, id, at, euler=(0.0, 0.0, 0.0), approach=None, **more):
        if id in getattr(self, "skip", ()):
            return id
        key = fn.__name__
        if key not in self.parts:
            self.parts[key] = fn()
        self.a.add_part(self.parts[key], id=id, at=at, euler=euler, approach=approach, **more)
        self.where[id] = (self.parts[key], at, euler)
        return id

    def port(self, id, name):
        """Where a port of a placed part is (world), the way it leaves and its lead."""
        if id.endswith("s/2"):           # (a part pattern's copy: here, half a turn about the lid's axis)
            p, d, lead = self.port(id[:-3], name)
            return (2 * BX - p[0], -p[1], p[2]), (-d[0], -d[1], d[2]), lead
        part, at, euler = self.where[id]
        steps = [s for s in part.recipe()["steps"] if isinstance(s, dict)]
        pose = next(s["args"]["pose"] for s in steps if s.get("op") == "AddFrame" and s["id"] == name + "_at")
        lead = next(s["args"]["lead"] for s in steps if s.get("op") == "Port" and s["id"] == name)
        R = rot_of(euler)
        x, y, z, w = pose["rotation"]
        local_z = (2 * (x * z + w * y), 2 * (y * z - w * x), 1 - 2 * (x * x + y * y))
        turn = lambda v: tuple(sum(R[i][k] * v[k] for k in range(3)) for i in range(3))
        p = tuple(a + b for a, b in zip(turn(pose["translation"]), at))
        return p, turn(local_z), lead

    def row(self, id, euler, d, count=2):
        """`count` of the placed `id` (a part pattern), each `d` (world) on from the last."""
        R = rot_of(euler)
        local = [sum(R[k][i] * d[k] for k in range(3)) for i in range(3)]
        self.a.op("PatternPart", id + "s", of=id, count=count,
                  step={"rotation": [0.0, 0.0, 0.0, 1.0], "translation": local})

    def ring(self, id, euler, at, centre, count):
        """`count` of the placed `id` about the vertical axis through `centre` (x, y)."""
        q = shop.quaternion([tuple(rot_of(euler)[k][i] for k in range(3)) for i in range(3)])
        pose = {"rotation": q, "at": [at[0] - centre[0], at[1] - centre[1], at[2]]}
        self.a.op("PatternPart", id + "s", of=id, count=count, step=shop.about_z(pose, 360.0 / count))

    def std(self, kind, size, id, at, euler=(0.0, 0.0, 0.0), length=None, approach=None):
        self.a.standard_part(kind, size, length, id=id, at=at, euler=euler, approach=approach)
        return id


def portafilter_asm():
    """The portafilter as one subassembly: body, basket, spout, handle and its screw; its origin
    at the rim's middle, the handle along +y."""
    pf = Part(title="PORTAFILTER", file="portafilter_asm.wpc")
    pf.add_part(turned.portafilter(), id="body")
    pf.add_part(bo.basket(), id="basket", approach=(0, 0, 1))
    boss = -(PF_DEPTH + PF_FLOOR + 6.0)
    pf.add_part(turned.spout(), id="spout", at=(0.0, 0.0, boss - 0.5), approach=(0, 0, -1))   # on a 0,5 PTFE washer
    flat = PF_CUP_D / 2 - 2.5
    pf.add_part(turned.handle(), id="handle", at=(0.0, flat, -PF_HANDLE_Z), euler=euler_of((1, 0, 0), (0, 1, 0)),
                approach=(0, 0, 1))
    pf.standard_part("SocketScrew", "M8", HANDLE_SCREW, id="handle_screw", at=(0.0, flat + HANDLE_L - HANDLE_CB, -PF_HANDLE_Z),
                     euler=euler_of((1, 0, 0), (0, 1, 0)))
    pf.instructions(title="PORTAFILTER", per_page=4)
    return pf


PF_LOCKED, PF_ENTRY = -90.0, -135.0   # the joint's angle locked (handle to the user) and going in (ears in the notches)


def build_asm(skip=(), locked=False):
    A = Asm()
    A.skip = set(skip)
    a = A.a
    # ---------------------------------------------------------------- the base and the frame
    A.part(sm.base, "base", sm.BASE_AT)
    # The feet: a row of two across at the front, and at the back (part patterns).
    (fx, fy) = FOOT_AT[0]
    for end, x in (("front", fx), ("back", -fx)):
        A.part(turned.foot, f"foot_{end}", (x, fy, 0.0), approach=(0, 0, -1))
        A.row(f"foot_{end}", (0, 0, 0), (0.0, -2 * fy, 0.0))
        A.std("SocketScrew", "M5", f"foot_screw_{end}", (x, fy, T_BASE), UP, length=10)
        A.row(f"foot_screw_{end}", UP, (0.0, -2 * fy, 0.0))
    # ---------------------------------------------------------------- boiler and group
    # The group first, with its elbow (screwed in on the bench), then the frame lowered over it.
    A.part(turned.group, "group", (BX, 0.0, MOUTH))
    # The group's side port: an elbow, its tube leaving upwards through the shelf.
    A.part(bo.elbow, "fit_group", (BX, -G_SKIRT_D / 2 + 2.5, MOUTH + G_PORT_Z), euler_of((0, 0, 1), (0, -1, 0)),
           approach=(0, 0, 1))
    A.part(sm.frame, "frame", sm.FRAME_AT)
    x, y = BAY_X - 17.0, -sm.FRAME_SCREWS_Y
    A.std("SocketScrew", "M4", "frame_screw", (x, y, 0.0), DOWN, length=10)
    A.row("frame_screw", DOWN, (0.0, 2 * sm.FRAME_SCREWS_Y, 0.0))
    A.std("HexNut", "M4", "frame_nut", (x, y, T_BASE + T_FRAME))
    A.row("frame_nut", (0, 0, 0), (0.0, 2 * sm.FRAME_SCREWS_Y, 0.0))
    A.part(turned.boiler, "boiler", (BX, 0.0, SHELF_Z))
    gs = (BX + GROUP_PCD / 2 * math.cos(math.radians(45)), GROUP_PCD / 2 * math.sin(math.radians(45)), SHELF_Z + B_FLANGE_T)
    A.std("SocketScrew", GROUP_SCREW, "group_screw", gs, UP, length=25)
    A.ring("group_screw", UP, gs, (BX, 0.0), 4)
    A.part(bo.shower_screen, "screen", (BX, 0.0, MOUTH + G_GASKET_Z + GASKET[2] + SCREEN_T))
    a.approach("screen", (200.0, 0.0, -60.0), (0.0, 0.0, -60.0))      # from the bay's front, then up into the group
    A.part(bo.gasket, "gasket", (BX, 0.0, MOUTH + G_GASKET_Z + GASKET[2]))
    a.approach("gasket", (200.0, 0.0, -60.0), (0.0, 0.0, -60.0))
    # The lid, its O-ring, the element, the dip tube, the sensors and the fittings.
    A.std("ORing", ORING, "oring", (BX, 0.0, LID_Z - GLAND_FROM_TOP - GLAND_W + (GLAND_W - ORING_CORD) / 2))
    A.part(turned.dip_tube, "dip_tube", (BX + LID_PORTS["inlet"][0], LID_PORTS["inlet"][1], LID_Z - 2.0),
           approach=(0, 0, 1))         # (pressed into the lid first; goes in with it)
    A.part(turned.lid, "lid", (BX, 0.0, LID_Z))
    A.part(bo.heater, "heater", (BX, 0.0, LID_TOP + 1.5))     # on its 1,5 bonded seal
    A.part(bo.thermocouple, "thermocouple", (BX + TC_AT[0], TC_AT[1], LID_TOP))
    A.part(bo.ksd301, "cutout", (BX + KSD_AT[0], KSD_AT[1], LID_TOP))
    A.std("SocketScrew", "M3", "cutout_screw", (BX + KSD_AT[0] - KSD_PITCH / 2, KSD_AT[1], LID_TOP + 1.0), UP, length=6)
    A.row("cutout_screw", UP, (KSD_PITCH, 0.0, 0.0))
    # Elbow fittings on the lid (no room over it for a tube to turn up and over): the inlet's
    # tube leaves backwards, the outlet's to the left.
    # (The outlet's a banjo, its eye turned to leave to the left.)
    x, y = LID_PORTS["inlet"]
    A.part(bo.elbow, "fit_lid", (BX + x, y, LID_TOP), euler_of((-1, 0, 0), (0, 0, 1)), approach=(0, 0, 1))
    x, y = LID_PORTS["outlet"]
    A.part(bo.banjo, "fit_out", (BX + x, y, LID_TOP), euler_of((0, -1, 0), (0, 0, 1)), approach=(0, 0, 1))
    # ---------------------------------------------------------------- water: tank, pump, valves
    # The SSR on the frame wall's back (the wall its heat sink, a thermal pad between), its two
    # M4 x 30 through it and the wall, nuts in the bay.
    sx, sy, sz = sm.SSR_AT
    turn = euler_of((0, 1, 0), (-1, 0, 0))
    A.part(bo.ssr, "ssr", (sx, sy, sz), turn)
    y0 = sy - sm.SSR_PITCH / 2
    A.std("SocketScrew", "M4", "ssr_screw", (sx - 23.0, y0, sz), (0.0, -90.0, 0.0), length=30)
    A.row("ssr_screw", (0.0, -90.0, 0.0), (0.0, sm.SSR_PITCH, 0.0))
    A.std("HexNut", "M4", "ssr_nut", (sx + T_FRAME, y0, sz), (0.0, 90.0, 0.0))
    A.row("ssr_nut", (0.0, 90.0, 0.0), (0.0, sm.SSR_PITCH, 0.0))
    A.part(sm.tank, "tank", sm.TANK_AT, approach=(0, 0, 1))
    y0, dy = sm.PUMP_Y[0], sm.PUMP_Y[1] - sm.PUMP_Y[0]
    A.part(bo.rivnut, "pb_rivnut", (sm.PUMP_X, y0, T_BASE), approach=(0, 0, 1))
    A.row("pb_rivnut", (0, 0, 0), (0.0, dy, 0.0))
    A.part(sm.pump_bracket, "pump_bracket", sm.PB_AT)
    A.std("SocketScrew", "M4", "pb_screw", (sm.PUMP_X, y0, T_BASE + 0.8 + sm.PB_T), UP, length=10)
    A.row("pb_screw", UP, (0.0, dy, 0.0))
    pump_y = sm.PUMP_CY
    A.part(bo.pump, "pump", (sm.PUMP_X, pump_y, sm.PUMP_Z))
    A.part(bo.opv, "opv", sm.OPV_AT)
    A.std("SocketScrew", "M4", "opv_screw", (BAY_X + T_FRAME, sm.OPV_AT[1] - 9.0, sm.OPV_AT[2]), (0.0, 90.0, 0.0), length=8)
    A.row("opv_screw", (0.0, 90.0, 0.0), (0.0, 18.0, 0.0))
    A.part(bo.solenoid, "solenoid", (sm.SOL_AT[0], sm.SOL_AT[1], SHELF_Z))
    A.std("SocketScrew", "M4", "sol_screw", (sm.SOL_AT[0] - sm.SOL_PITCH / 2, sm.SOL_AT[1], SHELF_Z - T_FRAME), DOWN, length=8)
    a.approach("sol_screw", (200.0, 0.0, 40.0), (0.0, 0.0, 40.0))     # from the bay's front, then up
    A.row("sol_screw", DOWN, (sm.SOL_PITCH, 0.0, 0.0))
    # ---------------------------------------------------------------- electrics on the base
    # The two lever-connector buses on the frame wall's back over the SSR (each on its 221-500
    # carrier, stuck on with the carrier's pad), their clamps up: the wires come down to them.
    bus = euler_of((0, 1, 0), (-1, 0, 0))
    A.part(bo.wago, "bus_L", (BAY_X, -45.0, 200.0), bus)
    A.part(bo.wago, "bus_N", (BAY_X, 0.0, 200.0), bus)
    A.part(bo.earth_stud, "earth", (sm.EARTH_AT[0], sm.EARTH_AT[1], T_BASE))
    # ---------------------------------------------------------------- the case
    A.part(sm.back, "back", sm.BACK_AT)
    A.part(bo.iec_inlet, "inlet", (X_BACK, sm.IEC_AT[0], sm.IEC_AT[1]), approach=(-1, 0, 0))
    A.part(sm.front, "front", sm.FRONT_AT)
    A.part(bo.pid, "pid", (X_FRONT, sm.PID_AT[0], sm.PID_AT[1]), approach=(1, 0, 0))
    for k, (y, z) in enumerate(sm.SWITCH_AT):
        A.part(bo.rocker, f"switch_{('power', 'brew')[k]}", (X_FRONT, y, z), approach=(1, 0, 0))
    # The back panel's foot: two M4 x 12 into rivet nuts in the base.
    A.std("SocketScrew", "M4", "back_screw", (X_BACK + 9.0, -sm.BACK_SCREWS_Y, BACK_FOOT_TOP), UP, length=12)
    A.row("back_screw", UP, (0.0, 2 * sm.BACK_SCREWS_Y, 0.0))
    A.part(sm.cover, "cover", sm.COVER_AT, approach=(0, 0, 1))
    # The cover's sides: M4 screws into the rivet nuts of the base's flanges (hex x 8), the
    # shelf's flanges (socket x 16), the front panel's (hex x 10) and the back panel's (hex x 12);
    # each pair one screw and a part pattern, on both sides (lengths differ by what they hold).
    for side, sy in (("l", -1), ("r", 1)):
        turn = euler_of((1, 0, 0), (0, sy, 0))
        y = sy * Y_SIDE
        for kind, n, length, (p0, p1) in (("HexScrew", "base", 8, sm.SIDE_SCREWS[0:2]),
                                          ("SocketScrew", "shelf", 16, sm.SIDE_SCREWS[2:4]),
                                          ("HexScrew", "front", 10, sm.SIDE_SCREWS[4:6]),
                                          ("HexScrew", "back", 12, sm.SIDE_SCREWS[6:8])):
            id = f"cover_{n}_{side}"
            A.std(kind, "M4", id, (p0[0], y, p0[1]), turn, length=length)
            A.row(id, turn, (p1[0] - p0[0], 0.0, p1[1] - p0[1]))
    A.part(sm.tank_lid, "tank_lid", sm.TANK_LID_AT, approach=(0, 0, 1))
    # ---------------------------------------------------------------- the brew bay
    A.part(sm.tray, "tray", (TRAY["x0"] + T_TRAY + R_BEND(T_TRAY), TRAY["y0"] + T_TRAY + R_BEND(T_TRAY), T_BASE),
           approach=(1, 0, 0))
    # The portafilter: turns in the group's bayonet (a revolute joint about the group's axis), its
    # rim up against the gasket; driven to locked (the handle towards the user).
    if "portafilter" not in A.skip:
        a.add_part(portafilter_asm(), id="portafilter",
                   mates=[mate(anchor(datum("origin"), "Datum", instance="group"), anchor(datum("origin"), "Datum"),
                               "Revolute", offset=(0.0, 0.0, PF_RIM_Z))])
        a.approach("portafilter", (-177.0, 177.0, -70.0), (0.0, 0.0, -70.0))   # in from the front, under the group, up
        a.op("Drive", "lock", joint="portafilter", at=PF_LOCKED if locked else PF_ENTRY)
    A.part(sm.grate, "grate", sm.GRATE_AT)
    a.approach("grate", (200.0, 0.0, 30.0), (0.0, 0.0, 30.0))      # over the tray's walls, then down into it
    if "cables" not in A.skip:
        cables(A)
    if "drawing" not in A.skip:
        # Cut open three ways (through the boiler and group; across the rear compartment; level
        # through the pump), the case shown whole beside them; parts list and balloons.
        a.op("Section", id="A", along="Plane", plane=axis("Y"), offset=0.0)
        a.op("Section", id="B", along="Plane", plane=axis("X"), offset=-30.0)
        a.op("Section", id="C", along="Plane", plane=axis("Z"), offset=50.0)
        a.op("Section", id="D", along="Plane", plane=axis("X"), offset=-10.0, flip=True)
        # Balloons by hand in the sections (the automatic ones go only where a view shows the
        # part whole: NOTES.md): (part, view, model point it points at), each view's mapping.
        def sheet_xy(v, p):
            x, y, z = p
            zc = 188.5
            return {"secA": (-(x - 23.5) / 2, (z - zc) / 2), "secB": (y / 2, (z - zc) / 2),
                    "secD": (-y / 2, (z - zc) / 2)}[v]
        by_hand = [("boiler", "secA", (87, 0, 290), "R"), ("lid", "secA", (87, 0, 341), "R"), ("heater", "secA", (87, 0, 300), "R"),
                   ("dip_tube", "secA", (63, 0, 270), "R"), ("gasket", "secA", (119, 0, 197), "L"), ("screen", "secA", (106, 0, 202), "L"),
                   ("portafilter", "secA", (60, 0, 160), "L"), ("oring", "secA", (121, 0, 317), "L"),
                   ("pump", "secA", (-45, 0, 50), "R"), ("pump_bracket", "secA", (-62, 0, 3), "R"),
                   ("earth", "secB", (-85, 62, 10), "R"), ("foot_screw_back", "secB", (-128, 98, 4), "R"),
                   ("bus_L", "secD", (15, -45, 200), "L"), ("ssr", "secD", (-3, -40, 150), "L"), ("opv", "secD", (0, 30, 110), "R"),
                   ("solenoid", "secD", (60, -90, 260), "L"), ("cutout", "secD", (87, 26, 355), "R"),
                   ("thermocouple", "secD", (87, -26, 355), "L"), ("cutout_screw", "secD", (75, 26, 346), "R"),
                   ("group_screw", "secD", (121, -34, 255), "L"), ("frame_nut", "secD", (3, 60, 5), "R"),
                   ("frame_screw", "secD", (3, -60, -3), "L"), ("ssr_screw", "secD", (-5, -64, 150), "L")]
        half = {"secA": 87.0, "secB": 59.0, "secD": 59.0}
        balloons = []
        rows = {}
        for part, v, p, side in by_hand:
            to = sheet_xy(v, p)
            k = rows.setdefault((v, side), 0)
            rows[(v, side)] += 1
            balloons.append(balloon(part, v, ((half[v] + 14) * (1 if side == "R" else -1), 90 - 14 * k), to=to))

        # (and opened: without the case, and without the tank, from behind on the left and
        # from the front on the right, where the balloons of what is inside stand)
        inside = [i for i in A.where if i not in ("cover", "front", "back", "tank_lid", "tank")]
        a.drawing(views=[view("front", "Front", (130, 420), scale=(1, 5)),
                         view("open", "IsometricBackLeft", (545, 455), bodies=inside, scale=(1, 5)),
                         view("open2", "Isometric", (725, 455), bodies=inside + ["tank"], scale=(1, 5)),
                         section_view("secA", "A", (360, 380), letter="A"),
                         section_view("secB", "B", (360, 140), letter="B"),
                         section_view("secC", "C", (130, 180), letter="C", scale=(1, 5)),
                         section_view("secD", "D", (560, 150), letter="D"),
                         view("iso", "Isometric", (130, 300), scale=(1, 5))],
                  scale=(1, 2), format="A1", id="drawing", parts_list=True, balloons=balloons + ["auto"],
                  general_tolerance=None, centre_lines="none",
                  notes=[note(None, (420, 560), "WIRING LIST, TUBES AND CUT LENGTHS: README.md / bom.json", height=5.0)])
    a.instructions(title="ESPRESSO MACHINE: ASSEMBLY", per_page=4)
    return A


# Wires (IEC 60335-1: mains ≥ 0,75 mm²; the heater's circuit 1,0 mm² silicone SiF for 180 °C near
# the boiler; PE green/yellow ≥ the phase) and tubes, each from a port to a port by points in
# the case (world coordinates, given on the base). Colours as the wires' insulation.
BROWN, BLUE, GY, RED, BLACK, WHITE = (120, 70, 30), (40, 70, 170), (170, 190, 40), (190, 30, 30), (25, 25, 25), (235, 235, 230)
PTFE, SILICONE = (240, 240, 235), (230, 200, 180)
WIRES = [
    # label, from (part, port), to (part, port), kind, Ø, colour, plugs, route (world points)
    ("W1", ("inlet", "L"), ("switch_power", "in"), "H05V-K 1,0 mm² brown", 2.6, BROWN, ("6.3 receptacle", "6.3 receptacle"),
     [(-70, 72, 110), (-25, 40, 215), (25, -25, 262), (80, -62, 270)]),
    ("W2", ("switch_power", "out"), ("bus_L", "p1"), "H05V-K 1,0 mm² brown", 2.6, BROWN, ("6.3 receptacle", "ferrule"),
     [(70, -62, 266), (22, -36, 252)]),
    ("W3", ("inlet", "N"), ("bus_N", "p1"), "H05V-K 1,0 mm² blue", 2.6, BLUE, ("6.3 receptacle", "ferrule"),
     [(-70, 80, 120), (-20, 40, 230), (12, 14, 248)]),
    ("W4", ("bus_L", "p2"), ("pid", "L"), "H05V-K 0,75 mm² brown", 2.4, BROWN, ("ferrule", "ferrule"),
     [(17, -36, 245), (25, 30, 300)]),
    ("W5", ("bus_N", "p2"), ("pid", "N"), "H05V-K 0,75 mm² blue", 2.4, BLUE, ("ferrule", "ferrule"),
     [(17, 8, 240), (26, 40, 295)]),
    ("W6", ("bus_L", "p3"), ("ssr", "1"), "SiF 1,0 mm² brown", 2.8, BROWN, ("ferrule", "ring M4"),
     [(8, -46, 245), (-22, -48, 230), (-42, -50, 195), (-32, -52, 166)]),
    ("W7", ("ssr", "2"), ("cutout", "a"), "SiF 1,0 mm² brown", 2.8, BROWN, ("ring M4", "6.3 flag receptacle"),
     [(-35, -52, 150), (-30, -10, 240), (10, 10, 300), (40, 18, 360)]),
    ("W8", ("cutout", "b"), ("heater", "a"), "SiF 1,0 mm² brown", 2.8, BROWN, ("6.3 flag receptacle", "ring M4"),
     [(52, 12, 368)]),
    ("W9", ("heater", "b"), ("bus_N", "p3"), "SiF 1,0 mm² blue", 2.8, BLUE, ("ring M4", "ferrule"),
     [(45, 4, 362), (15, 2, 300), (12, 0, 250)]),
    ("W10", ("bus_L", "p4"), ("switch_brew", "in"), "H05V-K 0,75 mm² brown", 2.4, BROWN, ("ferrule", "6.3 receptacle"),
     [(17, -52, 250), (40, -55, 300), (85, -70, 328)]),
    ("W11", ("switch_brew", "out"), ("pump", "L"), "H05V-K 0,75 mm² brown", 2.4, BROWN, ("6.3 piggy-back", "6.3 receptacle"),
     [(80, -62, 322), (25, -62, 270), (-25, -40, 200), (-53, -24, 120)]),
    ("W12", ("pump", "N"), ("bus_N", "p4"), "H05V-K 0,75 mm² blue", 2.4, BLUE, ("6.3 receptacle", "ferrule"),
     [(-37, -20, 140), (-20, -14, 230), (5, -8, 252)]),
    ("W13", ("switch_brew", "out"), ("solenoid", "L"), "H05V-K 0,75 mm² brown", 2.4, BROWN, ("6.3 piggy-back", "6.3 receptacle"),
     [(85, -75, 320)]),
    ("W14", ("solenoid", "N"), ("bus_N", "p5"), "H05V-K 0,75 mm² blue", 2.4, BLUE, ("6.3 receptacle", "ferrule"),
     [(55, -70, 320), (30, -30, 300), (18, 5, 262)]),
    ("W15", ("pid", "SSR+"), ("ssr", "3"), "LiY 0,5 mm² red", 2.0, RED, ("ferrule", "ferrule"),
     [(25, 60, 300), (0, 10, 250), (-30, -20, 185)]),
    ("W16", ("pid", "SSR-"), ("ssr", "4"), "LiY 0,5 mm² black", 2.0, BLACK, ("ferrule", "ferrule"),
     [(25, 62, 292), (-2, 12, 245), (-35, -22, 150)]),
    ("W17", ("thermocouple", "lead"), ("pid", "TC+"), "thermocouple K 2 x 0,22, glass/silicone", 3.0, WHITE,
     ("probe lead", "ferrules"), [(50, -15, 362), (30, 20, 350), (18, 60, 330)]),
    ("W18", ("inlet", "PE"), ("earth", "pe2"), "H07V-K 1,0 mm² green/yellow", 2.8, GY, ("6.3 receptacle", "ring M4"),
     [(-98, 90, 40), (-95, 80, 12)]),
    ("W19", ("earth", "pe1"), ("boiler", "pe"), "H07V-K 1,0 mm² green/yellow", 2.8, GY, ("ring M4", "ring M4"),
     [(-50, 62, 15), (-30, 55, 60), (-10, 40, 180), (5, 25, 275), (30, 5, 285)]),
]
# Tubes: PTFE 6 x 4 on the cold pressure side (pump to valve); annealed copper 6 x 0,8 on the hot
# side (valve to boiler, boiler to solenoid to group: bent on a spring bender, R 15); silicone
# hoses for suction, return and exhaust.
TUBES = [
    ("T1", ("tank", "suction"), ("pump", "inlet"), "silicone 5 x 9, food grade", 9.0, SILICONE, ("filter", "barb 8"),
     [(-102, -66, 255), (-85, -85, 262), (-65, -100, 200), (-52, -104, 100), (-46, -100, 52)], 20.0),
    ("T2", ("pump", "outlet"), ("opv", "in"), "PTFE 6 x 4", 6.0, PTFE, ("compression 6", "compression 6"),
     [(-38, 72, 42), (-10, 72, 45), (8, 45, 50), (10, 28, 60)], 25.0),
    ("T3", ("opv", "out"), ("fit_lid", "tube"), "copper 6 x 0,8, annealed", 6.0, (200, 120, 70), ("compression 6", "compression 6"),
     [(10, 30, 255), (22, 12, 340)], 15.0),
    ("T4", ("opv", "return"), ("tank", "return"), "silicone 4 x 7, food grade", 7.0, SILICONE, ("barb 6", "loose"),
     [(0, 104, 135), (-40, 100, 230), (-85, 60, 265), (-100, 35, 255)], 15.0),
    ("T5", ("fit_out", "tube"), ("solenoid", "in"), "copper 6 x 0,8, annealed", 6.0, (200, 120, 70), ("compression 6", "compression 6"),
     [(142, -22, 340), (130, -58, 300), (95, -58, 268), (64, -38, 250)], 15.0),
    ("T6", ("solenoid", "out"), ("fit_group", "tube"), "copper 6 x 0,8, annealed", 6.0, (200, 120, 70), ("compression 6", "compression 6"),
     [(112, -82, 248), (110, -62, 250), (95, -60.5, 250), (87, -60.5, 238)], 15.0),
    ("T7", ("solenoid", "exhaust"), ("tray", "drain"), "silicone 6 x 9, food grade", 9.0, SILICONE, ("barb 6", "loose"),
     [], 15.0),
]


ROUTES = {   # each cable's way, between the points a bend on from its two ports (world mm)
    "W1": [(-51.7, 74.2, 115.3), (-25.0, 40.0, 215.0), (5.9, -10.3, 248.9), (73.5, -63.5, 269.3)],
    "W2": [(60.0, -62.0, 268.0), (25.0, -58.0, 255.0)],
    "W3": [(-55.0, 86.0, 125.0), (-20.0, 40.0, 230.0), (5.0, 5.0, 265.0)],
    "W4": [(15.0, -45.0, 260.0), (15.0, 10.0, 300.0), (12.0, 42.0, 317.0)],
    "W5": [(15.0, 5.0, 262.0), (4.4, 44.8, 301.8)],
    "W6": [(8.9, -38.9, 270.2), (-17.3, -48.5, 268.2), (-42.0, -50.0, 220.0), (-50.0, -52.0, 185.0)],
    "W7": [(-45.0, -52.0, 150.0), (-50.0, -40.0, 240.0), (-20.0, -10.0, 290.0), (20.0, 15.0, 340.0), (45.0, 20.0, 362.0)],
    "W8": [(43.8, 23.6, 367.6), (38.6, 9.4, 369.7), (43.2, -0.2, 370.0)],
    "W9": [(46.0, 10.0, 359.4), (25.0, 4.0, 330.0), (16.0, 2.0, 262.0)],
    "W10": [(15.0, -40.0, 260.0), (35.0, -55.0, 300.0), (70.0, -70.0, 325.0)],
    "W11": [(60.0, -62.0, 325.0), (20.0, -50.0, 280.0), (-20.0, -40.0, 220.0), (-45.0, -28.0, 140.0)],
    "W12": [(-37.0, -18.0, 150.0), (-22.0, -10.0, 225.0), (0.0, -2.0, 268.0)],
    "W13": [(80.0, -75.0, 335.0), (64.0, -92.0, 330.0)],
    "W14": [(55.5, -72.2, 334.2), (38.5, -39.3, 322.1), (20.0, 0.0, 268.0)],
    "W15": [(14.4, 61.1, 313.0), (0.0, 30.0, 270.0), (-20.0, 0.0, 230.0), (-44.3, -27.2, 181.5)],
    "W16": [(14.4, 63.1, 305.0), (-2.0, 32.0, 262.0), (-22.0, 2.0, 222.0), (-37.6, -27.3, 155.6)],
    "W17": [(45.0, -15.0, 362.0), (28.0, 20.0, 352.0), (-2.9, 63.1, 328.5)],
    "W18": [(-52.2, 87.0, 64.6), (-91.6, 107.5, 25.6), (-99.5, 96.4, 13.4)],
    "W19": [(-40.0, 60.0, 20.0), (-25.0, 50.0, 80.0), (-10.0, 35.0, 180.0), (5.0, 20.0, 265.0), (25.0, 6.0, 282.0)],
    "T1": [(-102.0, -66.0, 240.0), (-95.0, -75.0, 262.0), (-71.5, -99.3, 257.1), (-60.0, -104.0, 190.0), (-50.0, -106.0, 110.0), (-45.0, -108.0, 60.0)],
    "T2": [(-32.8, 88.6, 45.9), (-2.6, 82.0, 48.3), (12.7, 72.4, 26.3), (11.2, 42.6, 12.5)],
    "T3": [(10.0, 30.0, 250.0), (7.9, 17.3, 323.5), (5.1, 9.1, 353.5)],
    "T4": [(8.9, 54.2, 188.3), (-20.0, 60.0, 260.0), (-65.1, 46.8, 287.7), (-94.9, 36.6, 273.0)],
    "T5": [(108.6, -98.7, 328.4), (77.9, -61.9, 281.7), (57.0, -35.4, 256.1)],
    "T6": [(117.8, -87.9, 257.2), (113.2, -68.3, 270.8), (96.8, -57.4, 268.5)],
    "T7": [],
}
BENDS = {"T1": 12.0, "T2": 15.0, "T3": 10.0, "T4": 15.0, "T5": 10.0, "T6": 10.0, "T7": 15.0}


def route_of(row):
    """A cable's (label, from, to, kind, Ø, colour, plugs, route, bend) with its way and bend."""
    label, dia = row[0], row[4]
    return ROUTES.get(label, row[7]), BENDS.get(label, row[8] if len(row) > 8 else 4 * dia)


# (Where the case is tight, the straight run past a port's lead is shorter: x bend radius.)
EXT = {"T1": (1.6, 1.0), "T2": (1.6, 2.5), "T5": (1.6, 1.0), "T6": (1.6, 2.8)}


def extended(route, start, end, bend, ext=(1.6, 1.6)):
    """The route with a point 1,6 bend radii on from each port's lead, straight out: room for
    the first and last bends (start, end: (place, way, lead) of the ports)."""
    (p0, d0, l0), (p1, d1, l1) = start, end
    fa, fb = ext
    a = tuple(p0[k] + d0[k] * (l0 + fa * bend) for k in range(3))
    b = tuple(p1[k] + d1[k] * (l1 + fb * bend) for k in range(3))
    return [a] + [tuple(map(float, r)) for r in route] + [b]


def cables(A):
    a = A.a
    import sheetmetal as sm_
    on_base = lambda p: dict(instance=["base"], face="", at=[p[0] - sm_.BASE_AT[0], p[1] - sm_.BASE_AT[1], p[2] - sm_.BASE_AT[2]],
                             centre=False, axis=[0.0, 0.0, 1.0])
    for row in WIRES + TUBES:
        label, (fp, fport), (tp, tport), kind, dia, colour, plugs = row[:7]
        route, bend = route_of(row)
        a.op("Cable", label, **{"from": dict(instance=[fp], port=fport), "to": dict(instance=[tp], port=tport)},
             kind=kind, diameter=float(dia), bend_radius=float(bend), slack=2.0, colour=list(colour), label=label,
             plugs=list(plugs), plug_diameter=float(dia) + 3.0, plug_length=12.0,
             via=[on_base(p) for p in extended(route, A.port(fp, fport), A.port(tp, tport), bend, EXT.get(label, (1.6, 1.6)))])


if __name__ == "__main__":
    materials()
    A = build_asm()
    A.a.verify(out("espresso_machine"), render=False)


def look(skip=("cover", "front", "back", "tank_lid")):
    materials()
    A = build_asm(skip)
    t = __import__("time").time()
    A.a.build(out("look") if skip else out("espresso_machine"), render=True, pictures=True)
    print("pictures", __import__("time").time() - t)

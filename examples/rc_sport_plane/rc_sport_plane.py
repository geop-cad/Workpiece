"""RC sport plane: a printed electric aeroplane of 0.96 m span on two carbon tubes.

    python3 rc_sport_plane.py            # all parts, the wing, the aeroplane, the pictures, the sums
    python3 rc_sport_plane.py --bare     # without the drawing and the picture (quick)
    python3 rc_sport_plane.py --at aileron=20,elevator=-10    # the surfaces moved, into .moved/ (a check)

The aircraft's axes: x to the nose, y to port, z up; the origin where the wing's spar crosses the middle, on the
wing's flat underside. The assembly's steps are in the order it was designed in: the wiring diagram, the
components where they work, the printed parts about them, the fasteners and linkages, the wires. The order it
is built in is BUILD_ORDER.
"""
import math, os, sys
from common import HERE, materials
from workpiece import Part, axis, on_surface, through, topo, view
import pod as P
import stock
import tail as T
import wing as W

AT = dict(aileron=0.0, elevator=0.0)
for k, a in enumerate(sys.argv):
    if a == "--at":
        AT.update((n, float(v)) for n, v in (one.split("=") for one in sys.argv[k + 1].split(",")))
MOVED = any(AT.values())
QUICK = MOVED or "--bare" in sys.argv          # no instructions, drawings or pictures
def flat(id, awg, across, bend, colours):
    """A flat wire of silicone, its conductors side by side: it bends as one of them does."""
    return {"id": id, "name": f"{len(colours)} x {awg} AWG silicone", "diameter": across * len(colours), "bend_radius": bend,
            "straight": True,
            "conductors": [{"colour": c, "mark": [255, 255, 255], "pattern": "Plain"} for c in colours]}


BLACK, RED, YELLOW, BLUE, GREEN = [30, 30, 32], [200, 30, 35], [240, 200, 40], [40, 110, 200], [50, 150, 70]
TYPES = [flat("battery_wire", 16, 3.0, 10.5, (BLACK, RED)), flat("motor_wire", 18, 2.3, 6.9, (YELLOW, BLUE, GREEN)),
         flat("servo_wire", 26, 1.2, 4.5, (BLACK, RED, YELLOW))]          # (as servos come with it)
# (The ailerons' servos are further out than their leads reach: an extension goes onto each.)
TYPES.append({**TYPES[-1], "id": "servo_extension", "name": "Servo extension, 3 x 26 AWG", "plugs": ["Servo male", "Servo female"]})
BATTERY_X = 150.0                         # the battery's middle: where the aeroplane balances (calc.py)
CARBON, STEEL = "Carbon tube", "Steel"

# --- Geometry of poses -----------------------------------------------------------------------------
X, Y, Z = (1, 0, 0), (0, 1, 0), (0, 0, 1)
neg = lambda v: tuple(-c for c in v)
cross = lambda a, b: (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def turned(x, z):
    """The angles (about the fixed x, y, z) that turn a part's x axis to `x` and its z axis to `z`."""
    y = cross(z, x)
    return tuple(round(math.degrees(a), 6) + 0.0 for a in (
        math.atan2(y[2], z[2]), -math.asin(max(-1.0, min(1.0, x[2]))), math.atan2(x[1], x[0])))


def swing(point, about, deg):
    """A point (x, z) turned about another, the trailing edge down for a positive angle."""
    a = math.radians(deg)
    dx, dz = point[0] - about[0], point[1] - about[1]
    return about[0] + dx * math.cos(a) - dz * math.sin(a), about[1] + dx * math.sin(a) + dz * math.cos(a)


def unit(a, b):
    d = [q - p for p, q in zip(a, b)]
    n = math.sqrt(sum(c * c for c in d))
    return tuple(c / n for c in d), n


def link(name, file, rod_part, apart, pin_b):
    """A rod with a clevis at each end, `apart` from pin to pin: the servo's pin at the origin along z, the horn's
    on the x axis along `pin_b`."""
    a = Part(title=name, file=file)
    a.add_part(rod_part, id="rod", at=(apart / 2, 0, 0))
    a.standard_part("Linkage", "Clevis M2", id="servo_clevis", at=(19, 0, 0), euler=turned(neg(X), Z))
    a.standard_part("Linkage", "Clevis M2", id="horn_clevis", at=(apart - 19, 0, 0), euler=turned(X, pin_b))
    return a


def horn():
    """The nylon control horn with its three screws, the foot on z = 0."""
    a = Part(title="CONTROL HORN", file="control_horn.wpc")
    a.standard_part("Linkage", "Control horn nylon", id="horn", at=(0, 0, 0))
    screw = stock.servo_screw()
    a.add_part(screw, id="screw", at=(-6, -4, 1.5))
    pair(a, "screws", "screw", (12, 0, 0))
    a.add_part(screw, id="screw_front", at=(0, 5, 1.5))
    return a


def pair(asm, id, of, by, euler=(0, 0, 0)):
    """A second one of a placed part, `by` further in the assembly's axes. (The step says it in the part's own axes,
    which stand turned by `euler`.)"""
    rx, ry, rz = (math.radians(c) for c in euler)
    v = [float(c) for c in by]
    for a, b, t in ((0, 1, -rz), (2, 0, -ry), (1, 2, -rx)):
        v[a], v[b] = v[a] * math.cos(t) - v[b] * math.sin(t), v[a] * math.sin(t) + v[b] * math.cos(t)
    asm.op("PatternPart", id, of=of, count=2, step={"rotation": [0.0, 0.0, 0.0, 1.0], "translation": [round(c, 6) + 0.0 for c in v]})


# --- Linkages: where the pins are --------------------------------------------------------------------
def solve_servo(arm_centre, r, horn_pin, length, start):
    """The angle of a servo's arm (in its plane, from pointing at `start`) that puts its pin `length` from `horn_pin`."""
    best = min((abs(math.dist((arm_centre[0] + r * math.cos(math.radians(start + d / 20)),
                               arm_centre[1] + r * math.sin(math.radians(start + d / 20))), horn_pin) - length), d / 20)
               for d in range(-1200, 1201))
    return best[1]


HATCH = (W.HATCH[0], W.PANEL + W.HATCH[1])
SHAFT = (HATCH[0], 7.9)                                  # the aileron servo's shaft: x, z
HORN_Y = W.PANEL + W.AIL_MID
AIL_PIN = (W.HORN_X + 0.75, -10.5)                             # the horn's second hole
AIL_LINK = math.dist((SHAFT[0], SHAFT[1] - 12), AIL_PIN)       # from pin to pin: the clevises are screwed on to suit
AIL_ROD = round(AIL_LINK) - 22.0
ELEV_ARM = (P.SERVO[0], P.SERVO[1])                            # its shaft: x, y
ELEV_Z = P.SERVO[2] + 12.4
ELEV_PIN = (T.PIVOT_X, P.AXIS_Z + 4 + 7.5)                     # x, z: the horn's first hole, over the pivot
ELEV_Y = T.BLADE / 2 + 0.5 + T.HORN_AT[1]
ELEV_LINK = math.dist((ELEV_ARM[0], ELEV_ARM[1] + 8, ELEV_Z), (ELEV_PIN[0], ELEV_Y, ELEV_PIN[1]))
ELEV_ROD = round(ELEV_LINK) - 22.0


def servo_pin_aileron(deg):
    pin = swing(AIL_PIN, (W.HINGE_X, W.HINGE_R), deg)
    turn = solve_servo(SHAFT, 12, pin, AIL_LINK, -90) if deg else 0.0
    a = math.radians(-90 + turn)
    return pin, turn, (SHAFT[0] + 12 * math.cos(a), SHAFT[1] + 12 * math.sin(a))


def servo_pin_elevator(deg):
    x, z = swing(ELEV_PIN, (T.PIVOT_X, P.AXIS_Z), deg)
    flat = math.sqrt(ELEV_LINK ** 2 - (z - ELEV_Z) ** 2)
    turn = solve_servo(ELEV_ARM, 8, (x, ELEV_Y), flat, 90) if deg else 0.0
    a = math.radians(90 + turn)
    return (x, z), turn, (ELEV_ARM[0] + 8 * math.cos(a), ELEV_ARM[1] + 8 * math.sin(a))


# --- The wing: one piece, with its servos in it ------------------------------------------------------
AILERON_TURN = {s: servo_pin_aileron(AT["aileron"] * s)[1] for s in (1, -1)}


def servo_unit(name, turn):
    """The aileron's servo on its hatch, with its arm: the same for both wings, turned half a turn."""
    a = Part(title="AILERON SERVO", file=name + ".wpc")
    a.standard_part("Servo", "9 g micro SG90", id="servo", at=(0, 0, SHAFT[1]), euler=turned(X, Y), approach=(0, 0, 1))
    a.add_part(W.hatch(), id="hatch")
    screw = stock.servo_screw()
    e = turned(X, Y)
    a.add_part(screw, id="servo_screw", at=(-19.25, 2.5, SHAFT[1]), euler=e, approach=(0, 0, 1))
    pair(a, "servo_screws", "servo_screw", (27.7, 0, 0), e)
    q = math.radians(-90 + turn)
    a.add_part(stock.servo_arm(), id="arm", at=(0, 8.8, SHAFT[1]), euler=turned((math.cos(q), 0, math.sin(q)), Y), approach=(0, 0, 1), stretch=True)
    if not QUICK:
      a.instructions(title="AILERON SERVO", order=["hatch", "servo", "servo_screw", "servo_screws", "arm"])
    return a


WING_ORDER = ["spar", "port_inner", "starboard_inner", "port_outer", "starboard_outer", "port_servo", "starboard_servo",
              "port_hatch_screw", "port_hatch_screws", "starboard_hatch_screw", "starboard_hatch_screws",
              "port_aileron", "starboard_aileron", "port_hinge_wire", "starboard_hinge_wire", "port_horn", "starboard_horn",
              "port_link", "starboard_link"]


def wing():
    a = Part(title="WING", file="wing.wpc")
    rods = link("AILERON LINK", "aileron_link.wpc", stock.pushrod("AILERON ROD", "aileron_rod.wpc", AIL_ROD, STEEL), AIL_LINK, Z)
    horns, inner, outer, aileron = horn(), W.inner(), W.outer(), W.aileron()
    sides = (("port", 1), ("starboard", -1))
    for name, s in sides:
        unit_file = "aileron_servo" if not MOVED or s > 0 else "aileron_servo_moved"
        # (Turned half a turn, the arm swings the other way: its angle in the unit is as the pin has it.)
        a.add_part(servo_unit(unit_file, AILERON_TURN[s] * s), id=f"{name}_servo", at=(HATCH[0], s * HATCH[1], 0),
                   euler=(0, 0, 0 if s > 0 else 180), approach=(0, 0, -1), text="Lead the servo's cable to the middle of the wing first.")
    a.add_part(stock.tube("SPAR", "spar.wpc", 650), id="spar", at=(0, 325, W.SPAR_Z), euler=(0, 0, 90))
    a.add_part(inner, id="port_inner", approach=(0, 1, 0), text="Glue the two root ribs together.")
    a.op("MirrorPart", "starboard_inner", of="port_inner", plane=axis("Y"))
    a.add_part(outer, id="port_outer", at=(0, W.PANEL, 0), approach=(0, 1, 0), text="Glue rib to rib, the spar's end in its sleeve.")
    a.op("MirrorPart", "starboard_outer", of="port_outer", plane=axis("Y"))
    for name, s in sides:
        a.standard_part("SocketScrew", "M2.5", 6, id=f"{name}_hatch_screw", at=(HATCH[0] - W.SCREW_X, s * HATCH[1], 0), euler=(180, 0, 0), approach=(0, 0, 1))
        pair(a, f"{name}_hatch_screws", f"{name}_hatch_screw", (2 * W.SCREW_X, 0, 0), (180, 0, 0))
    for name, s in sides:
        deg = AT["aileron"] * s
        pin, turn, servo_pin = servo_pin_aileron(deg)
        ax, az = swing((0, 0), (W.HINGE_X, W.HINGE_R), deg)
        a.add_part(aileron, id=f"{name}_aileron", at=(ax, s * HORN_Y, az), euler=(0, -deg, 0), approach=(-1, 0, 0))
        a.standard_part("Linkage", "Pushrod 2 mm x 200", id=f"{name}_hinge_wire", at=(W.HINGE_X, s * (W.PANEL + 28), W.HINGE_R), euler=(0, 0, s * 90), approach=(1, 0, 0))
        d = math.radians(deg)
        fwd, down = (math.cos(d), 0, math.sin(d)), (math.sin(d), 0, -math.cos(d))
        hx, hz = swing((W.HORN_X, 0), (W.HINGE_X, W.HINGE_R), deg)
        a.add_part(horns, id=f"{name}_horn", at=(hx, s * HORN_Y, hz), euler=turned(cross(fwd, down), down), approach=(0, 0, 1))
        a.add_part(rods, id=f"{name}_link", at=(servo_pin[0], s * HORN_Y, servo_pin[1]), approach=(0, -s, 0), stretch=True,
                   euler=turned(unit((servo_pin[0], 0, servo_pin[1]), (pin[0], 0, pin[1]))[0], Y))
    if not QUICK:
      a.instructions(title="WING", order=WING_ORDER, camera="IsometricBelowFrontLeft",
                   cameras={k: "IsometricFrontLeft" for k in ("spar", "port_inner", "port_outer")})
    return a


# --- The aeroplane -------------------------------------------------------------------------------------
BUILD_ORDER = [
    "pod", "motor", "motor_screw_side", "motor_screws_side", "motor_screw_upright", "motor_screws_upright",
    "elevator_servo", "servo_screw", "servo_screws", "elevator_arm", "esc", "MOT", "receiver", "THR", "ELE", "boom", "pod_bolt", "tail_mount", "tail_bolt",
    "pivot_rod", "joiner_rod", "port_stabiliser", "starboard_stabiliser", "fin_rod", "fin_rods", "fin", "elevator_horn", "elevator_link",
    "wing", "wing_bolt_front", "wing_bolts_front", "wing_bolt_rear", "wing_bolts_rear", "AIL-P", "AIL-S",
    "battery", "strap", "BAT", "canopy", "canopy_screw",
    "prop_adapter", "propeller", "prop_nut"]


def plane():
    a = Part(title="RC SPORT PLANE")
    # 1. What there is, and what is wired to what.
    a.harness({
        "Battery": ("LipoPack", "3S 2200 mAh", (20, 20)),
        "Speed controller": ("SpeedController", "30 A plane with BEC", (115, 20)),
        "Motor": ("Outrunner", "2212", (225, 20)),
        "Receiver": ("RadioModule", "Receiver 6-channel PWM", (115, 90)),
        "Elevator servo": ("Servo", "9 g micro SG90", (250, 80)),
        "Port aileron servo": ("Servo", "9 g micro SG90", (250, 130)),
        "Starboard aileron servo": ("Servo", "9 g micro SG90", (250, 180)),
    }, [
        ("Battery.power", "Speed controller.battery", "BAT", "battery_wire"),
        ("Motor.phases", "Speed controller.motor", "MOT", "motor_wire"),
        ("Speed controller.receiver", "Receiver.channel 3", "THR", "servo_wire"),
        ("Elevator servo.servo", "Receiver.channel 2", "ELE", "servo_wire"),
        ("Port aileron servo.servo", "Receiver.channel 1", "AIL-P", "servo_extension"),
        ("Starboard aileron servo.servo", "Receiver.channel 5", "AIL-S", "servo_extension"),
    ], types=TYPES, rules=[("Connectors", "Wire end", "Wire end 3-pin", True, "the motor's leads soldered to the controller's and sleeved")])
    # 2. The components where they work.
    a.harness_part("Motor", id="motor", at=(P.NOSE, 0, P.AXIS_Z), euler=(0, 90, 0))
    a.harness_part("Speed controller", id="esc", at=(P.STRAP_X, 0, -45.5))
    a.harness_part("Battery", id="battery", at=(BATTERY_X, 0, P.SHELF_TOP), euler=(0, 0, 180))
    a.harness_part("Receiver", id="receiver", at=(51.8, P.RECEIVER_Y, P.SHELF_TOP + 13.05), euler=(90, 0, 0))
    a.approach("receiver", (50, 60, 0), (50, 0.5, 0))      # down in front of the wing's bar, then back under it
    a.harness_part("Elevator servo", id="elevator_servo", at=P.SERVO)
    # 3. The printed parts about them, and the tubes they sit on.
    a.add_part(P.pod(), id="pod")
    a.add_part(wing(), id="wing")
    a.designate("Port aileron servo", ["wing", "port_servo", "servo"], id="port_servo_is")
    a.designate("Starboard aileron servo", ["wing", "starboard_servo", "servo"], id="starboard_servo_is")
    a.add_part(stock.tube("BOOM", "boom.wpc", 500, (13, 475)), id="boom", at=(P.BOOM_FRONT, 0, P.AXIS_Z), approach=(-1, 0, 0))
    a.add_part(T.mount(), id="tail_mount", approach=(-1, 0, 0))
    e = AT["elevator"]
    q = math.radians(e)
    fwd, up = (math.cos(q), 0, math.sin(q)), (-math.sin(q), 0, math.cos(q))
    panel = T.panel()
    gap = T.BLADE / 2 + 0.5
    a.add_part(panel, id="port_stabiliser", at=(T.PIVOT_X, gap, P.AXIS_Z), euler=turned(fwd, up), approach=(0, 1, 0))
    # (The other half is the same print, turned half a turn about the x axis.)
    a.op("PatternPart", "starboard_stabiliser", of="port_stabiliser", count=2,
         step={"rotation": [1.0, 0.0, 0.0, 0.0], "translation": [0.0, -2 * gap, 0.0]})
    a.add_part(panel, id="fin", at=(T.FIN_X, 0, T.FIN_Z), euler=(90, 0, 0), approach=(0, 1, 0), text="Glue the fin; the tailplane's halves are glued to the rear rod only.")
    a.add_part(P.canopy(), id="canopy", approach=[(30, 0, 40), (30, 0, 0)], text="Its tongue goes under the wing's leading edge.")
    # 4. Rods, fasteners, propeller and the elevator's linkage.
    rod = stock.rod("TAIL ROD 2 x 120", "carbon_rod.wpc", 2, 120)
    joiner = swing((T.PIVOT_X - 40, P.AXIS_Z), (T.PIVOT_X, P.AXIS_Z), e)
    a.add_part(rod, id="pivot_rod", at=(T.PIVOT_X, 0, P.AXIS_Z), euler=(0, 0, 90), approach=(1, 0, 0))
    pair(a, "joiner_rod", "pivot_rod", (joiner[0] - T.PIVOT_X, 0, joiner[1] - P.AXIS_Z), (0, 0, 90))
    a.add_part(rod, id="fin_rod", at=(T.FIN_X, 0, 28), euler=(0, -90, 0), approach=(1, 0, 0))
    pair(a, "fin_rods", "fin_rod", (-40, 0, 0), (0, -90, 0))
    a.add_part(stock.strap(), id="strap", at=(P.STRAP_X, 0, -28.5), approach=(0, 0, 1), stretch=True, text="Through the shelf's slots, under the controller, over the battery.")
    for name, (y, z) in (("side", P.MOTOR_HOLES[1]), ("upright", P.MOTOR_HOLES[3])):
        a.standard_part("SocketScrew", "M3", 8, id=f"motor_screw_{name}", at=(P.FIREWALL, y, P.AXIS_Z + z), euler=(0, -90, 0), approach=[(60, 0, 30), (0, 0, 30)])
        pair(a, f"motor_screws_{name}", f"motor_screw_{name}", (0, -2 * y, -2 * z), (0, -90, 0))
    screw = stock.servo_screw()
    a.add_part(screw, id="servo_screw", at=(P.SERVO[0] - 19.25, P.SERVO[1], P.SERVO[2] + 2.5), approach=(0, 0, 1))
    pair(a, "servo_screws", "servo_screw", (27.7, 0, 0))
    for name, x, half, length in (("pod_bolt", P.BOOM_BOLT, 15, 30), ("tail_bolt", T.MOUNT_BOLT, 10, 20)):
        a.standard_part("SocketScrew", "M3", length, id=name, at=(x, half, P.AXIS_Z), euler=(-90, 0, 0), approach=(0, 0, 1))
    for name, x in (("front", W.BOLTS[0][0]), ("rear", W.BOLTS[1][0])):
        a.standard_part("SocketScrew", "M3", 12, id=f"wing_bolt_{name}", at=(x, -10, 6), approach=(0, 0, 1))
        pair(a, f"wing_bolts_{name}", f"wing_bolt_{name}", (0, 20, 0))
    a.standard_part("SocketScrew", "M3", 12, id="canopy_screw", at=(P.FIREWALL, 0, 3), approach=(0, 0, 1))
    a.add_part(stock.adapter(), id="prop_adapter", at=(P.NOSE + 24, 0, P.AXIS_Z), euler=(0, 90, 0), approach=(0, 0, 1))
    a.standard_part("Propeller", "9x6x2", id="propeller", at=(P.NOSE + 30, 0, P.AXIS_Z), euler=(0, 90, 0), approach=(0, 0, 1))
    a.standard_part("HexNut", "M6", id="prop_nut", at=(P.NOSE + 39, 0, P.AXIS_Z), euler=(0, 90, 0), approach=(0, 0, 1))
    pin, turn, servo_pin = servo_pin_elevator(e)
    hx, hz = swing((T.PIVOT_X + T.HORN_AT[0], P.AXIS_Z + 4), (T.PIVOT_X, P.AXIS_Z), e)
    a.add_part(horn(), id="elevator_horn", at=(hx, ELEV_Y, hz), euler=turned(cross(fwd, up), up), approach=(0, 0, 1))
    a.add_part(stock.servo_arm(), id="elevator_arm", at=(ELEV_ARM[0], ELEV_ARM[1], P.SERVO[2] + 8.8), euler=(0, 0, 90 + turn), approach=(0, 0, 1), stretch=True)
    ends = (*servo_pin, ELEV_Z), (pin[0], ELEV_Y, pin[1])
    along = unit(*ends)[0]
    a.add_part(link("ELEVATOR LINK", "elevator_link.wpc", stock.pushrod("ELEVATOR ROD", "elevator_rod.wpc", ELEV_ROD, CARBON), ELEV_LINK, Y),
               id="elevator_link", at=ends[0], euler=turned(along, unit((0, 0, 0), cross(along, cross(Z, along)))[0]), approach=(1, 0, 0), stretch=True)
    # 5. The wires.
    for w in ("BAT", "MOT", "THR", "ELE", "AIL-P", "AIL-S"):
        a.harness_wire(w, route=True)
    if not QUICK:
      a.instructions(title="RC SPORT PLANE", order=BUILD_ORDER)
    return a


if __name__ == "__main__":
    materials()
    print("rods:", AIL_ROD, ELEV_ROD)
    p = plane()
    if MOVED:
        out = os.path.join(HERE, ".moved"); os.makedirs(out, exist_ok=True)
        import shutil; shutil.copy(os.path.join(HERE, "materials.json"), out)
        r = p.build(os.path.join(out, "rc_sport_plane.wpc"))
    else:
        r = p.build(os.path.join(HERE, "rc_sport_plane.wpc"), render=True, pictures=True,
                    picture=os.path.join(HERE, "render.png"), size=(1600, 1100), seconds=20.0)
    r.show()

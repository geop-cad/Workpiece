"""RC sport plane: a printed electric aeroplane of 0.96 m span on two carbon tubes.

    python3 rc_sport_plane.py            # all parts, the wing, the aeroplane, the pictures, the sums
    python3 rc_sport_plane.py --bare     # without the drawing and the picture (quick)
    python3 rc_sport_plane.py --at wing/port_aileron=20,port_stabiliser=-10    # joints driven, into .moved/ (a check)

The aircraft's axes: x to the nose, y to port, z up; the origin where the wing's spar crosses the middle, on the
wing's flat underside. The assembly's steps are in the order it is mated in: the wiring diagram, the pod at the
origin, wing and tail on it, the components, what turns, the fasteners, the wires. The order it is built in is
BUILD_ORDER. The ailerons are hinged in the wing, which moves inside where it is placed (`flexible`).
"""
import math, os, sys
from common import HERE, materials
from workpiece import Part, anchor, axis, mate, on_surface, through, topo, touching, view
import pod as P
import stock
import tail as T
import wing as W

AT = {}
for k, a in enumerate(sys.argv):
    if a == "--at":
        AT.update((n, float(v)) for n, v in (one.split("=") for one in sys.argv[k + 1].split(",")))
MOVED = bool(AT)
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
    if abs(x[2]) == 1:                  # (straight up or down: turned about it by the first angle alone)
        return round(math.degrees(math.atan2(-x[2] * y[0], y[1])), 6), -90.0 * x[2], 0.0
    return tuple(round(math.degrees(a), 6) + 0.0 for a in (
        math.atan2(y[2], z[2]), -math.asin(max(-1.0, min(1.0, x[2]))), math.atan2(x[1], x[0])))


# How a part is held where `at` puts it: on the faces and holes it touches of `what`; fastened to it by a rim; or by
# one it turns about.
on = lambda *what, **more: [touching(*what, **more)]
held = lambda *what: [touching(*what, joint="Fastened")]
turns = lambda what, **limits: [touching(what, joint="Revolute", **limits)]


def towards(a, b):
    return tuple((q - p) / math.dist(a, b) for p, q in zip(a, b))


def link(name, file, rod_part, apart, pin_b):
    """A rod with a clevis at each end, `apart` from pin to pin: the servo's pin at the origin along z, the horn's
    on the x axis along `pin_b`."""
    a = Part(title=name, file=file)
    a.add_part(rod_part, id="rod", at=(apart / 2, 0, 0))            # (screwed on: how far, is along the rod)
    a.standard_part("Linkage", "Clevis M2", id="servo_clevis", at=(19, 0, 0), euler=turned(neg(X), Z), mates=on("rod", free=1))
    a.standard_part("Linkage", "Clevis M2", id="horn_clevis", at=(apart - 19, 0, 0), euler=turned(X, pin_b), mates=on("rod", free=1))
    return a


def horn():
    """The nylon control horn with its three screws, the foot on z = 0."""
    a = Part(title="CONTROL HORN", file="control_horn.wpc")
    a.standard_part("Linkage", "Control horn nylon", id="horn", at=(0, 0, 0))
    screw = stock.servo_screw()
    a.add_part(screw, id="screw", at=(-6, -4, 1.5), mates=held("horn"))
    pair(a, "screws", "screw", (12, 0, 0))
    a.add_part(screw, id="screw_front", at=(0, 5, 1.5), mates=held("horn"))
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
HATCH = (W.HATCH[0], W.PANEL + W.HATCH[1])
SHAFT = (HATCH[0], 7.9)                                  # the aileron servo's shaft: x, z
HORN_Y = W.PANEL + W.AIL_MID
AIL_PIN = (W.HORN_X + 0.75, -10.5)                             # the horn's second hole
# (From pin to pin to the half millimetre: the clevises are screwed on so, and the mates swing the servo's arm that hair to suit.)
AIL_LINK = round(2 * math.dist((SHAFT[0], SHAFT[1] - 12), AIL_PIN)) / 2
AIL_ROD = round(AIL_LINK) - 22.0
ELEV_ARM = (P.SERVO[0], P.SERVO[1])                            # its shaft: x, y
ELEV_Z = P.SERVO[2] + 11.7                                     # (the clevis over the arm, its upper leaf on it)
ELEV_PIN = (T.PIVOT_X, P.AXIS_Z + 4 + 7.5)                     # x, z: the horn's first hole, over the pivot
ELEV_Y = T.BLADE / 2 + 0.5 + T.HORN_AT[1]
ELEV_ENDS = (ELEV_ARM[0], ELEV_ARM[1] + 12, ELEV_Z), (ELEV_PIN[0], ELEV_Y, ELEV_PIN[1])      # (straight aft: square to both pins)
ELEV_LINK = round(2 * math.dist(*ELEV_ENDS)) / 2
ELEV_ROD = round(ELEV_LINK) - 22.0


# --- The wing: one piece, with its servos in it ------------------------------------------------------
def servo_unit():
    """The aileron's servo on its hatch, with its arm: the same for both wings, turned half a turn."""
    a = Part(title="AILERON SERVO", file="aileron_servo.wpc")
    e = turned(X, Y)
    a.add_part(W.hatch(), id="hatch", at=(0, 0, 0))
    a.standard_part("Servo", "9 g micro SG90", id="servo", at=(0, 0, SHAFT[1]), euler=e, approach=(0, 0, 1), mates=on("hatch"))
    a.add_part(stock.servo_screw(), id="servo_screw", at=(-19.25, 2.5, SHAFT[1]), euler=e, approach=(0, 0, 1), mates=held("servo"))
    pair(a, "servo_screws", "servo_screw", (27.7, 0, 0), e)
    a.add_part(stock.servo_arm(), id="arm", at=(0, 8.8, SHAFT[1]), euler=turned(neg(Z), Y), approach=(0, 0, 1), stretch=True,
               mates=turns("servo", angle=(-45, 45)))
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
    horns, inner, outer, aileron, unit = horn(), W.inner(), W.outer(), W.aileron(), servo_unit()
    sides = (("port", 1), ("starboard", -1))
    a.add_part(inner, id="port_inner", at=(0, 0, 0), approach=(0, 1, 0), text="Glue the two root ribs together.")
    a.op("MirrorPart", "starboard_inner", of="port_inner", plane=axis("Y"))
    a.add_part(stock.tube("SPAR", "spar.wpc", 650), id="spar", at=(0, 325, W.SPAR_Z), euler=(0, 0, 90), mates=held("port_inner"))
    a.add_part(outer, id="port_outer", at=(0, W.PANEL, 0), approach=(0, 1, 0), text="Glue rib to rib, the spar's end in its sleeve.",
               mates=on("port_inner"))
    a.op("MirrorPart", "starboard_outer", of="port_outer", plane=axis("Y"))
    for name, s in sides:
        a.add_part(unit, id=f"{name}_servo", at=(HATCH[0], s * HATCH[1], 0), euler=(0, 0, 0 if s > 0 else 180), approach=(0, 0, -1),
                   text="Lead the servo's cable to the middle of the wing first.", mates=on(f"{name}_outer"), flexible=True)
        a.standard_part("SocketScrew", "M2.5", 6, id=f"{name}_hatch_screw", at=(HATCH[0] - W.SCREW_X, s * HATCH[1], 0), euler=(180, 0, 0), approach=(0, 0, 1),
                        mates=held(f"{name}_servo"))
        pair(a, f"{name}_hatch_screws", f"{name}_hatch_screw", (2 * W.SCREW_X, 0, 0), (180, 0, 0))
    for name, s in sides:
        # The aileron on its hinge, which the wire makes; its horn; and the link from the servo's arm to that.
        a.add_part(aileron, id=f"{name}_aileron", at=(0, s * HORN_Y, 0), approach=(-1, 0, 0), mates=turns(f"{name}_outer", angle=(-20, 20)))
        a.standard_part("Linkage", "Pushrod 2 mm x 200", id=f"{name}_hinge_wire", at=(W.HINGE_X, s * (W.PANEL + 28), W.HINGE_R), euler=(0, 0, s * 90), approach=(1, 0, 0),
                        mates=on(f"{name}_outer", free=1))
        a.add_part(horns, id=f"{name}_horn", at=(W.HORN_X, s * HORN_Y, 0), euler=turned(cross(X, neg(Z)), neg(Z)), approach=(0, 0, 1),
                   mates=on(f"{name}_aileron"))
        a.add_part(rods, id=f"{name}_link", at=(SHAFT[0], s * HORN_Y, SHAFT[1] - 12), approach=(0, -s, 0), stretch=True,
                   euler=turned(towards((SHAFT[0], 0, SHAFT[1] - 12), (AIL_PIN[0], 0, AIL_PIN[1])), Y),
                   mates=[touching(f"{name}_servo/arm", free=1), touching(f"{name}_horn", only=["Concentric"], free=2)])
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
    # 2. The pod at the origin; the boom in it, the tail on that.
    a.add_part(P.pod(), id="pod", at=(0, 0, 0))
    a.add_part(stock.tube("BOOM", "boom.wpc", 500, (13, 475)), id="boom", at=(P.BOOM_FRONT, 0, P.AXIS_Z), approach=(-1, 0, 0), mates=on("pod"))
    a.add_part(T.mount(), id="tail_mount", at=(0, 0, 0), approach=(-1, 0, 0), mates=on("boom"))
    panel = T.panel()
    # 3. The components in the pod.
    a.harness_part("Motor", id="motor", at=(P.NOSE, 0, P.AXIS_Z), euler=(0, 90, 0), mates=on("pod"))
    a.harness_part("Speed controller", id="esc", at=(P.STRAP_X, 0, -45.5), mates=on("pod"))
    a.harness_part("Battery", id="battery", at=(BATTERY_X, 0, P.SHELF_TOP), euler=(0, 0, 180), mates=on("pod"))
    a.harness_part("Receiver", id="receiver", at=(51.8, P.RECEIVER_Y, P.SHELF_TOP + 13.05), euler=(90, 0, 0), mates=on("pod"))
    a.approach("receiver", (50, 60, 0), (50, 0.5, 0))      # down in front of the wing's bar, then back under it
    a.harness_part("Elevator servo", id="elevator_servo", at=P.SERVO, mates=on("pod"))
    a.add_part(stock.strap(), id="strap", at=(P.STRAP_X, 0, -28.5), approach=(0, 0, 1), stretch=True, text="Through the shelf's slots, under the controller, over the battery.",
               mates=on("pod", "battery"))
    # 4. What turns: the tailplane about its rod in the mount, both halves as one by the rod behind it; the elevator
    # servo's arm; and the rod between them, that turns on the horn's pin and is held by a ball at the arm (the play
    # a clevis has: the arm's pin stands the other way).
    gap = T.BLADE / 2 + 0.5
    a.add_part(panel, id="port_stabiliser", at=(T.PIVOT_X, gap, P.AXIS_Z), approach=(0, 1, 0), mates=turns("tail_mount", angle=(-12, 12)))
    # (The other half is the same print, turned half a turn about the x axis.)
    a.op("PatternPart", "starboard_stabiliser", of="port_stabiliser", count=2,
         step={"rotation": [1.0, 0.0, 0.0, 0.0], "translation": [0.0, -2 * gap, 0.0]})
    rod = stock.rod("TAIL ROD 2 x 120", "carbon_rod.wpc", 2, 120)
    a.add_part(rod, id="pivot_rod", at=(T.PIVOT_X, 0, P.AXIS_Z), euler=(0, 0, 90), approach=(1, 0, 0), mates=on("tail_mount", free=1))
    a.add_part(rod, id="joiner_rod", at=(T.PIVOT_X - 40, 0, P.AXIS_Z), euler=(0, 0, 90), approach=(1, 0, 0), mates=on("port_stabiliser", free=1))
    a.add_part(rod, id="fin_rod", at=(T.FIN_X, 0, 28), euler=(0, -90, 0), approach=(1, 0, 0), mates=on("tail_mount", free=1))
    pair(a, "fin_rods", "fin_rod", (-40, 0, 0), (0, -90, 0))
    # (The fin over its rods, which are glued into the mount.)
    a.add_part(panel, id="fin", at=(T.FIN_X, 0, T.FIN_Z), euler=(90, 0, 0), approach=(0, 1, 0), mates=on("tail_mount"),
               text="Glue the fin; the tailplane's halves are glued to the rear rod only.")
    a.add_part(horn(), id="elevator_horn", at=(T.PIVOT_X + T.HORN_AT[0], ELEV_Y, P.AXIS_Z + 4), euler=turned(cross(X, Z), Z), approach=(0, 0, 1),
               mates=on("port_stabiliser"))
    a.add_part(stock.servo_arm(), id="elevator_arm", at=(ELEV_ARM[0], ELEV_ARM[1], P.SERVO[2] + 8.8), euler=(0, 0, 90), approach=(0, 0, 1), stretch=True,
               mates=turns("elevator_servo", angle=(-45, 45)))
    along = towards(*ELEV_ENDS)
    a.add_part(link("ELEVATOR LINK", "elevator_link.wpc", stock.pushrod("ELEVATOR ROD", "elevator_rod.wpc", ELEV_ROD, CARBON), ELEV_LINK, Y),
               id="elevator_link", at=ELEV_ENDS[0], euler=turned(along, towards((0, 0, 0), cross(along, cross(Z, along)))), approach=(1, 0, 0), stretch=True,
               mates=[touching("elevator_horn", only=["Concentric"], free=2),
                      mate(anchor(topo("arm/end"), {"FaceEdge": {"at": "Centre", "edge": "arm/end/e16"}}, instance="elevator_arm"),
                           anchor(topo("servo_clevis/leaf2/start"), {"FaceEdge": {"at": "Centre", "edge": "servo_clevis/leaf2/start/e11"}}, instance="servo_clevis"), "Centred")])
    # The wing, over what is in the pod.
    a.add_part(wing(), id="wing", at=(0, 0, 0), mates=on("pod"), flexible=True)
    a.designate("Port aileron servo", ["wing", "port_servo", "servo"], id="port_servo_is")
    a.designate("Starboard aileron servo", ["wing", "starboard_servo", "servo"], id="starboard_servo_is")
    # The propeller on its adapter on the motor's shaft.
    a.add_part(stock.adapter(), id="prop_adapter", at=(P.NOSE + 24, 0, P.AXIS_Z), euler=(0, 90, 0), approach=(0, 0, 1), mates=turns("motor"))
    a.standard_part("Propeller", "9x6x2", id="propeller", at=(P.NOSE + 30, 0, P.AXIS_Z), euler=(0, 90, 0), approach=(0, 0, 1), mates=held("prop_adapter"))
    a.standard_part("HexNut", "M6", id="prop_nut", at=(P.NOSE + 39, 0, P.AXIS_Z), euler=(0, 90, 0), approach=(0, 0, 1), mates=held("propeller"))
    # 5. The fasteners, each on the rim of its hole.
    for name, (y, z) in (("side", P.MOTOR_HOLES[1]), ("upright", P.MOTOR_HOLES[3])):
        a.standard_part("SocketScrew", "M3", 8, id=f"motor_screw_{name}", at=(P.FIREWALL, y, P.AXIS_Z + z), euler=(0, -90, 0), approach=[(60, 0, 30), (0, 0, 30)],
                        mates=held("pod"))
        pair(a, f"motor_screws_{name}", f"motor_screw_{name}", (0, -2 * y, -2 * z), (0, -90, 0))
    a.add_part(stock.servo_screw(), id="servo_screw", at=(P.SERVO[0] - 19.25, P.SERVO[1], P.SERVO[2] + 2.5), approach=(0, 0, 1), mates=held("elevator_servo"))
    pair(a, "servo_screws", "servo_screw", (27.7, 0, 0))
    for name, x, half, length, what in (("pod_bolt", P.BOOM_BOLT, 15, 30, "pod"), ("tail_bolt", T.MOUNT_BOLT, 10, 20, "tail_mount")):
        a.standard_part("SocketScrew", "M3", length, id=name, at=(x, half, P.AXIS_Z), euler=(-90, 0, 0), approach=(0, 0, 1), mates=held(what))
    for name, x in (("front", W.BOLTS[0][0]), ("rear", W.BOLTS[1][0])):
        a.standard_part("SocketScrew", "M3", 12, id=f"wing_bolt_{name}", at=(x, -10, 6), approach=(0, 0, 1), mates=held("wing"))
        pair(a, f"wing_bolts_{name}", f"wing_bolt_{name}", (0, 20, 0))
    # The canopy last, over all that is in the pod.
    a.add_part(P.canopy(), id="canopy", at=(0, 0, 0), approach=[(30, 0, 40), (30, 0, 0)], mates=on("pod"), text="Its tongue goes under the wing's leading edge.")
    a.standard_part("SocketScrew", "M3", 12, id="canopy_screw", at=(P.FIREWALL, 0, 3), approach=(0, 0, 1), mates=held("canopy"))
    for k, (joint, deg) in enumerate(AT.items()):
        a.op("Drive", f"moved{k + 1}", joint=joint, at=deg)
    # 6. The wires.
    for w in () if "--nowires" in sys.argv else ("BAT", "MOT", "THR", "ELE", "AIL-P", "AIL-S"):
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

"""An RC harbour tug, 413 mm long: a hard-chined hull lofted through three waterlines and shelled,
printed in two halves; a 540 motor in the bow half turning a 40 mm propeller through the
library's stern tube; a rudder worked by a servo through a pushrod along the deck.

The assembly is in the order it is mated in: the wiring first, then the bed at the origin, the hull and the
components on it, what turns in them, the fasteners, the wires. `BUILD_ORDER` is the order a builder
puts it together in; the instructions and their film follow that.

    python3 examples/rc_ship/rc_ship.py              parts, assembly, instructions, picture
    python3 examples/rc_ship/rc_ship.py --quick      no pictures
    hydro.py: how the hull floats, worked out from its built halves
"""
import math, os, sys

import parts as P
import design as D
from workpiece import Part, anchor, mate, on_surface, seat, topo, touching, view

HERE = os.path.dirname(os.path.abspath(__file__))
HELM = float(sys.argv[sys.argv.index("--helm") + 1]) if "--helm" in sys.argv else None
OUT = os.path.join(HERE, "rc_ship.wpc" if HELM is None else "helm.wpc")
QUICK = "--quick" in sys.argv

P.materials(HERE)
made = {name: make() for name, make in P.PARTS.items()}
built = {name: part.build(os.path.join(HERE, part.file)) for name, part in made.items()}
for name, rep in built.items():
    if rep.errors or rep.raw.get("lint"):
        rep.show()

tug = Part(title="HARBOUR TUG")

# --- 1. The wiring: what there is, and what is plugged into what. -------------------------------
tug.harness({
    "Battery": ("LipoPack", "2S 5000 mAh hard case", (20, 20)),
    "Speed controller": ("SpeedController", "Brushed 20 A car", (140, 20)),
    "Motor": ("CanMotor", "540 brushed", (260, 20)),
    "Receiver": ("RadioModule", "Receiver 6-channel PWM", (260, 80)),
    "Rudder servo": ("Servo", "9 g micro metal gear MG90S", (140, 120)),
}, [
    ("Battery.power", "Speed controller.battery", "MAIN"),
    ("Speed controller.motor", "Motor.motor", "MOTOR"),
    ("Speed controller.receiver", "Receiver.channel 2", "THROTTLE"),
    ("Rudder servo.servo", "Receiver.channel 1", "RUDDER"),
])

# --- 2. The bed at the origin, the hull about it, and the components on them. ---------------------
# (`at` says where a part goes, `on` what it is mated onto there: the faces it lies on, the holes it is in line with.)
on = lambda *what, **more: [touching(*what, **more)]
held = lambda what: [touching(what, joint="Fastened")]
turns = lambda what, **limits: [touching(what, joint="Revolute", **limits)]
FORE, UP, DOWN = (0, 90, 0), (0, 0, 0), (180, 0, 0)     # where a part's own z looks
tug.add_part(made["bed"], id="bed", at=(0, 0, 0))
tug.add_part(made["bow"], id="hull_bow", at=(0, 0, 0), mates=on("bed"))
tug.add_part(made["stern"], id="hull_stern", at=(0, 0, 0), mates=on("hull_bow"))
tug.harness_part("Battery", id="battery", at=(D.BATTERY[0], D.BATTERY[1], D.PLATE_Z), mates=on("bed"))
tug.harness_part("Speed controller", id="speed_controller", at=(D.ESC_X, D.WEB_Y, D.SHAFT_Z), euler=(90, 0, 180), mates=on("bed"))
tug.harness_part("Motor", id="motor", at=(D.MOTOR_X, 0, D.SHAFT_Z), euler=(90, 0, -90), mates=on("bed"))
tug.harness_part("Receiver", id="receiver", at=(D.RECEIVER_X, -1, D.PLATE_Z + 13), euler=(-90, 0, 0), mates=on("bed"))
tug.harness_part("Rudder servo", id="servo", at=(*D.SERVO, D.DECK_Z), mates=on("hull_bow"))

# --- 3. What turns. ------------------------------------------------------------------------------
# The shaft line: the coupling on the motor, the propeller on the shaft in the stern tube, and the one turns the other.
tug.standard_part("Marine", "Stern tube 4 mm x 150", id="stern_tube", at=(D.TUBE_X, 0, D.SHAFT_Z), mates=held("hull_stern"))
tug.standard_part("BoatPropeller", "40 mm x3", id="propeller", at=(D.TUBE_X - 20, 0, D.SHAFT_Z), euler=FORE, mates=turns("stern_tube"))
tug.add_part(made["coupling"], id="coupling", at=(D.COUPLING_X, 0, D.SHAFT_Z), euler=FORE, mates=turns("motor"))
tug.op("Mechanism", "shaft", kind={"Gear": {"ratio": 1.0}}, a="coupling", b="propeller")
# The steering: the rudder in its tube with the tiller on its stock, the servo's arm, and from the one to the other a
# pushrod between two clevises, each turning on its pin. (`--helm 40` builds it with the servo turned so, to look where
# it goes.)
tug.add_part(made["rudder"], id="rudder", at=(D.RUDDER_X, 0, D.RUDDER_Z), mates=turns("hull_stern"))
tug.add_part(made["tiller"], id="tiller", at=(D.RUDDER_X, 0, D.RUDDER_Z), approach=(0, 0, 1), mates=held("rudder"))
Z_ROD = D.RUDDER_Z + 29.5
# (Its arm in the middle of the clevis, but for the tenth that has it stand on the servo's shaft.)
tug.add_part(made["servo_horn"], id="servo_horn", at=(*D.SERVO, Z_ROD - 3.1), euler=(0, 0, -90), approach=(0, 0, 1),
             mates=turns("servo", angle=(-45, 45)))
aft, fore = (D.RUDDER_X, D.TILLER), (D.SERVO[0], D.SERVO[1] - D.HORN)
apart, turned = math.dist(aft, fore), math.atan2(fore[1] - aft[1], fore[0] - aft[0])
along = lambda t: (aft[0] + t * math.cos(turned), aft[1] + t * math.sin(turned), Z_ROD)
tug.standard_part("Linkage", "Clevis M2", id="clevis_aft", stretch=True, at=along(19), euler=(0, 0, math.degrees(turned) + 180),
                  mates=on("tiller", free=1))
tug.standard_part("Linkage", "Pushrod 2 mm x 200", id="pushrod", at=along((apart - 200) / 2), euler=(0, 0, math.degrees(turned)),
                  mates=on("clevis_aft", free=1))
tug.standard_part("Linkage", "Clevis M2", id="clevis_fore", stretch=True, at=along(apart - 19), euler=(0, 0, math.degrees(turned)),
                  mates=[touching("pushrod", free=1), touching("servo_horn", only=["Concentric"], free=2)])
# (Deckhouse, wheelhouse, funnel and mast are an assembly of their own, that lifts off in one.)
top = Part(title="SUPERSTRUCTURE", file="superstructure.wpc")


# --- 4. The fasteners, each on the rim of its hole. ----------------------------------------------
def rim(part, at, radius, instance=None):
    """The middle of the round edge of a made part about `at`, of this radius."""
    near = lambda p: abs(math.dist(p, at) - radius) < .02
    found = built[part].edges(where=lambda e: not e["straight"] and near(e["from"]) and near(e["to"]) and near(e["middle"]))
    if not found:
        raise LookupError(f"no rim of radius {radius} about {at} in {part}")
    # (On the flat face it is in: as a click on it says it.)
    inside = lambda f: f["flat"] and abs(sum(n * (m - a) for n, m, a in zip(f["normal"], f["middle"], at))) < .02
    face = built[part].faces(where=inside, near=at)[0]
    return anchor(topo(face), {"FaceEdge": {"at": "Centre", "edge": found[0]}}, instance=instance or IDS[part])


def turn(euler):
    """The rows of the turn `euler` (degrees about x, y, z in turn)."""
    a, b, c = map(math.radians, euler)
    x = ((1, 0, 0), (0, math.cos(a), -math.sin(a)), (0, math.sin(a), math.cos(a)))
    y = ((math.cos(b), 0, math.sin(b)), (0, 1, 0), (-math.sin(b), 0, math.cos(b)))
    z = ((math.cos(c), -math.sin(c), 0), (math.sin(c), math.cos(c), 0), (0, 0, 1))
    by = lambda m, n: tuple(tuple(sum(m[i][k] * n[k][j] for k in range(3)) for j in range(3)) for i in range(3))
    return by(z, by(y, x))


IDS = dict(bow="hull_bow", stern="hull_stern")
IDS.update({name: name for name in ("bed", "deckhouse", "wheelhouse", "funnel")})


def row(asm, id, of, turned, step, count=2):
    """`of` again `step` further, in the ship's axes: the step is said in the part's own, which
    is `turned` so."""
    r = turn(turned)
    own = [round(sum(r[i][j] * step[i] for i in range(3)), 6) for j in range(3)]
    asm.op("PatternPart", id, of=of, count=count, step={"rotation": [0, 0, 0, 1], "translation": own})
    ROWS.append((id, of, step, count))


ROWS = []


def fastener(asm, id, kind, size, length, rim, turned, step=None, count=2, way=None):
    """A screw or nut on the rim `rim`, where it stands `turned`, and `count` of them in a row.
    `way`: how it gets there, as `approach` takes it."""
    asm.standard_part(kind, size, length, id=id, mates=[mate(rim, seat(), "Fastened")])
    if way:
        asm.approach(id, *way)
    if step:
        row(asm, id + "s", id, turned, step, count)


AFT_M, FORE_M = (-90, 0, 90), (90, 0, 90)
fastener(tug, "motor_screw", "SocketScrew", "M3", 8, rim("bed", (D.MOTOR_X - 5, -12.5, D.SHAFT_Z), 1.6), AFT_M, (0, 25, 0),
         way=[(0, -60, 15), (0, 0, 15)])
for k, x in enumerate(D.BED_SCREWS_X):
    fastener(tug, f"bed_screw{k + 1}", "SocketScrew", "M3", 10, rim("bed", (x, -D.BED_SCREW_Y, D.BED_Z + 4), 1.7), UP,
             (0, 2 * D.BED_SCREW_Y, 0), way=[(0, 0, 1)])
# (Their heads are reached through the hatch: down behind the flange, then aft into the hole.)
(y0, z0), (y1, z1), (y2, z2), (y3, z3) = D.JOINT_SCREWS
for id, y, z, step, aside in (("joint_screw_low", -y0, z0, (0, 2 * y0, 0), 0), ("joint_screw_stbd", -y1, z1, (0, 0, z2 - z1), 12),
                              ("joint_screw_port", y1, z1, (0, 0, z2 - z1), -12), ("joint_screw_top", -y3, z3, (0, 2 * y3, 0), 0)):
    fastener(tug, id, "SocketScrew", "M3", 10, rim("bow", (D.JOINT + D.FLANGE_FORE, y, z), 1.7), FORE_M, step,
             way=[(aside, 100, 16), (aside, 0, 16), (0, 0, 16)])
sx, sy = D.SERVO
tug.add_part(made["servo_screw"], id="servo_screw", at=(sx - 19.4, sy, D.DECK_Z + 2.5), approach=(0, 0, 1), mates=held("servo"))
row(tug, "servo_screws", "servo_screw", UP, (28, 0, 0))
tug.add_part(made["strap"], id="strap", at=(D.STRAPS_X[0], 0, 0), stretch=True, approach=(0, 0, 1), mates=on("battery", "bed"))
row(tug, "straps", "strap", UP, (D.STRAPS_X[1] - D.STRAPS_X[0], 0, 0))
apart_x = D.TYRES_X[1] - D.TYRES_X[0]
PORT, STARBOARD = (-90, 0, 0), (90, 0, 0)
for side, sign, out, inn in (("port", 1, PORT, STARBOARD), ("starboard", -1, STARBOARD, PORT)):
    y = sign * D.DECK_HALF
    tug.add_part(made["tyre"], id=f"tyre_{side}", at=(D.TYRES_X[0], y + sign * 3, D.TYRE_Z), euler=out, approach=(0, 0, 1),
                 mates=held("hull_stern"))
    row(tug, f"tyres_{side}", f"tyre_{side}", out, (apart_x, 0, 0), len(D.TYRES_X))
    fastener(tug, f"tyre_screw_{side}", "SocketScrew", "M3", 12, rim("tyre", (0, 0, 3), 1.7, f"tyre_{side}"), out,
             (apart_x, 0, 0), len(D.TYRES_X), way=[(0, 0, 1)])
    fastener(tug, f"tyre_nut_{side}", "HexNut", "M3", None, rim("stern", (D.TYRES_X[0], y - sign * D.WALL, D.TYRE_Z), 1.7), inn,
             (apart_x, 0, 0), len(D.TYRES_X), way=[(0, sign * 40, 5), (0, 0, 5)])

# The superstructure, each part with its screws, all from inside.
top.add_part(made["wheelhouse"], id="wheelhouse", at=(0, 0, 0))
top.add_part(made["mast"], id="mast", at=(0, 0, 0), mates=on("wheelhouse"), approach=(0, 0, 1))
fastener(top, "mast_screw", "SocketScrew", "M3", 12, rim("wheelhouse", (D.MAST_X, D.MAST_SCREWS[0], D.WHEELHOUSE_TOP), 1.7), DOWN,
         (0, 22, 0), way=[(0, 0, 1)])
top.add_part(made["deckhouse"], id="deckhouse", at=(0, 0, 0), mates=on("wheelhouse"), approach=(0, 0, -1))
for k, (x, y) in enumerate(D.WHEELHOUSE_SCREWS):
    fastener(top, f"wheelhouse_screw{k + 1}", "SocketScrew", "M3", 10, rim("deckhouse", (x, -y, D.HOUSE_TOP - 2), 1.7), DOWN,
             (0, 2 * y, 0), way=[(0, 0, 1)])
top.add_part(made["funnel"], id="funnel", at=(0, 0, 0), mates=on("deckhouse"), approach=(0, 0, 1))
fastener(top, "funnel_screw", "SocketScrew", "M3", 8, rim("deckhouse", (D.FUNNEL_X + D.FUNNEL_SCREWS[0], 0, D.HOUSE_TOP - 2), 1.7), DOWN,
         (18, 0, 0), way=[(0, 0, 1)])
fastener(top, "funnel_nut", "HexNut", "M3", None, rim("funnel", (D.FUNNEL_X + D.FUNNEL_SCREWS[0], 0, D.HOUSE_TOP + 2), 1.7), UP,
         (18, 0, 0), way=[(-7, 0, 60), (0, 0, 8)])
tug.add_part(top, id="superstructure", at=(0, 0, 0), approach=(0, 0, 1), mates=on("hull_bow"))

# --- How each component gets to its place (points in its own axes: the first from outside). -------
tug.approach("motor", (0, -60, -18), (0, 0, -18))              # from below, its boss then aft into the wall
tug.approach("coupling", (-60, 0, -9), (0, 0, -9))            # down through the plate, then onto the shaft
tug.approach("speed_controller", (0, 0, 1))                   # from below, against the plate
tug.approach("receiver", (-54, -60, -20), (-54, -0.5, -20), (0, -0.5, -12))         # down the hatch, then forward under the deck
tug.approach("hull_bow", (1, 0, 0))                           # slid over the bed and all it carries
tug.approach("hull_stern", (-1, 0, 0))
tug.approach("stern_tube", (-1, 0, 0))
tug.approach("propeller", (0, 0, -1))
for id in ("battery", "servo", "servo_horn", "pushrod"):
    tug.approach(id, (0, 0, 1))
tug.approach("rudder", (0, 0, -1))
BUILD_ORDER = [
    "bed", "motor", "motor_screw", "motor_screws", "coupling", "speed_controller", "MOTOR", "hull_bow",
    "bed_screw1", "bed_screw1s", "bed_screw2", "bed_screw2s", "receiver", "THROTTLE", "hull_stern",
    "joint_screw_low", "joint_screw_lows", "joint_screw_stbd", "joint_screw_stbds",
    "joint_screw_port", "joint_screw_ports", "joint_screw_top", "joint_screw_tops",
    "stern_tube", "propeller", "rudder", "tiller", "servo", "servo_screw", "servo_screws", "RUDDER", "servo_horn",
    "clevis_aft", "pushrod", "clevis_fore", "battery", "strap", "straps", "MAIN",
    "tyre_port", "tyres_port", "tyre_screw_port", "tyre_screw_ports", "tyre_nut_port", "tyre_nut_ports",
    "tyre_starboard", "tyres_starboard", "tyre_screw_starboard", "tyre_screw_starboards", "tyre_nut_starboard", "tyre_nut_starboards",
    "superstructure"]

# --- 5. The wires, plug to plug. -----------------------------------------------------------------
if "--bare" not in sys.argv:
    tug.harness_wire("MAIN", route=True)
    tug.harness_wire("MOTOR", slack=0, route=True)
    tug.harness_wire("THROTTLE", route=True)
    tug.harness_wire("RUDDER", route=True)

if HELM is not None:
    tug.op("Drive", "helm", joint="servo_horn", at=HELM)

# --- 6. What comes of it: the instructions, in the builder's order. -------------------------------
LOW, AFT_VIEW = "IsometricBelowFrontLeft", "IsometricBackLeft"
top.instructions(title="SUPERSTRUCTURE")
tug.instructions(title="HARBOUR TUG: ASSEMBLY", per_page=4, order=BUILD_ORDER, notes={
    "bed": "Printed with its plate down on the printer's bed.",
    "motor": "From below, then aft until its boss sits in the wall. Leads cut short.",
    "coupling": "Its 3.175 mm end on the motor; set screws loose until the shaft is in.",
    "speed_controller": "On edge on the web, foam tape behind it and a cable tie round both.",
    "receiver": "Down the hatch and forward: foam tape, and a cable tie through the slots.",
    "hull_stern": "Silicone on both flanges first, outside the screws.",
    "stern_tube": "Glue the tube into the skeg with epoxy, fill it with grease, then tighten the coupling.",
    "propeller": "Screwed onto the shaft against a drop of thread lock.",
    "rudder": "Its tube glued into counter and deck; the stock runs in it, greased.",
    "tiller": "On from above, its screw tightened with the blade straight.",
    "servo_horn": "Its fourth hole drilled out to 1.6. Servo at its middle first.",
    "battery": "The rudder's rod passes beside it: it lifts straight out.",
    "superstructure": "Set over the coaming: it lifts off to change the battery."})



def wires_clear(rep):
    """Whether each wire stays inside the hull and out of what it passes: the app does not say."""
    from hydro import Hull
    import numpy as np
    hull = Hull([os.path.join(HERE, made[n].file) for n in ("stern", "bow")])
    cx, cy = D.BATTERY
    ex, rx, pz = D.ESC_X, D.RECEIVER_X, D.PLATE_Z
    solid = dict(battery=(cx - 69.5, cx + 69.5, cy - 23.5, cy + 23.5, pz, pz + 25.1), motor=(261, 311, -18, 18, 11, 47),
                 controller=(ex - 17.5, ex + 17.5, -6.5, 10.5, 15.5, 42.5), receiver=(rx - 23.5, rx + 23.5, -1, 12, pz, pz + 26),
                 plate=(200, 361, -29.5, 29.5, pz - 3, pz))
    for cable in rep.cables:
        r, found = cable["diameter"] / 2, {}
        for x, y, z in cable["line"][2:-2]:
            wall = np.interp(z, hull.z, hull.y[np.abs(hull.x - x).argmin()]) - 2.8
            if abs(y) + r > wall or z - r < D.WALL or z + r > D.DECK_Z - D.WALL and x > 326:
                found["hull"] = (round(x), round(y), round(z))
            for name, (x0, x1, y0, y1, z0, z1) in solid.items():
                if cable["label"] == "MOTOR" and name != "plate":       # (straight from the one to the other)
                    continue
                if x0 - r < x < x1 + r and y0 - r < y < y1 + r and z0 - r < z < z1 + r:
                    found[name] = (round(x), round(y), round(z))
        if "--wires" in sys.argv:
            print([[round(v) for v in q] for q in cable["line"][::max(1, len(cable["line"]) // 16)]])
        print(f"wire {cable['label']}: {cable['length']:.0f} long, tightest {cable['tightest']:.1f} of {cable['bend_radius']:.1f},",
              f"in the way: {found}" if found else "clear")


if __name__ == "__main__":
    rep = tug.build(OUT, render=not QUICK, pictures=not QUICK,
                    **({} if QUICK else dict(picture=os.path.join(HERE, "render.png"), size=(1600, 1100), seconds=20.0)))
    rep.show()
    wires_clear(rep)
    for id, of, step, count in ROWS:                # each row where it was meant
        asm = tug if any(p["name"] == of for p in rep.placed) else None
        if asm:
            a, b = (rep.placed_part(n)["pose"] for n in (of, f"{id}/{count}"))
            print(id, a, b) if "--rows" in sys.argv else None
    for o in tug.overlaps(OUT):
        print(o)

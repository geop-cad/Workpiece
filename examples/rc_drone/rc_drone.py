"""RC drone: a 5 inch quadcopter with a 3D-printed frame, designed from its components outwards.

The assembly's steps are in the order it is mated in: the wire harness, the bottom plate at the origin, the frame on
it, the components on the frame, the fasteners, what turns, the wires along the structure. The order it is
built in is another (BUILD_ORDER), and is what the assembly instructions follow.

    python3 rc_drone.py            the parts, the assembly, its drawing and pictures, the sums
    python3 rc_drone.py --check    and everything `verify` finds
    python3 rc_drone.py --bare     without the wires
    python3 rc_drone.py --film x.mp4   the assembly instructions as a film as well

x is forward, y to the left, z up, millimetres; z = 0 is the underside of the bottom plate."""
import math, os, sys
import calc
import parts as made
from parts import ARM, BOLTS, CAMERA_X, EAR_Y, HERE, PAD, PLATE, REACH, RECEIVER_X, SOCKET_Z, SPACER, STACK, SUNK, VTX_X, XT60_X
from workpiece import Part, anchor, axis, mate, on_surface, placed, seat, topo, touching, view

OUT = os.path.join(HERE, "rc_drone.wpc")
DECK = PLATE + ARM + PLATE        # the top of the top plate
UNDER_DECK = PLATE + ARM
AT = REACH / math.sqrt(2)         # the motors, across and along
ESC_Z = DECK + 8.0                # on dampers 8 high
FC_Z = ESC_Z + 1.6 + 8.0
PROP_Z = UNDER_DECK + 19.5 + SPACER        # the bell's top, and a spacer
TILT = 25                         # the camera looks up by so much

# The motors as flight controllers number them, with the turn that has their wires come in.
MOTORS = {"Motor 1": (-AT, -AT, 45), "Motor 2": (AT, -AT, 135), "Motor 3": (-AT, AT, -45), "Motor 4": (AT, AT, -135)}

BUILD_ORDER = [
    "bottom_plate", "xt60", "xt60_screw", "xt60_screws", "xt60_nut", "xt60_nuts", "vtx", "vtx_screw", "vtx_screws",
    "arm", "arms", "top_plate", "skid", "skids", "arm_bolts", "arm_bolts_1", "arm_bolts_2", "arm_bolts_3", "arm_bolts_4",
    "motor1", "motor2", "motor3", "motor4",
    "motor_screw", "motor_screws", "motor_screw_1", "motor_screw_2", "motor_screw_3", "motor_screw_4",
    "stack_screw", "stack_screws", "damper", "dampers", "esc", "PWR", "M1", "M2", "M3", "M4",
    "upper_damper", "upper_dampers", "fc", "ESC", "stack_nut", "stack_nuts",
    "receiver", "RX", "camera", "camera_screw", "camera_screws", "CAM", "VID", "VTX",
    "canopy", "canopy_screws", "battery", "strap", "BAT",
    "propeller_spacer", "propeller_spacers", "propeller2", "propeller3", "propeller1", "propeller4",
    "propeller2_nut", "propeller3_nut", "propeller1_nut", "propeller4_nut",
]


RED, BLACK, YELLOW, BLUE, GREEN = (200, 30, 35), (30, 30, 32), (240, 200, 40), (40, 110, 200), (50, 150, 70)


def heavy(id, awg, across, bend, colours, flat=False):
    """A type of wire of the drone's own: the harness takes 22 AWG where a port says no gauge, and
    these carry up to 90 A. `flat`: side by side, so that it bends as one of its conductors does."""
    return {"id": id, "name": f"{len(colours)} x {awg} AWG silicone", "diameter": across, "bend_radius": bend, "straight": flat and len(colours) > 1,
            "conductors": [{"colour": list(c)} for c in colours]}


COLOURS = (RED, BLACK, YELLOW, BLUE, GREEN, (235, 235, 235), (230, 120, 30), (150, 80, 180))


def ribbon(n):
    """The thin wires of a plug side by side, 28 AWG silicone, as they come: they bend as one of them does."""
    return heavy(f"ribbon{n}", 28, n * 1.0, 4.0, COLOURS[:n], flat=True)


WIRES = [ribbon(n) for n in (1, 2, 4, 8)] + [heavy("power", 14, 7.0, 10.5, (BLACK, RED), flat=True), heavy("phases", 20, 5.4, 6.3, (YELLOW, BLUE, GREEN), flat=True)]

# What is said under a step of the instructions.
NOTES = {
    "bottom_plate": "The socket's wall at the back, the four posts up.",
    "xt60": "Solder its two short 14 AWG wires on first, 40 long: black on minus.",
    "vtx": "On its posts, plug to the back. Clip its antenna on before it ever has power.",
    "arm": "Four equal arms, grooves up.",
    "top_plate": "The camera's cheeks to the front. Draw the socket's wires up through the round hole.",
    "skid": "Ears under the bottom plate, below the arms' outer bolts.",
    "arm_bolts": "Eight M3 x 25 from above, nuts under. Tighten once all eight are in.",
    "motor1": "Leads along the grooves, to the middle. The screws from below: M3 x 8 reach 2.2 into the motor, no more.",
    "stack_screw": "Four M3 x 25 from below, through the wide holes of the bottom plate.",
    "esc": "Battery pads to the back. Solder the battery's wires and three wires of each motor to it.",
    "fc": "On the second dampers, its arrow to the front. Plug the ESC's cable in.",
    "receiver": "In its frame, a tie through the two slots.",
    "camera": "Up by 25 degrees, two M2 x 6 in its sides.",
    "canopy": "Back to front over the lens, then down; the motors' wires in the arches. Nuts from below.",
    "battery": "Its lead to the back. Not plugged in while the propellers are on the bench.",
    "strap": "Through the slots over the bottom plate, round the battery, tight.",
    "propeller_spacer": "One on each shaft, 2.2 high.",
    "propeller2": "Front right and rear left turn left seen from above, the other two right. Try the motors' turn without them first.",
}


def quaternion(euler):
    """A turn of `euler` degrees about x, then y, then z, as a quaternion (x, y, z, w)."""
    q = (0.0, 0.0, 0.0, 1.0)
    for k, angle in enumerate(euler):
        h = math.radians(angle) / 2
        r = [0.0, 0.0, 0.0, math.cos(h)]
        r[k] = math.sin(h)
        q = times(r, q)
    return q


def times(p, q):
    (a, b, c, d), (x, y, z, w) = p, q
    return (d * x + a * w + b * z - c * y, d * y - a * z + b * w + c * x, d * z + a * y - b * x + c * w, d * w - a * x - b * y - c * z)


def turned(q, v):
    return times(times(q, (*v, 0.0)), (-q[0], -q[1], -q[2], q[3]))[:3]


def about(centre, by, at, euler=(0, 0, 0)):
    """The step of a pattern that goes `by` degrees about the vertical through `centre`, as the first
    part sees it, which stands at `at`, turned `euler`."""
    q, r = quaternion(euler), quaternion((0, 0, by))
    back = (-q[0], -q[1], -q[2], q[3])
    d = turned(r, (at[0] - centre[0], at[1] - centre[1], 0.0))
    move = turned(back, (centre[0] + d[0] - at[0], centre[1] + d[1] - at[1], 0.0))
    return {"rotation": [round(x, 12) for x in times(times(back, r), q)], "translation": [round(x, 9) for x in move]}


def wires(a):
    # Each motor's: along the groove of its arm, then free over the plate and through the canopy's arch to its pads.
    for k in (4, 3, 1, 2):
        a.harness_wire(f"M{k}", route=True)
    a.harness_wire("PWR", route=True)
    a.harness_wire("BAT", route=True)
    a.harness_wire("ESC", route=True)
    a.harness_wire("RX", route=True)
    a.harness_wire("VTX", route=True)
    a.harness_wire("CAM", route=True)
    a.harness_wire("VID", route=True)


def main(argv):
    made.materials()
    P = {name: make() for name, make in made.ALL.items()}
    a = Part(title="RC DRONE 5 INCH")

    # 1. The harness: what there is, and what is wired to what.
    a.harness({
        "Battery": ("LipoPack", "4S 1500 mAh", (15, 25)),
        "Battery socket": ("Supply", "XT60 panel mount", (15, 100)),
        "ESC": ("SpeedController", "4-in-1 45 A 30.5x30.5", (150, 25)),
        "Flight controller": ("FlightController", "FC 30.5x30.5", (265, 25)),
        "Receiver": ("RadioModule", "Receiver ELRS nano", (15, 215)),
        "Video transmitter": ("RadioModule", "Video transmitter 5.8 GHz 20x20", (265, 215)),
        "Camera": ("Detector", "FPV camera micro 19 mm", (150, 235)),
        "Motor 1": ("Outrunner", "2207", (15, 150)), "Motor 2": ("Outrunner", "2207", (75, 150)),
        "Motor 3": ("Outrunner", "2207", (75, 180)), "Motor 4": ("Outrunner", "2207", (15, 180)),
    }, [
        ("Battery.power", "Battery socket.outside", "BAT", "power"),
        ("Battery socket.inside", "ESC.battery", "PWR", "power"),
        ("Motor 1.phases", "ESC.motor 1", "M1", "phases"), ("Motor 2.phases", "ESC.motor 2", "M2", "phases"),
        ("Motor 3.phases", "ESC.motor 3", "M3", "phases"), ("Motor 4.phases", "ESC.motor 4", "M4", "phases"),
        ("ESC.signal", "Flight controller.esc", "ESC", "ribbon8"),
        ("Flight controller.receiver", "Receiver.serial", "RX", "ribbon4"),
        ("Flight controller.video:0,1,2,3", "Video transmitter.signal:0,1,2,3", "VTX", "ribbon4"),
        ("Camera.video:0,1", "Flight controller.camera:0,1", "CAM", "ribbon2"),
        ("Camera.video:2", "Video transmitter.signal:5", "VID", "ribbon1"),
    ], types=WIRES, rules=[("Connectors", "Wire end", "Wire end 3-pin", True, "soldered together and sleeved")])

    # 2. The frame: the bottom plate at the origin, and on it the arms, the top plate, the skids. (`at` says where a part
    # goes, `on` what it is mated onto there: the faces it lies on, the holes it is in line with.)
    on = lambda *what: [touching(*what)]
    held = lambda what: [touching(what, joint="Fastened")]
    a.add_part(P["bottom_plate"], id="bottom_plate", at=(0, 0, 0))
    a.add_part(P["arm"], id="arm", at=(0, 0, PLATE), euler=(0, 0, 45), mates=on("bottom_plate"))
    a.op("PatternPart", "arms", of="arm", count=4, step=about((0, 0), 90, (0, 0), (0, 0, 45)))
    a.add_part(P["top_plate"], id="top_plate", at=(0, 0, UNDER_DECK), mates=on("arm", "arms"))
    a.add_part(P["skid"], id="skid", at=(0, 0, 0), mates=on("bottom_plate"))
    a.op("MirrorPart", "skids", of="skid", plane=made.axis("Y"))

    # 3. The components on it: the battery under the middle, a motor on each arm. (The stack comes with its dampers.)
    a.harness_part("Battery", id="battery", at=(0, 0, -36.2), euler=(0, 0, 180), mates=on("bottom_plate"))
    a.add_part(P["strap"], id="strap", at=(0, 0, 0), stretch=True, approach=(0, 0, -1), mates=on("bottom_plate"))
    a.harness_part("Battery socket", id="xt60", at=(XT60_X, 0, SOCKET_Z), euler=(-90, 0, 90), mates=on("bottom_plate"))
    a.harness_part("Receiver", id="receiver", at=(RECEIVER_X, 0, DECK), euler=(0, 0, 90), mates=on("top_plate"))
    a.harness_part("Video transmitter", id="vtx", at=(VTX_X, 0, PLATE + 3), euler=(0, 0, -90), mates=on("bottom_plate"))
    for k, (name, (x, y, turn)) in enumerate(MOTORS.items()):
        a.harness_part(name, id=f"motor{k + 1}", at=(x, y, UNDER_DECK), euler=(0, 0, turn), mates=on("arm", "arms"))
    # The camera between its cheeks: on the axis of its screws, clear of the cheek, and looking up.
    of_plate = lambda face, snap: anchor(topo(face), snap, instance="top_plate")
    cheek_face = P["top_plate"].faces(normal="-Y", at=9.6, near=(CAMERA_X, 9.6, 16))[0]
    a.harness_part("Camera", id="camera", at=(43, 0, 28.7), euler=(90 - TILT, 0, 90), mates=[
        mate(of_plate(P["top_plate"].faces(of="camera_hole", surface="cylinder")[0], "FaceAxis"),
             anchor(topo("camera/right side/side/e7"), "FaceAxis"), "Concentric"),
        mate(of_plate(cheek_face, "FaceCentre"), anchor(topo("camera/right side/end"), "FaceCentre"), "Distance",
             value=0.1, flip_with=True),
        mate(of_plate(P["top_plate"].faces(normal="+Z", at=PLATE)[0], "FaceCentre"), anchor(topo("camera/side/e1"), "FaceCentre"),
             "Angle", value=TILT)])

    # 4. The fasteners. Each stands on the rim of its hole.
    # (The centre of the rim, on the face it is in: as a click on it says it.)
    def on_face(part, edge, normal, at, near):
        face = P[part].faces(normal=normal, at=at, near=near)[0]
        return anchor(topo(face), {"FaceEdge": {"at": "Centre", "edge": edge}}, instance=part)

    def cheek(side):         # the camera's screw hole in the cheek on that side
        y = side * 12.6
        hole = lambda e: not e["straight"] and abs(e["middle"][1] - y) < .01 and math.hypot(e["middle"][0] - CAMERA_X, e["middle"][2] - 16) < 1.3
        return on_face("top_plate", P["top_plate"].edges(where=hole)[0], "Y" if side > 0 else "-Y", y, (CAMERA_X, y, 16))

    def rim(part, at, z, r=1.7):
        near = lambda e: not e["straight"] and abs(math.hypot(e["middle"][0] - at[0], e["middle"][1] - at[1]) - r) < 0.02
        return on_face(part, P[part].edges(on=("Z", z), where=near)[0], "Z", z, (*at, z))

    def hardware(id, kind, size, length, onto, **how):
        if isinstance(kind, Part):
            # (Held by the rim under its head, as it is clicked.)
            under = kind.edges(on=("Z", 0), where=lambda e: not e["straight"])[0]
            a.add_part(kind, id=id, mates=[mate(onto, anchor(topo(kind.faces(normal="Z", at=0, near=(0, 0, 0))[0]), {"FaceEdge": {"at": "Centre", "edge": under}}), "Fastened", **how)])
        else:
            a.standard_part(kind, size, length, id=id, mates=[mate(onto, seat(), "Fastened", **how)])

    def four(id, of, centre, at, euler=(0, 0, 0)):
        a.op("PatternPart", id, of=of, count=4, step=about(centre, 90, at, euler))

    r2 = math.sqrt(0.5)
    corner, over = (STACK, STACK), (180, 0, 0)
    hardware("stack_screw", "SocketScrew", "M3", 25, rim("top_plate", corner, 0))
    four("stack_screws", "stack_screw", (0, 0), corner, over)
    top = rim("top_plate", corner, PLATE)
    for id, kind, size, up in (("damper", "Fitting", "Vibration damper M3", 0.0), ("upper_damper", "Fitting", "Vibration damper M3", 9.6),
                               ("stack_nut", "HexNut", "M3", 19.2)):
        hardware(id, kind, size, None, top, offset=(0, 0, up))
        four(id + "s", id, (0, 0), corner)
        if id == "damper":
            a.harness_part("ESC", id="esc", at=(0, 0, ESC_Z), euler=(0, 0, -90), mates=on("damper", "dampers"))
        elif id == "upper_damper":
            a.harness_part("Flight controller", id="fc", at=(0, 0, FC_Z), euler=(0, 0, 180), mates=on("upper_damper", "upper_dampers"))
    socket = lambda x: on_face("bottom_plate", P["bottom_plate"].edges(on=("X", x), where=lambda e: not e["straight"] and math.hypot(e["middle"][1] - 10, e["middle"][2] - SOCKET_Z) < 1.5)[0], "X", x, (x, 10, SOCKET_Z))
    hardware("xt60_screw", "SocketScrew", "M2.5", 10, socket(XT60_X), offset=(0, 0, 2.5))
    a.op("MirrorPart", "xt60_screws", of="xt60_screw", plane=axis("Y"))
    hardware("xt60_nut", "HexNut", "M2.5", None, socket(XT60_X + 3))
    a.op("MirrorPart", "xt60_nuts", of="xt60_nut", plane=axis("Y"))
    corner = (VTX_X + 10, 10)
    hardware("vtx_screw", P["m2_screw"], None, None, rim("bottom_plate", corner, PLATE + 3, 1.0), flip_onto=True, offset=(0, 0, 1.2))
    four("vtx_screws", "vtx_screw", (VTX_X, 0), corner)
    hardware("camera_screw", P["m2_screw"], None, None, cheek(1), flip_onto=True)
    hardware("camera_screws", P["m2_screw"], None, None, cheek(-1), flip_onto=True)
    # The arms' bolts and the canopy's, by the holes there are: the screw and the nut of each.
    # The arms' bolts: one arm's two, each a screw and a nut, and three times more about the middle.
    inner, outer = (BOLTS[0] * r2, BOLTS[0] * r2), (BOLTS[1] * r2, BOLTS[1] * r2)
    wall = lambda part, at: placed(part, topo(P[part].faces(surface="cylinder", where=lambda f: abs(math.hypot(f["middle"][0] - at[0], f["middle"][1] - at[1])) < 1.8)[0]))
    stack = [placed(n, topo(b)) for n, b in (("skid", "frame"), ("bottom_plate", "plate"), ("arm", "arm"), ("top_plate", "plate"))]
    a.op("Fasten", "arm_bolts", holes=[wall("top_plate", inner), wall("top_plate", outer)], size="M3", length=25, through=stack)
    for k, at in enumerate((inner, outer)):
        four(f"arm_bolts_{2 * k + 1}", f"arm_bolts/{k + 1}/screw", (0, 0), at, (0, 0, 90))
        four(f"arm_bolts_{2 * k + 2}", f"arm_bolts/{k + 1}/nut", (0, 0), at, (180, 0, -90))
    # (The canopy only now: under it the arms' bolts could not be clicked.)
    a.add_part(P["canopy"], id="canopy", at=(0, 0, DECK), mates=on("top_plate"), approach=[(4.5, 0, 60), (4.5, 0, 4.5)])
    a.op("Fasten", "canopy_screws", holes=[wall("canopy", (0, EAR_Y)), wall("canopy", (0, -EAR_Y))], size="M3", length=10,
         through=[placed("canopy", topo("body")), placed("top_plate", topo("plate"))])
    first = ((REACH + 8) * r2, (REACH + 8) * r2)
    hardware("motor_screw", "SocketScrew", "M3", 8, rim("arm", (REACH + 8, 0), PAD + SUNK))
    four("motor_screws", "motor_screw", (AT, AT), first, (180, 0, 45))
    for k in range(4):                           # each of the four, at the other three motors
        turn = math.radians(45 + 90 * k)
        at = (AT + 8 * math.cos(turn), AT + 8 * math.sin(turn))
        four(f"motor_screw_{k + 1}", f"motor_screws/{k + 1}" if k else "motor_screw", (0, 0), at, (180, 0, 45 + 90 * k))
    a.add_part(P["prop_spacer"], id="propeller_spacer", at=(AT, AT, PROP_Z - SPACER), mates=held("motor4"))
    four("propeller_spacers", "propeller_spacer", (0, 0), (AT, AT))
    # What turns, on the motors' shafts: two propellers to the left, seen from above, and two to the right (R), each with
    # its nut.
    for k, size, (x, y) in ((2, "5x4.3x3", (AT, -AT)), (3, "5x4.3x3", (-AT, AT)), (1, "5x4.3x3 R", (-AT, -AT)), (4, "5x4.3x3 R", (AT, AT))):
        a.standard_part("Propeller", size, id=f"propeller{k}", at=(x, y, PROP_Z), euler=(0, 0, {2: 20, 3: 200, 1: 160, 4: -20}[k]),
                        mates=[touching("propeller_spacers" if k != 4 else "propeller_spacer", joint="Revolute")])
        a.standard_part("HexNut", "M5", id=f"propeller{k}_nut", at=(x, y, PROP_Z + 6.5), mates=held(f"propeller{k}"))
    # 5. The wires: from port to port, held where the points say.
    if "--bare" not in argv:
        wires(a)
    a.instructions(title="RC DRONE 5 INCH: ASSEMBLY", per_page=4, order=BUILD_ORDER, notes=NOTES)
    if "--only" in argv:         # (as it is said, not built)
        return a, None
    a.drawing(views=[view("top", "Top", (135, 285)), view("front", "Right", (135, 110)), view("iso", "IsometricFrontLeft", (305, 300))],
              scale=(1, 2), format="A2", id="drawing", parts_list=True, dimensions=False)
    rep = a.build(OUT, render=True, pictures=True, picture=os.path.join(HERE, "render.png"), size=(1600, 1100), seconds=20.0)
    rep.show()
    for c in rep.cables:
        print(f"{c['label']:4} {c['kind']:24} {c['length']:5.0f} long, bent to {c['tightest']:.1f} (no tighter than {c['bend_radius']:.1f})")
    calc.main(rep.placed)
    if "--check" in argv:
        a.verify(OUT)
    if "--film" in argv:
        a.film(OUT, argv[argv.index("--film") + 1])
    return a, rep


if __name__ == "__main__":
    main(sys.argv[1:])

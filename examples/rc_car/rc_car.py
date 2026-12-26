"""A 1/12 radio-controlled car: a hot rod with its motor in the open, on two axles 210 apart, that prints in a weekend.

The harness says the electrics first: a 2S pack, a brushed speed controller with its BEC, a receiver, a steering
servo, a 370 motor. The components are placed where they balance; then come the printed parts that hold them (chassis,
drive frame, steering brace, two knuckles, tie rod, body, wing: parts.py), the wheels, bearings, gears and screws
of the library, and the wires. calc.py has the sums. The builder's order is BUILD_ORDER: the instructions follow it, not
the order in which the car was designed.

    python3 examples/rc_car/rc_car.py            # builds everything (--film film.mp4: its assembly film too)
"""
from common import *
import calc
import parts as made

materials()
P = {name: make() for name, make in made.ALL.items()}
P["front_hub"], P["front_axle"] = made.front_hub(P["knuckle"]), made.front_axle(P["tube"])
car = Part(title="RC CAR 1/12", file="rc_car.wpc")
LEFT, RIGHT, UP, DOWN = (-90, 0, 0), (90, 0, 0), (0, 0, 0), (180, 0, 0)    # which way a part's own z goes
AXLE_Z, MOTOR_Z = WHEEL_R - FLOOR_Z, DECK + 35.1


# The wires, as types of their own: the library lets a pair bend to three times the pair's width; laid flat, side by side,
# silicone wire bends over its single conductor, and three and a half of its diameters are taken here.
def flat(id, awg, across, *colours):
    n = len(colours)
    return {"id": id, "name": f"{n} × {awg} AWG silicone", "diameter": round(across * n, 2), "straight": True,
            "bend_radius": 3.5 * across, "plugs": ["", ""],
            "conductors": [{"colour": c, "mark": [255, 255, 255], "pattern": "Plain"} for c in colours]}


BLACK, RED, YELLOW, BLUE = [30, 30, 32], [200, 30, 35], [240, 200, 40], [40, 110, 200]
TYPES = [flat("battery_wire", 14, 3.5, BLACK, RED), flat("motor_wire", 18, 2.3, YELLOW, BLUE),
         flat("servo_wire", 22, 1.7, BLACK, RED, YELLOW)]


def again(of, count, x=0.0, y=0.0, way=UP):
    """More of a placed part, in a row: with its name and an s, so that they are one step of the instructions. The
    step from one to the next is said in the part's own axes, as the app has it: `way` is how the part is turned."""
    own = {UP: [x, y, 0.0], DOWN: [x, -y, 0.0], LEFT: [x, 0.0, y], RIGHT: [x, 0.0, -y]}[way]
    car.op("PatternPart", of + "s", of=of, count=count, step={"rotation": [0.0, 0.0, 0.0, 1.0], "translation": own})


# How a part is held: `at` says where it goes, `touching` what it is mated onto there. Only the chassis is put by numbers,
# at the origin: the rest sits on faces, in holes and on shafts, and what turns on the real car turns here.
def on(*what):
    """It cannot move: classic mates, the faces it lies on and the holes it is in line with."""
    return [touching(*what)]


def turns(what, **limits):
    """It turns on what it is on: a hinge."""
    return [touching(what, joint="Revolute", **limits)]


def held(what):
    """It goes with what it is on: a wheel clamped on its axle, a bearing pressed into its seat."""
    return [touching(what, joint="Fastened")]


def std(kind, size, id, at, way, length, mates, **how):
    car.standard_part(kind, size, length, id=id, at=at, euler=way, mates=mates, **how)


def screw(id, size, length, at, way, what, kind="SocketScrew", **how):
    """A screw with its head on `what`, tight."""
    std(kind, size, id, at, way, length, held(what), **how)


# --- 1. The harness: what there is, and what is wired to what.
car.harness({
    "Battery": ("LipoPack", "2S 5000 mAh hard case", (20, 30)),
    "Speed controller": ("SpeedController", "Brushed 20 A car", (130, 30)),
    "Motor": ("CanMotor", "370 brushed", (270, 30)),
    "Receiver": ("RadioModule", "Receiver 6-channel PWM", (130, 120)),
    "Steering servo": ("Servo", "17 g mini", (270, 130)),
}, [
    ("Battery.power", "Speed controller.battery", "BAT", "battery_wire"),
    ("Speed controller.motor", "Motor.motor", "MOT", "motor_wire"),
    # (All three pins said: the red one is what feeds the receiver, and through it the servo.)
    ("Speed controller.receiver:0,1,2", "Receiver.channel 2:2,1,0", "THR", "servo_wire"),
    ("Steering servo.servo", "Receiver.channel 1", "STR", "servo_wire"),
], types=TYPES, rules=[
    # The receiver has no supply of its own: the controller's BEC feeds its rail through the throttle's channel.
    ("Pins", "5V", "V+", True, "the BEC feeds the receiver's rail"),
])

# --- 2. The chassis first, at the origin; on it the printed frames, and on those the components, where they work: the pack
# low in the middle, the electronics beside it, the motor over the axle.
car.add_part(P["chassis"], id="chassis", at=(0, 0, 0))
car.add_part(P["drive_frame"], id="drive_frame", at=(REAR, 0, DECK), mates=on("chassis"))
car.add_part(P["steering_brace"], id="brace", at=(FRONT, 0, BRACE), mates=on("chassis"))
car.harness_part("Battery", id="battery", at=(0.5, 0, DECK), euler=(0, 0, 180), mates=on("chassis"))
car.harness_part("Speed controller", id="esc", at=(-25.5, 42, DECK), mates=on("chassis"))
car.harness_part("Receiver", id="receiver", at=(29.5, 41.5, DECK), mates=on("chassis"))
car.harness_part("Steering servo", id="servo", at=(FRONT - 5, 0, BRACE), euler=(0, 180, 0), mates=on("brace"))
car.harness_part("Motor", id="motor", at=(REAR, 1.5, MOTOR_Z), euler=LEFT, mates=on("drive_frame"))
car.add_part(P["wing"], id="wing", at=(REAR - 30, 0, DECK + 76), mates=on("drive_frame"))
car.add_part(P["strap"], id="strap", at=(0, 0, 0), stretch=True, mates=on("chassis"))

# --- 3. The steering: the hubs turn about their kingpins, the horn on the servo, and the tie rod takes the horn's screw,
# in its slot, to both knuckles' arms.
LOCK = 24
car.add_part(P["front_hub"], id="left_hub", at=(FRONT, KINGPIN_Y, AXLE_Z), mates=turns("chassis", angle=(-LOCK, LOCK)))
car.add_part(P["front_hub"], id="right_hub", at=(FRONT, -KINGPIN_Y, AXLE_Z), euler=DOWN, mates=turns("chassis"))
std("Linkage", "Servo horn 25T one arm", "horn", (FRONT - 5, 0, 24.6), (0, 180, 0), None, turns("servo"))
car.add_part(P["tie_rod"], id="tie_rod", at=(FRONT - 21, 0, 13.5), mates=[
    touching("left_hub", free=1), touching("right_hub", only=["Concentric"], free=1),
    mate(anchor(topo("horn/side/e10"), "FaceAxis", instance="horn"), anchor(topo("servo_slot/side/e13"), "FaceCentre"), "Distance", value=1.6)])

# --- 4. What drives: the pinion on the motor, the gear and its tubes on the rear axle in its two bearings, the wheels.
std("Drivetrain", "Pinion module 0.5 12T 2 mm bore", "pinion", (REAR, 5.9, MOTOR_Z), (-90, 15, 0), None, turns("motor"),
    approach=[(0, -60, 14), (0, 0, 14)])
std("Bearing", "608", "rear_bearing", (REAR, 52.8, AXLE_Z), LEFT, None, held("drive_frame"))
again("rear_bearing", 2, y=-112.6, way=LEFT)
car.add_part(P["axle"], id="axle", at=(REAR, 0, AXLE_Z), mates=turns("rear_bearing"))
std("Drivetrain", "Spur module 0.5 60T 5 mm bore", "spur", (REAR, 6, AXLE_Z), LEFT, None, held("axle"))
car.add_part(P["tube"], id="right_tube", at=(REAR, -16, AXLE_Z), mates=held("spur"))
again("right_tube", 3, y=-TUBE)
car.add_part(P["tube"], id="left_tube", at=(REAR, 16, AXLE_Z), mates=held("spur"))
again("left_tube", 2, y=TUBE)
HEX, WHEEL = "Wheel hex 12 mm, 5 mm axle", "65 mm car 1/10 touring, 12 mm hex"
std("Drivetrain", HEX, "hex", (REAR, HEX_Y, AXLE_Z), LEFT, None, held("left_tubes"))
again("hex", 2, y=-125, way=LEFT)
for side, k, way, of in (("left", 1, LEFT, "hex"), ("right", -1, RIGHT, "hexs")):
    std("Wheel", WHEEL, f"{side}_wheel", (REAR, k * 54.08, AXLE_Z), way, None, held(of))
    std("HexNut", "M5", f"{side}_nut", (REAR, k * 69.16, AXLE_Z), way, None, held(f"{side}_wheel"))
# (The spur has five times the pinion's teeth.)
car.op("Mechanism", "gears", kind={"Gear": {"ratio": -5.0}}, a="axle", b="pinion")
for side, k, way in (("left", 1, LEFT), ("right", -1, RIGHT)):
    y = k * KINGPIN_Y
    car.add_part(P["front_axle"], id=f"{side}_axle", at=(FRONT, y - k * 12, AXLE_Z), euler=UP if k > 0 else DOWN,
                 mates=turns(f"{side}_hub"))
    std("Drivetrain", HEX, f"{side}_front_hex", (FRONT, y + k * 11, AXLE_Z), way, None, held(f"{side}_axle"))
    std("Wheel", WHEEL, f"{side}_front_wheel", (FRONT, y + k * 5.08, AXLE_Z), way, None, held(f"{side}_front_hex"))
    std("HexNut", "M5", f"{side}_front_nut", (FRONT, y + k * 20.16, AXLE_Z), way, None, held(f"{side}_front_wheel"))

# --- 5. The screws.
screw("motor_screw", "M2.5", 6, (REAR - 8.5, 5.5, MOTOR_Z), LEFT, "drive_frame", approach=[(0, -60, 9), (0, 0, 9)])
again("motor_screw", 2, x=17, way=LEFT)
screw("servo_screw", "M3", 6, (FRONT - 14.75, 0, BRACE - 2), DOWN, "servo")
again("servo_screw", 2, x=34.5, way=DOWN)
screw("frame_screw", "M3", 12, (-72, 46, 0), DOWN, "chassis")
again("frame_screw", 2, y=-92, way=DOWN)
screw("post_screw", "M3", 12, (-60, 47, 0), DOWN, "chassis")
again("post_screw", 2, y=-94, way=DOWN)
screw("brace_screw", "M3", 12, (125, 18, BRACE + 5), UP, "brace")
again("brace_screw", 2, y=-36)
screw("brace_rear_screw", "M3", 12, (68, 30, BRACE + 5), UP, "brace")
again("brace_rear_screw", 2, y=-60)
screw("lower_kingpin", "M3", 12, (FRONT, KINGPIN_Y, 0), DOWN, "chassis", kind="CountersunkScrew")
again("lower_kingpin", 2, y=-98, way=DOWN)
screw("upper_kingpin", "M3", 12, (FRONT, KINGPIN_Y, BRACE + 5), UP, "brace", kind="CountersunkScrew")
again("upper_kingpin", 2, y=-98)
screw("rod_screw", "M3", 10, (84, 44, 13.5), DOWN, "tie_rod")
again("rod_screw", 2, y=-88, way=DOWN)
screw("horn_screw", "M3", 10, (84, 0, 13.5), DOWN, "horn")
screw("wing_screw", "M3", 12, (REAR - 30, 49, DECK + 79.5), UP, "wing")
again("wing_screw", 2, y=-98)

# --- 6. The body, last on and first off: four screws, and the pack is free.
car.add_part(P["body"], id="body", at=(0, 0, 4.1), mates=on("drive_frame", "brace"))
screw("hood_screw", "M3", 8, (78, 14, 54.5), UP, "body")
again("hood_screw", 2, y=-28)
screw("deck_screw", "M3", 8, (-60, 47, 40.1), UP, "body")
again("deck_screw", 2, y=-94)


# --- 7. The wires: over the controller, along the floor behind the pack, never across it, so that it comes out.
car.harness_wire("BAT", route=True)
car.harness_wire("MOT", route=True)
car.harness_wire("THR", route=True)
car.harness_wire("STR", route=True)

# The order in which it is built.
BUILD_ORDER = [
    # The rear on the bench: bearings, the gear and its tubes on the axle, then the motor from above.
    "drive_frame", "rear_bearing", "rear_bearings", "spur", "left_tube", "left_tubes", "right_tube", "right_tubes", "axle",
    "motor", "motor_screw", "motor_screws", "pinion", "wing", "wing_screw", "wing_screws",
    # The front: the servo in its brace, the tie rod on its horn, the chassis under them. The hubs go in from the
    # sides, over their axles, and the wheels last: they reach round the chassis's lugs.
    "servo", "brace", "servo_screw", "servo_screws", "horn", "tie_rod", "horn_screw",
    "chassis", "brace_screw", "brace_screws", "brace_rear_screw", "brace_rear_screws", "left_axle", "left_hub", "right_axle", "right_hub",
    "lower_kingpin", "lower_kingpins", "upper_kingpin", "upper_kingpins", "rod_screw", "rod_screws",
    "left_front_hex", "left_front_wheel", "left_front_nut", "right_front_hex", "right_front_wheel", "right_front_nut",
    # The rear to the chassis, and its wheels.
    "frame_screw", "frame_screws", "post_screw", "post_screws",
    "hex", "hexs", "left_wheel", "left_nut", "right_wheel", "right_nut",
    # The electrics, and the body.
    "esc", "MOT", "receiver", "THR", "STR", "battery", "strap", "BAT", "body", "hood_screw", "hood_screws", "deck_screw", "deck_screws",
]
car.instructions("RC CAR 1/12", per_page=4, order=BUILD_ORDER)

if __name__ == "__main__":
    out = os.path.join(HERE, "rc_car.wpc")
    r = car.build(out, render=True, pictures=True, picture=os.path.join(HERE, "render.png"), size=(1600, 1100), seconds=20.0)
    r.show()
    for q in car.overlaps(out):
        print("overlap", q)
    # (Wires are not among what `overlaps` compares: whether they stay inside the body's sides, from its outlines.)
    side = lambda x, z: 56.4 if -66 < x < 48 and z < 38.5 else 42.4 if -12 < x < 22 and z < 45.5 else 34.4
    for wire in r.cables:
        over = max((abs(y) + wire["diameter"] / 2 - side(x, z) for x, y, z in wire["line"] if x > -66), default=0.0)
        print(f"wire {wire['label']}: {wire['length']:.0f} long,", f"{over:.1f} into the body" if over > 0 else "inside the body")

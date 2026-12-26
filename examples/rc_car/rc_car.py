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
P["front_hub"] = made.front_hub(P["knuckle"], P["tube"])
car = Part(title="RC CAR 1/12", file="rc_car.wpc")
LEFT, RIGHT, UP, DOWN = (-90, 0, 0), (90, 0, 0), (0, 0, 0), (180, 0, 0)    # which way a part's own z goes
AXLE_Z, MOTOR_Z = WHEEL_R, DECK + 35.1


# The wires, as types of their own: the library lets a pair bend to three times the pair's width; laid flat, side by side,
# silicone wire bends over its single conductor, and three and a half of its diameters are taken here.
def flat(id, awg, across, *colours):
    n = len(colours)
    return {"id": id, "name": f"{n} × {awg} AWG silicone", "diameter": round(across * (2.0 if n == 2 else 2.155), 2),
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


def std(kind, size, id, at, way=UP, length=None, **how):
    car.standard_part(kind, size, length, id=id, at=at, euler=way, **how)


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

# --- 2. The components, where they work: the pack low in the middle, the electronics beside it, the motor over the axle.
car.harness_part("Battery", id="battery", at=(0.5, 0, DECK), euler=(0, 0, 180))
car.harness_part("Speed controller", id="esc", at=(-27.5, 42, DECK))
car.harness_part("Receiver", id="receiver", at=(22, 41.5, DECK))
car.harness_part("Steering servo", id="servo", at=(FRONT - 5, 0, BRACE), euler=(0, 180, 0))
car.harness_part("Motor", id="motor", at=(REAR, 1.5, MOTOR_Z), euler=LEFT)

# --- 3. The printed parts round them.
car.add_part(P["chassis"], id="chassis", at=(0, 0, FLOOR))
car.add_part(P["drive_frame"], id="drive_frame", at=(REAR, 0, DECK))
car.add_part(P["steering_brace"], id="brace", at=(FRONT, 0, BRACE))
car.add_part(P["front_hub"], id="left_hub", at=(FRONT, KINGPIN_Y, AXLE_Z))
car.add_part(P["front_hub"], id="right_hub", at=(FRONT, -KINGPIN_Y, AXLE_Z), euler=DOWN)
car.add_part(P["tie_rod"], id="tie_rod", at=(FRONT - 21, 0, 25.5))
car.add_part(P["wing"], id="wing", at=(REAR - 30, 0, DECK + 76))
car.add_part(P["strap"], id="strap", at=(0, 0, FLOOR), stretch=True)

# --- 4. What turns: the gears, the rear axle and its tubes, bearings, hexagons, wheels; the servo's horn.
std("Drivetrain", "Pinion module 0.5 12T 2 mm bore", "pinion", (REAR, 5.9, MOTOR_Z), (-90, 15, 0), approach=[(0, -60, 14), (0, 0, 14)])
std("Drivetrain", "Spur module 0.5 60T 5 mm bore", "spur", (REAR, 6, AXLE_Z), LEFT)
std("Bearing", "608", "rear_bearing", (REAR, 52.8, AXLE_Z), LEFT)
again("rear_bearing", 2, y=-112.6, way=LEFT)
car.add_part(P["tube"], id="right_tube", at=(REAR, -60, AXLE_Z))
again("right_tube", 3, y=TUBE)
car.add_part(P["tube"], id="left_tube", at=(REAR, 16, AXLE_Z))
again("left_tube", 2, y=TUBE)
car.add_part(P["axle"], id="axle", at=(REAR, 0, AXLE_Z))
std("Drivetrain", "Wheel hex 12 mm, 5 mm axle", "hex", (REAR, HEX_Y, AXLE_Z), LEFT)
again("hex", 2, y=-125, way=LEFT)
for side, k, way in (("left", 1, LEFT), ("right", -1, RIGHT)):
    std("Wheel", "65 mm car 1/10 touring, 12 mm hex", f"{side}_wheel", (REAR, k * 54.08, AXLE_Z), way)
    std("HexNut", "M5", f"{side}_nut", (REAR, k * 69.16, AXLE_Z), way)
std("Linkage", "Servo horn 25T one arm", "horn", (FRONT - 5, 0, 36.6), (0, 180, 0))

# --- 5. The screws.
std("SocketScrew", "M2.5", "motor_screw", (REAR - 8.5, 5.5, MOTOR_Z), LEFT, 6, approach=[(0, -60, 9), (0, 0, 9)])
again("motor_screw", 2, x=17, way=LEFT)
std("SocketScrew", "M3", "servo_screw", (FRONT - 14.75, 0, BRACE - 2), DOWN, 6)
again("servo_screw", 2, x=34.5, way=DOWN)
std("SocketScrew", "M3", "frame_screw", (-72, 46, FLOOR), DOWN, 12)
again("frame_screw", 2, y=-92, way=DOWN)
std("SocketScrew", "M3", "post_screw", (-60, 47, FLOOR), DOWN, 12)
again("post_screw", 2, y=-94, way=DOWN)
std("SocketScrew", "M3", "brace_screw", (125, 18, BRACE + 5), UP, 12)
again("brace_screw", 2, y=-36)
std("SocketScrew", "M3", "brace_rear_screw", (68, 30, BRACE + 5), UP, 12)
again("brace_rear_screw", 2, y=-60)
std("CountersunkScrew", "M3", "lower_kingpin", (FRONT, KINGPIN_Y, FLOOR), DOWN, 12)
again("lower_kingpin", 2, y=-98, way=DOWN)
std("CountersunkScrew", "M3", "upper_kingpin", (FRONT, KINGPIN_Y, BRACE + 5), UP, 12)
again("upper_kingpin", 2, y=-98)
std("SocketScrew", "M3", "rod_screw", (84, 44, 25.5), DOWN, 10)
again("rod_screw", 2, y=-88, way=DOWN)
std("SocketScrew", "M3", "horn_screw", (84, 0, 25.5), DOWN, 10)
std("SocketScrew", "M3", "wing_screw", (REAR - 30, 49, DECK + 79.5), UP, 12)
again("wing_screw", 2, y=-98)

# --- 6. The body, last on and first off: four screws, and the pack is free.
car.add_part(P["body"], id="body", at=(0, 0, 16.1))
std("SocketScrew", "M3", "hood_screw", (78, 14, 66.5), UP, 8)
again("hood_screw", 2, y=-28)
std("SocketScrew", "M3", "deck_screw", (-60, 47, 52.1), UP, 8)
again("deck_screw", 2, y=-94)



# --- 7. The wires: over the controller, along the floor behind the pack, never across it, so that it comes out.
on = lambda part, face, *at: on_surface(part, face, at)
ESC_TOP = "esc/fins/end"
car.harness_wire("BAT")
car.harness_wire("MOT", via=[on("esc", ESC_TOP, -12.25, -9, 17)])
car.harness_wire("THR", via=[on("esc", ESC_TOP, 2.45, 6, 17)])
car.harness_wire("STR", via=[on("brace", "plate/end", -20, 24, 5), on("battery", "battery/side/e3", -45, -20, 25.1)])   # (low along the pack: inside the body)

# The order in which it is built.
BUILD_ORDER = [
    # The rear on the bench: bearings, the gear and its tubes on the axle, then the motor from above.
    "drive_frame", "rear_bearing", "rear_bearings", "spur", "left_tube", "left_tubes", "right_tube", "right_tubes", "axle",
    "motor", "motor_screw", "motor_screws", "pinion", "wing", "wing_screw", "wing_screws",
    # The front: the servo in its brace, the tie rod on its horn, the chassis under them. The hubs go in from the
    # sides, wheels and all: the wheels reach round the chassis's lugs, so they cannot come from above.
    "servo", "brace", "servo_screw", "servo_screws", "horn", "tie_rod", "horn_screw",
    "chassis", "brace_screw", "brace_screws", "brace_rear_screw", "brace_rear_screws", "left_hub", "right_hub",
    "lower_kingpin", "lower_kingpins", "upper_kingpin", "upper_kingpins", "rod_screw", "rod_screws",
    # The rear to the chassis, and its wheels.
    "frame_screw", "frame_screws", "post_screw", "post_screws",
    "hex", "hexs", "left_wheel", "left_nut", "right_wheel", "right_nut",
    # The electrics, and the body.
    "esc", "receiver", "battery", "strap", "body", "hood_screw", "hood_screws", "deck_screw", "deck_screws",
]
car.instructions("RC CAR 1/12", per_page=4, order=BUILD_ORDER)

if __name__ == "__main__":
    out = os.path.join(HERE, "rc_car.wpc")
    r = car.build(out, render=True, pictures=True, picture=os.path.join(HERE, "render.png"), size=(1600, 1100), seconds=20.0)
    r.show()
    for q in car.overlaps(out):
        print("overlap", q)
    # (Wires are not among what `overlaps` compares: whether they stay inside the body's sides, from its outlines.)
    side = lambda x, z: 56.4 if -66 < x < 48 and z < 50.5 else 42.4 if -12 < x < 22 and z < 57.5 else 34.4
    for wire in r.cables:
        over = max((abs(y) + wire["diameter"] / 2 - side(x, z) for x, y, z in wire["line"] if x > -66), default=0.0)
        print(f"wire {wire['label']}: {wire['length']:.0f} long,", f"{over:.1f} into the body" if over > 0 else "inside the body")

"""A 1/16 radio-controlled excavator: a tracked undercarriage with a motor in each side wall, a turret
that slews on a printed ring through the library's one gear ratio, and an arm in three prints worked
by three servos through links and a pushrod, in the pose of the picture.

The harness says the electrics first (a 2S pack as counterweight, three brushed controllers, a
receiver, three servos, three motors); the components stand where they balance, and the printed parts
are made round them. calc.py has the sums: the tracks' pull and speed, the slew's turn, the arm's
linkage over each joint's swing, and the balance. The builder's order is BUILD_ORDER: the
instructions follow it, not the order in which the excavator was designed.

    python3 examples/rc_excavator/rc_excavator.py     # builds everything, with its picture
"""
import math
import os
import sys

from common import *
import calc
import parts as made

materials()
P = {name: make() for name, make in made.PARTS.items()}
BOOM_LINK = made.link(round(math.dist(calc.BOOM_SERVO, calc.PIVOT), 4), "boom_link")
BUCKET_LINK = made.link(round(math.dist(calc.BUCKET_SERVO, (calc.STICK_L, 0.0)), 4), "bucket_link")
built = {}
for name, part in list(P.items()) + [("boom_link", BOOM_LINK), ("bucket_link", BUCKET_LINK)]:
    rep = part.build(os.path.join(HERE, part.file))
    built[name] = rep
    if rep.errors or rep.raw.get("lint"):
        rep.show()

# The pose of the picture: the boom up, the stick curled under it, the bucket closed.
THETA, PSI, KAPPA = 35.0, -55.0, 25.0
q_b, q_s, q_k = calc.boom(THETA), calc.stick(PSI), calc.bucket(KAPPA)
dig = Part(title="RC EXCAVATOR 1/16", file="rc_excavator.wpc")


def up(angle, p):
    """A point of a part placed `angle` degrees up about y."""
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    return (c * p[0] - s * p[2], p[1], s * p[0] + c * p[2])


BOOM_AT = (calc.PIVOT[0], 0.0, calc.PIVOT[1] + TURRET_Z)
STICK_AT = tuple(a + b for a, b in zip(BOOM_AT, up(THETA, (calc.BOOM_L, 0.0, 0.0))))
BUCKET_AT = tuple(a + b for a, b in zip(STICK_AT, up(THETA + PSI, (calc.STICK_L, 0.0, 0.0))))


def of_boom(p):
    return tuple(a + b for a, b in zip(BOOM_AT, up(THETA, p)))


def of_stick(p):
    return tuple(a + b for a, b in zip(STICK_AT, up(THETA + PSI, p)))


def of_bucket(p):
    return tuple(a + b for a, b in zip(BUCKET_AT, up(THETA + PSI + KAPPA, p)))


def flat(angle):
    """How a flat part lies in the plane of x and z, its own x `angle` degrees up: its thickness
    lies along y, the pins' way."""
    return (90.0, -angle, 0.0)


def turn(euler):
    """The rows of the turn `euler` (degrees about x, y, z in turn)."""
    a, b, c = map(math.radians, euler)
    x = ((1, 0, 0), (0, math.cos(a), -math.sin(a)), (0, math.sin(a), math.cos(a)))
    y = ((math.cos(b), 0, math.sin(b)), (0, 1, 0), (-math.sin(b), 0, math.cos(b)))
    z = ((math.cos(c), -math.sin(c), 0), (math.sin(c), math.cos(c), 0), (0, 0, 1))
    by = lambda m, n: tuple(tuple(sum(m[i][k] * n[k][j] for k in range(3)) for j in range(3)) for i in range(3))
    return by(z, by(y, x))


EULER = {}


def row(id_, of, step, count=2):
    """`of` again `step` further along the machine's axes, and so on: one step of the instructions.
    (The step is said in the part's own axes, as the app has it.)"""
    r = turn(EULER[of])
    own = [round(sum(r[i][j] * step[i] for i in range(3)), 6) for j in range(3)]
    dig.op("PatternPart", id_, of=of, count=count,
           step={"rotation": [0, 0, 0, 1], "translation": own})


# How a part is held: `at` says where it goes, `touching` what it is mated onto there.
on = lambda *what, **more: [touching(*what, **more)]
held = lambda what: [touching(what, joint="Fastened")]
turns = lambda what, **limits: [touching(what, joint="Revolute", **limits)]


# --- 1. The harness: what there is, and what is wired to what. ------------------------------------
BLACK, RED, YELLOW, BLUE = [30, 30, 32], [200, 30, 35], [240, 200, 40], [40, 110, 200]


def flat_wire(id_, awg, across, *colours):
    n = len(colours)
    return {"id": id_, "name": f"{n} × {awg} AWG silicone", "diameter": round(across * n, 2), "straight": True,
            "bend_radius": 3.5 * across, "plugs": ["", ""],
            "conductors": [{"colour": c, "mark": [255, 255, 255], "pattern": "Plain"} for c in colours]}


TYPES = [flat_wire("battery_wire", 10, 2.3, BLACK, RED), flat_wire("motor_wire", 12, 2.3, YELLOW, BLUE),
         flat_wire("servo_wire", 22, 1.7, BLACK, RED, YELLOW)]
dig.harness({
    "Battery": ("LipoPack", "3S 850 mAh", (20, 12)),
    "Distribution": ("Converter", "Power distribution 36x36", (90, 12)),
    "Left ESC": ("SpeedController", "Brushed 20 A car", (140, 20)),
    "Right ESC": ("SpeedController", "Brushed 20 A car", (140, 60)),
    "Slew ESC": ("SpeedController", "Brushed 20 A car", (140, 100)),
    "Left motor": ("CanMotor", "370 brushed", (260, 20)),
    "Right motor": ("CanMotor", "370 brushed", (260, 60)),
    "Slew motor": ("CanMotor", "370 brushed", (260, 100)),
    "Receiver": ("RadioModule", "Receiver 6-channel PWM", (260, 140)),
    "Boom servo": ("Servo", "Standard 40x20", (60, 140)),
    "Stick servo": ("Servo", "Low profile", (20, 140)),
    "Bucket servo": ("Servo", "17 g mini", (340, 140)),
}, [
    ("Battery.power", "Distribution.battery", "BAT", "battery_wire"),
    ("Distribution.esc 1", "Left ESC.battery", "BAT_L", "battery_wire"),
    ("Distribution.esc 2", "Right ESC.battery", "BAT_R", "battery_wire"),
    ("Distribution.esc 3", "Slew ESC.battery", "BAT_S", "battery_wire"),
    ("Left ESC.motor", "Left motor.motor", "MOT_L", "motor_wire"),
    ("Right ESC.motor", "Right motor.motor", "MOT_R", "motor_wire"),
    ("Slew ESC.motor", "Slew motor.motor", "MOT_S", "motor_wire"),
    ("Left ESC.receiver", "Receiver.channel 1", "THR_L", "servo_wire"),
    ("Right ESC.receiver", "Receiver.channel 2", "THR_R", "servo_wire"),
    ("Slew ESC.receiver", "Receiver.channel 3", "THR_S", "servo_wire"),
    ("Boom servo.servo", "Receiver.channel 4", "ARM_B", "servo_wire"),
    ("Stick servo.servo", "Receiver.channel 5", "ARM_S", "servo_wire"),
    ("Bucket servo.servo", "Receiver.channel 6", "ARM_K", "servo_wire"),
], types=TYPES, rules=[
    # Only the slew controller's BEC feeds the receiver's rail; the two track controllers' feeds
    # are cut, so the three never argue.
    ("Pins", "5V", "V+", True, "the slew ESC's BEC feeds the receiver's rail; the track ESCs' feeds are cut"),
])

# --- 2. The undercarriage at the origin, the ring on it, and the turret on the ring. ----------------
dig.add_part(P["base"], id="base", at=(0, 0, 0))
dig.add_part(P["ring"], id="ring", at=(0, 0, 0), mates=held("base"))
dig.add_part(P["turret"], id="turret", at=(0, 0, TURRET_Z), mates=turns("ring", angle=(-180, 180)))
dig.approach("turret", (0, 0, 1))
dig.approach("base", (0, 0, -1))
# The slew: the motor hung under its shelf at the mesh's angle clear of the track motors' cans,
# the pinion on its shaft, the spur on the turret's pin.
SLEW_XY = 12.8
dig.harness_part("Slew motor", id="slew_motor", at=(SLEW_XY, SLEW_XY, 35.5), euler=(0, 0, 90), mates=[])
dig.standard_part("Drivetrain", "Pinion module 0.5 12T 2 mm bore", id="slew_pinion", at=(SLEW_XY, SLEW_XY, 42),
                 euler=(0, 0, 15), mates=turns("slew_motor"))
dig.standard_part("Drivetrain", "Spur module 0.5 60T 5 mm bore", id="slew_spur", at=(0, 0, 42), mates=held("turret"))
dig.op("Mechanism", "slew", kind={"Gear": {"ratio": -5.0}}, a="turret", b="slew_pinion")
for k, side in ((1, "left"), (-1, "right")):
    # The track's motor flush on its wall, the pinion beyond the wall, the spur on the drum's axle.
    # (The right's drive is at the front, so the two motors' solder pads, each at the far end of
    # its can, do not stand facing one another across the box's middle. The drums, idlers and wheels
    # are drawn along +y and turned about z for the right; the screws' shafts point out, the nuts'
    # threads in.)
    way = (-90, 0, 0) if k > 0 else (90, 0, 0)
    away = (90, 0, 0) if k > 0 else (-90, 0, 0)
    dway = (0, 0, 0) if k > 0 else (0, 0, 180)
    drive_x, idler_x, motor_x = ((DRUM_AXLE_X, IDLER_X, MOTOR_X) if k > 0
                                 else (IDLER_X, DRUM_AXLE_X, -MOTOR_X))
    dig.harness_part(f"{side.capitalize()} motor", id=f"{side}_motor", at=(motor_x, k * 31, DRUM_Z),
                     euler=way, mates=[])
    dig.standard_part("Drivetrain", "Pinion module 0.5 12T 2 mm bore", id=f"{side}_pinion",
                     at=(motor_x, k * 36.5, DRUM_Z), euler=(way[0], 15.0, 0),
                     mates=turns(f"{side}_motor"))
    dig.add_part(P["axle"], id=f"{side}_axle", at=(drive_x, k * 59.5, DRUM_Z), euler=dway, mates=turns("base"))
    dig.standard_part("Drivetrain", "Spur module 0.5 60T 5 mm bore", id=f"{side}_spur",
                     at=(drive_x, k * 38.75, DRUM_Z), euler=way, mates=held(f"{side}_axle"))
    dig.op("Mechanism", f"{side}_gears", kind={"Gear": {"ratio": -5.0}}, a=f"{side}_axle", b=f"{side}_pinion")
    dig.standard_part("HexNut", "M5", id=f"{side}_axle_nut", at=(drive_x, k * 26.0, DRUM_Z), euler=way,
                      mates=held(f"{side}_spur"))
    dig.add_part(P["drive_drum"], id=f"{side}_drum", at=(drive_x, k * 36.5, DRUM_Z), euler=dway,
                 mates=held(f"{side}_axle"))
    dig.standard_part("Washer", "M5", id=f"{side}_drum_washer", at=(drive_x, k * 87.5, DRUM_Z), euler=way,
                      mates=held(f"{side}_drum"))
    dig.standard_part("HexNut", "M5", id=f"{side}_drum_nut", at=(drive_x, k * 89, DRUM_Z), euler=way,
                      mates=held(f"{side}_drum_washer"))
    # The idler on its screw, the road wheels on theirs, and the band stretched over the lot.
    dig.standard_part("HexScrew", "M5", 50, id=f"{side}_idler_screw", at=(idler_x, k * 31, DRUM_Z), euler=away,
                      mates=held("base"))
    dig.add_part(P["idler"], id=f"{side}_idler", at=(idler_x, k * 36.5, DRUM_Z), euler=dway,
                 mates=turns(f"{side}_idler_screw"))
    dig.standard_part("Washer", "M5", id=f"{side}_idler_washer", at=(idler_x, k * 74, DRUM_Z), euler=way,
                      mates=held(f"{side}_idler"))
    dig.standard_part("HexNut", "M5", id=f"{side}_idler_nut", at=(idler_x, k * 75.5, DRUM_Z), euler=way,
                      mates=held(f"{side}_idler_washer"))
    dig.standard_part("HexScrew", "M5", 50, id=f"{side}_wheel_screw", at=(ROAD_X[0], k * 31, WHEEL_Z), euler=away,
                      mates=held("base"))
    EULER[f"{side}_wheel_screw"] = away
    row(f"{side}_wheel_screws", f"{side}_wheel_screw", (ROAD_X[1] - ROAD_X[0], 0, 0), len(ROAD_X))
    dig.add_part(P["road_wheel"], id=f"{side}_wheel", at=(ROAD_X[0], k * 52, WHEEL_Z), euler=dway,
                 mates=turns(f"{side}_wheel_screw"))
    EULER[f"{side}_wheel"] = dway
    row(f"{side}_wheels", f"{side}_wheel", (ROAD_X[1] - ROAD_X[0], 0, 0), len(ROAD_X))
    dig.standard_part("HexNut", "M5", id=f"{side}_wheel_nut", at=(ROAD_X[0], k * 74, WHEEL_Z), euler=way,
                      mates=held(f"{side}_wheel"))
    EULER[f"{side}_wheel_nut"] = way
    row(f"{side}_wheel_nuts", f"{side}_wheel_nut", (ROAD_X[1] - ROAD_X[0], 0, 0), len(ROAD_X))
    dig.add_part(P["band"], id=f"{side}_band", at=(0, k * TRACK_Y, 0), mates=[])
    # The motor's two screws, from the bay between the wall and the band.
    dig.standard_part("SocketScrew", "M2.5", 8, id=f"{side}_motor_screw", at=(motor_x + 8.5, k * 36.0, DRUM_Z),
                      euler=way, mates=held("base"))
    EULER[f"{side}_motor_screw"] = way
    row(f"{side}_motor_screws", f"{side}_motor_screw", (-17, 0, 0))
# The slew motor's screws, from above the shelf.
dig.standard_part("SocketScrew", "M2.5", 8, id="slew_motor_screw", at=(12.8, 21.3, 39.5), mates=held("base"))
EULER["slew_motor_screw"] = (0, 0, 0)
row("slew_motor_screws", "slew_motor_screw", (0, -17, 0))

# --- 3. The electrics on the turret: the pack in the back corner as the counterweight, the --------
#        distribution board beside it, the three controllers in a row behind the servo, each end
#        of the deck free for its wires' bends.
dig.harness_part("Battery", id="battery", at=(-68, -49, TURRET_Z), euler=(0, 0, 90), mates=on("turret"))
dig.add_part(P["strap"], id="strap", at=(-68, -49, TURRET_Z), stretch=True, mates=on("battery", "turret"))
EULER["strap"] = (0, 0, 0)
dig.harness_part("Distribution", id="distribution", at=(-50, 0, TURRET_Z), euler=(0, 0, 180),
                 mates=on("turret"))
for name, y in (("Left ESC", 6.0), ("Right ESC", 36.0), ("Slew ESC", 65.0)):
    dig.harness_part(name, id=name.lower().replace(" ", "_"), at=(5.0, y, TURRET_Z), mates=on("turret"))
dig.harness_part("Receiver", id="receiver", at=(-50, 46, TURRET_Z + 13), euler=(-90, 0, 0),
                 mates=on("turret"))

# --- 4. The arm: the boom between the turret's ears, the stick between the boom's, the bucket
#        between the stick's; each worked by its servo through its link, in the pose of the picture.
# Each pivot first: a screw through it held by the part that carries it, its nut on the far ear.
def pivot(what, at, ear, parent, length):
    dig.standard_part("HexScrew", "M5", length, id=f"{what}_pivot", at=(at[0], at[1] + ear, at[2]), euler=(-90, 0, 0),
                      mates=held(parent))
    dig.standard_part("HexNut", "M5", id=f"{what}_pivot_nut", at=(at[0], at[1] - ear, at[2]), euler=(90, 0, 0),
                      mates=held(f"{what}_pivot"))


pivot("boom", BOOM_AT, 18.5, "turret", 45)
dig.add_part(P["boom"], id="boom", at=BOOM_AT, euler=(0, -THETA, 0), mates=turns("boom_pivot", angle=(-45, 50)))
pivot("stick", STICK_AT, 18.0, "boom", 40)
dig.add_part(P["stick"], id="stick", at=STICK_AT, euler=(0, -(THETA + PSI), 0),
             mates=turns("stick_pivot", angle=(-115, 50)))
pivot("bucket", BUCKET_AT, 19.0, "stick", 45)
dig.add_part(P["bucket"], id="bucket", at=BUCKET_AT, euler=(0, -(THETA + PSI + KAPPA), 0),
             mates=turns("bucket_pivot", angle=(-65, 80)))
# The boom's servo and its link: the servo lies in the house, the link crosses the wall's slot.
BOOM_SERVO_Y, STICK_SERVO_Y, BUCKET_SERVO_Y = -45.0, 2.0, 10.1
HORN_UP = {"Standard 40x20": 13.0, "Low profile": 11.5, "17 g mini": 10.9}   # a servo's spline
HORN_PIN = {"Standard 40x20": 17.8, "Low profile": 17.0, "17 g mini": 16.4}  # its horn's pin hole
boom_servo_at = (calc.BOOM_SERVO[0], BOOM_SERVO_Y, calc.BOOM_SERVO[1] + TURRET_Z)
dig.harness_part("Boom servo", id="boom_servo", at=boom_servo_at, euler=(-90, 0, 0), mates=[])
boom_hole = (q_b["hole"][0], BOOM_SERVO_Y + HORN_PIN["Standard 40x20"], q_b["hole"][1] + TURRET_Z)
dig.standard_part("Linkage", "Servo horn 25T one arm", id="boom_horn",
                  at=(boom_servo_at[0], boom_servo_at[1] + HORN_UP["Standard 40x20"], boom_servo_at[2]),
                  euler=(-90, -q_b["horn"], 0), mates=turns("boom_servo"))
boom_lug = of_boom((-14.14, -17.2, -14.14))
alpha_b = math.degrees(math.atan2(boom_hole[2] - boom_lug[2], boom_hole[0] - boom_lug[0]))
dig.add_part(BOOM_LINK, id="boom_link", at=(boom_lug[0], -21.0, boom_lug[2]), euler=flat(alpha_b),
             mates=[touching("boom", free=1), touching("boom_horn", only=["Concentric"], free=1)])
dig.standard_part("SocketScrew", "M2.5", 16, id="boom_pin", at=(boom_hole[0], -32.0, boom_hole[2]), euler=(90, 0, 0),
                 mates=held("boom_horn"))
dig.standard_part("SocketScrew", "M2.5", 10, id="boom_lug_pin", at=(boom_lug[0], -25.0, boom_lug[2]), euler=(90, 0, 0),
                 mates=held("boom"))
# The stick's servo on the boom's back, its horn, and the pushrod to the stick's lug.
stick_servo_at = of_boom((calc.STICK_SERVO[0], STICK_SERVO_Y, calc.STICK_SERVO[1]))
dig.harness_part("Stick servo", id="stick_servo", at=stick_servo_at, euler=(-90, -THETA, 0), mates=[])
stick_hole = of_boom((q_s["hole"][0], STICK_SERVO_Y + HORN_PIN["Low profile"], q_s["hole"][1]))
dig.standard_part("Linkage", "Servo horn 25T one arm", id="stick_horn",
                  at=of_boom((calc.STICK_SERVO[0], STICK_SERVO_Y + HORN_UP["Low profile"], calc.STICK_SERVO[1])),
                  euler=(-90, -(q_s["horn"] + THETA), 0), mates=turns("stick_servo"))
stick_lug = of_stick((15.76, 19.0, -2.78))
along_s = math.dist(stick_hole, stick_lug)
way_s = tuple((stick_hole[i] - stick_lug[i]) / along_s for i in (0, 2))
alpha_s = math.degrees(math.atan2(way_s[1], way_s[0]))
dig.standard_part("Linkage", "Clevis M2", id="stick_clevis_aft",
                  at=(stick_lug[0] + 19 * way_s[0], 19.0, stick_lug[2] + 19 * way_s[1]),
                  euler=(90, 180 - alpha_s, 0), stretch=True, mates=on("stick", free=1))
dig.standard_part("Linkage", "Pushrod 2 mm x 100", id="stick_pushrod",
                  at=(stick_lug[0] + 19 * way_s[0], 19.0, stick_lug[2] + 19 * way_s[1]),
                  euler=(90, -alpha_s, 0), mates=on("stick_clevis_aft", free=1))
dig.standard_part("Linkage", "Clevis M2", id="stick_clevis_fore",
                  at=(stick_hole[0] - 19 * way_s[0], 19.0, stick_hole[2] - 19 * way_s[1]),
                  euler=(90, -alpha_s, 0), stretch=True,
                  mates=[touching("stick_pushrod", free=1), touching("stick_horn", only=["Concentric"], free=2)])
# The bucket's servo on the stick's back, its horn, and its link to the bucket's lug.
bucket_servo_at = of_stick((calc.BUCKET_SERVO[0], BUCKET_SERVO_Y, calc.BUCKET_SERVO[1]))
dig.harness_part("Bucket servo", id="bucket_servo", at=bucket_servo_at, euler=(-90, -(THETA + PSI), 0), mates=[])
bucket_hole = of_stick((q_k["hole"][0], BUCKET_SERVO_Y + HORN_PIN["17 g mini"], q_k["hole"][1]))
dig.standard_part("Linkage", "Servo horn 25T one arm", id="bucket_horn",
                  at=of_stick((calc.BUCKET_SERVO[0], BUCKET_SERVO_Y + HORN_UP["17 g mini"], calc.BUCKET_SERVO[1])),
                  euler=(-90, -(q_k["horn"] + THETA + PSI), 0), mates=turns("bucket_servo"))
bucket_lug = of_bucket((8.0, 21.0, 13.86))
alpha_k = math.degrees(math.atan2(bucket_hole[2] - bucket_lug[2], bucket_hole[0] - bucket_lug[0]))
dig.add_part(BUCKET_LINK, id="bucket_link", at=(bucket_lug[0], bucket_lug[1], bucket_lug[2]), euler=flat(alpha_k),
             mates=[touching("bucket", free=1), touching("bucket_horn", only=["Concentric"], free=1)])
dig.standard_part("SocketScrew", "M2.5", 16, id="bucket_pin", at=(bucket_hole[0], 28.0, bucket_hole[2]), euler=(-90, 0, 0),
                 mates=held("bucket_horn"))
dig.standard_part("SocketScrew", "M2.5", 10, id="bucket_lug_pin", at=(bucket_lug[0], 21.0, bucket_lug[2]), euler=(-90, 0, 0),
                 mates=held("bucket"))

# --- 5. The wires, plug to plug. --------------------------------------------------------------------
for wire in ("BAT", "BAT_L", "BAT_R", "BAT_S", "MOT_L", "MOT_R", "MOT_S",
             "THR_L", "THR_R", "THR_S", "ARM_B", "ARM_K", "ARM_S"):
    dig.harness_wire(wire, route=True)

# The order in which it is built.
BUILD_ORDER = [
    # The undercarriage on the bench: the motors on their walls, then the gear trains.
    "slew_motor", "slew_motor_screw", "slew_motor_screws", "slew_pinion",
    "left_motor", "left_motor_screw", "left_motor_screws", "left_pinion", "left_axle", "left_axle_nut",
    "left_spur", "left_drum", "left_drum_washer", "left_drum_nut",
    "left_idler_screw", "left_idler", "left_idler_washer", "left_idler_nut",
    "left_wheel_screw", "left_wheel_screws", "left_wheel", "left_wheels", "left_wheel_nut", "left_wheel_nuts",
    "right_motor", "right_motor_screw", "right_motor_screws", "right_pinion", "right_axle", "right_axle_nut",
    "right_spur", "right_drum", "right_drum_washer", "right_drum_nut",
    "right_idler_screw", "right_idler", "right_idler_washer", "right_idler_nut",
    "right_wheel_screw", "right_wheel_screws", "right_wheel", "right_wheels", "right_wheel_nut", "right_wheel_nuts",
    # The ring glued down, the turret set on it with its spur, and the tracks closed around.
    "ring", "turret", "slew_spur", "left_band", "right_band",
    # The electrics on the turret, and the wires down through the floor.
    "battery", "strap", "distribution", "left_esc", "right_esc", "slew_esc", "receiver",
    "BAT", "BAT_L", "BAT_R", "BAT_S", "MOT_L", "MOT_R", "THR_L", "THR_R", "MOT_S", "THR_S",
    # The arm: the boom, its servo and link, then the stick and the bucket the same way.
    "boom_pivot", "boom_pivot_nut", "boom", "boom_servo", "boom_horn", "boom_link", "boom_pin", "boom_lug_pin", "ARM_B",
    "stick_pivot", "stick_pivot_nut", "stick", "stick_servo", "stick_horn", "stick_clevis_aft",
    "stick_pushrod", "stick_clevis_fore", "ARM_S",
    "bucket_pivot", "bucket_pivot_nut", "bucket", "bucket_servo", "bucket_horn", "bucket_link",
    "bucket_pin", "bucket_lug_pin", "ARM_K",
]
dig.instructions("RC EXCAVATOR 1/16", per_page=4, order=BUILD_ORDER, notes={
    "ring": "Glued to the top plate, printed face down.",
    "left_band": "The bands go on last, warmed in hot water and stretched over their wheels.",
    "turret": "Set on the ring with the spur's set screws loose on the pin, then tightened.",
    "battery": "The pack lies in the back corner under its strap, its lead forward to the board.",
    "distribution": "The board is screwed or taped down; its four ESC pairs are soldered, one to a controller.",
    "left_esc": "The three controllers lie in a row behind the servo, their leads forward into the open.",
    "boom_servo": "Taped to the deck inside the house, its lead to the receiver beside it.",
    "stick_servo": "Taped to the boom's back; its lead follows the boom's, with a slack loop at the pivot.",
    "bucket_servo": "Taped to the stick's back, the same; its lead needs a 300 extension to reach the receiver.",
    "boom_horn": "The horns' holes are reamed 1.6 where the clevis pins pass; the links' pins thread into the lugs.",
    "boom_link": "The links and the pushrod are set with the arm mid-stroke, then the clevises' lock tubes tightened.",
})

if __name__ == "__main__":
    out = os.path.join(HERE, "rc_excavator.wpc")
    r = dig.build(out, render="--quick" not in sys.argv, pictures="--quick" not in sys.argv,
                  picture=os.path.join(HERE, "render.png"), size=(1600, 1100), seconds=20.0)
    r.show()
    for cable in r.cables:
        print(f"wire {cable['label']}: {cable['length']:.0f} long")
    for o in dig.overlaps(out):
        print("overlap", o)

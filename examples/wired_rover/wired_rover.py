"""Wired rover: a two-wheeled robot whose wiring was said first, in a harness diagram, and then carried
out in the assembly.

The harness names seven electrical components of the library and the wires between them. The assembly
places each out of the diagram (two of them are placed as ordinary standard parts and then designated),
and routes every wire from port to port: along the chassis at its own radius off it, and through the
holes it has for them. `wired_rover.wpc` opens in the app with the diagram as its first step.
"""
import math, os, sys
try:
    import workpiece
except ImportError:  # a source checkout: the package's sources
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
from workpiece import Part, on_surface, shop, through, view

HERE = os.path.dirname(os.path.abspath(__file__))
THICK = 3.0           # the plate
AXLE = -50.0          # where the wheels' axis is along the rover
MOTOR_Y = 48.0        # the motors' faces, either side
DRIVER = (23.0, 0.0)  # the middle of the motor driver
BOARD = (68.0, 0.0)   # of the controller board
SWITCH = (66.0, -38.0)
GROMMETS = [(32.0, 40.0), (32.0, -40.0)]     # where the motors' wires come up through the plate
SWITCH_HOLE = (48.0, -32.0)                  # and the switch's
CASTER_X = 72.0

# --- The chassis: a plate with a wall at its front for the distance sensor, and its holes.
chassis = Part(material="Polycarbonate", title="CHASSIS", file="chassis.wpc")
shop.rounded_box(chassis, "plate", "Z", 0.0, THICK, -95.0, 95.0, -48.0, 48.0, 8.0, combine="NewBody")
shop.block(chassis, "wall", "X", 86.0, 89.0, -24.0, 24.0, 1.0, 26.0)
holes = lambda id, at, dia: shop.holes_on(chassis, id, "Z", THICK, at, dia, THICK, through=True, plain=True)
around = lambda c, dx, dy: [(c[0] + x * dx, c[1] + y * dy) for x in (-1, 1) for y in (-1, 1)]
holes("grommet", GROMMETS + [SWITCH_HOLE], 9.0)
holes("switch_hole", [SWITCH], 6.2)
holes("driver_hole", around(DRIVER, 18.5, 18.5), 3.2)
holes("board_hole", around(BOARD, 7.4, 20.9), 1.8)
holes("caster_hole", [(CASTER_X, -19.0), (CASTER_X, 19.0)], 3.2)
holes("battery_hole", [(-56.0 - 22.75, 0.0), (-56.0 + 22.75, 0.0)], 3.2)
report = chassis.build(os.path.join(HERE, "chassis.wpc"))
top = report.faces(where=lambda f: f["flat"] and f["normal"][2] > 0.99 and f["area"] > 5000)[0]
under = report.faces(where=lambda f: f["flat"] and f["normal"][2] < -0.99 and f["area"] > 5000)[0]


def rim(at, z=THICK):
    """The round edge of the chassis about `at` on its face at `z`."""
    return report.edges(where=lambda e: not e["straight"] and abs(e["middle"][2] - z) < 1e-6
                        and abs(math.hypot(e["middle"][0] - at[0], e["middle"][1] - at[1]) - 4.5) < 0.01)[0]


# --- The harness: what there is, and what is wired to what.
rover = Part(title="WIRED ROVER")
rover.harness({
    "Battery": ("BatteryHolder", "2x 18650", (20, 20)),
    "Switch": ("Supply", "Toggle switch MTS-102", (20, 60)),
    "Motor driver": ("MotorDriver", "L298N dual H-bridge", (125, 20)),
    "Left motor": ("GearMotor", "TT yellow", (20, 110)),
    "Right motor": ("GearMotor", "TT yellow", (20, 150)),
    "Brain": ("ControllerBoard", "Arduino Nano", (240, 20)),
    "Eyes": ("SensorBoard", "Ultrasonic HC-SR04", (335, 60)),
}, [
    # (An end is component.port, with the pins by place where not all of them are meant.)
    ("Battery.power:1", "Switch.contacts:1", "BAT"),
    ("Battery.power:0", "Motor driver.power:1", "GND"),
    ("Switch.contacts:0", "Motor driver.power:0", "SW"),
    ("Left motor.motor", "Motor driver.motor a", "ML"),
    ("Right motor.motor", "Motor driver.motor b", "MR"),
    ("Motor driver.power:0,1", "Brain.analog:0,1", "VIN"),
    ("Motor driver.control:0,1,2,3,4,5", "Brain.digital:7,8,9,10,11,12", "CTRL"),
    ("Eyes.pins:0,1,2,3", "Brain.analog:3,8,9,1", "ECHO"),
])

# --- The assembly: the chassis, and what holds the components.
rover.add_part(chassis, id="chassis")
for side, y in (("left", MOTOR_Y), ("right", -MOTOR_Y)):
    # (The motor lies on its side under the plate, its shaft out, its tail to the front.)
    rover.harness_part(f"{side.capitalize()} motor", id=f"{side}_motor", at=(AXLE, y, -11.25),
                       euler=(-90 if y > 0 else 90, 180, 0))
    rover.standard_part("Wheel", "65 mm robot, TT gear motor", id=f"{side}_wheel", at=(AXLE, y + math.copysign(1.5, y), -11.25),
                        euler=(-90 if y > 0 else 90, 0, 0))
for k, y in enumerate((-19.0, 19.0)):
    rover.standard_part("Fitting", "Standoff M3 x 25 hexagon", id=f"caster_post{k + 1}", at=(CASTER_X, y, -25.0))
rover.standard_part("Wheel", "Ball caster 16 mm", id="caster", at=(CASTER_X, 0, -25.0), euler=(0, 0, 90))
rover.standard_part("Fitting", "Standoff M3 x 5 hexagon", id="driver_post", at=(DRIVER[0] + 18.5, DRIVER[1] + 18.5, THICK))
# (A quarter turn on about the driver's middle, from each to the next.)
rover.op("PatternPart", "driver_posts", of="driver_post", count=4,
         step={"rotation": [0.0, 0.0, math.sqrt(0.5), math.sqrt(0.5)], "translation": [-37.0, 0.0, 0.0]})

# --- The components, out of the diagram ...
rover.harness_part("Battery", id="battery", at=(-56, 0, THICK))
rover.harness_part("Switch", id="switch", at=(*SWITCH, 0.0), euler=(0, 0, 0))
rover.harness_part("Motor driver", id="driver", at=(*DRIVER, THICK + 5.0), euler=(0, 0, -90))
rover.harness_part("Brain", id="brain", at=(*BOARD, THICK + 3.0), euler=(0, 0, 90))
# ... and the sensor, placed as any standard part and then said to be the harness's.
rover.standard_part("SensorBoard", "Ultrasonic HC-SR04", id="sonar", at=(89.0, 0.0, 15.0), euler=(-90, 0, -90))
rover.designate("Eyes", "sonar", id="eyes")

# --- The wires. Each goes from port to port by itself; the points say where it is held.
up = lambda x, y, **how: on_surface("chassis", top, (x, y, THICK), **how)
down = lambda x, y: on_surface("chassis", under, (x, y, 0.0), normal=(0, 0, -1))
if "--bare" not in sys.argv:
    rover.harness_wire("ML", via=[through("chassis", rim(GROMMETS[0]), (*GROMMETS[0], THICK))])
    rover.harness_wire("MR", via=[through("chassis", rim(GROMMETS[1]), (*GROMMETS[1], THICK))])
    rover.harness_wire("BAT", via=[up(0, -28), up(30, -28), through("chassis", rim(SWITCH_HOLE), (*SWITCH_HOLE, THICK))])
    rover.harness_wire("GND")
    rover.harness_wire("SW", via=[through("chassis", rim(SWITCH_HOLE), (*SWITCH_HOLE, THICK)), up(20, -34)])
    rover.harness_wire("VIN", via=[up(4, 32), up(46, 30)])
    rover.harness_wire("CTRL")
    rover.harness_wire("ECHO")
rover.drawing(views=[view("top", "Top", (110, 190)), view("front", "Front", (110, 85)),
                     view("iso", "IsometricFrontLeft", (290, 238))],
              scale=(1, 2), format="A3", id="drawing", parts_list=True)
rep = rover.build(os.path.join(HERE, "wired_rover.wpc"), render=True, pictures=True,
                  picture=os.path.join(HERE, "render.png"))
rep.show()
for cable in rep.cables:
    print(f"{cable['label']:5} {cable['kind']:24} {cable['length']:6.0f}  tightest {cable['tightest']:.1f} of {cable['bend_radius']:.1f}")

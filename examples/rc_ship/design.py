"""The numbers the tug's parts share, in mm: x forward from the stern, y to port, z up from the keel."""

WALL = 2.4            # the hull's skin: six lines of a 0.4 nozzle
JOINT = 175.0         # where the hull's halves meet; each prints standing on this face (175 and 238 high)
CHINE_Z, DECK_Z = 20.0, 80.0
KEEL_HALF, CHINE_HALF, DECK_HALF = 36.0, 54.0, 70.0
# Waterlines at keel, chine and deck: the stern's half breadth and the middle of its half round; the
# bow's half breadth, the stem's round and its middle.
STERN = [(KEEL_HALF, 64.0), (CHINE_HALF, 66.0), (DECK_HALF, 70.0)]
BOW_FROM = 270.0      # where the straight sides end
BOW = [(KEEL_HALF, 8.0, 370.0), (CHINE_HALF, 13.0, 378.0), (DECK_HALF, 22.0, 388.0)]
RUN_FROM, COUNTER_Z = 170.0, 53.0
BULWARK, BOW_HIGH = 15.0, 32.0
STRAKE, STRAKE_HIGH = 3.0, 6.0

# The joint's flange: open in the middle, and its screws (half breadth, height). The heads are
# forward, where the hatch lets a key in; the thread is in the stern's flange.
OPEN_Y, OPEN_Z0, OPEN_Z1 = 40.0, 10.0, 70.0
JOINT_SCREWS = [(22.0, 6.0), (47.0, 30.0), (47.0, 58.0), (22.0, 74.0)]
FLANGE_AFT, FLANGE_FORE = 8.0, 4.0

# The shaft line: the library's stern tube, 150 long with a shaft of 195, and what it turns.
SHAFT_Z = 29.0
TUBE_X = 70.0         # the tube's aft end; the shaft reaches 20 aft of it and 25 forward of the tube
MOTOR_X = 261.0       # the motor's face
COUPLING_X, COUPLING_LONG = 233.0, 22.0
SKEG = 14.0
RUDDER_X, RUDDER_Z = 38.0, 62.0       # the rudder's origin: its blade from 2 to 52, its tiller's middle at 91.5

# The bed that carries battery, motor, controller and receiver, screwed down on two bearers.
BED_Z, PLATE_Z = 11.0, 50.5
BEARER = (28.0, 37.0)
BED_SCREW_Y, BED_SCREWS_X = 33.0, (207.0, 231.0)
BED_X = (200.0, 361.0)
BATTERY = (254.0, -4.0)
STRAPS_X = (233.0, 317.5)
ESC_X, RECEIVER_X = 342.5, 351.0
WEB_Y = -6.5                          # the web under the plate the controller is tied to: its lead in line with the motor

# The hatch, its coaming (x, x, y, y), and the servo's axis on the deck beside the battery.
COAMING = (181.0, 327.0, -46.0, 46.0)
COAMING_HIGH = 7.0
HATCH = (184.5, 324.0, -42.0, 42.0)
HATCH_PAST = (236.0, 21.5)            # from here on the hatch ends at this y: deck for the servo
SERVO = (262.0, 36.0)
HORN = 12.0                           # the hole of its arm that the pushrod is in
TILLER = 18.0

# The deckhouse over the coaming, the wheelhouse on it, the funnel and the mast.
HOUSE = (178.5, 329.5, -48.5, 48.5)
HOUSE_TOP = 116.0
HOUSE_WALL = 2.0
WHEELHOUSE_TOP = 152.0
WHEELHOUSE_SCREWS = [(258.0, 26.0), (302.0, 26.0)]
FUNNEL_X = 210.0
FUNNEL_SCREWS = [-9.0, 9.0]
MAST_X = 268.0
MAST_SCREWS = [-11.0, 11.0]

TYRE_Z = 89.0
TYRES_X = (90.0, 140.0, 190.0, 240.0)


def steered(helm):
    """The servo turned `helm` degrees from its middle: helm, how far the rudder turns, and where
    the rod's two pins are (x, y). The rod keeps its length."""
    import math
    pins = lambda h, r: ((RUDDER_X - TILLER * math.sin(math.radians(r)), TILLER * math.cos(math.radians(r))),
                         (SERVO[0] + HORN * math.sin(math.radians(h)), SERVO[1] - HORN * math.cos(math.radians(h))))
    long = math.dist(*pins(0, 0))
    low, high = -80.0, 80.0             # the further the rudder, the further aft its pin: the longer
    for _ in range(60):
        r = (low + high) / 2
        low, high = (r, high) if math.dist(*pins(helm, r)) < long else (low, r)
    return helm, round(r, 6), *pins(helm, r)

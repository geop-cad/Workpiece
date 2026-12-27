"""What the excavator's scripts share: where the package is, the materials, the numbers of the machine,
and a sketch helper that dimensions an outline the way a person clicks it."""
import math, os, sys
try:
    import workpiece
except ImportError:  # a source checkout: the package's sources
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
from workpiece import Part, anchor, axis, datum, mate, material, on_surface, seat, through, topo, touching, view

HERE = os.path.dirname(os.path.abspath(__file__))

# The machine: x forward, y to its left, z up from the ground (mm). The slew axis is the origin, and the
# base and the turret are drawn about it; the base's origin is on the ground, the turret's on its deck.
TRACK_Y = 62.0          # where each track's middle runs
BAND_HALF, BAND_T = 23.0, 6.0     # the track band: half its width, its thickness
DRUM_R, WHEEL_R = 20.0, 16.0      # the driven drum and a road wheel, and how high their axles are
DRUM_Z, WHEEL_Z = 26.0, 22.4
SPOCKET_X, IDLER_X = -55.0, 55.0  # the two arcs of the band's inside, where the drums ride it
ROAD_X = (-19.0, 0.0, 19.0)     # the road wheels, their rims and screws clear of one another
WALL_IN, WALL_OUT = 31.0, 39.0    # the base's side walls, between the tracks' bands
FLOOR_Z, DECK_Z = 16.0, 20.0      # the base's bottom plate, and its top (the top plate is 44 to 48)
PLATE_Z, RING_TOP = 48.0, 59.0    # the top plate's top, and the slew ring's
TURRET_Z = 62.0                   # the turret's deck, and what stands on it is said in its own z
MESH = 18.0                       # a 12T pinion to a 60T spur, module 0.5: pitch radii 3 + 15

# The base's drivetrain, in its own bay: the motor axis, the drum axle, and where their gears stand
# along y. The pinion rides the motor's shaft in the same band of y as the spur on the axle.
MOTOR_X, DRUM_AXLE_X = -37.0, -55.0
MOTOR_PLATE = (10.9, 14.9)        # the plate the motor's face stands against
PINION_Y, SPUR_Y = 18.9, 19.0     # where the pinion and the spur begin, along y
TUBE_Y, BEARING_Y = (24.0, 32.0), (32.0, 39.0)     # the tube and the 608 bearing behind them

# The turret: its deck is 0 in its own z. The house at the back, the cab at the front left, the boom's
# ears at the front, and the deck box at the front right.
DECK = (0.0, 3.0)                 # the floor plate
HOUSE_X = (-85.0, 2.0)            # the house: walls 3 thick, from its floor to its roof
HOUSE_Z = 38.0
CAB_X, CAB_Y = (5.0, 50.0), (-72.0, -15.0)      # the cab's walls are 3 thick too, and its roof is at 35
CAB_Z = 35.0
EAR_X, EAR_Z = 48.0, 30.0         # the boom's pivot: its axis, above the deck
BOOM_L, STICK_L, BUCKET_R = 145.0, 95.0, 20.0   # the boom and the stick, and the bucket's hinge reach
BOX_X, BOX_Y = (15.0, 50.0), (20.0, 72.0)      # the deck box over the speed controllers
BOX_Z = 34.0

PETG = 1270


def materials():
    material(HERE, "PETG graphite", PETG, colour=(52, 56, 62), roughness=0.55)
    material(HERE, "PETG yellow", PETG, colour=(245, 180, 0), roughness=0.5)
    material(HERE, "TPU black", 1210, colour=(30, 30, 32), roughness=0.9)
    material(HERE, "Webbing", 900, colour=(25, 25, 28), roughness=0.95)


def outline(s, prefix, corners):
    """A closed outline of straight lines through `corners`: lines along the sketch's axes are said to
    be so, and what is left is dimensioned from the origin, each length once."""
    n = len(corners)
    shape = s.polyline(corners, True, prefix)
    for k in (0, 1):
        group = list(range(n))
        for i in range(n):
            j = (i + 1) % n
            if abs(corners[i][k] - corners[j][k]) < 1e-9:
                (s.vertical if k == 0 else s.horizontal)(shape.curves[i])
                a, b = group[i], group[j]
                group = [a if g == b else g for g in group]
        for g in sorted(set(group)):
            i = group.index(g)
            value = corners[i][k]
            if abs(value) < 1e-9:
                s.point_on(shape.points[i], "v" if k == 0 else "u")
            else:
                (s.distance_u if k == 0 else s.distance_v)(s.origin, shape.points[i], abs(value))
    return shape


def middle_rect(s, prefix, u, v, w, h):
    """A rectangle w x h about (u, v)."""
    return outline(s, prefix, [(u - w / 2, v - h / 2), (u + w / 2, v - h / 2), (u + w / 2, v + h / 2), (u - w / 2, v + h / 2)])


def circle(s, u, v, d, name=None):
    """A circle Ø d at (u, v), dimensioned from the origin."""
    c = s.point(u, v)
    put(s, c, u, v)
    k = s.circle(c, d / 2, name)
    s.diameter(k, d)
    return k


def put(s, p, u, v):
    s.distance_u(s.origin, p, abs(u)) if abs(u) > 1e-9 else s.point_on(p, "v")
    s.distance_v(s.origin, p, abs(v)) if abs(v) > 1e-9 else s.point_on(p, "u")


def dots(s, at):
    for u, v in at:
        put(s, s.dot(u, v), u, v)


def upright_edges(p, at, axis_=2, tol=0.05):
    """The straight edges along an axis (2: z) that stand at the places `at` (their other two coordinates)."""
    others = [k for k in range(3) if k != axis_]
    out = p.edges(straight=True, where=lambda e: all(abs(e["from"][k] - e["to"][k]) < 1e-6 for k in others)
                  and any(all(abs(e["middle"][k] - c) < tol for k, c in zip(others, a)) for a in at))
    assert len(out) >= len(at), (at, out, p.probe().errors)
    return out


def rim(report, at, radius, tol=0.02):
    """The round edge of a built part about the point `at`, of that radius."""
    from math import dist
    found = report.edges(where=lambda e: not e["straight"] and abs(dist(e["from"], at) - radius) < tol
                         and abs(dist(e["to"], at) - radius) < tol and abs(dist(e["middle"], at) - radius) < tol)
    assert found, (at, radius)
    return found[0]

"""What the car's scripts share: where the package is, the materials, the numbers of the car, and a
sketch helper that dimensions an outline the way a person clicks it."""
import math, os, sys
try:
    import workpiece
except ImportError:  # a source checkout: the package's sources
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
from workpiece import Part, anchor, axis, datum, mate, material, on_surface, seat, through, topo, touching, view

HERE = os.path.dirname(os.path.abspath(__file__))

# The car: x to the front, y to its left, z up from the underside of the chassis (mm), which is
# FLOOR_Z above the ground.
WHEEL_R = 32.5        # the 65 mm touring wheel: its axle is that high above the ground
FRONT, REAR = 105.0, -105.0
HEX_Y = 60.0          # the inner face of the wheels' 12 mm hexagons
KINGPIN_Y = 49.0
FLOOR_Z = 12.0        # how high the underside of the chassis is
DECK = 3.5            # its top, 3.5 thick; the drive frame and the components stand on it
BRACE = 35.5          # the underside of the steering brace
TUBE = 22.0           # the length of the pieces of 8 x 5 tube

PETG, PLA = 1270, 1240


def materials():
    material(HERE, "PETG graphite", PETG, colour=(52, 56, 62), roughness=0.55)
    material(HERE, "PETG teal", PETG, colour=(0, 150, 150), roughness=0.5)
    material(HERE, "PLA orange", PLA, colour=(240, 92, 20), roughness=0.4)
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

"""Small helpers of this example's scripts: sketches dimensioned as a person would."""
import math, os, sys
try:
    import workpiece
except ImportError:  # a source checkout: the package's sources
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
from workpiece import material

HERE = os.path.dirname(os.path.abspath(__file__))


def materials():
    """The filaments and what else is not in the built-in library, into the folder's materials.json."""
    material(HERE, "LW-PLA", 650, colour=(240, 241, 243), roughness=0.6)
    material(HERE, "PETG", 1270, colour=(34, 40, 52), roughness=0.4)
    material(HERE, "PLA", 1240, colour=(236, 92, 30), roughness=0.45)
    material(HERE, "Carbon tube", 1550, colour=(24, 25, 28), roughness=0.35)
    material(HERE, "Nylon webbing", 700, colour=(28, 30, 34), roughness=0.9)


def place(s, p, u, v):
    """Dimensions a point from the origin; on an axis, it is held on the axis."""
    if abs(u) < 1e-9: s.point_on(p, "v")
    else: s.distance_u(s.origin, p, abs(u))
    if abs(v) < 1e-9: s.point_on(p, "u")
    else: s.distance_v(s.origin, p, abs(v))
    return p


def box(s, name, u, v, w, h):
    """A rectangle from its corner (u, v), `w` and `h` on from there (either may be negative): its size
    and that corner's place dimensioned."""
    r = s.rect(name, min(u, u + w), min(v, v + h), abs(w), abs(h))
    a, b, c, d = r.points
    place(s, {(True, True): a, (False, True): b, (False, False): c, (True, False): d}[w > 0, h > 0], u, v)
    s.distance_u(a, b, abs(w)); s.distance_v(a, d, abs(h))
    return r


def middle(s, name, u, v, w, h):
    """A rectangle about the point (u, v): its size, and its middle on a point (a diagonal's midpoint)."""
    r = s.rect(name, u - w / 2, v - h / 2, w, h)
    a, b, c, d = r.points
    m = s.point(u, v, f"{name}_m")
    diagonal = s.line(a, c, f"{name}_diagonal"); s.construction(diagonal)
    s.midpoint(m, diagonal)
    place(s, m, u, v)
    s.distance_u(a, b, w); s.distance_v(a, d, h)
    return r


def ring(s, name, u, v, d):
    """A circle of diameter `d` about (u, v)."""
    s.point(u, v, f"{name}_c")
    c = s.circle(f"{name}_c", d / 2, name)
    place(s, f"{name}_c", u, v)
    s.diameter(c, d)
    return c


def dot(s, name, u, v):
    s.dot(u, v, name)
    return place(s, name, u, v)

"""What every part script of the steam engine shares: where files go, the materials, sheets, frames."""
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))

from workpiece import (Part, anchor, axis, datum, mate, material, note, projected, section_view,  # noqa: E402
                       seat, shop, topo, view)

at = lambda name: os.path.join(HERE, name)

# ---------------------------------------------------------------------------------------------
# Materials as model engineers buy them (densities kg/m³ from the suppliers' data sheets).
CAST_IRON = "Cast iron EN-GJL-250"
BRONZE = "Bronze CuSn7Zn4Pb7"          # SAE 660 / LG2 continuous-cast bearing bronze
BRASS = "Brass CuZn39Pb3"              # free-cutting brass CZ121
ALU = "Aluminium EN AW-6082"
STEEL = "Steel 11SMnPb30"              # free-cutting mild steel EN1A
SILVER = "Silver steel 115CrV3"        # ground silver steel bar
STAINLESS = "Stainless 1.4305"         # 303 free-cutting stainless
GASKET = "Gasket fibre 0.5"            # compressed fibre gasket sheet (Klingersil C-4400 type)

_MATERIALS = [(CAST_IRON, 7200, dict(like="Cast iron")),
              (BRONZE, 8800, dict(colour=(176, 120, 64), metallic=1.0, roughness=0.3)),
              (BRASS, 8470, dict(like="Brass")),
              (ALU, 2700, dict(like="Aluminium")),
              (STEEL, 7850, dict(like="Steel")),
              (SILVER, 7850, dict(like="Polished steel")),
              (STAINLESS, 7900, dict(like="Stainless steel")),
              (GASKET, 1700, dict(colour=(70, 64, 58), roughness=0.9))]


def materials():
    """The project's materials in its folder's library (once)."""
    import json
    path = at("materials.json")
    have = set()
    if os.path.exists(path):
        have = {m["name"] for m in json.load(open(path))["materials"]}
    for name, density, how in _MATERIALS:
        if name not in have:
            material(HERE, name, density, **how)


# ---------------------------------------------------------------------------------------------
# Placing: rotations as euler angles (degrees about the fixed x, y, z) for add_part.
ALONG_X = (0.0, 90.0, 0.0)      # a turned part's z along world +x (its x along world -z)
ALONG_MX = (0.0, -90.0, 0.0)    # its z along world -x (its x along world +z)
ALONG_Y = (-90.0, 0.0, 0.0)     # its z along world +y (its y along world -z)
ALONG_Z = (0.0, 0.0, 0.0)


def frame(part, name, origin, x=(1, 0, 0), z=(0, 0, 1)):
    """A frame of the part, for a joint: at `origin` (part coordinates), its z along `z`."""
    shop.frame(part, name, origin, shop.rot(tuple(float(c) for c in x), tuple(float(c) for c in z)))


def joint(onto_instance, onto_frame, own_frame, kind="Fastened", **more):
    """A mate between a frame of a part placed before and one of the part being placed."""
    return mate(anchor(datum(onto_frame), "Datum", instance=onto_instance), anchor(datum(own_frame), "Datum"),
                kind, **more)


# ---------------------------------------------------------------------------------------------
# Sheets
def turned_sheet(p, scale, sec_at=(140, 150), end_at=(300, 150), fmt="A3", notes=(), **more):
    """A turned part's drawing (shop.sheet): the section through its axis, the end view."""
    shop.sheet(p, scale, sec_at, end_at, fmt=fmt, notes=stock_note(fmt, *notes, made="turned") if notes and isinstance(notes[0], str) else [n for n in notes if n], **more)


def milled_sheet(p, views, scale, fmt="A3", notes=(), made="milled", tol="ISO 2768-mK"):
    p.drawing(views=views, scale=scale, format=fmt, id="drawing", general_tolerance=tol,
              notes=[n for n in notes if n] + (shop.edge_notes(fmt, made) if made else []))


def stock_note(fmt, *lines, made="milled"):
    """The stock and process lines (shop.stock_notes), without its edge notes: the sheet helpers
    add those."""
    return shop.stock_notes(fmt, *lines, made=made, edges=False)


def run(p, name):
    """Build one part with its sheet and check it; prints the problems."""
    materials()
    return p.verify(at(name + ".wpc"))


def holes(p, id, normal, offset, at_uv, dia, depth, show_in=None, from_first=False, lay=None, **how):
    """shop.holes_on with the view its placing dimensions stand in (`show_in`); `from_first`: the
    first hole from the origin, the others from the first (a group's spacing, not each from the
    corner)."""
    ref, to = shop.surface(p, normal, offset, id)
    s = p.sketch(ref, id=id + "_place", show_in=show_in)
    uv = [to(u, v) for u, v in at_uv]
    if len(uv) == 2 and any(abs(uv[0][i] + uv[1][i]) < 1e-9 and abs(uv[0][1 - i] - uv[1][1 - i]) < 1e-9
                            and abs(uv[0][i]) > 1e-9 for i in (0, 1)):
        # Two holes either side of the middle: their distance apart, and symmetric (a drawing does not
        # dimension from a middle line it does not draw).
        i = 0 if abs(uv[0][0] + uv[1][0]) < 1e-9 and abs(uv[0][0]) > 1e-9 else 1
        lo, hi = sorted(uv, key=lambda q: q[i])
        a, b = s.dot(*lo, "h0"), s.dot(*hi, "h1")
        s.symmetric(a, b, "v" if i == 0 else "u")
        (s.distance_u if i == 0 else s.distance_v)(a, b, hi[i] - lo[i])
        other = lo[1 - i]
        if abs(other) < 1e-9:
            (s.horizontal if i == 0 else s.vertical)(s.origin, a)
        elif other > 0:
            (s.distance_v if i == 0 else s.distance_u)(s.origin, a, other)
        else:
            (s.distance_v if i == 0 else s.distance_u)(a, s.origin, -other)
        at_uv = []
    elif len(uv) == 4 and all(abs(a) > 1e-9 and abs(b) > 1e-9 for a, b in uv) and \
            {(round(abs(a), 6), round(abs(b), 6)) for a, b in uv} == {(round(abs(uv[0][0]), 6), round(abs(uv[0][1]), 6))} and \
            len({(a > 0, b > 0) for a, b in uv}) == 4:
        # Four holes on a rectangle about the middle: its two sides, symmetric both ways.
        A, B = abs(uv[0][0]), abs(uv[0][1])
        dots = {(sa, sb): s.dot(sa * A, sb * B, f"h{k}") for k, (sa, sb) in enumerate(((-1, -1), (1, -1), (1, 1), (-1, 1)))}
        s.symmetric(dots[(-1, -1)], dots[(1, -1)], "v")
        s.symmetric(dots[(-1, -1)], dots[(-1, 1)], "u")
        s.horizontal(dots[(-1, 1)], dots[(1, 1)])
        s.vertical(dots[(1, -1)], dots[(1, 1)])
        s.distance_u(dots[(-1, -1)], dots[(1, -1)], 2 * A, id="du")
        s.distance_v(dots[(-1, -1)], dots[(-1, 1)], 2 * B, id="dv")
        at_uv = []
    us, vs = {}, {}
    zero = (0.0, 0.0)
    model = list(at_uv)
    for k, (u, v) in enumerate(at_uv):
        mu, mv = u, v
        u, v = to(u, v)
        dot = s.dot(u, v, f"h{k}")
        if from_first and k:
            u, v = u - zero[0], v - zero[1]
        elif from_first:
            zero = (u, v)
        for axis_, value, seen, level, distance in ((0, u, us, s.vertical, s.distance_u), (1, v, vs, s.horizontal, s.distance_v)):
            key = round(value, 6)
            base = first if (from_first and k) else s.origin
            name = f"d{k}{'uv'[axis_]}"
            # (the model's coordinates of both ends, along the plane's own u or v: PLANE_UV)
            m_end = (mu, mv)[axis_]
            m_base = ((model[0][axis_]) if (from_first and k) else 0.0)
            if key in seen:
                level(seen[key], dot)
            elif abs(value) < 1e-9:
                level(base, dot)
            else:
                if value > 0:
                    distance(base, dot, value, id=name)
                else:
                    distance(dot, base, -value, id=name)
                if lay is not None:
                    other = (mv, mu)[axis_]
                    lay.add(f"{id}_place/{name}", axis_, m_base, m_end, other)
            seen.setdefault(key, dot)
        if k == 0:
            first = dot
            if from_first:
                us, vs = {}, {}
    through, plain = how.pop("through", False), how.pop("plain", False)
    how = dict(how, depth=depth)
    p.hole(s, dia, id=id, **(how if plain else shop.deburred(how, dia, how.get("kind"), how.get("size"), through)))
    return s


def tapped(p, id, normal, offset, pts, size, depth, show_in=None, thread=None):
    """Tapped holes: the tap drill `depth` deep (None: through), threaded `thread` deep (the
    workshop's 1.5 x d by default; through where the hole goes through)."""
    how = dict(kind="Tapped", size=size)
    if depth is None:
        how["thread_through"] = True
    elif thread is not None:
        how["thread_depth"] = thread
    elif depth < 2.0 * float(size.lstrip("M")):
        how["thread_depth"] = round(depth - 0.5 * float(size.lstrip("M")), 2)
    holes(p, id, normal, offset, pts, shop.SCREW[size]["tap"], depth, show_in=show_in, **how)
    return None


class Lay:
    """Where the dimensions of one view stand: those along the view's x stacked under (or over) it,
    those along its y left (or right) of it, 7 mm apart, the shortest nearest; texts in the middle
    of what they measure. Model coordinates (x, y as the view shows them), the view's middle and
    scale (sheet mm per model mm). `add` takes the dimension's name, 0 (along x) or 1 (along y),
    the two ends, and where across it the thing measured is (to choose the nearer side)."""

    def __init__(self, box, scale=1.0, gap=10.0, step=7.0):
        self.x0, self.x1, self.y0, self.y1 = box
        self.cx, self.cy = (self.x0 + self.x1) / 2, (self.y0 + self.y1) / 2
        self.k, self.gap, self.step = scale, gap, step
        self.dims = []

    def add(self, name, axis_, a, b, across=None, side=None):
        self.dims.append((name, axis_, min(a, b), max(a, b), across, side))

    def apply(self, p, view_id=None):
        rows = {}
        for name, axis_, a, b, across, side in self.dims:
            if side is None:
                mid = self.cy if axis_ == 0 else self.cx
                side = ("below" if (across is None or across <= mid) else "above") if axis_ == 0 else \
                       ("left" if (across is None or across <= mid) else "right")
            rows.setdefault(side, []).append((b - a, name, a, b))
        for side, items in rows.items():
            items.sort()
            for n, (_, name, a, b) in enumerate(items):
                off = self.gap + self.step * n
                m = ((a + b) / 2 - (self.cx if side in ("below", "above") else self.cy)) * self.k
                if side == "below":
                    at = (m, (self.y0 - self.cy) * self.k - off)
                elif side == "above":
                    at = (m, (self.y1 - self.cy) * self.k + off)
                elif side == "left":
                    at = ((self.x0 - self.cx) * self.k - off, m)
                else:
                    at = ((self.x1 - self.cx) * self.k + off, m)
                p.on_sheet(name, at=at, **({"show_in": view_id} if view_id else {}))

    def to_sheet(self, x, y):
        """A model point (as the view shows it) in sheet mm from the view's middle."""
        return ((x - self.cx) * self.k, (y - self.cy) * self.k)


def plan(id, at, **more):
    """A view from above with world x to the right (the engine's length across the sheet)."""
    return view(id, direction=(0, 0, 1), up=(0, 1, 0), at=at, **more)


def elevation(id, at, **more):
    """A view from -y (the side the valve gear is not on), x to the right, z up."""
    return view(id, direction=(0, -1, 0), up=(0, 0, 1), at=at, **more)

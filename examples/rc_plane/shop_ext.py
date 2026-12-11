"""Helpers the library lacks (logged in NOTES.md)."""
from workpiece import shop


def frame(part, name, origin, r):
    """A frame of the part (shop.frame) with its rotation given as columns (x, y, z axes)."""
    shop.frame(part, name, origin, r)


def plain(part, id, prof):
    """shop.plain with its rotation axis held along u (the library's leaves it free to turn: 1 degree of freedom)."""
    from workpiece import axis
    s = part.sketch("ZX", id=id + "_profile")
    ax = s.rotation_axis(s.origin, (1, 0))
    s.horizontal(ax)
    pts = [s.point(z, r, f"p{i}") for i, (z, r) in enumerate(prof)]
    for i in range(len(pts)):
        s.line(pts[i], pts[(i + 1) % len(pts)])
    s.fix(*pts)
    part.revolve(s, about=axis("Z"), combine="NewBody", id=id)
    part.on_sheet(id + "_profile", on_drawing=False)


def cylinder(part, id, normal, lo, hi, u, v, r, combine="Join", show_in=None):
    """shop.cylinder with its radius said (the library's circle is left free: 1 degree of freedom)."""
    s = part.sketch(shop.plane(part, normal, lo, f"{id}_plane"), id=id + "_sketch", on_drawing=False)
    c = s.point(u, v, "c")
    s.fix(c)
    s.circle(c, r, "k")
    s.radius("k", r, **({"show_in": show_in} if show_in else {}))
    part.extrude(s, hi - lo, id=id, combine=combine)
    part.on_sheet(id, on_drawing=False)
    part.on_sheet(f"{id}_plane", on_drawing=False)


def tube(part, id, lo, hi, od, id_, show_in="secA"):
    """A tube about Z from z = lo to hi, Ø od / Ø id_, joined to the part; its diameters dimensioned."""
    s = part.sketch(shop.plane(part, "Z", lo, f"{id}_plane"), id=id + "_sketch", show_in=show_in)
    s.circle(s.origin, od / 2, "o")
    s.circle(s.origin, id_ / 2, "i")
    s.diameter("o", od, id="od")
    s.diameter("i", id_, id="id")
    part.extrude(s, hi - lo, id=id)
    part.on_sheet(f"{id}_plane", on_drawing=False)

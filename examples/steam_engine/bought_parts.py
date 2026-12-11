"""Bought parts the standard-part library has not: hexagon socket set screws with cup point
(ISO 4029), as simple bodies of their catalogue sizes. Their tapped holes are on the drawings of the
flywheel and the eccentric sheave. Not part drawings: bought by designation."""
from common import *  # noqa: F403

# ISO 4029 cup point: thread d, socket s (AF), socket depth t (short lengths), cup diameter dz.
SET_SCREW = {"M3": dict(d=3.0, s=1.5, t=1.2, dz=1.4), "M4": dict(d=4.0, s=2.0, t=2.0, dz=2.0)}


def set_screw(size, length):
    """A set screw M`size` x `length`: z = 0 at its cup point, z = length at its socket end; the frame
    "seat" at the cup point, z along the screw towards the socket."""
    k = SET_SCREW[size]
    r, L = k["d"] / 2, float(length)
    name = f"set_screw_{size.lower()}x{length:g}"
    p = Part(material="Steel", title=f"SET SCREW ISO 4029 {size} x {length:g}", file=name + ".wpc")   # (45H alloy steel)
    c = 0.25 * k["d"] / 2                      # edge chamfers
    cup = k["dz"] / 2
    shop.plain(p, "body", [(cup * 0.6, 0), (0, cup), (0, r - c), (c, r), (L - c, r), (L, r - c), (L, 0)])
    s = p.sketch(p.face(normal="+Z", at=L), id="socket_sk", on_drawing=False)
    hx = s.polygon("hex", s.origin, 6, k["s"])
    s.horizontal(hx.curves[0])
    p.cut(s, k["t"], id="socket")
    p.op("Thread", "thread", face=topo(p.faces(surface="cylinder", radius=r)[0]))
    frame(p, "seat", (0, 0, 0), x=(1, 0, 0), z=(0, 0, 1))
    return p


def flywheel_screw():
    return set_screw("M4", 6)


def sheave_screw():
    return set_screw("M3", 3)


PARTS = dict(set_screw_m4x6=flywheel_screw, set_screw_m3x3=sheave_screw)

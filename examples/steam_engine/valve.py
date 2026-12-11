"""Valve events of the slide valve, worked out on the real linkage (connecting rod and eccentric rod
of their true lengths, not the "infinitely long rod" of the textbook), and the eccentric's angle.

The textbook relations (Zeuner) for a valve with steam lap L, lead l and eccentric throw e:
    advance angle        delta = asin((L + l) / e)
    eccentric ahead of the crank by 90 + delta (in the direction of rotation)
    max port opening     e - L
    cut-off              crank at 180 - asin(L / e) - delta from the dead centre
Here they are checked by stepping the crank round in 0.05 deg steps and finding where the valve edge
passes each port edge.

The engine runs "over" (the top of the flywheel moves away from the cylinder): with the crank
angle THETA of dims.py (0 = crank pin at +x, towards +z) that is THETA decreasing.

    python valve.py        prints the table README.md quotes
"""
import math

import dims as d

E = d.THROW
LE = d.ECC_ROD_L
SENSE = -1.0               # running over: THETA decreases as the engine turns


def eccentric_angle(theta):
    """Where the eccentric's centre points (deg, as THETA) when the crank is at theta: ahead of the
    crank by 90 + advance in the direction of rotation."""
    return theta + SENSE * (90.0 + d.ADVANCE)


def valve_x(theta):
    """x of the valve rod fork pin: the eccentric centre on its circle, the eccentric rod's length."""
    a = math.radians(eccentric_angle(theta))
    ex, ez = E * math.cos(a), E * math.sin(a)
    return ex - math.sqrt(LE ** 2 - ez ** 2)


MID = (max(valve_x(t / 10) for t in range(3600)) + min(valve_x(t / 10) for t in range(3600))) / 2
# The valve is set (by the valve rod's thread in its fork) for equal lead at both dead centres, as a
# model engineer sets it: the eccentric rod's angularity would otherwise give 0.21 and 0.09.
MID += ((valve_x(180.0) - MID - d.LAP) - (-(valve_x(0.0) - MID) - d.LAP)) / 2


def xi(theta):
    """Valve displacement from mid travel (+x: towards the crank), the valve rod set to centre it."""
    return valve_x(theta) - MID


def piston_frac_from_head(theta):
    """Piston position as a share of the stroke, from the head-end dead centre."""
    return (d.crosshead_x(theta) - d.XC_OUT) / d.STROKE


def events():
    """Admission, cut-off, release, compression for both ends of the cylinder, as crank angles moved
    since the dead centre and as shares of the stroke."""
    out = {}
    step = 0.05
    n = int(360 / step)
    # Head end: its stroke is from THETA = 180 towards THETA = 0 (running over: decreasing).
    # Its port is the one at -x; it opens to steam when xi > LAP, to exhaust when xi < -EXH_LAP.
    for end, start, sign in (("head end", 180.0, +1.0), ("crank end", 0.0, -1.0)):
        ang = [start - SENSE * 0 + SENSE * k * step for k in range(n + 1)]   # turning on from the dead centre
        open_ = lambda t: sign * xi(t) - d.LAP          # > 0: open to steam
        exh = lambda t: -sign * xi(t) - d.EXH_LAP       # > 0: open to exhaust
        travel = lambda t: (piston_frac_from_head(t) if sign > 0 else 1 - piston_frac_from_head(t))
        lead = open_(start)
        cutoff = next(a for a in ang[1:] if open_(a) <= 0 and open_(a - SENSE * step) > 0)
        release = next(a for a in ang[1:] if exh(a) > 0 and exh(a - SENSE * step) <= 0)
        # compression: on the return stroke, the exhaust closing
        comp = next(a for a in ang[1:] if exh(a) <= 0 and exh(a - SENSE * step) > 0 and abs(a - start) > 180)
        # admission before the dead centre: going back from it
        adm = next(start - SENSE * k * step for k in range(1, n) if open_(start - SENSE * k * step) <= 0)
        max_open = max(open_(a) for a in ang)
        moved = lambda a: abs(a - start)
        out[end] = dict(lead=lead, admission_before_dc=moved(adm), cutoff_deg=moved(cutoff),
                        cutoff=travel(cutoff), release_deg=moved(release), release=travel(release),
                        compression_deg=moved(comp), compression=travel(comp),
                        max_opening=min(max_open, d.PORT_W))
    return out


def table():
    ev = events()
    lines = [f"steam lap {d.LAP} mm, lead {d.LEAD} mm, exhaust lap {d.EXH_LAP} mm, throw {E} mm "
             f"(travel {2 * E} mm), advance {d.ADVANCE:.1f} deg: eccentric {90 + d.ADVANCE:.1f} deg ahead of the crank",
             f"textbook cut-off: crank {180 - math.degrees(math.asin(d.LAP / E)) - d.ADVANCE:.1f} deg from dead centre",
             "",
             "| | head end | crank end |", "|---|---|---|"]
    h, c = ev["head end"], ev["crank end"]
    rows = [("lead at dead centre (mm)", "lead", "{:.2f}"),
            ("admission begins before dead centre (deg)", "admission_before_dc", "{:.1f}"),
            ("max port opening (mm, port 2.5)", "max_opening", "{:.2f}"),
            ("cut-off (crank deg)", "cutoff_deg", "{:.1f}"),
            ("cut-off (share of stroke)", "cutoff", "{:.0%}"),
            ("release (crank deg)", "release_deg", "{:.1f}"),
            ("release (share of stroke)", "release", "{:.0%}"),
            ("compression begins (crank deg)", "compression_deg", "{:.1f}"),
            ("compression: share of the return stroke left", "compression", "{:.0%}")]
    for label, key, fmt in rows:
        lines.append(f"| {label} | {fmt.format(h[key])} | {fmt.format(c[key])} |")
    return "\n".join(lines)


if __name__ == "__main__":
    print(table())

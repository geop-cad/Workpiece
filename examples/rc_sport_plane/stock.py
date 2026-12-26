"""What is bought but not in the standard library, or cut from stock: tubes, rods, small screws, the strap."""
from common import box, dot, middle, place, ring
from workpiece import Part, axis, datum, profile, shop, topo


def tube(title, file, length, bolts=()):
    """A 10 x 8 carbon tube along x, from x = 0 back; `bolts`: where it is drilled across, 3.2."""
    p = Part(auto_dimension=True, material="Carbon tube", title=title, file=file)
    s = p.sketch("YZ", id="section")
    ring(s, "outside", 0, 0, 10); s.diameter(s.circle("outside_c", 4, "inside"), 8)
    p.extrude(s, length, flip=True, id="tube")
    if bolts:
        b = p.sketch("ZX", id="bolts_at")
        for k, x in enumerate(bolts):
            ring(b, f"bolt{k}", 0, -x, 3.2)
        p.cut(b, 12, symmetric=True, id="bolt_holes")
    return p


def rod(title, file, d, length, material="Carbon tube"):
    p = Part(auto_dimension=True, material=material, title=title, file=file)
    s = p.sketch("YZ", id="section")
    ring(s, "rod", 0, 0, d)
    p.extrude(s, length, symmetric=True, id="rod")
    return p


def pushrod(title, file, length, material):
    """A 2 mm rod with M2 ends 9 long (drawn at the thread's core), its middle the origin, along x."""
    p = Part(auto_dimension=True, material=material, title=title, file=file)
    s = p.sketch("YZ", id="section")
    ring(s, "rod", 0, 0, 2)
    p.extrude(s, length - 18, symmetric=True, id="rod")
    t = p.sketch("YZ", id="thread")
    ring(t, "core", 0, 0, 1.6)
    p.extrude(t, length, symmetric=True, combine="Join", id="threaded_ends")
    return p


def servo_screw():
    """The 2 x 6 screw for plastic that comes with a micro servo; its seat is z = 0, the point down.
    (Drawn at its core, 1.6: the thread cuts itself into a hole of that size.)"""
    p = Part(auto_dimension=True, material="Steel", title="SCREW 2 x 6 FOR PLASTIC", file="screw_2x6.wpc")
    s = p.sketch("ZX", id="half")
    q = s.polyline([(-6, 0), (-5.2, 0.8), (0, 0.8), (0, 1.9), (1, 1.9), (1.4, 1.2), (1.4, 0)], True, "half").points
    s.point_on(q[0], "u"); s.point_on(q[6], "u"); s.horizontal(q[1], q[2]); s.vertical(q[2], q[3]); s.point_on(q[2], "v")
    s.horizontal(q[3], q[4]); s.vertical(q[5], q[6])
    s.distance_u(q[0], s.origin, 6); s.distance_u(q[0], q[1], 0.8); s.distance_v(s.origin, q[2], 0.8)
    s.distance_v(s.origin, q[3], 1.9); s.distance_u(s.origin, q[4], 1); s.distance_u(s.origin, q[5], 1.4); s.distance_v(s.origin, q[5], 1.2)
    p.revolve(s, about="u", id="screw")
    return p


def servo_arm():
    """The micro servo's arm, its two holes in use drilled out to the clevis pin's 1.6."""
    p = Part(auto_dimension=True, material="ABS", title="SERVO ARM", file="servo_arm.wpc")
    s = p.sketch(datum(p.plane("Z", 2.8, id="under_arm")), id="arm_line")
    import math
    R, r, L = 3.5, 2.5, 12.0
    a = math.acos((R - r) / L)
    s.point(L, 0, "tip")
    for n, side in (("l", 1), ("r", -1)):
        s.point(R * math.cos(a), side * R * math.sin(a), "hub_" + n); s.point(L + r * math.cos(a), side * r * math.sin(a), "tip_" + n)
        s.line("hub_" + n, "tip_" + n, "side_" + n)
    s.arc(s.origin, "hub_l", "hub_r", "hub", cw=False); s.arc("tip", "tip_r", "tip_l", "end", cw=False)
    for n in "lr":
        s.tangent("side_" + n, "hub"); s.tangent("side_" + n, "end")
    s.point_on("tip", "u"); s.distance_u(s.origin, "tip", L); s.radius("hub", R); s.radius("end", r)
    s.diameter(s.circle("tip", 0.8, "outer_hole"), 1.6); ring(s, "inner_hole", 8, 0, 1.6)
    p.extrude(s, 1.6, id="arm")
    h = p.sketch("XY", id="hub_line")
    ring(h, "outside", 0, 0, 7); h.diameter(h.circle("outside_c", 2.4, "spline"), 4.8)
    p.extrude(h, 2.8, combine="Join", id="socket")
    return p


def adapter():
    """The collet that carries the propeller on the motor's 3.175 shaft: a flange and an M6 stud. z = 0 is its foot on the bell."""
    p = Part(auto_dimension=True, material="Aluminium", title="PROPELLER ADAPTER 3.17 / M6", file="prop_adapter.wpc")
    s = p.sketch("ZX", id="half")
    q = s.polyline([(0, 1.6), (0, 5), (6, 5), (6, 3), (24, 3), (24, 0), (14.5, 0), (14.5, 1.6)], True, "half").points
    s.horizontal(q[7], q[0]); s.vertical(q[0], q[1]); s.horizontal(q[1], q[2]); s.vertical(q[2], q[3]); s.horizontal(q[3], q[4])
    s.vertical(q[4], q[5]); s.point_on(q[5], "u"); s.point_on(q[6], "u"); s.vertical(q[6], q[7]); s.point_on(q[0], "v")
    s.distance_v(s.origin, q[0], 1.6); s.distance_v(s.origin, q[1], 5); s.distance_u(s.origin, q[2], 6)
    s.distance_v(s.origin, q[3], 3); s.distance_u(s.origin, q[4], 24); s.distance_u(s.origin, q[6], 14.5)
    p.revolve(s, about="u", id="adapter")
    return p


def strap():
    """A hook and loop strap 16 wide, closed about battery, shelf and speed controller; its middle is the origin."""
    p = Part(auto_dimension=True, material="Nylon webbing", title="STRAP 16 x 120", file="strap.wpc")
    s = p.sketch("YZ", id="loop")
    middle(s, "inside", 0, 0, 35, 34); middle(s, "outside", 0, 0, 37.4, 36.4)
    p.extrude(s, 16, symmetric=True, id="strap")
    p.fillet(p.edges(where=lambda e: e["straight"] and abs(e["length"] - 16) < 1e-6 and abs(abs(e["middle"][1]) - 18.7) < 1e-3), 2.5, id="corners")
    return p


if __name__ == "__main__":
    import os, sys
    for q in (tube("BOOM", "boom.wpc", 500, (13, 475)), rod("ROD", "carbon_rod.wpc", 2, 120), servo_screw(), servo_arm(), adapter(), strap()):
        r = q.build(os.environ["S"] + "/" + q.file); print(q.file, r.ok, r.lint, [s for s in r.steps if not s["ok"]], r.mass_total, [b["volume"] for b in r.bodies])

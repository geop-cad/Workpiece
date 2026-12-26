"""The tail: one panel printed three times (both halves of the all-moving tailplane, and the fin), and the mount."""
import math
from common import box, dot, middle, place, ring
from workpiece import Part, axis, datum, profile, topo
from pod import AXIS_Z

SPAN = 125.0
ROD, JOINER = 0.0, -40.0         # the panel's two rods: the pivot, and the one that ties the halves together
PIVOT_X, FIN_X = -570.0, -552.0  # the tailplane's pivot; the fin's front rod
FIN_Z = -10.0                    # where the fin stands on the mount
BLADE = 6.0
MOUNT_BOLT = -500.0
HORN_AT = (-0.75, 9.5)           # the horn's middle on the port half: its first hole over the pivot
HORN_SCREWS = [(-4.0, -6.0), (-4.0, 6.0), (5.0, 0.0)]


def flat_section(p, plane, id, nose):
    """A flat plate 8 thick with a round nose, tapered from the joiner's rod to the trailing edge."""
    s = p.sketch(plane, id=id)
    pt = s.point
    pt(-0.8, -70, "te_l"); pt(0.8, -70, "te_u"); pt(4, -36, "back_u"); pt(4, nose - 4, "front_u"); pt(-4, nose - 4, "front_l"); pt(-4, -36, "back_l")
    pt(0, nose - 4, "middle")
    s.line("te_l", "te_u", "edge"); s.line("te_u", "back_u", "taper_u"); s.line("back_u", "front_u", "upper")
    s.arc("middle", "front_u", "front_l", "nose", cw=False); s.line("front_l", "back_l", "lower"); s.line("back_l", "te_l", "taper_l")
    s.horizontal("edge"); s.vertical("upper"); s.vertical("lower"); s.tangent("nose", "upper"); s.tangent("nose", "lower")
    s.symmetric("te_l", "te_u", "v"); s.symmetric("back_l", "back_u", "v")
    s.distance_u("te_l", "te_u", 1.6); s.radius("nose", 4)
    s.distance_v(s.origin, "te_l", 70); s.distance_v(s.origin, "back_u", 36)
    if nose == 4: s.point_on("middle", "u")
    else: s.distance_v(s.origin, "middle", nose - 4)
    return s


def panel():
    p = Part(auto_dimension=True, material="LW-PLA", title="TAIL PANEL", file="tail_panel.wpc")
    root = flat_section(p, "ZX", "root_section", 30)
    tip = flat_section(p, datum(p.plane("Y", SPAN, id="tip")), "tip_section", 5)
    p.op("Loft", "panel", sections=[{"of": profile(root)}, {"of": profile(tip)}])
    t = p.sketch("XY", id="tip_outline")
    t.point(-23, SPAN, "end"); t.point(30, SPAN, "corner"); t.point(30, SPAN - 35, "out"); t.point(12, SPAN - 35, "nose")
    t.point(-23, SPAN - 35, "about")
    t.line("end", "corner", "along"); t.line("corner", "out", "side"); t.line("out", "nose", "back")
    t.arc("about", "nose", "end", "round")
    t.horizontal("along"); t.vertical("side"); t.horizontal("back"); t.tangent("round", "along"); t.horizontal("about", "nose")
    t.radius("round", 35)
    t.distance_v(t.origin, "end", SPAN); t.distance_u("end", t.origin, 23); t.distance_u(t.origin, "corner", 30)
    p.cut(t, through=True, symmetric=True, id="round_tip")
    p.shell([p.face(normal="-Y", at=0)], 0.8, id="skin")
    p.extrude(root, 1, combine="Join", id="root_rib")
    r = p.sketch("ZX", id="rods_at")
    for n, x in (("rod", ROD), ("joiner", JOINER)):
        ring(r, n + "_sleeve", 0, x, 5); r.diameter(r.circle(n + "_sleeve_c", 1.05, n), 2.1)
    p.extrude(r, 100, combine="Join", areas=[(1.8, ROD), (0, ROD), (1.8, JOINER), (0, JOINER)], id="sleeves")
    h = p.sketch(datum(p.plane("Z", 4, id="upper_side")), id="horn_at")
    middle(h, "pad", HORN_AT[0], 10, 16, 20)
    for n, (x, y) in enumerate(HORN_SCREWS):
        ring(h, f"screw{n}", HORN_AT[0] + x, HORN_AT[1] + y, 1.6)
    p.extrude(h, 4.5, flip=True, combine="Join", id="horn_pad", areas=[(HORN_AT[0], HORN_AT[1] + 4)] + [(HORN_AT[0] + x, HORN_AT[1] + y) for x, y in HORN_SCREWS])
    p.cut(h, 4.5, flip=True, areas=[(HORN_AT[0] + x, HORN_AT[1] + y) for x, y in HORN_SCREWS], id="horn_screws")
    p.cut(r, 98, areas=[(0, ROD), (0, JOINER)], id="rod_bores")
    return p


def mount():
    p = Part(auto_dimension=True, material="PLA", title="TAIL MOUNT", file="tail_mount.wpc")
    s = p.sketch("ZX", id="side_view")
    pts = [(FIN_Z, -522), (FIN_Z, -622), (-26, -628), (-39, -618), (-39, -600), (-31, -575), (-31, -530), (-20, -505)]
    q = s.polyline(pts, True, "blade").points
    s.vertical(q[0], q[1]); s.vertical(q[3], q[4]); s.vertical(q[5], q[6])
    for a, (z, x) in zip(q, pts):
        if a in (q[1], q[4], q[6]):
            s.distance_v(s.origin, a, -x)
        else:
            place(s, a, z, x)
    p.extrude(s, BLADE, symmetric=True, id="blade")
    b = p.sketch(datum(p.plane("X", -487, id="mouth")), id="boom_at")
    ring(b, "socket", 0, AXIS_Z, 14); b.diameter(b.circle("socket_c", 5.1, "boom"), 10.2)
    p.extrude(b, 42, flip=True, combine="Join", id="socket")
    c = p.sketch("ZX", id="cross_bolt_at")
    ring(c, "boss", AXIS_Z, MOUNT_BOLT, 9); c.diameter(c.circle("boss_c", 1.7, "bolt"), 3.4)
    # (On the same sketch: the pivot's hole, and the slot the joiner's rod swings in, 12 degrees either way.)
    ring(c, "pivot", AXIS_Z, PIVOT_X, 2.1)
    g = c.slot("window", -17.5, PIVOT_X - 9, 18, 8, upright=True).points          # (lightens it)
    c.vertical(g[0], g[1]); place(c, g[0], -17.5, PIVOT_X - 9)
    a = math.radians(12.0)
    r_in, r_out = 38.6, 41.4
    c.construction(c.line("pivot_c", c.point(AXIS_Z, PIVOT_X - 40, "neutral"), "level")); c.vertical("level")
    for n, side in (("up", 1), ("down", -1)):
        u, v = AXIS_Z + side * 40 * math.sin(a), PIVOT_X - 40 * math.cos(a)
        e = c.point(u, v, n)
        c.construction(c.line("pivot_c", n, n + "_arm"));
        c.angle(*(("level", n + "_arm") if side > 0 else (n + "_arm", "level")), 12)
        c.point(AXIS_Z + side * r_in * math.sin(a), PIVOT_X - r_in * math.cos(a), n + "_in")
        c.point(AXIS_Z + side * r_out * math.sin(a), PIVOT_X - r_out * math.cos(a), n + "_out")
        c.point_on(n + "_in", n + "_arm"); c.point_on(n + "_out", n + "_arm")
    c.distance_v("pivot_c", "neutral", 40)
    c.arc("pivot_c", "down_in", "up_in", "slot_in", cw=False); c.arc("pivot_c", "down_out", "up_out", "slot_out", cw=False)
    c.arc("up", "up_in", "up_out", "end_up", cw=True); c.arc("down", "down_out", "down_in", "end_down", cw=True)
    c.distance("pivot_c", "up", 40)
    c.radius("slot_in", r_in);
    p.extrude(c, 20, symmetric=True, combine="Join", areas=[(AXIS_Z, MOUNT_BOLT), (AXIS_Z + 3, MOUNT_BOLT)], id="cross_boss")
    p.cut(c, 20, areas=[(AXIS_Z, MOUNT_BOLT)], id="cross_bolt")
    p.cut(c, through=True, symmetric=True, areas=[(AXIS_Z, PIVOT_X), (AXIS_Z, PIVOT_X - 40), (-17.5, PIVOT_X)], id="pivot_and_slot")
    p.hole(None, 3, on=p.face(normal="-Y", at=-10), off=[(axis("Z"), AXIS_Z), (axis("X"), MOUNT_BOLT)], kind="Tapped", size="M3",
           depth=8, point=180, thread_depth=8, id="cross_thread")
    p.cut(b, 40, flip=True, areas=[(0, AXIS_Z)], id="boom_bore")
    f = p.sketch(datum(p.plane("Z", FIN_Z, id="fin_foot")), id="fin_rods_at")
    for n, x in (("front", FIN_X), ("rear", FIN_X + JOINER)):
        dot(f, n, x, 0)
    p.hole(f, 2.1, depth=22, point=180, flip=True, id="fin_rods")
    return p


if __name__ == "__main__":
    import os, sys
    p = globals()[sys.argv[1]]()
    r = p.build(os.environ["S"] + "/t.wpc", pictures=True, render=True); r.show()

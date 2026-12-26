"""The wing's printed parts: the inner panel, the outer panel, the aileron and the hatch that carries its servo.

All are drawn where they work in the port (left) half, in the aircraft's axes: x to the nose, y to port,
z up, the origin where the spar crosses the middle, on the wing's flat underside. The outer panel's own
origin is the joint between the panels. The starboard half is the mirror image of the port half.
"""
import math
from common import box, dot, middle, place, ring
from workpiece import Part, axis, datum, profile, topo

PANEL = 240.0            # one panel's span: what a 250 mm high printer prints standing on its end
TE = 140.0               # the trailing edge aft of the spar (straight, so the aileron is a plain extrusion)
SKIN, RIB = 0.8, 1.0
SPAR_Z = 11.0            # the spar's axis over the underside
HINGE = 45.0             # the hinge line ahead of the trailing edge
HINGE_X = HINGE - TE
HINGE_R = 4.73           # the round leading edge of the aileron: the circle that touches both its faces there
AIL_Y0, AIL_LEN = 41.0, 176.0
AIL_MID = AIL_Y0 + AIL_LEN / 2
SPAR_IN = 85.0           # how far the spar goes into the outer panel
HATCH = (-28.0, 117.0)   # the servo hatch's middle in the outer panel, 60 x 40
SCREW_X = 26.5           # its screws, either side
BOLTS = [(35.0, 10.0), (-20.0, 10.0)]        # the wing's bolts to the pod
HORN_X = -103.0          # the control horn's middle on the aileron
HORN_SCREWS = [(-4.0, -6.0), (-4.0, 6.0), (5.0, 0.0)]        # its screws about that (the library's nylon horn)
LEAD_HOLE = (-11.5, 17.0)                    # where the servo's lead comes up from the pod


def _guess(back, nose, r, top):
    """Where the curves of the section meet (only the solver's starting guess): x, z of the top arc's
    middle, its rear and its front end."""
    a = math.radians(10.0)
    n = (math.sin(-a), math.cos(a))
    xn = -back + nose
    best = None
    for k in range(4000):
        # (the arc's middle, `top` under the rear line, slid along it)
        x = -back + 40 + 0.03 * k
        cx, cz = x - n[0] * top, 1.6 + (x + back) * math.tan(a) - n[1] * top
        cx, cz = x + math.sin(a) * top * 1.0, cz
        e = abs(math.hypot(cx - xn, cz - r) - (top - r))
        if best is None or e < best[0]:
            best = (e, cx, cz, x, 1.6 + (x + back) * math.tan(a))
    _, cx, cz, x, z = best
    d = math.hypot(cx - xn, cz - r)
    return (cx, cz), (x, z), (xn + (xn - cx) / d * r, r + (r - cz) / d * r)


def section(p, plane, id, nose, r, top):
    """The wing's section on a plane square to the span: flat below, a round nose of radius `r` whose
    middle is `nose` ahead of the trailing edge, a top arc of radius `top` and a straight rear at 10 degrees."""
    s = p.sketch(plane, id=id)
    (cx, cz), rear, front = _guess(TE, nose, r, top)
    s.point(0, -TE, "te"); s.point(1.6, -TE, "te_top")
    s.point(rear[1], rear[0], "rear"); s.point(front[1], front[0], "front")
    s.point(0, nose - TE, "under"); s.point(r, nose - TE, "nose"); s.point(cz, cx, "middle")
    s.line("te", "te_top", "edge")
    s.line("te_top", "rear", "slope")
    s.arc("middle", "rear", "front", "crown", cw=cw_of(cz, cx, rear, front))
    s.arc("nose", "front", "under", "round", cw=cw_of(r, nose - TE, front, (nose - TE, 0)))
    s.line("under", "te", "bottom")
    s.horizontal("edge")
    s.vertical("bottom")
    s.point_on("te", "v")
    s.tangent("bottom", "round"); s.tangent("round", "crown"); s.tangent("crown", "slope")
    s.distance_v(s.origin, "te", TE)
    s.distance_u("te", "te_top", 1.6)
    s.angle("v", "slope", -10)
    s.distance_v("te", "nose", nose)
    s.radius("round", r)
    s.radius("crown", top)
    return s


def cw_of(cu, cv, a, b):
    """Whether the short way from a to b (each x, z) about (u, v) runs clockwise in the sketch (u is z)."""
    (au, av), (bu, bv) = (a[1] - cu, a[0] - cv), (b[1] - cu, b[0] - cv)
    return au * bv - av * bu < 0


def inner():
    p = Part(auto_dimension=True, material="LW-PLA", title="WING INNER PANEL", file="wing_inner.wpc")
    s = section(p, "ZX", "section", 192, 8, 170)
    p.extrude(s, PANEL, id="panel")
    p.shell([p.face(normal="-Y", at=0)], SKIN, id="skin")
    p.extrude(s, RIB, combine="Join", id="root_rib")
    # Two upright webs along the span, and the sleeve the spar goes through.
    w = p.sketch("ZX", id="web_lines")
    box(w, "front", 0.4, -0.6, 23.2, 1.2)
    box(w, "back", 0.4, -60, 14.9, 1.2)
    p.extrude(w, PANEL, combine="Join", id="webs")
    sleeve(p, PANEL)
    # Where the wing is bolted down to the pod, and where the servo's lead comes up.
    b = p.sketch("XY", id="bolts_at")
    for k, (x, y) in enumerate(BOLTS):
        ring(b, f"boss{k}", x, y, 9)
        b.diameter(b.circle(f"boss{k}_c", 1.7, f"bolt{k}"), 3.4)
    ring(b, "lead", *LEAD_HOLE, 8)
    p.extrude(b, 6, combine="Join", areas=[(x + 3, y) for x, y in BOLTS], id="bolt_bosses")
    p.extrude(b, 6, combine="Cut", areas=[*BOLTS, LEAD_HOLE], id="bolt_holes")
    h = p.sketch(datum(p.plane("Z", 6, id="bolt_seat")), id="driver_at")
    for k, (x, y) in enumerate(BOLTS):
        ring(h, f"driver{k}", x, y, 6.5)
    p.cut(h, through=True, id="driver_holes")
    return p


def sleeve(p, length):
    """The spar's sleeve, bored through the ribs, and the round hole in them the servo's lead goes through."""
    t = p.sketch("ZX", id="spar_at")
    ring(t, "sleeve", SPAR_Z, 0, 13.4)
    c = t.circle("sleeve_c", 5.1, "bore"); t.diameter(c, 10.2)
    ring(t, "lead_hole", 9, -30, 8)
    p.extrude(t, length, combine="Join", areas=[(SPAR_Z, 5.9)], id="sleeve")
    p.extrude(t, length, combine="Cut", areas=[(SPAR_Z, 0), (9, -30)], id="bore")


def outer():
    p = Part(auto_dimension=True, material="LW-PLA", title="WING OUTER PANEL", file="wing_outer.wpc")
    root = section(p, "ZX", "root_section", 192, 8, 170)
    tip = section(p, datum(p.plane("Y", PANEL, id="tip")), "tip_section", 134, 6, 130)
    p.op("Loft", "panel", sections=[{"of": profile(root)}, {"of": profile(tip)}])
    # The bay the aileron moves in, 1 clear at each end and at its nose.
    bay = p.sketch("XY", id="aileron_bay")
    box(bay, "bay", -89, AIL_Y0 - 1, -61, AIL_LEN + 2)
    p.cut(bay, through=True, symmetric=True, id="bay")
    # The tip rounded as seen from above: a quarter of a circle from the end to the leading edge.
    t = p.sketch("XY", id="tip_outline")
    t.point(-60, PANEL, "end"); t.point(40, PANEL, "corner"); t.point(40, PANEL - 80, "out"); t.point(20, PANEL - 80, "nose")
    t.point(-60, PANEL - 80, "about")
    t.line("end", "corner", "along"); t.line("corner", "out", "side"); t.line("out", "nose", "back")
    t.arc("about", "nose", "end", "round")
    t.horizontal("along"); t.vertical("side"); t.horizontal("back"); t.tangent("round", "along"); t.horizontal("about", "nose")
    t.radius("round", 80)
    t.distance_v(t.origin, "end", PANEL); t.distance_u("end", t.origin, 60); t.distance_u(t.origin, "corner", 40)
    p.cut(t, through=True, symmetric=True, id="round_tip")
    p.shell([p.face(normal="-Y", at=0)], SKIN, id="skin")
    p.extrude(root, RIB, combine="Join", id="root_rib")
    sleeve(p, SPAR_IN + 3)
    # An upright web along the span where the spar's is, following the panel's taper.
    w = p.sketch("YZ", id="web_line")
    a, b, c, d, e = w.polyline([(0.4, 0.4), (160, 0.4), (160, 16.5), (85, 20.6), (0.4, 23.6)], True, "web").points
    w.horizontal(a, b); w.vertical(b, c); w.vertical(a, e)
    place(w, a, 0.4, 0.4); w.distance_v(a, e, 23.2)
    w.distance_u(w.origin, b, 160); w.distance_v(w.origin, c, 16.5); place(w, d, 85, 20.6)
    p.extrude(w, 1.2, symmetric=True, combine="Join", id="web")
    # Bosses for the hinge wire either side of the bay, bored from the tip.
    hb = p.sketch(datum(p.plane("Y", 18, id="hinge_end")), id="hinge_at")
    ring(hb, "boss", HINGE_R, HINGE_X, 8)
    p.extrude(hb, AIL_Y0 - 1 - 18, combine="Join", id="hinge_boss")
    p.plane("Y", AIL_MID, id="aileron_middle")
    p.feature_mirror(p.faces(of="hinge_boss", surface="cylinder")[:1], datum("aileron_middle"), id="tip_boss")
    p.hole(None, 2.2, on=p.face(normal="+Y", at=PANEL), off=[(axis("Z"), HINGE_R), (axis("X"), HINGE_X)],
           depth=PANEL - 28, point=180, id="wire_hole")
    # The frame the servo hatch lies in, flush, and its screws' bores.
    f = p.sketch(datum(p.plane("Z", 1.6, id="hatch_seat")), id="hatch_frame")
    middle(f, "outer", *HATCH, 64, 44); middle(f, "hatch", *HATCH, 60.6, 40.6); middle(f, "opening", *HATCH, 46, 36)
    p.extrude(f, 6, combine="Join", areas=[(HATCH[0] + SCREW_X, HATCH[1]), (HATCH[0] + 31.2, HATCH[1])], id="frame")
    p.cut(f, 5, areas=[(HATCH[0] + SCREW_X, HATCH[1]), HATCH], flip=True, id="hatch_recess")
    for k, side in enumerate((-1, 1)):
        p.hole(None, 2.5, on=datum("hatch_seat"), at=(HATCH[0] + side * SCREW_X, HATCH[1]), depth=6, point=180,
               kind="Tapped", size="M2.5", thread_depth=5.5, id=f"hatch_thread{k + 1}")
    return p


def aileron():
    """Its own origin is over the hinge line's middle: the same part serves both wings."""
    p = Part(auto_dimension=True, material="LW-PLA", title="AILERON", file="aileron.wpc")
    s = p.sketch("ZX", id="section")
    s.point(0, -TE, "te"); s.point(1.6, -TE, "te_top"); s.point(HINGE_R, HINGE_X, "hinge")
    a = math.radians(10)
    s.point(0, HINGE_X, "under"); s.point(HINGE_R + HINGE_R * math.cos(a), HINGE_X - HINGE_R * math.sin(a), "over")
    s.line("te", "te_top", "edge"); s.line("te_top", "over", "slope"); s.line("under", "te", "bottom")
    s.arc("hinge", "over", "under", "nose", cw=not cw_of(HINGE_R, HINGE_X, (HINGE_X - 0.8, 9.4), (HINGE_X, 0)))
    s.horizontal("edge"); s.vertical("bottom"); s.point_on("te", "v")
    s.tangent("bottom", "nose"); s.tangent("nose", "slope")
    s.distance_v(s.origin, "te", TE); s.distance_u("te", "te_top", 1.6)
    s.distance_v("te", "hinge", HINGE); s.angle("v", "slope", -10)
    p.extrude(s, AIL_LEN, symmetric=True, id="aileron")
    p.shell([p.face(normal="+Y", at=AIL_LEN / 2)], SKIN, id="skin")
    # Three knuckles for the hinge wire, and a solid pad under the horn.
    k = p.sketch(datum(p.plane("Y", -AIL_LEN / 2, id="end")), id="knuckle_at")
    ring(k, "knuckle", HINGE_R, HINGE_X, 8.6)
    p.extrude(k, 12, combine="Join", id="knuckle")
    p.feature_pattern(p.faces(of="knuckle", surface="cylinder")[:1], 3, along=axis("Y"), spacing=82, id="knuckles")
    f = p.sketch("XY", id="horn_pad_at")
    middle(f, "pad", HORN_X, 0, 16, 20)
    for n, (x, y) in enumerate(HORN_SCREWS):
        ring(f, f"screw{n}", HORN_X + x, y, 1.6)
    p.extrude(f, 4.5, combine="Join", areas=[(HORN_X, 3)], id="horn_pad")
    p.cut(f, 4.5, areas=[(HORN_X + x, y) for x, y in HORN_SCREWS], flip=True, id="horn_screws")
    p.hole(None, 2.2, on=datum("end"), at=(HINGE_R, HINGE_X), flip=True, id="wire_hole")
    return p


def hatch():
    """The hatch, its outside on z = 0 and the servo's shaft over its middle, so that turned half a turn it serves
    the other wing: the servo is screwed to its two posts."""
    p = Part(auto_dimension=True, material="PETG", title="SERVO HATCH", file="servo_hatch.wpc")
    s = p.sketch("XY", id="outline")
    middle(s, "plate", 0, 0, 60, 40)
    for k, side in enumerate((-1, 1)):
        ring(s, f"screw{k}", side * SCREW_X, 0, 2.9)
    a = s.slot("arm", -10, 12, 20, 7)
    s.horizontal(a.points[0], a.points[1]); place(s, a.points[0], -10, 12)
    p.extrude(s, 1.6, id="plate")
    p.fillet(p.edges(where=lambda e: abs(abs(e["middle"][0]) - 30) < 1e-6 and abs(abs(e["middle"][1]) - 20) < 1e-6), 1.5, id="corners")
    q = p.sketch(datum(p.plane("Z", 1.6, id="inside")), id="posts_at")
    box(q, "aft", -17, 0, -5, -4); box(q, "fore", 6.4, 0, 5, -4)
    p.extrude(q, 12.4, combine="Join", id="posts")
    for name, x in (("aft", -19.25), ("fore", 8.45)):
        p.hole(None, 1.6, on=p.face(normal="+Y", of="posts", where=lambda f: f["middle"][0] * x > 0),
               off=[(datum("inside"), 6.3), (axis("X"), x)], depth=9, id=f"screw_{name}")
    return p


if __name__ == "__main__":
    import sys
    p = globals()[sys.argv[1]]()
    r = p.build("/tmp/claude-1000/s/923464877840/scratchpad/fleet/plane/t.wpc", pictures=True, render=True); r.show()

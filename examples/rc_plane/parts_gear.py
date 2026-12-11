"""The landing gear's wire and the wing's hold-down parts that are not printed."""
import math
from workpiece import Part, shop, view, projected, profile, topo
import design as D
import common as C
import shop_ext

GEAR_AXLE = 32.0           # axle stub: wheel hub 24 + collar 5 + 3 spare
GEAR_TOP_HALF = 35.0       # the top run either side of the middle (under the straps at ±24)
GEAR_BEND_R = 6.0          # bends: R6 on the centre line (2 x the wire, music wire bent cold)


def gear_points():
    """The wire's centre-line corners (y, z), z from the top run's axis down to the axles."""
    drop = (D.Z_BOTTOM - D.SKIN_T - D.GEAR_WIRE / 2) - (D.Z_GROUND + D.WHEEL_D / 2)
    a = D.GEAR_TRACK / 2 - 14.0                          # the axle's bend: the wheel's inner hub face + 2
    return [(-a - GEAR_AXLE, -drop), (-a, -drop), (-GEAR_TOP_HALF, 0.0), (GEAR_TOP_HALF, 0.0), (a, -drop),
            (a + GEAR_AXLE, -drop)], drop


def fillet_path(pts, r):
    """Tangent points and arc centres of a polyline rounded with radius r at each inner corner."""
    out = [pts[0]]
    arcs = []
    for k in range(1, len(pts) - 1):
        p0, p1, p2 = pts[k - 1], pts[k], pts[k + 1]
        a = (p0[0] - p1[0], p0[1] - p1[1]); b = (p2[0] - p1[0], p2[1] - p1[1])
        la, lb = math.hypot(*a), math.hypot(*b)
        a = (a[0] / la, a[1] / la); b = (b[0] / lb, b[1] / lb)
        th = math.acos(max(-1, min(1, a[0] * b[0] + a[1] * b[1])))
        t = r / math.tan(th / 2)
        ta = (p1[0] + a[0] * t, p1[1] + a[1] * t)
        tb = (p1[0] + b[0] * t, p1[1] + b[1] * t)
        bis = (a[0] + b[0], a[1] + b[1]); lbis = math.hypot(*bis)
        d = r / math.sin(th / 2)
        c = (p1[0] + bis[0] / lbis * d, p1[1] + bis[1] / lbis * d)
        ccw = (ta[0] - c[0]) * (tb[1] - c[1]) - (ta[1] - c[1]) * (tb[0] - c[0]) > 0   # the short way round
        arcs.append((ta, tb, c, ccw))
        out += [ta, tb]
    out.append(pts[-1])
    return out, arcs


def gear_wire():
    """Main gear: one music wire Ø3, bent cold: the top run clamped under the front bottom by two straps, the
    legs down and out to the axle stubs. Its frame: aircraft axes, origin on the top run's axis in the middle
    (placed at x = X_GEAR under the bottom)."""
    p = Part(material="Music wire", file="gear_wire.wpc", title="MAIN GEAR WIRE")
    corners, drop = gear_points()
    tp, arcs = fillet_path(corners, GEAR_BEND_R)
    s = p.sketch("YZ", id="path", show_in="front")
    names = [s.point(u, v, f"t{k}") for k, (u, v) in enumerate(tp)]
    s.fix(*names)
    for k in range(0, len(names), 2):
        s.line(names[k], names[k + 1], f"run{k // 2}")
    for k, (ta, tb, c, ccw) in enumerate(arcs):
        cn = s.point(c[0], c[1], f"c{k}")
        s.fix(cn)
        a0, a1 = names[2 * k + 1], names[2 * k + 2]
        s.arc(cn, a0, a1, f"bend{k}", cw=not ccw)
    # The corners (where the centre lines meet), as references: what a bender sets out.
    cp = []
    for k, (u, v) in enumerate(corners):
        q = s.point(u, v, f"P{k}")
        cp.append(q)
    s.coincident(cp[0], names[0]); s.coincident(cp[-1], names[-1])
    runs = [f"run{k}" for k in range(len(corners) - 1)]
    for k in range(1, len(corners) - 1):
        s.point_on(cp[k], runs[k - 1]); s.point_on(cp[k], runs[k])
    s.distance_u(cp[0], cp[-1], corners[-1][0] - corners[0][0], reference=True, id="overall")
    s.distance_u(cp[1], cp[-2], corners[-2][0] - corners[1][0], reference=True, id="track_bends")
    s.distance_u(cp[2], cp[3], corners[3][0] - corners[2][0], reference=True, id="top")
    s.distance_v(cp[1], cp[2], drop, reference=True, id="drop", at=(-25, 0))
    s.distance_u(cp[0], cp[1], GEAR_AXLE, reference=True, id="axle")
    # The section: Ø3 at the left axle's end, square to the first run (along y).
    sec = p.sketch(shop.plane(p, "Y", corners[0][0], "end_plane"), id="section", on_drawing=False)
    c0 = sec.point(corners[0][1], 0.0, "c")
    sec.fix(c0)
    sec.circle(c0, D.GEAR_WIRE / 2, "wire")
    sec.diameter("wire", D.GEAR_WIRE, show_in="front", id="d")
    p.sweep(sec, s, combine="NewBody", id="wire")
    p.on_sheet("end_plane", on_drawing=False)
    p.drawing(views=[view("front", "Front", (170, 150)), view("iso", "Isometric", (340, 200), scale=(1, 2))],
              scale=(1, 1), format="A3", id="drawing", general_tolerance="±1 (BENT WIRE)",
              notes=C.cut_notes("A3", f"MUSIC WIRE (SPRING STEEL, EN 10270-1 SH) Ø3, CUT {math.ceil(wire_length() + 6)} LONG",
                                "BENT COLD IN A WIRE BENDER, ALL BENDS IN ONE PLANE, R6 ON THE CENTRE LINE",
                                ["BRACKETED: TO WHERE THE CENTRE LINES MEET (SET OUT)",
                                 "AXLE ENDS: FILE A FLAT FOR THE COLLARS' SET SCREWS", "QTY 1 PER AEROPLANE"],
                                process=None))
    return p


def wire_length():
    corners, _ = gear_points()
    tp, arcs = fillet_path(corners, GEAR_BEND_R)
    L = sum(math.hypot(tp[k + 1][0] - tp[k][0], tp[k + 1][1] - tp[k][1]) for k in range(0, len(tp), 2))
    for ta, tb, c, _ in arcs:
        a0 = math.atan2(ta[1] - c[1], ta[0] - c[0]); a1 = math.atan2(tb[1] - c[1], tb[0] - c[0])
        d = abs(a1 - a0); d = min(d, 2 * math.pi - d)
        L += GEAR_BEND_R * d
    return L


PARTS = {"gear_wire": gear_wire}


def bolt_plate():
    """Wing bolt plate: birch ply under the trailing edges' roots and the web, spreading the nylon bolts' pull;
    the two Ø5,5 holes (the bolts drilled on through the trailing edge with it as the guide). Drawn in plan
    (u = y, v = -x from the wing's nose); placed under the wing (z -3 .. 0)."""
    p = Part(material="Birch ply", file="bolt_plate.wpc", title="WING BOLT PLATE")
    x0, x1, w = 150.0, 195.0, 24.0
    s = p.sketch("YZ", id="outline", show_in="front")
    q = [s.point(u, v, f"p{k}") for k, (u, v) in enumerate([(-w, -x0), (w, -x0), (w, -x1), (-w, -x1)])]
    for k in range(4):
        s.line(q[k], q[(k + 1) % 4], f"l{k}")
    s.horizontal("l0"); s.horizontal("l2"); s.vertical("l1"); s.vertical("l3")
    s.symmetric(q[0], q[1], "v")
    s.distance_u(q[0], q[1], 2 * w, id="w")
    s.distance_v(q[3], q[0], x1 - x0, id="l")
    s.distance_v(q[0], s.origin, x0, on_drawing=False)
    h = [s.point(-D.BOLT_Y, -D.BOLT_X, "h0"), s.point(D.BOLT_Y, -D.BOLT_X, "h1")]
    s.circle(h[0], 2.75, "c0"); s.circle(h[1], 2.75, "c1")
    s.diameter("c0", 5.5, id="hole_d"); s.equal("c0", "c1")
    s.symmetric(h[0], h[1], "v")
    s.distance_u(h[0], h[1], 2 * D.BOLT_Y, id="pitch")
    s.distance_v(h[0], q[0], D.BOLT_X - x0, id="hole_x")
    p.extrude(s, 3.0, combine="NewBody", id="plate")
    p.on_sheet("plate", on_drawing=False)
    p.drawing(views=[view("front", "Front", (180, 170))], scale=(2, 1), format="A3", id="drawing",
              general_tolerance="±0,2 (LASER CUT)",
              notes=C.cut_notes("A3", "BIRCH AIRCRAFT PLY 3 mm (3-PLY)", "OUTER GRAIN ACROSS (LEFT-RIGHT)",
                                ["GLUED (EPOXY) UNDER THE TRAILING EDGES' ROOTS AND THE WEB, CENTRED",
                                 "DRILL Ø5,5 ON THROUGH THE TRAILING EDGE WITH THE PLATE AS THE GUIDE",
                                 "QTY 1 PER AEROPLANE"]))
    return p


def dowel():
    """Wing dowel: beech Ø6, 35 long, ends chamfered; epoxied through the leading edge into the dowel block,
    13 standing out ahead to go into F2."""
    p = Part(material="Beech", file="dowel.wpc", title="WING DOWEL", sectioned=False)
    shop.revolve(p, "dowel", [(0, 0), (0, D.DOWEL_D / 2), (35.0, D.DOWEL_D / 2), (35.0, 0)], 0.0)
    shop.sheet(p, (2, 1), (150, 170), (330, 170), notes=[C.note(None, (150, 90), "BEECH DOWEL Ø6 (BOUGHT 1 m), CUT 35, ENDS CHAMFERED", 3.5)])
    return p


PARTS.update({"bolt_plate": bolt_plate, "dowel": dowel})

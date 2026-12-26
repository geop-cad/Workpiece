"""The pod, its canopy, and the strap that holds battery and speed controller. In the aircraft's axes, as wing.py says."""
from common import box, dot, middle, place, ring
from workpiece import Part, axis, datum, profile, topo

NOSE, TAIL = 212.0, -55.0        # the firewall's front and the pod's end: 267 long, printed standing on its nose
AXIS_Z = -26.0                   # the motor's and the boom's axis
WALL = 1.6
BOLTS = [(NOSE - 5.5, 0.0), (35.0, 10.0), (35.0, -10.0), (-20.0, 10.0), (-20.0, -10.0)]     # the canopy's screw, the wing's
SHELF_TOP = -36.0
RECEIVER_Y = 20.5                         # the receiver's back, on its side: against the port wall
ROD_Y = 6.0                              # the elevator's rod where it leaves the pod
FIREWALL = NOSE - 5.5                        # the firewall's inner face
MOTOR_HOLES = [(9.5, 0.0), (-9.5, 0.0), (0.0, 8.0), (0.0, -8.0)]        # y, z about the motor's axis
BOOM_FRONT, BOOM_BOLT = -25.0, -38.0
SERVO = (17.0, -3.0, -26.0)              # the elevator servo: its shaft, and the underside of its ears
STRAP_X = 137.0                           # the battery's strap: its middle

# The pod's cross sections, each open at the top (z = 0): x, how wide, how deep, the corners' radius.
SECTIONS = [(NOSE, 36.0, 50.0, 14.0), (135.0, 46.0, 56.0, 14.0), (5.0, 44.0, 56.0, 14.0), (TAIL, 19.0, 36.0, 9.0)]


def trough(p, plane, id, wide, deep, r):
    """One cross section on a plane square to x: a flat top, upright sides, round corners below."""
    s = p.sketch(plane, id=id)
    b = wide / 2
    up = -1 if deep < 0 else 1            # (deep < 0: standing on z = 0 instead of hanging from it, the canopy's)
    for n, (u, v) in dict(tl=(-b, 0), tr=(b, 0), dl=(-b, up * r - deep), dr=(b, up * r - deep), bl=(r - b, -deep), br=(b - r, -deep),
                          cl=(r - b, up * r - deep), cr=(b - r, up * r - deep)).items():
        s.point(u, v, n)
    s.line("tl", "dl", "left"); s.arc("cl", "dl", "bl", "corner_l", cw=up < 0); s.line("bl", "br", "floor")
    s.arc("cr", "br", "dr", "corner_r", cw=up < 0); s.line("dr", "tr", "right"); s.line("tr", "tl", "top")
    s.vertical("left"); s.vertical("right"); s.horizontal("floor"); s.point_on("tl", "u"); s.point_on("tr", "u")
    s.symmetric("tl", "tr", "v")
    for a, c in (("left", "corner_l"), ("corner_l", "floor"), ("floor", "corner_r"), ("corner_r", "right")):
        s.tangent(a, c)
    s.equal("corner_l", "corner_r")
    s.distance_u("tl", "tr", wide); s.distance_v("tl", "bl", abs(deep)); s.radius("corner_l", r)
    return s


def pod():
    p = Part(auto_dimension=True, material="PLA", title="POD", file="pod.wpc")
    names = ("nose", "chest", "waist", "tail")
    cuts = [trough(p, datum(p.plane("X", x, id=n)), n + "_section", w, d, r) for n, (x, w, d, r) in zip(names, SECTIONS)]
    p.op("Loft", "body", sections=[{"of": profile(c)} for c in cuts])
    # The deck slopes down to the boom behind the wing's bolts.
    d = p.sketch("ZX", id="deck_slope")
    a, b, c = d.polyline([(0, -32), (0, TAIL - 5), (-20, TAIL - 5)], True, "slope").points
    d.vertical(a, b); d.horizontal(b, c); place(d, a, 0, -32); d.distance_v(d.origin, b, 60); d.distance_u(b, c, 20)
    p.cut(d, 60, symmetric=True, id="slope")
    p.shell(p.faces(normal="+Z", at=0), WALL, id="walls")
    # Three bars across, wall to wall: the canopy's screw goes into the first, the wing's into the others.
    # (In the same sketch: the slot the elevator's rod comes out by.)
    b = p.sketch("XY", id="bars_at")
    middle(b, "nose_bar", FIREWALL, 0, 7, 35.4); middle(b, "wing_bar", 35, 0, 10, 47.6); middle(b, "rear_bar", -20, 0, 8, 34.7)
    middle(b, "rod_slot", -48, ROD_Y, 22, 5)
    for k, (x, y) in enumerate(BOLTS):
        dot(b, f"bolt{k}", x, y)
    # (9 deep: the receiver, on its side, goes in under the wing's first one.)
    p.extrude(b, 9, flip=True, combine="Join", areas=[(NOSE - 8, 5), (32, 5), (-22, 5)], id="bars")
    p.cut(b, 18, flip=True, areas=[(-48, ROD_Y)], id="rod_slot")
    p.hole(b, 3, depth=12, point=180, flip=True, kind="Tapped", size="M3", thread_depth=9, id="bolt_threads")
    # The shelf: the speed controller lies in its window, the strap goes through its two slots.
    h = p.sketch(datum(p.plane("Z", SHELF_TOP, id="shelf_top")), id="shelf_outline")
    half(h, "shelf", [(28, 23.4), (70, 24.4), (165, 20.9)])
    middle(h, "window", STRAP_X, 0, 46, 25); box(h, "leads", 113, -12, -34, 24)
    for k, side in enumerate((-1, 1)):
        middle(h, f"slot{k}", STRAP_X, side * 18.3, 17, 2.2)
    p.extrude(h, 2, flip=True, combine="Join", areas=[(40, 0)], id="shelf")
    # A ledge the receiver stands behind, on its side against the port wall; the wing's bar is over it.
    c = p.sketch(datum(p.plane("Z", SHELF_TOP, id="ledge_foot")), id="ledge_at")
    middle(c, "ledge", 50, RECEIVER_Y - 22.6, 40, 2)
    p.extrude(c, 2.4, combine="Join", id="ledge")
    # The elevator servo's deck.
    d = p.sketch(datum(p.plane("Z", SERVO[2], id="deck_top")), id="deck_outline")
    half(d, "deck", [(-7, 19.6), (28, 23.4)])
    middle(d, "servo", SERVO[0] - 5.4, SERVO[1], 23.2, 12.4)
    for k, x in enumerate((-19.25, 8.45)):
        ring(d, f"screw{k}", SERVO[0] + x, SERVO[1], 1.6)
    p.extrude(d, 4, flip=True, combine="Join", areas=[(12, 15)], id="deck")
    # The boom's socket, the bolt across it, and on the same sketch the air's way in, through both flanks.
    t = p.sketch(datum("tail"), id="boom_at")
    ring(t, "socket", 0, AXIS_Z, 14); t.diameter(t.circle("socket_c", 5.1, "boom"), 10.2)
    p.extrude(t, BOOM_FRONT - TAIL, combine="Join", id="socket")
    x = p.sketch("ZX", id="cross_bolt_at")
    ring(x, "boss", AXIS_Z, BOOM_BOLT, 9); x.diameter(x.circle("boss_c", 1.7, "bolt"), 3.4)
    vents = [-14, -22, -30]
    for k, z in enumerate(vents):
        a = x.slot(f"vent{k}", z, 170, 22, 4, upright=True).points
        x.vertical(a[0], a[1]); place(x, a[0], z, 170)
    p.extrude(x, 30, symmetric=True, combine="Join", areas=[(AXIS_Z, BOOM_BOLT), (AXIS_Z + 3, BOOM_BOLT)], id="cross_boss")
    p.cut(x, 20, areas=[(AXIS_Z, BOOM_BOLT)], id="cross_bolt")
    p.cut(x, through=True, symmetric=True, areas=[(z, 180) for z in vents], id="vents")
    p.hole(None, 3, on=p.face(normal="-Y", at=-15), off=[(axis("Z"), AXIS_Z), (axis("X"), BOOM_BOLT)], kind="Tapped", size="M3",
           depth=12, point=180, thread_depth=12, id="cross_thread")
    p.cut(t, BOOM_FRONT - TAIL, areas=[(0, AXIS_Z)], id="boom_bore")
    # The firewall behind the motor made 5.5 thick, with its screws' holes and the one its wires come in by.
    m = p.sketch(datum(p.plane("X", FIREWALL, id="firewall")), id="motor_at")
    ring(m, "pad", 0, AXIS_Z, 32); middle(m, "wires", 0, AXIS_Z - 17.2, 11, 9.6)
    for k, (y, z) in enumerate(MOTOR_HOLES):
        ring(m, f"screw{k}", y, AXIS_Z + z, 3.4)
    p.extrude(m, 4, combine="Join", areas=[(12, AXIS_Z)], id="motor_pad")
    p.cut(m, 10, areas=[(y, AXIS_Z + z) for y, z in MOTOR_HOLES] + [(0, AXIS_Z - 14), (0, AXIS_Z - 18)], id="motor_holes")
    return p


# The canopy's cross sections: x, how wide, how high, the corners' radius.
HOOD = [(NOSE, 36.4, 8.0, 7.0), (150.0, 44.0, 25.0, 17.0), (61.0, 50.4, 22.0, 17.0)]


def canopy():
    p = Part(auto_dimension=True, material="PETG", title="CANOPY", file="canopy.wpc")
    cuts = []
    for n, (x, w, h, r) in zip(("nose", "crown", "back"), HOOD):
        cuts.append(trough(p, datum(p.plane("X", x, id=n)), n + "_section", w, -h, r))
    p.op("Loft", "hood", sections=[{"of": profile(c)} for c in cuts])
    p.shell(p.faces(normal="-Z", at=0), 1.2, id="walls")
    # The tongue that goes under the wing's leading edge, and the screw at the nose.
    t = p.sketch("ZX", id="tongue_line")
    q = t.polyline([(-0.2, 42), (-0.2, 61), (3, 61), (3, 68), (-2.2, 68), (-2.2, 42)], True, "tongue").points
    t.vertical(q[0], q[1]); t.horizontal(q[1], q[2]); t.vertical(q[2], q[3]); t.horizontal(q[3], q[4]); t.vertical(q[4], q[5]); t.horizontal(q[5], q[0])
    place(t, q[0], -0.2, 42); t.distance_v(q[0], q[1], 19); t.distance_v(q[2], q[3], 7); t.distance_u(q[1], q[2], 3.2); t.distance_u(q[5], q[0], 2)
    p.extrude(t, 30, symmetric=True, combine="Join", id="tongue")
    b = p.sketch("XY", id="screw_at")
    middle(b, "boss", NOSE - 7, 0, 12, 10); ring(b, "bolt", FIREWALL, 0, 3.4)
    p.extrude(b, 7, combine="Join", id="screw_boss")
    p.cut(b, through=True, areas=[(FIREWALL, 0)], id="screw_hole")
    h = p.sketch(datum(p.plane("Z", 3, id="screw_seat")), id="head_at")
    ring(h, "head", FIREWALL, 0, 6.5)
    p.cut(h, through=True, id="head_hole")
    return p


def half(s, name, points):
    """An outline symmetric about the x axis, from its port corners (x, y), aft to front, dimensioned."""
    q = [s.point(x, y, f"{name}_p{k}") for k, (x, y) in enumerate(points)]
    r = [s.point(x, -y, f"{name}_s{k}") for k, (x, y) in enumerate(points)]
    for n, side in (("p", q), ("s", r)):
        for k in range(len(side) - 1):
            s.line(side[k], side[k + 1], f"{name}_{n}side{k}")
    for end, k in (("aft", 0), ("front", -1)):
        s.line(q[k], r[k], f"{name}_{end}")
    for k, (x, y) in enumerate(points):
        s.symmetric(q[k], r[k], "u")
        place_u(s, q[k], x); s.distance_v(q[k], r[k], 2 * y)


def place_u(s, p, u):
    if abs(u) < 1e-9: s.point_on(p, "v")
    else: s.distance_u(s.origin, p, abs(u))


if __name__ == "__main__":
    import os, sys
    p = globals()[sys.argv[1]]()
    r = p.build(os.environ["S"] + "/t.wpc", pictures=True, render=True); r.show()
    if len(sys.argv) > 2:
        for b in r.bodies:
            for e in b["edges"]: print(e["name"], [round(x) for x in e["from"]], [round(x) for x in e["to"]])

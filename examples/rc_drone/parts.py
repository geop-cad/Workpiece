"""The printed parts of the drone, and the two small things the library has not: an M2 screw and a strap.

x is forward, y to the left, z up, millimetres. Each part is drawn where it is easiest to draw:
the plates about the middle of the drone, the arm along +x (it is placed at 45 degrees)."""
import os, sys
try:
    import workpiece
except ImportError:  # a source checkout: the package's sources
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
from workpiece import Part, axis, datum, material, topo

HERE = os.path.dirname(os.path.abspath(__file__))
PLATE = 3.0            # both plates
ARM = 12.0             # the arm's height: the room between the plates
REACH = 115.0          # the motor's axis from the middle
BOLTS = (34.0, 50.0)   # the arm's two bolts from the middle, along the arm
MOTOR_CIRCLE = 16.0    # the 2207's four M3 holes
PAD = 4.0              # cut away under the motor: 8 are left
SUNK = 2.2             # the motor screws' heads into it
STACK = 15.25          # half of 30.5 x 30.5
XT60_X, VTX_X, CAMERA_X, RECEIVER_X = -55.0, 44.0, 48.0, 29.5
CAMERA_UP = 13.0       # the camera's screws over the top plate
EAR_Y = 35.0           # the canopy's screws
SOCKET_Z = 9.0         # the battery's socket, midway between the plates
SPACER = 2.2           # under a propeller, whose blades reach lower than its hub
STRAP_Y = 19.75        # the strap's slots


def materials():
    material(HERE, "PETG-CF, black", 1250, colour=(66, 71, 80), roughness=0.6)
    material(HERE, "PET-CF, black", 1290, colour=(50, 53, 60), roughness=0.55)      # stiffer: the arms
    material(HERE, "PETG, orange", 1270, colour=(255, 92, 20), roughness=0.38)
    material(HERE, "Nylon strap", 1100, colour=(24, 24, 26), roughness=0.9, texture="Weave")


def rect(s, prefix, u, v, w, h):
    """A level rectangle, its corners a b c d from the lower left, its sides ab bc cd da."""
    for k, x, y in (("a", u, v), ("b", u + w, v), ("c", u + w, v + h), ("d", u, v + h)):
        s.point(x, y, f"{prefix}_{k}")
    for a, b in ("ab", "bc", "cd", "da"):
        side = s.line(f"{prefix}_{a}", f"{prefix}_{b}", f"{prefix}_{a}{b}")
        s.horizontal(side) if a + b in ("ab", "cd") else s.vertical(side)


def size(s, prefix, w, h):
    """A rectangle's width and height."""
    s.distance_u(f"{prefix}_a", f"{prefix}_b", w)
    s.distance_v(f"{prefix}_b", f"{prefix}_c", h)


def upright(p, long, at, tol=0.6):
    """The straight edges `long` whose middles stand at one of the places (|x|, |y|) `at`."""
    return [topo(n) for n in p.edges(straight=True, where=lambda e: abs(e["length"] - long) < 1e-3 and any(
        abs(abs(e["middle"][0]) - x) < tol and abs(abs(e["middle"][1]) - y) < tol for x, y in at))]


def rim_chamfer(p, z, id, d=0.8):
    p.chamfer([topo(p.edges(on=("Z", z), where=lambda e: abs(abs(e["middle"][0]) - 64) < .01)[0])], d, id=id)


def outline(p):
    """The plates' outline: a quarter of it, mirrored twice."""
    s = p.sketch("XY", id="outline")
    pts = [s.origin, s.point(64, 0, "nose"), s.point(64, 16, "nose_corner"), s.point(50, 32, "front_lobe"),
           s.point(32, 50, "side_lobe"), s.point(14, 40, "waist"), s.point(0, 40, "side")]
    names = ["along", "tip", "taper", "end_of_arm", "back", "flank", "across"]
    for a, b, n in zip(pts, pts[1:] + pts[:1], names):
        s.line(a, b, n)
    s.horizontal("along"); s.vertical("tip"); s.horizontal("flank"); s.vertical("across")
    s.distance_u(s.origin, "nose", 64); s.distance_v("nose", "nose_corner", 16)
    s.distance_u(s.origin, "front_lobe", 50); s.distance_v(s.origin, "front_lobe", 32)
    s.distance_u(s.origin, "side_lobe", 32); s.distance_v(s.origin, "side_lobe", 50)
    s.distance_u("side", "waist", 14); s.distance_v(s.origin, "side", 40)
    p.extrude(s, PLATE, id="plate", combine="NewBody")
    p.mirror("plate", "X", join=True, id="front_and_back")
    p.mirror("plate", "Y", join=True, id="both_sides")
    p.fillet(upright(p, PLATE, [(64, 16), (50, 32), (32, 50)]), 6, id="corners")
    p.fillet(upright(p, PLATE, [(14, 40)]), 20, id="waists")
    p.top = topo(p.faces(normal="+Z", at=PLATE)[0])


def arm_holes(p, access=None, stack=False):
    """Holes on the 45 degree line for an arm's bolts (and one of the stack's), and three times more."""
    s = p.sketch(p.top, id="hole_places")
    s.point(42, 42, "far"); s.line(s.origin, "far", "arm_line", construction=True)
    s.angle("u", "arm_line", 45); s.distance(s.origin, "far", 60)
    for k, r in enumerate(BOLTS):
        d = s.dot(r * .7071, r * .7071, f"bolt{k + 1}")
        s.point_on(d, "arm_line"); s.distance(s.origin, d, r)
    if stack:
        d = s.dot(STACK, STACK, "stack")
        s.point_on(d, "arm_line"); s.distance_u(s.origin, d, STACK)
    p.hole(s, 3.4, id="bolt_holes")
    holes = [p.faces(of="bolt_holes", surface="cylinder")[0]]
    if access:              # a screwdriver's way to the stack's screws
        p.hole(None, access, on=p.top, at=(STACK, STACK), id="driver_hole")
        holes.append(p.faces(of="driver_hole", surface="cylinder")[0])
    p.feature_pattern(holes, 4, about=axis("Z"), id="four_arms")


def square(s, x):
    """A construction square 20 x 20 about (x, 0): the video transmitter's holes."""
    rect(s, "sq", x - 10, -10, 20, 20); s.construction("sq_ab", "sq_bc", "sq_cd", "sq_da")
    size(s, "sq", 20, 20); s.symmetric("sq_a", "sq_d", "u"); s.distance_u(s.origin, "sq_a", x - 10)


def bottom_plate():
    p = Part(auto_dimension=True, material="PETG-CF, black", title="BOTTOM PLATE", file="bottom_plate.wpc")
    outline(p)
    arm_holes(p, access=6.5)
    # The strap's slots, the XT60's opening and a round one to save weight.
    s = p.sketch(p.top, id="opening_places")
    s.diameter(s.circle(s.origin, 14, "middle"), 28)
    rect(s, "slot1", -11, STRAP_Y - 1.75, 22, 3.5); rect(s, "slot2", -11, -STRAP_Y - 1.75, 22, 3.5)
    size(s, "slot1", 22, 3.5); size(s, "slot2", 22, 3.5);
    s.symmetric("slot1_a", "slot1_b", "v"); s.symmetric("slot2_a", "slot2_b", "v")
    s.distance_v(s.origin, "slot1_a", 18); s.distance_v(s.origin, "slot2_d", 18)
    for k, y in (("left", EAR_Y), ("right", -EAR_Y)):      # to the canopy's nuts, from below
        s.circle(s.point(0, y, f"nut_{k}_at"), 3.75, f"nut_{k}")
        s.point_on(f"nut_{k}_at", "v"); s.distance_v(s.origin, f"nut_{k}_at", EAR_Y)
    s.diameter("nut_left", 7.5); s.equal("nut_left", "nut_right")
    p.cut(s, through=True, id="openings")
    # A wall at the back for the battery's socket: the socket fits between the plates.
    s = p.sketch(p.top, id="wall_foot")
    rect(s, "wall", XT60_X, -14, 3, 28); size(s, "wall", 3, 28); s.symmetric("wall_a", "wall_d", "u"); s.distance_u("wall_a", s.origin, 55)
    p.extrude(s, ARM, id="socket_wall")
    s = p.sketch(topo(p.faces(of="socket_wall", normal="-X", at=XT60_X)[0]), id="socket_places")     # u is -y, v is z
    rect(s, "socket", -7.25, 5, 14.5, 8); size(s, "socket", 14.5, 8); s.symmetric("socket_a", "socket_b", "v"); s.distance_v(s.origin, "socket_a", 5)
    for k, u in (("left", -10), ("right", 10)):
        s.circle(s.point(u, SOCKET_Z, f"{k}_at"), 1.45, k); s.distance_v(s.origin, f"{k}_at", SOCKET_Z)
    s.symmetric("left_at", "right_at", "v"); s.distance_u("left_at", "right_at", 20); s.diameter("left", 2.9); s.equal("left", "right")
    p.cut(s, 3, id="socket_opening")
    # Four posts for the video transmitter.
    s = p.sketch(p.top, id="post_places")
    square(s, VTX_X)
    for k in "abcd":
        s.circle(f"sq_{k}", 3, f"post_{k}")
        s.diameter("post_a", 6) if k == "a" else s.equal("post_a", f"post_{k}")
    p.extrude(s, 3, id="posts")
    s = p.sketch(topo(p.faces(normal="+Z", at=PLATE + 3)[0]), id="post_hole_places")
    square(s, VTX_X)
    for k, c in dict(a=(34, -10), b=(54, -10), c=(54, 10), d=(34, 10)).items():
        s.coincident(s.dot(*c, f"hole_{k}"), f"sq_{k}")
    p.hole(s, 2, depth=5, point=180, id="post_holes")
    rim_chamfer(p, 0.0, "lower_rim")
    return p


def top_plate():
    p = Part(auto_dimension=True, material="PETG-CF, black", title="TOP PLATE", file="top_plate.wpc")
    outline(p)
    arm_holes(p, stack=True)
    # Openings: the middle, the battery's wires, the canopy's screws, the camera's wire, a tie's slots.
    s = p.sketch(p.top, id="opening_places")
    s.diameter(s.circle(s.origin, 11, "middle"), 22)
    s.circle(s.point(-38, 0, "wires_at"), 8.5, "wires"); s.diameter("wires", 17)
    s.point_on("wires_at", "u"); s.distance_u("wires_at", s.origin, 38)
    for k, y in (("left", EAR_Y), ("right", -EAR_Y)):
        s.circle(s.point(0, y, f"ear_{k}_at"), 1.7, f"ear_{k}")
        s.point_on(f"ear_{k}_at", "v"); s.distance_v(s.origin, f"ear_{k}_at", EAR_Y)
    s.diameter("ear_left", 3.4); s.equal("ear_left", "ear_right")
    for k, y in (("camera", 5), ("video", -5)):
        s.circle(s.point(41, y, f"{k}_at"), 3, k); s.distance_u(s.origin, f"{k}_at", 41)
    s.symmetric("camera_at", "video_at", "u"); s.distance_v("video_at", "camera_at", 10); s.diameter("camera", 6); s.equal("camera", "video")
    for k, y in (("tie1", 11.5), ("tie2", -14.0)):
        rect(s, k, RECEIVER_X - 2.5, y, 5, 2.5); size(s, k, 5, 2.5); s.distance_u(s.origin, f"{k}_a", 27)
    s.distance_v(s.origin, "tie1_a", 11.5); s.distance_v(s.origin, "tie2_d", 11.5)
    p.cut(s, through=True, id="openings")
    # A frame about the receiver.
    s = p.sketch(p.top, id="tray_outline")
    rect(s, "in", RECEIVER_X - 5.75, -9.25, 11.5, 18.5); rect(s, "out", RECEIVER_X - 6.95, -10.45, 13.9, 20.9)
    size(s, "in", 11.5, 18.5); s.symmetric("in_a", "in_d", "u"); s.distance_u(s.origin, "in_a", 23.75)
    for side in ("ab", "bc", "cd", "da"):
        s.point_line(f"in_{side[0]}", f"out_{side}", 1.2)
    p.extrude(s, 2, id="tray")
    # Its wire leaves low: a notch under it, out to the tie's slot.
    s = p.sketch(p.top, id="notch_outline")
    rect(s, "notch", RECEIVER_X - 2.5, -11.5, 5, 4); size(s, "notch", 5, 4); s.distance_u(s.origin, "notch_a", 27); s.distance_v("notch_a", s.origin, 11.5)
    p.cut(s, through=True, symmetric=True, id="notch")
    # The camera's cheeks: one, and its mirror image.
    s = p.sketch(p.top, id="cheek_foot")
    rect(s, "foot", CAMERA_X - 6, 9.6, 12, 3); size(s, "foot", 12, 3)
    s.distance_u(s.origin, "foot_a", 42); s.distance_v(s.origin, "foot_a", 9.6)
    p.extrude(s, 19, id="cheek")
    p.fillet([topo(n) for n in p.edges(on=("Z", PLATE + 19), straight=True, where=lambda e: abs(e["length"] - 3) < .01)], 5.5, id="cheek_round")
    s = p.sketch(topo(p.faces(normal="+Y", at=12.6)[0]), id="camera_place")
    d = s.dot(-CAMERA_X, PLATE + CAMERA_UP, "screw")
    s.distance_u(s.origin, d, CAMERA_X); s.distance_v(s.origin, d, PLATE + CAMERA_UP)
    p.hole(s, 2.2, depth=3, point=180, id="camera_hole")
    p.fillet([topo(n) for n in p.edges(on=("Z", PLATE), straight=True, where=lambda e: abs(e["middle"][1] - 12.6) < .01 and e["length"] > 11)], 2.5, id="cheek_root", tangent=False)
    p.feature_mirror([p.faces(of="cheek", normal="+Y")[0], p.faces(of="cheek_round")[0], p.faces(of="camera_hole")[0], p.faces(of="cheek_root")[0]], "Y", id="other_cheek")
    rim_chamfer(p, PLATE, "upper_rim")
    return p


def arm():
    p = Part(auto_dimension=True, material="PET-CF, black", title="ARM", file="arm.wpc")
    s = p.sketch("XY", id="outline")
    s.point(REACH, 0, "motor")
    for n, x, y in (("tip", 26, 5), ("root", 30, 10), ("taper", 58, 10), ("end", 102, 8)):
        s.point(x, y, n + "_left"); s.point(x, -y, n + "_right"); s.symmetric(n + "_left", n + "_right", "u")
    s.line("tip_right", "tip_left", "tip")
    for a, b, n in (("tip", "root", "point"), ("root", "taper", "side"), ("taper", "end", "slope")):
        for k in ("_left", "_right"):
            s.line(a + k, b + k, n + k)
    s.arc("motor", "end_right", "end_left", "round")
    s.distance_u(s.origin, "motor", REACH); s.radius("round", 15); s.horizontal("side_left")
    s.distance_u(s.origin, "tip_left", 26); s.distance_v("tip_right", "tip_left", 10)
    s.distance_u(s.origin, "root_left", 30); s.distance_v("root_right", "root_left", 20)
    s.distance_u(s.origin, "taper_left", 58); s.distance_v("end_right", "end_left", 16)
    p.extrude(s, ARM, id="arm", combine="NewBody")
    p.fillet(upright(p, ARM, [(102.3, 8)]), 12, id="necks", tangent=False)
    p.fillet(upright(p, ARM, [(58, 10)]), 40, id="shoulders", tangent=False)
    # Thinner towards the motor, from below.
    s = p.sketch("ZX", id="underside")
    s.point(0, 72, "start"); s.point(PAD, 98, "pad"); s.point(PAD, 132, "past"); s.point(0, 132, "below")
    s.line("start", "pad", "slope"); s.line("pad", "past", "flat"); s.line("past", "below", "far_end"); s.line("below", "start", "bottom")
    s.vertical("flat"); s.vertical("bottom"); s.horizontal("far_end"); s.point_on("start", "v")
    s.distance_v(s.origin, "start", 72); s.distance_v(s.origin, "pad", 98); s.distance_v(s.origin, "past", 132); s.distance_u(s.origin, "pad", PAD)
    p.cut(s, through=True, symmetric=True, id="undercut")
    top = topo(p.faces(normal="+Z", at=ARM)[0])
    # The motor's wires lie in a groove.
    s = p.sketch(top, id="groove_outline")
    s.slot("g", 67, 0, 34.5, 7)
    s.point_on("g_c0", "u"); s.horizontal("g_c0", "g_c1"); s.distance_u(s.origin, "g_c0", 67)
    p.cut(s, 3, id="groove")
    s = p.sketch(top, id="bolt_places")
    for k, r in enumerate(BOLTS):
        d = s.dot(r, 0, f"bolt{k + 1}"); s.point_on(d, "u"); s.distance_u(s.origin, d, r)
    p.hole(s, 3.4, id="bolt_holes")
    # The motor's screws, their heads sunk in the pad's underside, and a hole under its shaft.
    pad = topo(p.faces(normal="-Z", at=PAD)[0])
    s = p.sketch(pad, id="motor_places")
    s.circle(s.point(REACH, 0, "motor"), MOTOR_CIRCLE / 2, "circle", construction=True)
    s.point_on("motor", "u"); s.distance_u(s.origin, "motor", REACH); s.diameter("circle", MOTOR_CIRCLE)
    for k, (du, dv) in enumerate(((8, 0), (0, 8), (-8, 0), (0, -8))):
        s.dot(REACH + du, dv, f"m{k + 1}"); s.point_on(f"m{k + 1}", "circle")
    s.point_on("m1", "u"); s.point_on("m3", "u"); s.vertical("motor", "m2"); s.vertical("motor", "m4")
    p.hole(s, 3.4, kind="Counterbore", head=6.5, head_depth=SUNK, id="motor_holes")
    s = p.sketch(pad, id="shaft_place")
    d = s.dot(REACH, 0, "shaft"); s.point_on(d, "u"); s.distance_u(s.origin, d, REACH)
    p.hole(s, 8, id="shaft_hole")
    return p


def skid():
    p = Part(auto_dimension=True, material="PETG-CF, black", title="SKID", file="skid.wpc")
    inner = p.plane("Y", 28, id="inner_side")
    s = p.sketch(datum(inner), id="frame_outline")     # u is z, v is x
    for n, c in dict(tf=(0, 42), tb=(0, -42), bb=(-44, -54), bf=(-44, 54), itf=(-6, 34), itb=(-6, -34), ibb=(-39, -43), ibf=(-39, 43)).items():
        s.point(*c, n)
    for a, b, n in (("tf", "tb", "top"), ("tb", "bb", "rear"), ("bb", "bf", "runner"), ("bf", "tf", "front")):
        s.line(a, b, n); s.line("i" + a, "i" + b, "in_" + n); s.parallel("in_" + n, n)
    s.point_on("tf", "v"); s.symmetric("tf", "tb", "u"); s.symmetric("bf", "bb", "u")
    s.distance_v("tb", "tf", 84); s.distance_v("bb", "bf", 108); s.distance_u("bf", "tf", 44)
    s.point_line("itf", "top", 6); s.point_line("ibf", "runner", 5); s.point_line("itf", "front", 7); s.point_line("itb", "rear", 7)
    p.extrude(s, 3.5, id="frame", combine="NewBody")
    up = lambda x, z: [topo(n) for n in p.edges(straight=True, where=lambda e: abs(e["length"] - 3.5) < .01 and abs(abs(e["middle"][0]) - x) < 3 and abs(e["middle"][2] - z) < 1)]
    p.fillet(up(54, -44), 12, id="toes")
    p.fillet(up(34.5, -6) + up(43.5, -39), 7, id="window_corners")
    # The ears that the arms' outer bolts go through.
    s = p.sketch("XY", id="ear_outline")
    rect(s, "ear", 28, 29, 14, 13.5); size(s, "ear", 14, 13.5); s.distance_u(s.origin, "ear_a", 28); s.distance_v(s.origin, "ear_a", 29)
    p.extrude(s, 3, flip=True, id="ear")
    p.fillet([topo(n) for n in p.edges(straight=True, where=lambda e: abs(e["length"] - 3) < .01 and e["middle"][1] > 42)], 6, id="ear_corners")
    under = topo(p.faces(normal="-Z", at=-3)[0])
    s = p.sketch(under, id="bolt_place")
    s.point(42, -42, "far"); s.line(s.origin, "far", "arm_line", construction=True); s.angle("arm_line", "u", 45); s.distance(s.origin, "far", 60)
    d = s.dot(35.36, -35.36, "bolt"); s.point_on(d, "arm_line"); s.distance(s.origin, d, BOLTS[1])
    p.hole(s, 3.4, id="bolt_hole")
    p.feature_mirror([p.faces(of="ear", normal="+Y")[0], p.faces(of="ear_corners")[0], p.faces(of="bolt_hole")[0]], "X", id="rear_ear")
    p.fillet([topo(n) for n in p.edges(on=("Z", -3.0), straight=True, where=lambda e: abs(e["middle"][1] - 31.5) < .01)], 1, id="ear_roots", tangent=False)
    return p


def canopy():
    p = Part(auto_dimension=True, material="PETG, orange", title="CANOPY", file="canopy.wpc")
    s = p.sketch("ZX", id="side_view")               # u is z, v is x: the nose up
    for n, c in dict(tail_low=(0, -64), nose_low=(0, 65), brow=(32.8, 49.7), crown=(32.8, 20), tail_high=(16, -64), roof_centre=(-185.6, 20)).items():
        s.point(*c, n)
    s.line("tail_low", "nose_low", "base"); s.line("nose_low", "brow", "windshield"); s.line("brow", "crown", "roof")
    s.arc("roof_centre", "tail_high", "crown", "back"); s.line("tail_high", "tail_low", "tail")
    s.point_on("tail_low", "v"); s.point_on("nose_low", "v"); s.vertical("roof"); s.horizontal("tail"); s.tangent("roof", "back")
    s.distance_v("tail_low", s.origin, 64); s.distance_v(s.origin, "nose_low", 65); s.distance_v(s.origin, "crown", 20)
    s.distance_u("nose_low", "crown", 32.8); s.distance_u("tail_low", "tail_high", 16); s.angle("windshield", "u", 25)
    p.extrude(s, 80, symmetric=True, id="body", combine="NewBody")
    s = p.sketch("XY", id="top_view")
    N = [("nose", 66, 13), ("front", 24, 30), ("rear", -24, 30), ("tail", -65, 13)]
    for n, x, y in N:
        s.point(x, y, n + "_l"); s.point(x, -y, n + "_r"); s.symmetric(n + "_l", n + "_r", "u")
    for (a, *_), (b, *_) in zip(N, N[1:]):
        s.line(a + "_l", b + "_l"); s.line(a + "_r", b + "_r")
    s.line("nose_r", "nose_l"); s.line("tail_l", "tail_r")
    s.horizontal("front_l", "rear_l"); s.symmetric("front_l", "rear_l", "v"); s.distance_u("rear_l", "front_l", 48); s.distance_v("front_r", "front_l", 60)
    s.distance_v("nose_r", "nose_l", 26); s.distance_v("tail_r", "tail_l", 26); s.distance_u(s.origin, "nose_l", 66); s.distance_u("tail_l", s.origin, 65)
    p.extrude(s, 40, combine="Intersect", id="plan")
    # Facets round the roof, like a cut stone's, then hollow from below.
    roof = p.edges(where=lambda e: min(e["from"][2], e["to"][2]) > 15.9 and abs(e["middle"][1]) > .1)
    p.chamfer([topo(n) for n in roof], 6, id="facets", tangent=False)
    p.shell(p.faces(normal="-Z", at=0), 1.6, id="hollow")
    # The ears it is screwed down by.
    s = p.sketch("XY", id="ear_outline")
    s.slot("ear", 0, 30, 5, 10, upright=True); s.point_on("ear_c0", "v"); s.point_on("ear_c1", "v"); s.distance_v(s.origin, "ear_c0", 30)
    p.extrude(s, 3, id="ear")
    s = p.sketch(topo(p.faces(of="ear", normal="+Z", at=3)[0]), id="ear_hole_place")
    d = s.dot(0, EAR_Y, "screw"); s.point_on(d, "v"); s.distance_v(s.origin, d, EAR_Y)
    p.hole(s, 3.4, depth=3, point=180, id="ear_hole")
    p.feature_mirror([p.faces(of="ear", normal="+Z", at=3)[0], p.faces(of="ear_hole")[0]], "Y", id="other_ear")
    # Through both sides: arches for the motors' wires, and gills.
    s = p.sketch("ZX", id="side_openings")
    for k, v in (("front", 6), ("rear", -18)):
        rect(s, k, 0, v, 11, 12); size(s, k, 11, 12)
    s.point_on("front_a", "v"); s.point_on("rear_a", "v"); s.distance_v(s.origin, "front_a", 6); s.distance_v("rear_d", s.origin, 6)
    p.cut(s, through=True, symmetric=True, id="arches")
    s = p.sketch("ZX", id="gill_outline")
    s.slot("gill", 13.5, 14, 7, 2.6); s.distance_u(s.origin, "gill_c0", 13.5); s.distance_v(s.origin, "gill_c0", 14); s.angle("gill_la", "u", 25)
    p.cut(s, through=True, symmetric=True, id="gill")
    p.feature_pattern([p.faces(of="gill", surface="cylinder")[0]], 5, along=axis("X"), spacing=-7, id="gills")
    # The camera looks out of the windshield, the video antenna's socket out of the tail.
    front = p.faces(where=lambda f: f["flat"] and f["normal"][0] > .85 and f["normal"][2] > .3)[0]
    s = p.sketch(topo(front), id="window")
    s.project("sill", p.edges(of="body", on=("Z", 0.0), where=lambda e: abs(e["middle"][0] - 65) < .01)[0])
    s.point(0, -8.5, "lens"); s.diameter(s.circle("lens", 8, "rim"), 16); s.point_on("lens", "v"); s.point_line("lens", "sill", 19)
    p.cut(s, 12, id="lens_window")
    s = p.sketch(topo(p.faces(normal="-X", at=-64)[0]), id="antenna_place")
    d = s.dot(0, 6, "socket"); s.point_on(d, "v"); s.distance_v(s.origin, d, 6)
    p.hole(s, 6.5, depth=4, point=180, id="antenna_hole")
    return p


def m2_screw():
    p = Part(auto_dimension=True, material="Stainless steel", title="M2 x 6 CAP SCREW", file="m2_screw.wpc")
    s = p.sketch("ZX", id="half_section")            # u is z, v is x
    P = [("top", 2, 0), ("head_top", 2, 1.9), ("head_low", 0, 1.9), ("neck", 0, 1), ("end_rim", -6, 1), ("end", -6, 0)]
    for k, *c in P: s.point(*c, k)
    n = [k for k, *_ in P]
    for a, b, l in zip(n, n[1:] + n[:1], ("face", "head", "seat", "shank", "point", "middle")): s.line(a, b, l)
    s.vertical("face"); s.horizontal("head"); s.vertical("seat"); s.horizontal("shank"); s.vertical("point")
    s.point_on("top", "u"); s.point_on("end", "u"); s.point_on("neck", "v")
    s.distance_u("neck", "head_top", 2); s.distance_u("end_rim", "neck", 6); s.distance_v("top", "head_top", 1.9); s.distance_v("end", "end_rim", 1)
    p.revolve(s, about="u", id="screw")
    s = p.sketch(topo(p.faces(normal="+Z", at=2)[0]), id="socket_outline")
    s.diameter(s.circle(s.origin, .8, "socket"), 1.6)
    p.cut(s, 1, id="socket")
    return p


def prop_spacer():
    p = Part(auto_dimension=True, material="Aluminium", title="PROPELLER SPACER 5 x 9 x 2.2", file="prop_spacer.wpc")
    s = p.sketch("XY", id="ring")
    s.diameter(s.circle(s.origin, 4.5, "outside"), 9); s.diameter(s.circle(s.origin, 2.5, "bore"), 5)
    p.extrude(s, SPACER, id="spacer", combine="NewBody")
    return p


def strap():
    p = Part(auto_dimension=True, material="Nylon strap", title="BATTERY STRAP 20 mm", file="strap.wpc")
    s = p.sketch("YZ", id="loop")
    rect(s, "in", -18.2, -36.4, 36.4, 39.5); rect(s, "out", -19.7, -37.9, 39.4, 42.5)
    size(s, "in", 36.4, 39.5); s.symmetric("in_a", "in_b", "v"); s.distance_v(s.origin, "in_d", 3.1)
    for a in ("ab", "bc", "cd", "da"): s.point_line(f"in_{a[0]}", f"out_{a}", 1.5)
    p.extrude(s, 20, symmetric=True, id="strap", combine="NewBody")
    return p


ALL = dict(arm=arm, bottom_plate=bottom_plate, top_plate=top_plate, skid=skid, canopy=canopy, m2_screw=m2_screw, prop_spacer=prop_spacer, strap=strap)
if __name__ == "__main__":
    materials()
    for name in sys.argv[1:] or ALL:
        p = ALL[name]()
        r = p.build(os.path.join(HERE, name + ".wpc"), render=True, pictures=True)
        r.show()

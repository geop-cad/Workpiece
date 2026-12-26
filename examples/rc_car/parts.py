"""The made parts of the car: six prints, a wing, and the stock cut to length."""
from common import *


def chassis():
    """The floor: one half drawn, mirrored; pods, a narrow waist between the front wheels, the arms the
    lower kingpins go through, four columns that carry the steering brace."""
    p = Part(auto_dimension=True, material="PETG graphite", title="CHASSIS", file="chassis.wpc")
    s = p.sketch("XY", id="floor_sketch")
    outline(s, "o", [(-76, 0), (-76, 52), (-66, 58), (52, 58), (62, 38), (88, 38), (98, 46), (98, 56), (112, 56), (112, 46),
                     (122, 34), (140, 34), (140, 0)])
    p.extrude(s, 3.5, "NewBody", id="floor")
    p.fillet(upright_edges(p, [(98, 56), (112, 56)]), 6.5, id="arm_ends")
    p.fillet(upright_edges(p, [(-66, 58), (52, 58), (62, 38), (88, 38), (122, 34), (140, 34)]), 8, id="corners")
    # What stands on the floor: the battery's rail and front stop, the lug under the knuckle, the columns.
    s = p.sketch(datum(p.plane("Z", 3.5, id="deck")), id="tray_sketch")
    outline(s, "rail", [(-46, 24), (56, 24), (56, 26), (-46, 26)])
    outline(s, "stop", [(71, 0), (73.5, 0), (73.5, 20), (71, 20)])
    p.extrude(s, 9, id="tray")
    s = p.sketch(datum("deck"), id="column_sketch")
    circle(s, 68, 30, 10), circle(s, 125, 18, 10)
    p.extrude(s, 32, id="columns")
    s = p.sketch(datum("deck"), id="lug_sketch")
    circle(s, 105, 49, 13)
    p.extrude(s, 2, id="lug")
    p.fillet(p.edges(on=("Z", 3.5), of="columns", straight=False), 2.5, id="column_feet")
    # Holes.
    s = p.sketch("XY", id="frame_hole_sketch")
    dots(s, [(-72, 46), (-60, 47)])
    p.hole(s, 3.4, id="frame_holes")
    s = p.sketch("XY", id="kingpin_sketch")
    dots(s, [(105, 49)])
    p.hole(s, 3.2, kind="Countersink", head=6.8, head_angle=90, id="kingpin_hole")
    s = p.sketch(topo(p.faces(normal="+Z", at=35.5)[0]), id="column_hole_sketch")
    dots(s, [(68, 30), (125, 18)])
    p.hole(s, 2.5, depth=14, kind="Tapped", size="M3", thread_depth=12, id="column_holes")
    s = p.sketch("XY", id="slot_sketch")
    outline(s, "strap", [(-10.5, 26), (10.5, 26), (10.5, 29), (-10.5, 29)])
    outline(s, "w1", [(-40, 0), (-14, 0), (-14, 17), (-40, 17)])
    outline(s, "w2", [(16, 0), (56, 0), (56, 17), (16, 17)])
    p.cut(s, 3.5, id="windows")
    p.fillet(upright_edges(p, [(-40, 17), (-14, 17), (16, 17), (56, 17)]), 8, id="window_corners")
    p.mirror("floor", "Y", join=True, id="other_half")
    s = p.sketch("XY", id="driver_hole_sketch")
    dots(s, [(84, 0)])
    p.hole(s, 8, id="driver_hole")
    return p


def drive_frame():
    """The rear: both axle bearings, the motor's wall and the wing's masts in one print, so that the gears'
    distance is the printer's and nobody's screwing. Its origin is under the rear axle."""
    p = Part(auto_dimension=True, material="PETG graphite", title="DRIVE FRAME", file="drive_frame.wpc")
    s = p.sketch("XY", id="base_sketch")
    outline(s, "o", [(-23, -52), (55, -52), (55, -25), (35, -25), (35, 25), (55, 25), (55, 52), (-23, 52)])
    outline(s, "gear", [(-11, 5.5), (11, 5.5), (11, 12), (-11, 12)])
    p.extrude(s, 4, "NewBody", id="base")
    # A bearing housing: an arch that stands on the bed, so that nothing under it needs support.
    s = p.sketch(datum(p.plane("Y", 46, id="side")), id="housing_sketch")
    a, b, c, d, m = s.point(0, -14), s.point(0, 14), s.point(17, 14), s.point(17, -14), s.point(17, 0)
    s.line(a, b, "foot"), s.line(b, c, "l1"), s.arc(m, d, c, "top"), s.line(d, a, "l2")
    s.vertical("foot"), s.horizontal("l1"), s.horizontal("l2"), s.point_on(m, "u"), s.point_on(a, "v")
    s.distance_u(s.origin, m, 17), s.tangent("l1", "top"), s.tangent("l2", "top"), s.radius("top", 14)
    p.extrude(s, 13.8, id="housing")
    s = p.sketch(datum("side"), id="mast_sketch")
    outline(s, "o", [(0, -23), (0, 14), (24, 14), (76, -16), (76, -44)])
    outline(s, "w", [(38, -25), (38, -3), (66, -18), (66, -34)])
    p.extrude(s, 6, id="mast")
    p.fillet(upright_edges(p, [(-25, 38), (-3, 38), (-18, 66), (-34, 66)], axis_=1), 4, id="mast_window")
    s = p.sketch(topo(p.faces(normal="+Y", at=59.8)[0]), id="bore_sketch")
    s.point_on(s.dot(0, 17, "h"), "v"), s.distance_v(s.origin, "h", 17)
    p.hole(s, 14, depth=13.8, kind="Counterbore", head=22, head_depth=7, point=180, id="bearing_bore")
    s = p.sketch(topo(p.faces(normal="+Z", at=76)[0]), id="wing_hole_sketch")
    dots(s, [(-30, 49)])
    p.hole(s, 2.5, depth=14, kind="Tapped", size="M3", thread_depth=12, id="wing_holes")
    first = lambda step: p.faces(of=step)[0]
    p.feature_mirror([first("housing"), first("mast"), first("mast_window"), first("bearing_bore"), first("wing_holes")], "Y",
                     id="other_side")
    # The motor's wall: the motor drops in from above, two screws beside its shaft hold it.
    s = p.sketch(datum(p.plane("Y", 1.5, id="motor_face")), id="wall_sketch")
    outline(s, "o", [(0, -20), (0, 20), (43, 15), (43, -15)])
    p.extrude(s, 4, id="motor_wall")
    p.fillet(upright_edges(p, [(15, 43), (-15, 43)], axis_=1), 5, id="wall_corners")
    s = p.sketch(datum("motor_face"), id="motor_cut_sketch")
    circle(s, 17, 0, 12, "axle")
    circle(s, 35.1, 8.5, 2.7), circle(s, 35.1, -8.5, 2.7)
    a, b, c, d, m = s.point(35.1, 3.3), s.point(48, 3.3), s.point(48, -3.3), s.point(35.1, -3.3), s.point(35.1, 0)
    s.line(a, b, "k1"), s.line(b, c, "k2"), s.line(c, d, "k3"), s.arc(m, a, d, "round")
    s.horizontal("k1"), s.horizontal("k3"), s.vertical("k2"), s.point_on(m, "u"), s.tangent("k1", "round"), s.tangent("k3", "round")
    s.radius("round", 3.3), s.distance_u(s.origin, m, 35.1), s.distance_u(s.origin, b, 48)
    p.cut(s, 4, id="motor_slot")
    # Bosses for the rear screws; posts, tapped from below for the front ones and from above for the body's.
    s = p.sketch(p.face(normal="+Z", at=4), id="boss_sketch")
    circle(s, 33, 46, 10), circle(s, 33, -46, 10)
    p.extrude(s, 9, id="bosses")
    s = p.sketch(datum(p.plane("Z", 4, id="floor_top")), id="post_sketch")
    circle(s, 45, 47, 10), circle(s, 45, -47, 10)
    p.extrude(s, 31, id="posts")
    s = p.sketch("XY", id="screw_hole_sketch")
    dots(s, [(33, 46), (33, -46), (45, 47), (45, -47)])
    p.hole(s, 2.5, depth=11, kind="Tapped", size="M3", thread_depth=9, id="screw_holes")
    s = p.sketch(topo(p.faces(normal="+Z", at=35)[0]), id="body_hole_sketch")
    dots(s, [(45, 47), (45, -47)])
    p.hole(s, 2.5, depth=10, kind="Tapped", size="M3", thread_depth=8, id="body_holes")
    p.fillet(p.edges(on=("Z", 4), where=lambda e: abs(e["middle"][1] - 1.5) < 0.01 and e["length"] > 20), 4, id="wall_foot")
    p.fillet(upright_edges(p, [(55, 52), (55, -52)]), 4, id="corners")
    return p


def steering_brace():
    """The upper kingpins, the servo and the body's front posts, on the chassis's four columns. Its origin
    is on the front axle's middle."""
    p = Part(auto_dimension=True, material="PETG teal", title="STEERING BRACE", file="steering_brace.wpc")
    s = p.sketch("XY", id="plate_sketch")
    outline(s, "o", [(25, 0), (25, 23), (14, 28), (7, 40), (7, 56), (-7, 56), (-7, 40), (-17, 36), (-43, 36), (-43, 25), (-33, 25), (-33, 0)])
    p.extrude(s, 5, "NewBody", id="plate")
    p.fillet(upright_edges(p, [(7, 56), (-7, 56)]), 6.5, id="arm_ends")
    p.fillet(upright_edges(p, [(25, 23), (14, 28), (7, 40), (-7, 40), (-17, 36), (-43, 36)]), 5, id="corners")
    p.fillet(upright_edges(p, [(-43, 25), (-33, 25)]), 3, id="notch_corners")
    s = p.sketch("XY", id="window_sketch")
    outline(s, "servo", [(-12.3, 0), (17.3, 0), (17.3, 6.8), (-12.3, 6.8)])
    outline(s, "light", [(-26, 0), (-18, 0), (-18, 7), (-26, 7)])
    p.cut(s, 5, id="windows")
    p.fillet(upright_edges(p, [(-26, 7), (-18, 7)]), 3, id="window_corners")
    s = p.sketch("XY", id="hole_sketch")
    dots(s, [(20, 18), (-37, 30)])
    p.hole(s, 3.4, id="screw_holes")
    s = p.sketch(p.face(normal="+Z", at=5), id="kingpin_sketch")
    dots(s, [(0, 49)])
    p.hole(s, 3.2, kind="Countersink", head=6.8, head_angle=90, id="kingpin_hole")
    s = p.sketch(p.face(normal="+Z", at=5), id="post_sketch")
    circle(s, -27, 14, 9)
    p.extrude(s, 10, id="post")
    s = p.sketch(topo(p.faces(normal="+Z", at=15)[0]), id="post_hole_sketch")
    dots(s, [(-27, 14)])
    p.hole(s, 2.5, depth=12, kind="Tapped", size="M3", thread_depth=10, id="post_hole")
    p.mirror("plate", "Y", join=True, id="other_half")
    s = p.sketch("XY", id="servo_hole_sketch")
    dots(s, [(-14.75, 0), (19.75, 0)])
    p.hole(s, 2.5, kind="Tapped", size="M3", thread_through=True, id="servo_holes")
    p.chamfer([e for e in p.edges(on=("Z", 5)) if e in p.edges(on=("Z", 5), of="plate")][:1], 0.8, id="top_edge")
    return p


def knuckle():
    """The steering knuckle. Alike above and below, so the right one is the left one turned over. Its origin is
    where the kingpin's axis crosses the wheel's."""
    p = Part(auto_dimension=True, material="PETG teal", title="KNUCKLE", file="knuckle.wpc")
    s = p.sketch("ZX", id="block_sketch")
    middle_rect(s, "o", 0, 0, 30, 28)
    p.extrude(s, 21.5, "NewBody", symmetric=True, id="block")
    p.fillet(upright_edges(p, [(14, 15), (14, -15), (-14, 15), (-14, -15)], axis_=1), 5, id="corners")
    s = p.sketch("XY", id="arm_sketch")
    outline(s, "o", [(-25.5, -9.5), (-13, -9.5), (-13, -0.5), (-25.5, -0.5)])
    p.extrude(s, 6, symmetric=True, id="arm")
    p.fillet(upright_edges(p, [(-25.5, -9.5), (-25.5, -0.5)]), 4.4, id="arm_end")
    s = p.sketch(p.face(normal="+Y", at=10.75), id="bore_sketch")
    s.coincident(s.dot(0, 0), s.origin)
    p.hole(s, 12, kind="Counterbore", head=22, head_depth=7, id="bearing_bore")
    s = p.sketch(p.face(normal="-Y", at=-10.75), id="inner_bore_sketch")
    s.coincident(s.dot(0, 0), s.origin)
    p.hole(s, 22, depth=7, point=180, id="inner_bore")
    s = p.sketch(p.face(normal="+Z", at=15), id="kingpin_sketch")
    s.coincident(s.dot(0, 0), s.origin)
    p.hole(s, 2.5, depth=8, kind="Tapped", size="M3", thread_depth=7, id="kingpin_hole")
    p.feature_mirror([p.faces(of="kingpin_hole")[0]], "Z", id="other_kingpin_hole")
    s = p.sketch(topo(p.faces(normal="+Z", at=3)[0]), id="pivot_sketch")
    dots(s, [(-21, -5)])
    p.hole(s, 2.5, kind="Tapped", size="M3", thread_through=True, id="pivot_hole")
    return p


def tie_rod():
    p = Part(auto_dimension=True, material="PETG teal", title="TIE ROD", file="tie_rod.wpc")
    s = p.sketch("XY", id="bar_sketch")
    q = s.slot("bar", 0, -44, 88, 6.5, upright=True)     # (as narrow as clears the knuckles at full lock)
    s.point_on(q.points[0], "v"), s.point_on(q.points[1], "v"), s.distance_v(s.origin, q.points[0], 44)
    p.extrude(s, 4, "NewBody", id="bar")
    s = p.sketch("XY", id="eye_sketch")
    s.diameter(s.circle(s.origin, 9, "eye"), 18)
    p.extrude(s, 4, id="eye")
    p.fillet(upright_edges(p, [(x, y) for x in (3.25, -3.25) for y in (8.393, -8.393)]), 6, id="eye_blend")
    s = p.sketch("XY", id="servo_slot_sketch")
    q = s.slot("slot", -3, 0, 6, 3.2)
    s.point_on(q.points[0], "u"), s.point_on(q.points[1], "u"), s.distance_u(s.origin, q.points[0], 3)
    p.cut(s, 4, id="servo_slot")
    s = p.sketch("XY", id="pivot_sketch")
    dots(s, [(0, 44), (0, -44)])
    p.hole(s, 3.2, id="pivot_holes")
    return p


def tube():
    p = Part(auto_dimension=True, material="Aluminium", title="TUBE 8 x 5 x 22", file="tube.wpc")
    s = p.sketch("ZX", id="ring")
    s.diameter(s.circle(s.origin, 4), 8), s.diameter(s.circle(s.origin, 2.5), 5)
    p.extrude(s, TUBE, "NewBody", id="tube")
    return p


def axle():
    p = Part(auto_dimension=True, material="Steel", title="THREADED ROD M5 x 150", file="axle.wpc")
    s = p.sketch("ZX", id="round")
    s.diameter(s.circle(s.origin, 2.5), 5)
    p.extrude(s, 150, "NewBody", symmetric=True, id="rod")
    p.chamfer(p.edges(straight=False), 0.5, id="ends")
    return p


def strap():
    """The hook-and-loop strap, as it lies round the battery and the floor."""
    p = Part(auto_dimension=True, material="Webbing", title="STRAP 18 mm", file="strap.wpc")
    s = p.sketch("YZ", id="loop_sketch")
    outline(s, "in", [(-26.6, 0), (26.6, 0), (26.6, 28.8), (-26.6, 28.8)])
    outline(s, "out", [(-28.1, -1.5), (28.1, -1.5), (28.1, 30.3), (-28.1, 30.3)])
    p.extrude(s, 18, "NewBody", symmetric=True, id="loop")
    p.fillet(upright_edges(p, [(28.1, 30.3), (-28.1, 30.3), (28.1, -1.5), (-28.1, -1.5)], axis_=0), 1.4, id="corners")
    return p


def wing():
    p = Part(auto_dimension=True, material="PLA orange", title="WING", file="wing.wpc")
    s = p.sketch("ZX", id="blade_sketch")
    tail, foot, nose = s.point(0, -26), s.point(0, 20), s.point(9.5, 18)
    lip = s.point(1.6, -26)
    m, n = s.point(5, 20), s.point(-60, -5)
    s.line(lip, tail, "end"), s.line(tail, foot, "under")
    s.arc(m, nose, foot, "nose", cw=False), s.arc(n, lip, nose, "back", cw=False)
    s.horizontal("end"), s.vertical("under"), s.point_on(tail, "v"), s.distance_v(s.origin, tail, 26)
    s.tangent("under", "nose"), s.tangent("nose", "back", True), s.radius("nose", 5), s.distance_v(s.origin, foot, 20)
    s.distance_u(tail, lip, 1.6), s.radius("back", 70)
    p.extrude(s, 140, "NewBody", symmetric=True, id="blade")
    s = p.sketch(p.face(normal="+Y", at=70), id="plate_sketch")
    outline(s, "o", [(-28, -14), (30, -14), (30, 20), (-34, 20)])
    p.extrude(s, 3, id="end_plate")
    p.fillet(upright_edges(p, [(-30, -14), (28, -14), (34, 20), (-30, 20)], axis_=1), 6, id="plate_corners")
    p.feature_mirror([p.faces(of="end_plate")[0], p.faces(of="plate_corners")[0]], "Y", id="other_plate")
    s = p.sketch(datum(p.plane("Z", 14, id="above")), id="hole_sketch")
    dots(s, [(0, 49), (0, -49)])
    p.hole(s, 3.2, depth=20, kind="Counterbore", head=6.4, head_depth=10.5, id="screw_holes")
    return p


def body():
    """The body: a hot rod's hood and cabin between two pods: the silhouette from the side, rounded,
    the pods put beside it, then hollowed from below and behind. Printed standing on its tail."""
    p = Part(auto_dimension=True, material="PLA orange", title="BODY", file="body.wpc")
    at = lambda *places: [n for a in places for n in p.edges(where=lambda e: all(abs(c - w) < 0.6 for c, w in zip(e["middle"], a)))]
    s = p.sketch("ZX", id="side_sketch")
    outline(s, "o", [(0, -66), (56, -66), (84, -40), (86, -4), (59, 38), (54, 130), (0, 139)])
    p.extrude(s, 72, "NewBody", symmetric=True, id="side")
    p.fillet(at((-40, 0, 84), (-4, 0, 86)), 20, id="roof")
    p.fillet(at((38, 0, 59)), 30, id="cowl")
    p.fillet(at((130, 0, 54)), 18, id="nose")
    p.fillet(p.edges(where=lambda e: abs(e["middle"][0] - 90) < 15 and abs(e["middle"][1]) > 25 and e["middle"][2] > 50), 12, id="shoulders")
    s = p.sketch("XY", id="pod_sketch")
    outline(s, "o", [(-66, -58), (54, -58), (62, -32), (62, 32), (54, 58), (-66, 58)])
    p.extrude(s, 36, id="pods")
    p.fillet(p.edges(where=lambda e: abs(e["middle"][0] - 54) < 1 and abs(e["middle"][1]) > 50 and abs(e["middle"][2] - 18) < 1), 6, id="pod_fronts")
    p.fillet(p.edges(on=("Z", 36), where=lambda e: abs(e["middle"][1]) > 57.9), 6, id="pod_tops")
    s = p.sketch("XY", id="scoop_sketch")
    outline(s, "l", [(-12, 30), (22, 30), (22, 44), (-12, 44)])
    outline(s, "r", [(-12, -44), (22, -44), (22, -30), (-12, -30)])
    p.extrude(s, 43, id="scoops")
    p.fillet(p.edges(on=("Z", 43), of="scoops", where=lambda e: abs(e["middle"][1]) > 36.5), 4, id="scoop_tops")
    p.shell(p.faces(normal="-Z", at=0) + p.faces(normal="-X", at=-66), 1.6, id="hollow")
    # From the side: the opening the axles and the steering reach through, and two windows.
    s = p.sketch("ZX", id="side_cut_sketch")
    outline(s, "steer", [(0, 62), (39, 62), (39, 118), (0, 118)])  # (its front corners stay sharp: they lie in the nose's rounding)
    outline(s, "rear", [(44, -52), (68, -36), (68, -18), (44, -18)])
    outline(s, "door", [(44, -10), (68, -10), (68, -1), (54, 22), (44, 22)])
    p.cut(s, through=True, symmetric=True, id="side_openings")
    p.fillet(upright_edges(p, [(62, 39), (-52, 44), (-36, 68), (-18, 68), (-18, 44), (-10, 44), (-10, 68), (-1, 68),
                               (22, 54), (22, 44)], axis_=1), 4, id="side_corners")
    # From the front: the windscreen, the grille, two headlights.
    s = p.sketch(datum(p.plane("X", 145, id="front")), id="front_cut_sketch")
    outline(s, "screen", [(-25, 62), (25, 62), (21, 78), (-21, 78)])
    outline(s, "g1", [(-15, 8), (15, 8), (15, 13), (-15, 13)])
    outline(s, "g2", [(-15, 18), (15, 18), (15, 23), (-15, 23)])
    circle(s, 17, 36, 11), circle(s, -17, 36, 11)
    p.cut(s, 145, flip=True, id="front_openings")
    # From above: bosses down to the front posts, their screws, louvres.
    s = p.sketch(datum(p.plane("Z", 46.4, id="post_tops")), id="boss_sketch")
    circle(s, 78, 14, 10), circle(s, 78, -14, 10)
    p.extrude(s, 9.5, id="bosses")
    s = p.sketch(datum(p.plane("Z", 60, id="above")), id="front_screw_sketch")
    dots(s, [(78, 14), (78, -14)])
    p.hole(s, 3.4, depth=20, kind="Counterbore", head=6.4, head_depth=9.6, point=180, id="front_screws")
    s = p.sketch(datum("above"), id="rear_screw_sketch")
    dots(s, [(-60, 47), (-60, -47)])
    p.hole(s, 3.4, depth=40, id="rear_screws")
    s = p.sketch(datum("above"), id="louvre_sketch")
    # (In one sketch, cut at once: a pattern of the cut would be worked out against the whole shell again and again.)
    for k, x in enumerate((94, 102, 110)):
        outline(s, f"l{k}", [(x, 8), (x + 3, 8), (x + 3, 24), (x, 24)])
        outline(s, f"r{k}", [(x, -24), (x + 3, -24), (x + 3, -8), (x, -8)])
    p.cut(s, 12, id="louvres")
    return p


def front_hub(knuckle):
    """A front corner, put together on the bench: the knuckle and its two bearings. The left one; turned over it is the
    right one."""
    a = Part(title="FRONT HUB", file="front_hub.wpc")
    OUT, IN = (-90, 0, 0), (90, 0, 0)
    a.add_part(knuckle, id="knuckle", at=(0, 0, 0))
    a.standard_part("Bearing", "608", id="outer_bearing", at=(0, 3.75, 0), euler=OUT, mates=[touching("knuckle", joint="Fastened")])
    a.standard_part("Bearing", "608", id="inner_bearing", at=(0, -10.75, 0), euler=OUT, mates=[touching("knuckle", joint="Fastened")])
    return a


def front_axle(tube):
    """What turns in a front corner, with the wheel on it: an M5 screw, a washer, and the piece of tube the bearings sit
    on. Its origin is under the screw's head."""
    a = Part(title="FRONT AXLE", file="front_axle.wpc")
    IN = (90, 0, 0)
    a.standard_part("HexScrew", "M5", 40, id="screw", at=(0, 0, 0), euler=IN)
    on = lambda what: [touching(what, joint="Fastened")]
    a.standard_part("Washer", "M5", id="washer", at=(0, 1, 0), euler=IN, mates=on("screw"))
    a.add_part(tube, id="tube", at=(0, 1, 0), mates=on("washer"))
    return a


ALL = dict(chassis=chassis, drive_frame=drive_frame, steering_brace=steering_brace, knuckle=knuckle, tie_rod=tie_rod,
           tube=tube, axle=axle, strap=strap, wing=wing, body=body)

if __name__ == "__main__":
    materials()
    out = os.environ.get("OUT", HERE)
    for name in sys.argv[1:] or ALL:
        q = ALL[name]()
        r = q.build(os.path.join(out, name + ".wpc"), render=True, pictures=True)
        bad = [k for k in r.errors]
        print(name, "ok" if r.ok else r.errors, len(r.bodies), "bodies", round(r.mass_total or 0, 4), "kg")
        r.show()

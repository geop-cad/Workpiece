"""The made parts of the tug, each in the ship's own coordinates: x forward from the stern, y to
port, z up from the keel (so the assembly puts the big ones at its origin). `design.py` has the
numbers they share."""
import os, sys
try:
    import workpiece
except ImportError:  # a source checkout: the package's sources
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
from workpiece import Part, datum, material, profile, topo

import design as D


# --- Sketching as one does by hand: lines, then dimensions from the origin ---------------------

def draw(part, plane, id, outlines, dots=()):
    """A sketch of closed `outlines` — corners [(u, v), ...] or ("circle", u, v, radius) — and
    `dots` (holes), level and upright lines held so, and each line that is left with a freedom
    dimensioned once from the origin."""
    s = part.sketch(plane, id=id)
    points, level, upright = [], [], []
    for k, corners in enumerate(outlines):
        if corners[0] == "circle":
            _, u, v, r = corners
            points.append((s.point(u, v, f"m{k}"), u, v))
            s.radius(s.circle(f"m{k}", r, f"round{k}"), r)
            continue
        names = [s.point(u, v, f"o{k}p{i}") for i, (u, v) in enumerate(corners)]
        points += [(n, u, v) for n, (u, v) in zip(names, corners)]
        for i, (u, v) in enumerate(corners):
            j = (i + 1) % len(corners)
            line = s.line(names[i], names[j], f"o{k}l{i}")
            if u == corners[j][0]:
                s.vertical(line)
                upright.append((names[i], names[j]))
            elif v == corners[j][1]:
                s.horizontal(line)
                level.append((names[i], names[j]))
    points += [(s.dot(u, v, f"dot{k}"), u, v) for k, (u, v) in enumerate(dots)]
    for axis, joined in ((1, upright), (2, level)):
        done, together = {}, {n: {n: None} for n, *_ in points}   # (in order: the same file each time)
        for a, b in joined:
            both = together[a] | together[b]
            for n in both:
                together[n] = both
        for p in points:
            if p[0] in done:
                continue
            n, at = p[0], p[axis]
            same = next((m for m, value in done.items() if value == at), None)
            if at == 0:
                s.point_on(n, "v" if axis == 1 else "u")
            elif same:                                       # in line with one that is dimensioned
                (s.vertical if axis == 1 else s.horizontal)(same, n)
            else:
                (s.distance_u if axis == 1 else s.distance_v)(s.origin, n, abs(at))
            done.update({m: at for m in together[n]})
    return s


def rect(u0, u1, v0, v1):
    return [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]


def edges(part, where):
    return [topo(n) for n in part.edges(where=where)]


def upright(part, xs, ys):
    """The edges along z that stand at these x and y."""
    near = lambda value, among: any(abs(value - a) < 0.01 for a in among)
    return edges(part, lambda e: e["straight"] and abs(e["from"][2] - e["to"][2]) > 1
                 and near(e["from"][0], xs) and near(e["to"][0], xs) and near(e["from"][1], ys) and near(e["to"][1], ys))


def loft(part, id, sketches, combine="Join"):
    part.op("Loft", id=id, sections=[{"of": profile(s)} for s in sketches], combine=combine)


# --- The hull -----------------------------------------------------------------------------------

def joint_line(s, ends):
    """The line across at the joint, through the outlines' ends."""
    ends = [name for _, name in sorted(ends)]
    for k, (a, b) in enumerate(zip(ends, ends[1:])):
        s.line(a, b, f"joint{k}")
        s.vertical(f"joint{k}")
    s.distance_u(s.origin, ends[0], D.JOINT)


def stern_outline(part, plane, id, half, centre, offsets=()):
    """A waterline of the stern half: a half round, and straight sides to the joint. `offsets`:
    the same again that far in or out."""
    s = part.sketch(plane, id=id)
    o = s.point(centre, 0, "o")
    s.point_on(o, "u")
    s.distance_u(s.origin, o, centre)
    ends = []
    for k, off in enumerate((0.0, *offsets)):
        r = half + off
        b, c = s.point(D.JOINT, r, f"b{k}"), s.point(centre, r, f"c{k}")
        a, d = s.point(D.JOINT, -r, f"a{k}"), s.point(centre, -r, f"d{k}")
        s.line(b, c, f"port{k}")
        s.arc(o, c, d, f"stern{k}")
        s.line(d, a, f"stbd{k}")
        s.horizontal(f"port{k}")
        s.horizontal(f"stbd{k}")
        s.tangent(f"port{k}", f"stern{k}")
        s.tangent(f"stbd{k}", f"stern{k}")
        s.radius(f"stern{k}", r)
        ends += [(r, b), (-r, a)]
    joint_line(s, ends)
    return s


def bow_outline(part, plane, id, half, nose, centre, offsets=()):
    """A waterline of the bow half: straight sides on from the joint, a big arc in either side, and
    the stem's own round."""
    s = part.sketch(plane, id=id)
    o = s.point(centre, 0, "o")
    big = half * 2.2
    s.point(D.BOW_FROM, half - big, "cp")
    s.point(D.BOW_FROM, big - half, "cs")
    ends = []
    for k, off in enumerate((0.0, *offsets)):
        r, n = half + off, nose + off
        a, b = s.point(D.JOINT, -r, f"a{k}"), s.point(D.JOINT, r, f"b{k}")
        c, d = s.point(D.BOW_FROM, r, f"c{k}"), s.point(D.BOW_FROM, -r, f"d{k}")
        e, f = s.point(centre + n * .6, n * .8, f"e{k}"), s.point(centre + n * .6, -n * .8, f"f{k}")
        s.line(b, c, f"port{k}")
        s.arc("cp", c, e, f"port_bow{k}", cw=True)
        s.arc(o, f, e, f"stem{k}")
        s.arc("cs", d, f, f"stbd_bow{k}")
        s.line(d, a, f"stbd{k}")
        s.horizontal(f"port{k}")
        s.horizontal(f"stbd{k}")
        for one, other in (("port", "port_bow"), ("port_bow", "stem"), ("stem", "stbd_bow"), ("stbd_bow", "stbd")):
            s.tangent(f"{one}{k}", f"{other}{k}")
        s.radius(f"stem{k}", n)
        ends += [(r, b), (-r, a)]
    s.point_on(o, "u")
    s.vertical("c0", "d0")
    s.distance_u(s.origin, "c0", D.BOW_FROM)
    s.distance_u(s.origin, o, centre)
    s.distance_v(s.origin, "b0", half)
    s.distance_v(s.origin, "a0", half)
    joint_line(s, ends)
    return s


def hull(part, outline, shapes):
    """Keel, chine and deck lines, and the hard-chined hull lofted through them."""
    keel = outline(part, "XY", "keel_line", *shapes[0])
    chine = outline(part, datum(part.plane("Z", D.CHINE_Z, id="chine_level")), "chine_line", *shapes[1])
    level = datum(part.plane("Z", D.DECK_Z, id="deck_level"))
    deck = outline(part, level, "deck_line", *shapes[2])
    loft(part, "hull", [keel, chine], "NewBody")
    loft(part, "topsides", [chine, deck])
    return level


def rails(part, outline, level, shape, high, tip):
    """Bulwark (up) and rubbing strake (down), out of one sketch of the deck's edge."""
    s = outline(part, level, "deck_edge", *shape, offsets=(-D.WALL, D.STRAKE))
    y, x = shape[0], D.JOINT + tip * 5
    inner, outer = [(x, y - D.WALL / 2)], [(x, y + D.STRAKE / 2)]
    part.extrude(s, high, id="bulwark", areas=inner)
    part.extrude(s, D.STRAKE_HIGH, id="strake", areas=inner + outer, flip=True)


def flange(part, deep):
    """The joint's flange inside the hull: its outline 1 inside the skin's outside, open in the
    middle for the bed, with the screws' places."""
    y0, y1, y2 = D.KEEL_HALF - 1, D.CHINE_HALF - 1, D.DECK_HALF - 1.5
    skin = [(-y0, 1), (y0, 1), (y1, D.CHINE_Z), (y2, D.DECK_Z - 1), (-y2, D.DECK_Z - 1), (-y1, D.CHINE_Z)]
    s = draw(part, datum(part.plane("X", D.JOINT, id="joint_plane")), "joint_face",
             [skin, rect(-D.OPEN_Y, D.OPEN_Y, D.OPEN_Z0, D.OPEN_Z1)],
             [(side * y, z) for y, z in D.JOINT_SCREWS for side in (-1, 1)])
    part.extrude(s, abs(deep), id="flange", flip=deep < 0)
    return s


def bitts(part, level, at):
    s = draw(part, level, "bitts_plan", [("circle", x, y, 3.5) for x, y in at])
    part.extrude(s, 11, id="bitts")


def stern():
    p = Part(auto_dimension=True, material="PETG, hull blue", title="HULL, STERN HALF", file="hull_stern.wpc")
    level = hull(p, stern_outline, D.STERN)
    # The run: the bottom rises aft, over the propeller and the rudder.
    s = p.sketch("ZX", id="run")
    for n, (u, v) in dict(a=(-10, 185), b=(0, 185), c=(0, 170), d=(12, 134), e=(41, 96), f=(D.COUNTER_Z, 60),
                          g=(D.COUNTER_Z, -10), h=(-10, -10), m=(60, 170), n=(D.COUNTER_Z - 60, 60)).items():
        s.point(u, v, n)
    s.line("a", "b", "front")
    s.line("b", "c", "keel")
    s.arc("m", "c", "d", "ease")
    s.line("d", "e", "rise")
    s.arc("n", "f", "e", "turn")
    s.line("f", "g", "counter")
    s.line("g", "h", "aft")
    s.line("h", "a", "under")
    for one in ("front", "aft"):
        s.horizontal(one)
    for one in ("counter", "under"):
        s.vertical(one)
    s.point_on("b", "v")
    s.point_on("c", "v")
    for one, other in (("keel", "ease"), ("ease", "rise"), ("rise", "turn"), ("turn", "counter")):
        s.tangent(one, other)
    s.radius("ease", 60)
    s.radius("turn", 60)
    s.distance_u(s.origin, "f", D.COUNTER_Z)
    s.distance_u(s.origin, "h", 10)
    s.distance_v(s.origin, "h", 10)
    s.distance_v(s.origin, "b", 185)
    s.distance_v(s.origin, "c", D.RUN_FROM)
    s.distance_v(s.origin, "f", 60)
    p.cut(s, through=True, symmetric=True, id="run_cut")
    p.shell([p.face(normal="+X", at=D.JOINT)], D.WALL, id="skin")
    rails(p, stern_outline, level, D.STERN[2], D.BULWARK, -1)
    s = flange(p, -D.FLANGE_AFT)
    p.hole(s, 2.5, depth=D.FLANGE_AFT, id="joint_holes", kind="Tapped", size="M3", thread_depth=7.5, point=180)
    # The skeg with the stern tube through it, and the rudder's tube through deck and counter.
    s = draw(p, "ZX", "skeg_side", [[(0, 162), (0, 84), (16, 72), (53, 72), (51.8, 78), (42.5, 96), (13, 134), (1, 162)]])
    p.extrude(s, D.SKEG, id="skeg", symmetric=True)
    p.hole(None, 8.1, on=p.face(normal="-X", at=72), at=(0, D.SHAFT_Z), depth=80, id="tube_bore", point=180)
    p.hole(None, 7.1, on=datum("deck_level"), at=(D.RUDDER_X, 0), depth=40, id="rudder_bore", point=180)
    # The bulwark: the tyres' screws, and a freeing port that lets the water off the deck.
    s = draw(p, "ZX", "bulwark_side", [("circle", D.TYRE_Z, x, 1.7) for x in D.TYRES_X if x < D.JOINT] + [
        rect(D.DECK_Z + .6, D.DECK_Z + 5, 34, 56)])
    p.cut(s, through=True, symmetric=True, id="bulwark_holes")
    bitts(p, level, [(66, 52), (66, -52), (66, 40), (66, -40)])
    return p


def bow():
    p = Part(auto_dimension=True, material="PETG, hull blue", title="HULL, BOW HALF", file="hull_bow.wpc")
    level = hull(p, bow_outline, D.BOW)
    p.shell([p.face(normal="-X", at=D.JOINT)], D.WALL, id="skin")
    rails(p, bow_outline, level, D.BOW[2], 34, 1)
    # The sheer: the rail sweeps up to the stem.
    s = p.sketch("ZX", id="sheer")
    z0, z1, x1 = D.DECK_Z + D.BULWARK, D.DECK_Z + D.BOW_HIGH, 420
    for n, (u, v) in dict(a=(z0, D.JOINT), b=(z1, x1), c=(125, x1), d=(125, D.JOINT), m=(z0 + 900, D.JOINT)).items():
        s.point(u, v, n)
    s.arc("m", "b", "a", "rail")
    s.line("b", "c", "fore")
    s.line("c", "d", "over")
    s.line("d", "a", "aft")
    for one in ("fore", "aft"):
        s.horizontal(one)
    s.vertical("over")
    s.horizontal("m", "a")
    s.distance_v(s.origin, "a", D.JOINT)
    s.distance_u(s.origin, "a", z0)
    s.distance_v(s.origin, "b", x1)
    s.distance_u(s.origin, "b", z1)
    s.distance_u(s.origin, "c", 125)
    p.cut(s, through=True, symmetric=True, id="sheer_cut")
    s = flange(p, D.FLANGE_FORE)
    p.hole(s, 3.4, depth=D.FLANGE_FORE, id="joint_holes", point=180, flip=True)
    # The hatch: its coaming, and the opening for battery and hands, which leaves deck beside the
    # battery for the servo.
    x0, x1, y0, y1 = D.COAMING
    s = draw(p, level, "coaming_plan", [rect(x0, x1, y0, y1), rect(x0 + 2, x1 - 2, y0 + 2, y1 - 2)])
    p.extrude(s, D.COAMING_HIGH, id="coaming")
    p.fillet(upright(p, (x0, x1), (y0, y1)), 4, id="coaming_corners")
    x0, x1, y0, y1 = D.HATCH
    xs, ys = D.HATCH_PAST
    sx, sy = D.SERVO
    s = draw(p, level, "openings", [
        [(x0, y0), (x1, y0), (x1, ys), (xs, ys), (xs, y1), (x0, y1)],
        rect(sx - 17, sx + 6.2, sy - 6.3, sy + 6.3)], [(sx - 19.4, sy), (sx + 8.6, sy)])
    p.cut(s, 5, id="hatch")
    p.hole(s, 1.6, depth=5, id="servo_holes", point=180)
    # Bearers the bed is screwed down on.
    b0, b1 = D.BEARER
    s = draw(p, datum("joint_plane"), "bearers_section", [rect(b0, b1, 2, D.BED_Z), rect(-b1, -b0, 2, D.BED_Z)])
    p.extrude(s, 68, id="bearers")
    s = draw(p, datum(p.plane("Z", D.BED_Z, id="bed_level")), "bed_screws", [],
             [(x, side * D.BED_SCREW_Y) for x in D.BED_SCREWS_X for side in (-1, 1)])
    p.hole(s, 2.5, depth=7.5, id="bed_holes", kind="Tapped", size="M3", thread_depth=6.5, point=180)
    s = draw(p, "ZX", "bulwark_side", [("circle", D.TYRE_Z, x, 1.7) for x in D.TYRES_X if x > D.JOINT])
    p.cut(s, through=True, symmetric=True, id="bulwark_holes")
    bitts(p, level, [(345, 14), (345, -14)])
    return p


# --- The bed --------------------------------------------------------------------------------------

def bed():
    p = Part(auto_dimension=True, material="PETG, grey", title="BED", file="bed.wpc")
    x0, x1 = D.BED_X
    z0, z1, shaft = D.BED_Z, D.PLATE_Z, D.SHAFT_Z
    aft = datum(p.plane("X", x0, id="aft_end"))
    side = [(38, z0), (38, z0 + 4), (24, z0 + 4), (24, z1 - 3), (29.5, z1 - 3), (29.5, z1)]
    s = draw(p, aft, "section", [side + [(-y, z) for y, z in reversed(side)] + [(-21, z0), (-21, z1 - 3), (21, z1 - 3), (21, z0)]])
    p.extrude(s, x1 - x0, combine="NewBody", id="table")
    # Seen from the side: no feet past the bearers, legs that end behind the motor, windows for air,
    # for a key to the coupling's screws and for the battery's straps.
    windows = [rect(z1 - 7, z1 - 3, x - 6, x + 6) for x in D.STRAPS_X]
    s = draw(p, "ZX", "side_cuts", [
        [(0, 239), (z0 + 4, 239), (z0 + 4, 312), (z1 - 3, 324), (z1 - 3, 380), (0, 380)],
        rect(20, 38, 214, 228), rect(20, 38, 268, 304), *windows])
    p.cut(s, through=True, symmetric=True, id="cut_sides")
    # Two walls between the legs: one holds the stern tube's end, one the motor.
    # A web under the plate for the controller, on edge in line with the motor.
    s = draw(p, datum(p.plane("Y", D.WEB_Y - 3, id="web_side")), "web_side_view", [rect(15, z1 - 1, D.ESC_X - 7, D.ESC_X + 15)])
    p.extrude(s, 3, id="web")
    s = draw(p, "ZX", "walls_plan", [rect(z0, z1 - 1, 205, 210), rect(z0 + 4, z1 - 1, D.MOTOR_X - 5, D.MOTOR_X)])
    p.extrude(s, 46, id="walls", symmetric=True)
    face = datum(p.plane("X", D.MOTOR_X, id="motor_face"))
    s = draw(p, face, "motor_screws", [], [(-12.5, shaft), (12.5, shaft)])
    p.hole(s, 3.2, depth=8, id="motor_holes", point=180)
    p.hole(None, 13.4, on=face, at=(0, shaft), depth=8, id="motor_boss", point=180)
    p.hole(None, 8.2, on=face, at=(0, shaft), depth=70, id="tube_seat", point=180)
    # From above: room over coupling and motor, slots for the straps and for the ties of controller
    # and receiver.
    b = D.BATTERY[1]
    straps = [r for x in D.STRAPS_X for r in (rect(x - 5.5, x + 5.5, b + 23.5, b + 26), rect(x - 5.5, x + 5.5, -31, b - 23.5))]
    s = draw(p, datum(p.plane("Z", z1, id="top")), "plate_plan", [
        rect(214, 250, -17, 17), rect(261, 311.5, -17, 17), *straps,
        rect(D.RECEIVER_X - 1.5, D.RECEIVER_X + 1.5, -4.5, -2), rect(D.RECEIVER_X - 1.5, D.RECEIVER_X + 1.5, 13, 15.5)])
    p.cut(s, 4, id="cut_plate")
    s = draw(p, datum(p.plane("Z", z0 + 4, id="feet")), "foot_screws", [],
             [(x, side * D.BED_SCREW_Y) for x in D.BED_SCREWS_X for side in (-1, 1)])
    p.hole(s, 3.4, depth=6, id="foot_holes", point=180)
    p.fillet(upright(p, (x0, x1), (-29.5, 29.5)), 8, id="plate_corners")
    return p


# --- What stands on deck -------------------------------------------------------------------------

def deckhouse():
    p = Part(auto_dimension=True, material="PETG, cream", title="DECKHOUSE", file="deckhouse.wpc")
    x0, x1, y0, y1 = D.HOUSE
    s = draw(p, datum(p.plane("Z", D.DECK_Z, id="deck_level")), "plan", [rect(x0, x1, y0, y1)])
    p.extrude(s, D.HOUSE_TOP - D.DECK_Z, combine="NewBody", id="house")
    p.fillet(upright(p, (x0, x1), (y0, y1)), 6, id="corners")
    p.shell([p.face(normal="-Z", at=D.DECK_Z)], D.HOUSE_WALL, id="skin")
    # Portholes, and a door in either side (sunk, not through).
    s = draw(p, "ZX", "portholes", [("circle", 102, x, 5.5) for x in (226, 250, 274, 298)])
    p.cut(s, through=True, symmetric=True, id="cut_portholes")
    s = draw(p, p.face(normal="-X", at=x0), "rod_slot", [rect(-26, -15, D.DECK_Z - 2, 97)])
    p.cut(s, 5, id="cut_rod_slot")
    s = draw(p, p.face(normal="+Z", at=D.HOUSE_TOP), "top_plan", [rect(268, 292, -14, 14)],
             [(x, side * y) for x, y in D.WHEELHOUSE_SCREWS for side in (-1, 1)] + [(D.FUNNEL_X + x, 0) for x in D.FUNNEL_SCREWS])
    p.hole(s, 3.4, depth=5, id="screw_holes", point=180)
    p.cut(s, 5, id="cut_top")
    p.chamfer([topo(p.edges(on=("Z", D.HOUSE_TOP), near=((x0 + x1) / 2, y1, D.HOUSE_TOP))[0])], 1.5, id="top_edge")
    return p


def wheelhouse():
    p = Part(auto_dimension=True, material="PETG, cream", title="WHEELHOUSE", file="wheelhouse.wpc")
    z0, z1 = D.HOUSE_TOP, D.WHEELHOUSE_TOP
    # Its front leans out over the deck, so the panes show no sky to the helmsman.
    s = draw(p, "ZX", "side", [[(z0, 250), (z1, 250), (z1, 322), (z0, 310)]])
    p.extrude(s, 68, combine="NewBody", id="house", symmetric=True)
    p.fillet(edges(p, lambda e: e["straight"] and e["middle"][0] > 315 and abs(e["middle"][1]) > 33 and abs(e["from"][2] - e["to"][2]) > 1), 12, id="front_corners")
    p.shell([p.face(normal="-Z", at=z0), p.face(normal="+Z", at=z1)], 2, id="skin")
    # Panes: three in front, two in either side.
    s = draw(p, datum(p.plane("X", 330, id="ahead")), "front_panes", [rect(-22, -9, 131, 146), rect(-6.5, 6.5, 131, 146), rect(9, 22, 131, 146)])
    p.cut(s, 40, id="cut_front", flip=True)
    s = draw(p, "ZX", "side_panes", [rect(131, 146, 263, 280), [(131, 284), (146, 284), (146, 304), (131, 299)]])
    p.cut(s, through=True, symmetric=True, id="cut_sides")
    # Posts in the corners take the screws from below.
    s = draw(p, datum(p.plane("Z", z0, id="foot")), "posts_plan", [("circle", x, side * y, 4.5) for x, y in D.WHEELHOUSE_SCREWS for side in (-1, 1)])
    p.extrude(s, z1 - z0, id="posts")
    s = draw(p, datum("foot"), "post_screws", [], [(x, side * y) for x, y in D.WHEELHOUSE_SCREWS for side in (-1, 1)])
    p.hole(s, 2.5, depth=9, id="post_holes", kind="Tapped", size="M3", thread_depth=8, flip=True, point=180)
    # The roof, with a brow over the panes.
    s = draw(p, datum(p.plane("Z", z1, id="eaves")), "roof_plan", [rect(245, 330, -38, 38)], [(D.MAST_X, y) for y in D.MAST_SCREWS])
    p.extrude(s, 4, id="roof")
    p.fillet(upright(p, (245, 330), (-38, 38)), 10, id="roof_corners")
    p.chamfer([topo(p.edges(on=("Z", z1 + 4), near=(290, 38, z1 + 4))[0])], 1.5, id="roof_edge")
    p.hole(s, 3.4, depth=6, id="mast_holes", flip=True, point=180)
    return p


def obround(part, plane, id, x, straight, r):
    """A slot's outline along x with its middle at (x, 0): two lines and two half rounds."""
    s = part.sketch(plane, id=id)
    a, b = s.point(x - straight / 2, 0, "a"), s.point(x + straight / 2, 0, "b")
    for n, u, v in (("p", a, r), ("q", b, r), ("r", b, -r), ("t", a, -r)):
        s.point(x + (-1 if u == a else 1) * straight / 2, v, n)
    s.line("q", "p", "port")
    s.line("t", "r", "stbd")
    s.arc(a, "p", "t", "aft")
    s.arc(b, "r", "q", "fore")
    s.point_on(a, "u")
    s.point_on(b, "u")
    s.horizontal("port")
    for line in ("port", "stbd"):
        s.tangent(line, "aft")
        s.tangent(line, "fore")
    s.radius("aft", r)
    s.distance_u(s.origin, a, x - straight / 2)
    s.distance_u(a, b, straight)
    return s


def funnel():
    p = Part(auto_dimension=True, material="PETG, signal orange", title="FUNNEL", file="funnel.wpc")
    z0, z1, x = D.HOUSE_TOP, D.HOUSE_TOP + 48, D.FUNNEL_X
    foot = obround(p, datum(p.plane("Z", z0, id="foot")), "foot_plan", x, 16, 13)
    top = obround(p, datum(p.plane("Z", z1, id="top")), "top_plan", x - 7, 14, 10)
    loft(p, "casing", [foot, top], "NewBody")
    p.shell([p.face(normal="+Z", at=z1)], 2, id="skin")
    s = draw(p, datum("foot"), "foot_screws", [], [(x + a, 0) for a in D.FUNNEL_SCREWS])
    p.hole(s, 3.4, depth=4, id="foot_holes", flip=True, point=180)
    return p


def mast():
    p = Part(auto_dimension=True, material="PETG, signal orange", title="MAST", file="mast.wpc")
    z = D.WHEELHOUSE_TOP + 4
    s = draw(p, datum(p.plane("X", D.MAST_X - 3, id="aft_side")), "outline", [
        [(-14, z), (-8, z), (-4, z + 34), (4, z + 34), (8, z), (14, z), (8, z + 38), (18, z + 38), (18, z + 42), (2.5, z + 42),
         (2.5, z + 66), (-2.5, z + 66), (-2.5, z + 42), (-18, z + 42), (-18, z + 38), (-8, z + 38)],
        ])
    p.extrude(s, 6, combine="NewBody", id="frame")
    s = draw(p, datum(p.plane("Z", z, id="foot")), "foot_screws", [], [(D.MAST_X, y) for y in D.MAST_SCREWS])
    p.hole(s, 2.5, depth=9, id="foot_holes", kind="Tapped", size="M3", thread_depth=8, flip=True, point=180)
    return p


# --- Small things, each about its own z axis ------------------------------------------------------

def tyre():
    """A fender: a tyre with a web that is screwed on, and a foot behind that clears the strake."""
    p = Part(auto_dimension=True, material="TPU, black", title="TYRE FENDER", file="tyre.wpc")
    s = draw(p, "ZX", "profile", [[(-3, 1.7), (-3, 5), (0, 5), (0, 11), (9, 11), (9, 6), (3, 6), (3, 1.7)]])
    p.revolve(s, about="u", combine="NewBody", id="turned")
    p.fillet([topo(p.edges(on=("Z", z), radius=11)[0]) for z in (0, 9)], 3, id="tread")
    return p


def strap():
    """A 10 mm hook-and-loop strap as it lies round battery and bed."""
    p = Part(auto_dimension=True, material="Nylon, black", title="BATTERY STRAP 10 mm", file="strap.wpc")
    b, z = D.BATTERY[1], D.PLATE_Z
    y0, y1, z0, z1 = b - 23.5, b + 23.5, z - 3, z + 25.2
    s = draw(p, "YZ", "loop", [rect(y0, y1, z0, z1), rect(y0 - 1.5, y1 + 1.5, z0 - 1.5, z1 + 1.5)])
    p.extrude(s, 10, combine="NewBody", id="strap", symmetric=True)
    return p


def coupling():
    """A bought brass coupling, 3.175 to 4 mm, with its four set screws' holes."""
    p = Part(auto_dimension=True, material="Brass", title="COUPLING 3.175 / 4 mm", file="coupling.wpc")
    long = D.COUPLING_LONG
    s = draw(p, "ZX", "profile", [[(0, 2), (0, 5), (long, 5), (long, 1.6), (long - 9, 1.6), (long - 9, 2)]])
    p.revolve(s, about="u", combine="NewBody", id="turned")
    s = draw(p, "ZX", "set_screws", [("circle", 5, 0, 1.25), ("circle", long - 5, 0, 1.25)])
    p.cut(s, through=True, symmetric=True, id="cut_set_screws")
    return p


def servo_screw():
    """The servo's own self-tapping screw, 2 x 8 (as it comes in the servo's bag), drawn at its core: the
    thread's 2 mm are in the plastic."""
    p = Part(auto_dimension=True, material="Steel", title="SELF-TAPPING SCREW 2 x 8", file="servo_screw.wpc")
    s = draw(p, "ZX", "profile", [[(0, 0), (1.4, 0), (1.4, 1.9), (0, 1.9), (0, 0.8), (-6.5, 0.8), (-8, 0)]])
    p.revolve(s, about="u", combine="NewBody", id="turned")
    return p


def servo_horn():
    """The micro servo's arm (as it comes in the servo's bag), its hole at the pushrod drilled out to the
    clevis pin's 1.6."""
    p = Part(auto_dimension=True, material="Nylon, black", title="SERVO HORN MICRO, DRILLED 1.6", file="servo_horn.wpc")
    foot = datum(p.plane("Z", 2.4, id="under_arm"))
    s = draw(p, foot, "arm_plan", [rect(0, D.HORN + 2.5, -2.5, 2.5)])
    p.extrude(s, 1.6, combine="NewBody", id="arm")
    s = draw(p, "XY", "hub_plan", [("circle", 0, 0, 3.5)])
    p.extrude(s, 4, id="hub")
    p.fillet(upright(p, (D.HORN + 2.5, D.HORN + 2.5), (-2.5, 2.5)), 2.3, id="arm_end")
    p.hole(None, 4.8, on=p.face(normal="-Z", at=0), at=(0, 0), depth=2.4, id="spline", point=180)
    p.hole(None, 2, on=p.face(normal="+Z", at=4), at=(0, 0), depth=3, id="screw_hole", point=180)
    p.hole(None, 1.6, on=p.face(normal="+Z", at=4), at=(D.HORN, 0), depth=3, id="rod_hole", point=180)
    return p


def rudder():
    """A bought brass rudder on a 4 mm stock, with its tube. (The library's is in one piece with its
    tiller, and so goes into no boat: here they are two.)"""
    p = Part(auto_dimension=True, material="Brass", title="RUDDER 32 x 50, STOCK 4 mm, TUBE 7 mm", file="rudder.wpc")
    s = draw(p, "ZX", "blade_side", [rect(-60, -10, -28, 4)])
    p.extrude(s, 3, combine="NewBody", symmetric=True, id="blade")
    p.fillet(upright(p, (-28, 4), (-1.5, 1.5)), 1.4, id="blade_edges")
    s = draw(p, datum(p.plane("Z", -12, id="stock_foot")), "stock_round", [("circle", 0, 0, 2)])
    p.extrude(s, 52, id="stock")
    s = draw(p, datum(p.plane("Z", -8, id="tube_foot")), "tube_round", [("circle", 0, 0, 3.5), ("circle", 0, 0, 2.05)])
    p.extrude(s, 33, combine="NewBody", id="tube")
    return p


def tiller():
    """The rudder's bought arm, clamped on its stock: a 2 mm hole 18 mm from the axis."""
    p = Part(auto_dimension=True, material="Nylon, black", title="TILLER 4 mm, 18 mm LONG", file="tiller.wpc")
    foot = datum(p.plane("Z", 28, id="foot"))
    s = draw(p, foot, "arm_plan", [rect(-3, 3, 0, 20)])
    p.extrude(s, 3, combine="NewBody", id="arm")
    s = draw(p, foot, "hub_plan", [("circle", 0, 0, 5)])
    p.extrude(s, 6, id="hub")
    p.hole(None, 4, on=p.face(normal="+Z", at=34), at=(0, 0), depth=8, id="stock_hole", point=180)
    p.hole(None, 2, on=p.face(normal="+Z", at=31), at=(0, D.TILLER), depth=5, id="rod_hole", point=180)
    p.fillet(upright(p, (-3, 3), (20, 20)), 2.5, id="arm_end")
    return p


PARTS = dict(stern=stern, bow=bow, bed=bed, deckhouse=deckhouse, wheelhouse=wheelhouse, funnel=funnel, mast=mast,
             tyre=tyre, strap=strap, coupling=coupling, servo_screw=servo_screw,
             rudder=rudder, tiller=tiller, servo_horn=servo_horn)

MATERIALS = {   # density in kg/m3, colour
    "PETG, hull blue": (1270, (24, 82, 112)), "PETG, grey": (1270, (120, 126, 132)),
    "PETG, cream": (1270, (238, 230, 208)), "PETG, signal orange": (1270, (232, 104, 28)),
    "TPU, black": (1210, (34, 34, 36)), "Nylon, black": (1140, (28, 28, 30))}


def materials(folder):
    for name, (density, colour) in MATERIALS.items():
        material(folder, name, density, colour, roughness=0.5)


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    materials(here)
    for name in sys.argv[1:] or PARTS:
        part = PARTS[name]()
        rep = part.build(os.path.join(here, part.file), render=True, pictures=True)
        rep.show()

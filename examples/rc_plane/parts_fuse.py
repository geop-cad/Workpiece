"""The fuselage's laser-cut parts. Each is drawn on YZ (the Front view shows it as cut) and is its sheet's
thickness along x: a side lies along its own length (u), a former across the fuselage (u = y), a deck in
plan (u = y, v = the aircraft's x, toward the tail upward)."""
import math
from workpiece import Part, view, projected, note
import design as D
import common as C

LP = "LITE-PLY 3 mm (POPLAR, 0,45 g/cm3), SHEET 3 x 300 x 900"
BP = "BIRCH AIRCRAFT PLY 3 mm (3-PLY, BS-V3), SHEET 3 x 300 x 600"


def plate_sheet(p, at, scale, material, grain, more, qty, fmt="A3", extra_views=(), edge_at=None, edge="Below",
                extra_notes=()):
    views = [view("front", "Front", at)]
    if edge_at is not None:
        views.append(projected("edge", "front", edge, edge_at))
    p.drawing(views=views + list(extra_views), scale=scale, format=fmt, id="drawing",
              general_tolerance="±0,2 (LASER CUT)",
              notes=C.cut_notes(fmt, material, grain, list(more) + [f"QTY {qty} PER AEROPLANE"]) + list(extra_notes))


# ------------------------------------------------------------------------------------------------- the side
TABS = {   # former: its faces' stations and the z ranges of its tabs (two a side)
    "F2": (D.X_F["F2"], ((-85.0, -75.0), (-8.0, 2.0))),
    "F3": (D.X_F["F3"], ((-85.0, -75.0), (-18.0, -8.0))),
    "F4": (D.X_F["F4"], ((-45.0, -35.0), (-18.0, -8.0))),
}
def pushrod_exits():
    """The pushrods' exits: where each rod crosses its side's middle plane (linkage.py), a slot 50 long and 9
    high from 25 ahead to 35 behind it (the rod crosses the slanted 3 mm sheet over some 27 mm, and moves ±7 along itself). Both
    sides are cut alike: each side has the other's slot too (one part, turned over)."""
    import linkage
    out = {}
    for name, v in linkage.report().items():
        x, _, z = v["exit"]
        ahead, behind = EXIT_SPAN[name]
        out[name] = (round(D.u_side(x) - ahead, 1), ahead + behind, round(z - 6.5, 1), 13.0)
    return out


# How far each exit runs ahead of and behind where its rod crosses the side at neutral: the rudder's rod crosses
# at 7 deg and its horn swings it ±6 across, so its crossing travels ±45 along the side.
EXIT_SPAN = {"elevator": (25.0, 35.0), "rudder": (55.0, 68.0)}
EXIT_SIDE = {"elevator": "r", "rudder": "l"}           # the elevator's rod leaves on the right, the rudder's on the left
PUSHROD_EXIT = pushrod_exits()        # name: (u0, length, z0, height)


def side_outline():
    """The side's outline in aircraft (x, z), from its front lower corner round over the top."""
    # (0,2 under the wing's lower surface: the film's thickness, and the slanted sheet's corners stay clear.)
    top_saddle = [(D.X_LE + x * D.CHORD / 100, z * D.CHORD / 100 - D.SADDLE_GAP) for x, z in D.CLARK_Y_LOWER if x <= 30]
    pts = [(0.0, D.Z_BOTTOM), (D.X_BOTTOM_KINK, D.Z_BOTTOM), (D.FUSE_L, D.Z_TAIL_BOTTOM), (D.FUSE_L, 0.0)]
    pts += top_saddle[::-1]                     # the wing saddle: the aerofoil's lower surface, 30 % to the nose
    nose_z = pts[-1][1]
    pts += [(D.X_LE - 0.5, nose_z), (D.X_LE - 0.5, D.F2_TOP), (D.X_F["F2"], D.F2_TOP), (0.0, D.Z_NOSE_TOP)]
    return pts, len(pts) - 4 - len(top_saddle), len(pts) - 4


def side(hand="r"):
    """Fuselage side, lite-ply 3: its outline in its own true length (u along the side = x / cos 2.17 deg),
    the slots for the formers' tabs (wide enough for the tab where it crosses the slanted sheet) and its
    pushrod's exit (the right side the elevator's, the left the rudder's). Its middle plane is x = 0 of the
    part; u = 0 its front edge."""
    p = Part(material="Lite-ply", file=f"side_{hand}.wpc", title=f"FUSELAGE SIDE, {'RIGHT' if hand == 'r' else 'LEFT'}")
    s = p.sketch("YZ", id="outline", show_in="front")
    pts, s0, s1 = side_outline()
    uv = [(D.u_side(x), z) for x, z in pts]
    # The saddle's points are the aerofoil table's: fixed, the rest dimensioned from the front lower corner.
    names = [s.point(u, v, f"p{k}") for k, (u, v) in enumerate(uv)]
    n = len(names)
    lines = [s.line(names[k], names[(k + 1) % n], f"pl{k}") for k in range(n)]
    s.vertical(names[0], s.origin)                    # the origin: front edge, at the wing's bottom line
    s.distance_v(names[0], s.origin, -D.Z_BOTTOM, id="to_saddle")
    s.horizontal(lines[0]); s.vertical(lines[2])
    s.distance_u(names[0], names[1], uv[1][0], id="kink_u", decimals=1)
    s.distance_u(names[0], names[2], uv[2][0], id="length", decimals=1)
    s.distance_v(names[2], names[3], -D.Z_TAIL_BOTTOM, id="tail_h")
    s.distance_v(names[0], names[3], -D.Z_BOTTOM, id="height")
    s.fix(*names[s0:s1])
    # (The leading edge's nose sits 0,5 behind the cap over F2: a step 0,5 back, then up.)
    s.horizontal(lines[s1 - 1]); s.vertical(lines[s1]); s.horizontal(lines[s1 + 1])
    s.distance_u(names[s1], names[s1 - 1], uv[s1 - 1][0] - uv[s1][0], id="nose_gap", decimals=1)
    s.distance_u(names[s1 + 2], names[s1 + 1], uv[s1 + 1][0] - uv[s1 + 2][0], id="f2_t", decimals=1)
    s.distance_v(names[0], names[s1 + 1], D.F2_TOP - D.Z_BOTTOM, id="f2_top")
    s.vertical(names[0], names[-1])
    s.distance_v(names[0], names[-1], D.Z_NOSE_TOP - D.Z_BOTTOM, id="nose_h")
    # Slots for the formers' tabs and the pushrods' exits: rectangles placed from the front lower corner, their
    # sizes in a table on the sheet (S1.. / E1..), each labelled beside it.
    off = dict(on_drawing=False)
    rows, labels = [["SLOT", "U", "V", "LENGTH", "HEIGHT", "FOR"]], []
    mid = (D.u_side(D.FUSE_L) / 2, (D.Z_BOTTOM + D.F2_TOP) / 2)
    k = 0
    slots = []
    for f, (x0, tabs) in TABS.items():
        a, w = D.slot_span(x0, x0 + 3.0)
        for z0, z1 in tabs:
            slots.append((f"S{k + 1}", a, z0 - D.SLOT_CLEAR / 2, w, z1 - z0 + D.SLOT_CLEAR, f"{f} TAB"))
            k += 1
    for k, (name, (u0, L, z0, h)) in enumerate(PUSHROD_EXIT.items()):
        if EXIT_SIDE[name] == hand:
            slots.append(("E1", u0, z0, L, h, f"{name.upper()} PUSHROD"))
    # Lightening holes in the rear, between the formers: 12 clear of every edge (the slots' table holds them).
    for k, (x0, x1) in enumerate(((D.X_F["F3"] + 25.0, D.X_F["F4"] - 15.0), (D.X_F["F4"] + 18.0, 625.0))):     # (L2 ends 16 ahead of the rudder's exit on the left side)
        z0 = round(D.bottom_z(x1) + 12.0)
        slots.append((f"L{k + 1}", round(D.u_side(x0)), z0, round(x1 - x0), -12.0 - z0, "LIGHTENING"))
    for name, a, z0, w, h, what in slots:
        r = s.rect(name, a, z0, w, h)
        s.distance_u(names[0], r.points[0], a, **off)
        s.distance_v(names[0], r.points[0], z0 - D.Z_BOTTOM, **off)
        s.distance_u(r.points[0], r.points[1], w, **off)
        s.distance_v(r.points[1], r.points[2], h, **off)
        rows.append([name, C.fmt(a), C.fmt(z0 - D.Z_BOTTOM, 1), C.fmt(w), C.fmt(h, 1), what])
        labels.append(note("front", ((a + w / 2 - mid[0]) / 2, (z0 + h + 6 - mid[1]) / 2), name, height=2.5))
    table = C.table(30, 200, rows, [14, 22, 18, 20, 18, 42], height=2.5)
    table.append(C.note(None, (30 + 67, 204), "SLOTS: NEAR CORNER FROM THE FRONT LOWER CORNER", height=2.5))
    p.extrude(s, D.SKIN_T, combine="NewBody", symmetric=True, id="side")
    p.on_sheet("side", on_drawing=False)          # (the sheet's thickness: in the material note)
    p.on_sheet("outline/f2_top", at=(-150, 40))
    plate_sheet(p, (300, 300), (1, 2), LP, "GRAIN ALONG THE LENGTH (LEFT-RIGHT IN THE FRONT VIEW)",
                [f"SADDLE: CLARK Y LOWER SURFACE LESS 0,2 (TABLE ON THE RIB DRAWING), ITS NOSE AT U = {C.fmt(D.u_side(D.X_LE))}",
                 "LEFT AND RIGHT SIDES ALIKE BUT FOR THE PUSHROD EXIT E1"], 1, fmt="A2", extra_notes=table + labels)
    return p


PARTS = {"side_r": lambda: side("r"), "side_l": lambda: side("l")}


# ---------------------------------------------------------------------------------------------- the formers
def former_outline(name, z0, z1):
    """A former's outline (y, z): its width the sides' inner faces at its back face, its tabs out to their
    outer faces there; from the lower left corner, counter-clockwise."""
    x0 = D.X_F[name]
    w = D.floor_to(D.inner_half_width(x0 + 3.0))
    t = D.floor_to(D.half_width(x0 + 3.0)) - 0.1          # tab tip 0.1 short of the outer face
    pts = [(-w, z0), (w, z0)]
    tabs = TABS.get(name, (None, ()))[1]
    for a, b in tabs:                                       # right side, upward
        pts += [(w, a), (t, a), (t, b), (w, b)]
    pts += [(w, z1), (-w, z1)]
    for a, b in reversed(tabs):                             # left side, downward
        pts += [(-w, b), (-t, b), (-t, a), (-w, a)]
    return pts


def former(name, title, z0, z1, material="Lite-ply", sheet=LP, holes=(), cutouts=(), more=(), scale=(1, 1), place=None):
    """A former, 3 thick, its front face on part x = 0 (placed at its station). `holes` [(y, z, Ø, label)],
    `cutouts` [outline points (y, z)] (an opening's own outline, dimensioned from the same corner)."""
    p = Part(material=material, file=f"{name.lower()}.wpc", title=title)
    s = p.sketch("YZ", id="outline", show_in="front")
    names, lines, known = C.symmetric_plate(s, former_outline(name, z0, z1), prefix="p")
    for k, pts in enumerate(cutouts):
        C.plate(s, pts, prefix=f"c{k}_", known=known)
    for k, (y, z, d, _) in enumerate(holes):
        c = s.point(y, z, f"h{k}")
        s.circle(c, d / 2, f"hole{k}")
        if k == 0 or d != holes[0][2]:
            s.diameter(f"hole{k}", d, id=f"hole{k}_d")
        else:
            s.equal(f"hole{k}", "hole0")
        for axis, idx, same, dist in (("u", 0, s.vertical, s.distance_u), ("v", 1, s.horizontal, s.distance_v)):
            key = round((y, z)[idx], 6)
            if key in known[axis]:
                same(known[axis][key], c)
            else:
                o, base = known["origin"][idx], known["datum"]
                v = (y, z)[idx]
                (dist(base, c, v - o) if v > o else dist(c, base, o - v))
                known[axis][key] = c
    p.extrude(s, 3.0, combine="NewBody", id="former")
    p.on_sheet("former", on_drawing=False)
    for n, at in (place or {}).items():
        p.on_sheet(n, at=at)
    plate_sheet(p, (190, 170), scale, sheet, "GRAIN ACROSS (LEFT-RIGHT IN THE FRONT VIEW)", list(more), 1)
    return p


def f1():
    """Firewall: birch ply, glued between the sides' fronts and onto the bottom; the motor mount's four M3
    bolts (blind nuts behind) on a 32 square about the thrust line, a hole for the motor's leads."""
    import parts_print as PP
    h = PP.MOUNT_BOLT_SQ / 2
    holes = [(y, D.THRUST_Z + z, 3.4, "M3") for y, z in ((-h, -h), (h, -h), (h, h), (-h, h))]
    holes.append((0.0, D.THRUST_Z, 14.0, "LEADS"))
    return former("F1", "FIREWALL F1", D.Z_BOTTOM, D.Z_NOSE_TOP, material="Birch ply", sheet=BP, holes=holes,
                  more=["4x Ø3,4: MOTOR MOUNT, M3 SCREWS, NYLOC NUTS BEHIND", "Ø14: MOTOR LEADS"], scale=(1, 1),
                  place={"outline/d39": (-48, 0)})


def f2():
    """F2, at the wing's leading edge: the battery's opening (open at the bottom), the wing dowel's hole."""
    return former_with_opening("F2", "FORMER F2", D.Z_BOTTOM, D.F2_TOP, 23.0, -55.0,
                               [(0.0, D.DOWEL_Z, D.DOWEL_D + 0.2, "DOWEL")],
                               place={"outline/hole0_z": (6, 0)})


def former_with_opening(name, title, z0, z1, w, top, holes, place=None):
    """A former with an opening from its bottom edge up to `top`, `w` either side of the middle (for the
    battery, the leads): the outline runs round it."""
    pts = former_outline(name, z0, z1)
    out = [pts[0], (-w, z0), (-w, top), (w, top), (w, z0)] + pts[1:]
    out = [out[0]] + out[1:][::-1]           # clockwise: up the left side first
    p = Part(material="Lite-ply", file=f"{name.lower()}.wpc", title=title)
    s = p.sketch("YZ", id="outline", show_in="front")
    names, lines, known = C.symmetric_plate(s, out, prefix="p")
    for k, (y, z, d, _) in enumerate(holes):
        c = s.point(y, z, f"h{k}")
        s.circle(c, d / 2, f"hole{k}")
        s.diameter(f"hole{k}", d, id=f"hole{k}_d")
        s.vertical(s.origin, c)                                # on the middle line
        s.distance_v(names[0], c, z - z0, id=f"hole{k}_z")
    p.extrude(s, 3.0, combine="NewBody", id="former")
    p.on_sheet("former", on_drawing=False)
    for n, at in (place or {}).items():
        p.on_sheet(n, at=at)
    plate_sheet(p, (190, 170), (1, 1), LP, "GRAIN ACROSS (LEFT-RIGHT IN THE FRONT VIEW)", [], 1)
    return p


def f3():
    """F3, at the wing's trailing edge: an opening for the servo leads and the pushrods."""
    z0 = math.ceil(D.bottom_z(D.X_F["F3"] + 3.0) * 10) / 10        # its back corner clear of the rear bottom's rise
    return former_with_opening("F3", "FORMER F3", z0, 0.0, 18.0, -20.0, [],
                               place={})


def f4():
    """F4: an opening for the pushrods."""
    z0 = math.ceil(D.bottom_z(D.X_F["F4"] + 3.0) * 10) / 10
    return former_with_opening("F4", "FORMER F4", z0, 0.0, 13.0, -12.0, [])   # ±13: the elevator rod passes at y 11


def f5():
    """Tail post F5: glued between the sides' ends; the rudder's hinges in its back face."""
    return former("F5", "TAIL POST F5", D.Z_TAIL_BOTTOM, 0.0, material="Birch ply", sheet=BP, scale=(2, 1))


PARTS.update({"f1": f1, "f2": f2, "f3": f3, "f4": f4, "f5": f5})


# ---------------------------------------------------------------------------------------------- the decks
def deck(file, title, x0, x1, slope, material="Lite-ply", sheet=LP, holes=(), more=(), scale=(1, 2), at=(200, 158)):
    """A deck or bottom laid on (or under) the sides' edges from station x0 to x1 along a slope (deg, rising
    aft): its true shape, u across (aircraft y), v = minus the length along it from its front edge (the front
    edge up in the view), its width the fuselage's outside width where it lies."""
    c = math.cos(math.radians(slope))
    L = (x1 - x0) / c
    w0, w1 = D.floor_to(D.half_width(x0)), D.floor_to(D.half_width(x1))
    pts = [(-w0, 0.0), (w0, 0.0), (w1, -L), (-w1, -L)]
    p = Part(material=material, file=file, title=title)
    s = p.sketch("YZ", id="outline", show_in="front")
    q = [s.point(u, v, f"p{k}") for k, (u, v) in enumerate(pts)]
    for k in range(4):
        s.line(q[k], q[(k + 1) % 4], f"pl{k}")
    s.horizontal("pl0"); s.horizontal("pl2")
    s.symmetric(q[0], q[1], "v"); s.symmetric(q[3], q[2], "v")
    s.horizontal(q[0], s.origin)                            # the front edge on the origin, the middle on v
    s.distance_u(q[0], q[1], 2 * w0, id="w_front", decimals=1)
    s.distance_u(q[3], q[2], 2 * w1, id="w_back", decimals=1)
    s.distance_v(q[3], q[0], L, id="length", decimals=1)
    for k, (y, v, d) in enumerate(holes):
        h = s.point(y, v, f"h{k}")
        s.circle(h, d / 2, f"hole{k}")
        (s.diameter(f"hole{k}", d, id=f"hole{k}_d") if k == 0 else s.equal(f"hole{k}", "hole0"))
    seen = {}
    for k, (y, v, d) in enumerate(holes):                   # from the middle line and the front edge, once each
        h = f"h{k}"
        mirror = next((f"h{j}" for j, (y2, v2, _) in enumerate(holes) if abs(y2 + y) < 1e-6 and abs(v2 - v) < 1e-6
                       and y < 0), None)
        if y > 0 and ("m", y) in seen:
            pass                                            # held by its mirror image's symmetry
        elif ("u", y) in seen:
            s.vertical(seen[("u", y)], h)
        elif mirror:
            hv = (L / 2 + v) * scale[0] / scale[1]          # its height on the sheet, from the view's middle
            s.distance_u(h, mirror, -2 * y, decimals=1, at=(-32, hv + 6))
        else:
            (s.distance_u(s.origin, h, y, decimals=1) if y > 0 else s.distance_u(h, s.origin, -y, decimals=1))
        if mirror:
            s.symmetric(h, mirror, "v")
            seen[("m", -y)] = h
        seen.setdefault(("u", y), h)
        if y > 0 and ("m", y) in seen:
            continue
        if ("v", v) in seen:
            s.horizontal(seen[("v", v)], h)
        else:
            s.distance_v(h, s.origin, -v, decimals=1)
            seen[("v", v)] = h
    p.extrude(s, D.SKIN_T, combine="NewBody", id="deck")
    p.on_sheet("deck", on_drawing=False)
    k = scale[0] / scale[1]
    p.on_sheet("outline/w_front", at=(0, L / 2 * k + 8))
    p.on_sheet("outline/w_back", at=(0, -L / 2 * k - 8))
    plate_sheet(p, at, scale, sheet, "GRAIN ACROSS (LEFT-RIGHT IN THE FRONT VIEW)", list(more), 1)
    return p


def deck_pose(x0, z_top_front, slope, under):
    """Where a deck goes: euler turning its sketch plane onto the slope; its face toward the sides on their
    edge line through (x0, z_top_front)."""
    a = math.radians(slope)
    n = (-math.sin(a), 0.0, math.cos(a))                    # the part's x: up, square to the deck
    o = (x0, 0.0, z_top_front)
    if under:                                               # its top face (part x = 3) on the line
        o = (x0 - 3 * n[0], 0.0, z_top_front - 3 * n[2])
    return dict(at=o, euler=(0, -90 - slope, 0))


def bottom_front():
    """Front bottom, birch ply (it carries the landing gear): under the sides from the firewall to the wing's
    trailing edge; the gear straps' four M3 holes."""
    v = lambda x: -(x - 0.0)
    holes = [(sy * D.GEAR_STRAP_Y, v(D.X_GEAR + sx * D.GEAR_SCREW_DX), 3.4) for sy in (-1, 1) for sx in (-1, 1)]
    return deck("bottom_front.wpc", "FRONT BOTTOM", 0.0, D.X_BOTTOM_KINK, 0.0, material="Birch ply", sheet=BP,
                holes=holes, more=["4x Ø3,4: GEAR STRAPS (M3 SCREWS, NUTS INSIDE)"])


def bottom_rear():
    return deck("bottom_rear.wpc", "REAR BOTTOM", D.X_BOTTOM_KINK, D.FUSE_L, D.SLOPE_REAR,
                more=["LAID UNDER THE SIDES; ITS FRONT EDGE BUTTS THE FRONT BOTTOM"])


def nose_deck():
    return deck("nose_deck.wpc", "NOSE DECK", 0.0, D.X_F["F2"], D.SLOPE_NOSE, scale=(1, 1),
                more=["LAID ON THE SIDES FROM THE FIREWALL TO F2"])


def top_deck():
    return deck("top_deck.wpc", "REAR TOP DECK", D.X_DECK, D.X_DECK_END, 0.0,
                more=["LAID ON THE SIDES FROM 12 BEHIND F3 TO UNDER THE STAB'S TRAILING EDGE; THE STAB SITS ON IT"])


PARTS.update({"bottom_front": bottom_front, "bottom_rear": bottom_rear, "nose_deck": nose_deck, "top_deck": top_deck})

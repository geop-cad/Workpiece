"""Sheet-metal parts of the espresso machine: laser-cut stainless 1.4301, bent on a press brake
(inside radius = thickness, K = 0,44). Each part is modelled flat-plate-first in its own frame
(origin at a corner of its main plate), flanged with `Flange`, holed, and drawn twice: the bent
part, and its flat pattern with the bend lines (`Unfold`)."""
from common import *  # noqa: F401,F403


def bbox(p):
    """The part so far's extent: ((x0, y0, z0), (x1, y1, z1)), from its edges' ends."""
    pts = [e[k] for b in p.probe().bodies for e in b["edges"] for k in ("from", "to", "middle")]
    return tuple(min(q[i] for q in pts) for i in range(3)), tuple(max(q[i] for q in pts) for i in range(3))


def plate(p, id, plane, L, W, t, show_in="top", flip=False):
    """The main plate: L x W from the origin (corner) on the origin's `plane` ("XY", "YZ", "ZX"),
    t thick along the plane's normal (flip: the other way)."""
    s = p.sketch(plane, id=id + "_sk", show_in=show_in)
    r = s.rect(id, 0, 0, L, W)
    ll, lr, ur, ul = r.points
    s.coincident(ll, s.origin)
    s.distance_u(ll, lr, L, id="length")
    s.distance_v(ll, ul, W, id="width")
    p.extrude(s, t, combine="NewBody", id=id, flip=flip)
    p.on_sheet(id, on_drawing=False)      # (its thickness: in the title notes)
    return s


def edge_at(p, axis_n, at_n, axis_e, at_e, min_len=10.0):
    """The straight edge lying in the plane axis_n = at_n (a face of the plate) and in the plane
    axis_e = at_e (the plate's end), at least min_len long."""
    i, k = "XYZ".index(axis_n), "XYZ".index(axis_e)
    found = p.edges(where=lambda e: e["straight"] and e["length"] >= min_len
                    and all(abs(e[w][i] - at_n) < 1e-4 and abs(e[w][k] - at_e) < 1e-4 for w in ("from", "to")))
    if len(found) != 1:
        raise LookupError(f"{p.file}: edge {axis_n}={at_n} {axis_e}={at_e}: {found}")
    return found[0]


def flange(p, id, axis_n, at_n, axis_e, at_e, length, t, angle=90.0, min_len=10.0):
    """A flange bent along the edge where the face axis_n = at_n meets the plate's end
    axis_e = at_e: it rises the way that face looks (out of the body), its tip R + length from
    that face (R = t)."""
    e = edge_at(p, axis_n, at_n, axis_e, at_e, min_len)
    p.op("Flange", id=id, edge=topo(e), thickness=t, radius=R_BEND(t), angle=angle, length=length)
    p.on_sheet(id, on_drawing=False)
    return e


SIDE_MAP = {"Top": lambda x, y, z: (y, -x), "Right": lambda x, y, z: (-x, z), "Left": lambda x, y, z: (x, z),
            "Front": lambda x, y, z: (y, z), "Back": lambda x, y, z: (-y, z)}


def hole_table(p, rows, view_id, scale, table_at, label_dx=6.0, label_dy=6.0, title="HOLES (FROM ORIGIN O)",
               side="Top", bodies=None, first=True):
    """A hole table instead of a forest of coordinate dimensions: each hole tagged on the view
    (a short leader to its rim) and listed with its X, Y and size. rows: (tag, x, y, z, Ø, what),
    model coordinates; the view is a Top view (sheet x = model y, sheet y = -model x)."""
    lo, hi = bbox(p)
    mid = [(a + b) / 2 for a, b in zip(lo, hi)]
    k = scale[0] / scale[1]
    out = notes_of(p)
    tx, ty = table_at
    if first:
        out.append(note(None, (tx, ty), title, height=3.5))
    to_sheet = SIDE_MAP[side]
    cx, cy = to_sheet(*mid)
    for n, (tag, x, y, z, d, what) in enumerate(rows):
        sx, sy = to_sheet(x, y, z)
        sx, sy = (sx - cx) * k, (sy - cy) * k
        rim = {"Top": (x, y + d / 2, z), "Right": (x - d / 2, y, z), "Left": (x + d / 2, y, z),
               "Front": (x, y + d / 2, z), "Back": (x, y - d / 2, z)}[side]
        if tag.endswith("*"):
            # (no leader: a line of the table only)
            out.append(note(None, (tx, ty - 5.5 * (n + 1)), f"{tag[:-1]}   {what}", height=3.5))
            continue
        out.append(note(view_id, (sx + label_dx, sy + label_dy), tag, to=rim))
        coords = {"Top": f"X {fmt(x)}   Y {fmt(y)}", "Right": f"X {fmt(x)}   Z {fmt(z)}", "Left": f"X {fmt(x)}   Z {fmt(z)}",
                  "Front": f"Y {fmt(y)}   Z {fmt(z)}", "Back": f"Y {fmt(y)}   Z {fmt(z)}"}[side]
        out.append(note(None, (tx, ty - 5.5 * (n + 1)), f"{tag}   {coords}   {what}", height=3.5))


def bend_line(L, t):
    """How far a 90° bend's line lies from the flat's edge: the flange's flat length and half
    the bend's developed length on the neutral layer."""
    return L + math.pi / 4 * (R_BEND(t) + K_FACTOR * t)


def notes_sheet(p, t, more=(), at=(110, 62)):
    """The sheet's stock and process lines, one left-aligned block (shop.notes_block) whose
    upper middle is about `at`."""
    x, y = at
    lines = [f"STAINLESS 1.4301 (X5CrNi18-10) 2B, {fmt(t)} THICK; LASER CUT, PRESS-BRAKE BENT",
             f"INSIDE BEND RADIUS R{fmt(R_BEND(t))}; FLAT PATTERN K 0,44"] + list(more)
    return shop.notes_block(lines, x - 95.0, y + 3.0, wrap=180.0)


def flat_pattern(p, face, t, dims, view_id="flat", at=()):
    """The flat pattern: Unfold from `face` (a new body "flat", laid out in that face's plane,
    with its bend lines flat/bend1, ...), and its overall sizes between its outermost faces
    along `dims` (axes), shown in the view `view_id`."""
    p.op("Unfold", id="flat", face=face, thickness=t, k=K_FACTOR)
    flat = next(b for b in p.probe().bodies if b["name"] == "flat")
    for k, axis_i in enumerate(dims):
        i = "XYZ".index(axis_i)
        side = [f for f in flat["faces"] if f["flat"] and abs(abs(f["normal"][i]) - 1) < 1e-6]
        lo = min(side, key=lambda f: f["middle"][i])
        hi = max(side, key=lambda f: f["middle"][i])
        p.dimension(lo["name"], hi["name"], show_in=view_id, id=f"flat_size{k}", decimals=1,
                    **({"at": at[k]} if k < len(at) and at[k] else {}))


def sheet_drawing(p, t, views, bends, notes_at=(300, 85), extra=(), fmt_="A3", scale=(1, 2), flat_view="flat",
                  bend_words=None):
    """The part's one sheet: its views (of the bent body only) and the flat pattern's view with
    its bend lines, each said "BEND 90° R.."; then the flat body taken away again (the part
    weighs as bent, and the assembly places it bent)."""
    lines = [{"of": f"flat/bend{k + 1}", "view": flat_view, "label": f"BEND 90° R{fmt(R_BEND(t))}" if not bend_words else bend_words[k],
              "label_at": "start"} for k in range(bends)]
    p.drawing(views=views, scale=scale, format=fmt_, id="drawing", general_tolerance="ISO 2768-m",
              centre_lines=["holes"] + lines,
              notes=notes_of(p) + notes_sheet(p, t, list(extra) + ["FLAT PATTERN: CUT FROM THE MODEL'S DXF"], notes_at))
    p.op("DeleteBody", id="flat_gone", bodies=[topo("flat")])


# ---------------------------------------------------------------------------------- the parts
BASE_W = 2 * (Y_IN - T_BASE - R_BEND(T_BASE))      # plate between the side flanges' bends
BASE_AT = (X_BACK, -BASE_W / 2, 0.0)                  # where its origin (corner) goes in the assembly


def to_base(x, y):
    return (x - BASE_AT[0], y - BASE_AT[1])


FRAME_SCREWS_Y = 60.0
PUMP_X = -45.0
PUMP_Y = (-20.0 - 30.5, -20.0 + 30.5)   # the pump bracket's two screws, 10 in from its arms
SSR_AT = (BAY_X, -40.0, 150.0)   # on the frame wall's back (the wall its heat sink), its length along y
SSR_PITCH = 47.6                 # Fotek SSR-25DA mounting holes (datasheet)
EARTH_AT = (-85.0, 62.0)        # earth stud: M4 screw, two nuts, the PE lugs between
BACK_SCREWS_Y = 60.0
COVER_SCREWS_X = (-100.0, 100.0)  # through the cover's sides into the base's flanges (rivet nuts)
RIVNUT_HOLE = 6.0                # M4 steel rivet nut, flat head, hole Ø6,0 (datasheet)


def base():
    """Base pan: 1,5 stainless, two side flanges up to z = 30; the feet, frame, pump bracket,
    SSR, earth stud and back panel are screwed to it, the cover's sides to its flanges."""
    t = T_BASE
    p = Part(material="Stainless 1.4301", title="BASE PAN", file="base.wpc")
    plate(p, "plate", "XY", CASE_D, BASE_W, t)
    L = BASE_FLANGE - t - R_BEND(t)
    for k, y in enumerate((0.0, BASE_W)):
        flange(p, f"side{k + 1}", "Z", t, "Y", y, L, t)
    # Holes: feet Ø5,5; M4 clearance Ø4,5 for frame, pump bracket, SSR, earth stud, back panel.
    feet = [to_base(x, y) for x, y in FOOT_AT]
    holes(p, "feet", "Z", t, feet, 5.5, None, through=True, place_in=None)
    m4 = [(BAY_X - 17.0, sy * FRAME_SCREWS_Y) for sy in (-1, 1)] + [EARTH_AT] + \
         []
    m4 = [to_base(x, y) for x, y in m4]
    holes(p, "m4", "Z", t, m4, 4.5, None, through=True, place_in=None)
    for h in ("feet", "m4"):
        p.on_sheet(h + "_place", on_drawing=False)
    what = ["FRAME", "FRAME", "EARTH STUD"]
    pb = [to_base(PUMP_X, y) for y in PUMP_Y] + [to_base(X_BACK + 9.0, sy * BACK_SCREWS_Y) for sy in (-1, 1)]
    holes(p, "pb", "Z", t, pb, RIVNUT_HOLE, None, through=True, place_in=None)
    p.on_sheet("pb_place", on_drawing=False)
    rows = [(f"A{n + 1}", x, y, t, 5.5, "Ø5,5 FOOT") for n, (x, y) in enumerate(feet)] + \
           [(f"B{n + 1}", x, y, t, 4.5, f"Ø4,5 {w}") for n, ((x, y), w) in enumerate(zip(m4, what))] + \
           [(f"C{n + 1}", x, y, t, 6.0, "Ø6 RIVET NUT M4 " + ("(PUMP BRKT)" if n < 2 else "(BACK PANEL)"))
            for n, (x, y) in enumerate(pb)]
    hole_table(p, rows, "top", (1, 2), (480, 330))
    notes_of(p).append(note("top", (-60, 80), "O", to=(0.0, 0.0, t)))
    # Rivet nuts in the side flanges for the cover's screws (one hole step each side).
    zf = 15.0
    for k, y in enumerate((-(t + R_BEND(t)), BASE_W + t + R_BEND(t))):
        holes(p, f"rivnut{k + 1}", "Y", y, [(zf, x - X_BACK) for x in COVER_SCREWS_X], RIVNUT_HOLE, None,
              through=True, place_in=None)
        p.on_sheet(f"rivnut{k + 1}_place", on_drawing=False)
    p.on_sheet("rivnut2/callout", on_drawing=False)
    # The side flanges notched at the back, where the back panel's side flanges stand.
    notch = T_CASE + R_BEND(T_CASE) + 15.0 + 1.0
    cutout(p, "notch", "Y", -(t + R_BEND(t)) - 1.0, BASE_W + t + R_BEND(t) + 1.0, t + R_BEND(t), -1.0,
           BASE_FLANGE, notch + 1.0, None)
    notes_of(p).append(note(None, (480, 330 - 5.5 * 16), f"N   BOTH SIDE FLANGES CUT AWAY {fmt(notch)} FROM THE BACK EDGE", height=3.5))
    xs = " AND ".join(fmt(x - X_BACK) for x in COVER_SCREWS_X)
    notes_of(p).append(note(None, (480, 330 - 5.5 * 15), f"R   Ø6 RIVET NUTS, BOTH SIDE FLANGES: X {xs}, Z {fmt(zf)}", height=3.5))
    p.on_sheet("m4/callout", at=(-72, -10))
    p.on_sheet("pb/callout", at=(-72, 30))
    flat_pattern(p, p.face(normal="-Z", at=0.0), t, ("X", "Y"))
    b = ["plate"]
    sheet_drawing(p, t, [view("top", "Top", (130, 250), bodies=b), projected("front", "top", "Below", 115, bodies=b),
                         view("flat", "Top", (330, 250), bodies=["flat"]), view("iso", "Isometric", (330, 110), scale=(1, 5), bodies=b)],
                  2, notes_at=(480, 110), fmt_="A2",
                  extra=["8 RIVET NUTS M4 (FLAT HEAD, STEEL ZINC): 4 IN THE FLANGES, 2 PUMP BRACKET, 2 BACK PANEL",
                         f"BEND LINES {fmt(round(bend_line(L, t), 1))} FROM THE FLAT'S LONG EDGES"])
    return p


def sheet_views(p, t, plan=True, extra=(), top_at=(130, 185), front_dist=105, scale=(1, 2), iso_at=(340, 250),
                notes_at=(300, 95)):
    views = [view("top", "Top", top_at), projected("front", "top", "Below", front_dist),
             view("iso", "Isometric", iso_at, scale=(1, 5))]
    p.drawing(views=views, scale=scale, format="A3", id="drawing", general_tolerance="ISO 2768-m",
              notes=notes_of(p) + notes_sheet(p, t, extra, notes_at))


FRAME_W = 2 * (Y_IN - T_FRAME - R_BEND(T_FRAME))
FRAME_Z0 = T_BASE + R_BEND(T_FRAME) + T_FRAME                       # wall's lower end
FRAME_H = SHELF_Z - R_BEND(T_FRAME) - T_FRAME - FRAME_Z0           # wall's height
FRAME_AT = (BAY_X, -FRAME_W / 2, FRAME_Z0)
SOL_AT = (60.0, -90.0)           # the solenoid valve's middle on the shelf
SOL_PITCH = 20.0                 # its two M4 in the body's base (datasheet), along x
OPV_AT = (BAY_X, 30.0, 110.0)    # the over-pressure valve's face on the wall's back
EXHAUST_HOLE = (60.0, -82.0)     # the solenoid's exhaust spigot down through the shelf, over the drip tray
GROUP_TUBE = (BX, -60.5)         # the tube up from the group's side port
SHELF_SCREWS_X = (60.0, 130.0)   # cover's sides into the shelf's side flanges (rivet nuts)


def to_frame(x, y, z=None):
    q = (x - FRAME_AT[0], y - FRAME_AT[1])
    return q if z is None else q + (z - FRAME_AT[2],)


def frame():
    """Brew-bay frame: 2,0 stainless bent in a Z: a foot screwed to the base, the bay's back
    wall, the shelf that carries boiler and group (clamped between them by four M5) with its
    sides bent down and screwed to the cover's sides."""
    t, r = T_FRAME, R_BEND(T_FRAME)
    p = Part(material="Stainless 1.4301", title="BREW-BAY FRAME", file="frame.wpc")
    plate(p, "wall", "YZ", FRAME_W, FRAME_H, t, show_in="front")
    shelf_len = X_FRONT - BAY_X - t - r
    flange(p, "shelf", "X", t, "Z", FRAME_H, shelf_len, t)
    flange(p, "foot", "X", 0.0, "Z", 0.0, 30.0, t)
    zs = FRAME_H + r                     # the shelf's underside
    for k, y in enumerate((0.0, FRAME_W)):
        flange(p, f"side{k + 1}", "Z", zs, "Y", y, SHELF_FLANGE, t)
    top = zs + t
    # Shelf: boiler spigot Ø60, the four M5 Ø5,5, the tubes Ø12, the solenoid's M4 Ø4,5.
    c = to_frame(BX, 0.0)
    holes(p, "spigot", "Z", top, [c], 60.0, None, through=True, place_in=None)
    pcd = [(c[0] + GROUP_PCD / 2 * math.cos(math.radians(a)), c[1] + GROUP_PCD / 2 * math.sin(math.radians(a)))
           for a in (45, 135, 225, 315)]
    holes(p, "m5", "Z", top, pcd, 5.5, None, through=True, place_in=None)
    tubes = [to_frame(*GROUP_TUBE), to_frame(*EXHAUST_HOLE)]
    holes(p, "tubes", "Z", top, tubes, 12.0, None, through=True, place_in=None)
    sol = [to_frame(SOL_AT[0] + d * SOL_PITCH / 2, SOL_AT[1]) for d in (-1, 1)]
    holes(p, "sol", "Z", top, sol, 4.5, None, through=True, place_in=None)
    # The over-pressure valve's two M4 through the wall (its block on the wall's back).
    opv = [(OPV_AT[1] + d * 9.0 - FRAME_AT[1], OPV_AT[2] - FRAME_AT[2]) for d in (-1, 1)]
    holes(p, "opv", "X", t, opv, 4.5, None, through=True, place_in=None)
    p.on_sheet("opv_place", on_drawing=False)
    ssr = [(SSR_AT[1] + d * SSR_PITCH / 2 - FRAME_AT[1], SSR_AT[2] - FRAME_AT[2]) for d in (-1, 1)]
    holes(p, "ssr", "X", t, ssr, 4.5, None, through=True, place_in=None)
    p.on_sheet("ssr_place", on_drawing=False)
    p.on_sheet("ssr/callout", on_drawing=False)       # (the wall's holes: in the table, H and J)
    p.on_sheet("opv/callout", on_drawing=False)
    feet = [to_frame(BAY_X - 17.0, sy * FRAME_SCREWS_Y) for sy in (-1, 1)]
    holes(p, "foot_m4", "Z", -r - t, feet, 4.5, None, through=True, place_in=None)
    for h in ("spigot", "m5", "tubes", "sol", "foot_m4"):
        p.on_sheet(h + "_place", on_drawing=False)
    zf = 213.0 - FRAME_AT[2]
    for k, y in enumerate((-(t + r), FRAME_W + t + r)):
        holes(p, f"rivnut{k + 1}", "Y", y, [(zf, x - BAY_X) for x in SHELF_SCREWS_X], RIVNUT_HOLE, None,
              through=True, place_in=None)
        p.on_sheet(f"rivnut{k + 1}_place", on_drawing=False)
    p.on_sheet("rivnut2/callout", on_drawing=False)
    p.on_sheet("rivnut1/callout", at=(-55, 70))
    xs = " AND ".join(fmt(x - BAY_X) for x in SHELF_SCREWS_X)
    notes_of(p).append(note(None, (480, 370 - 5.5 * 12), f"G   Ø6 RIVET NUTS, BOTH SIDE FLANGES: X {xs}, Z {fmt(zf)}", height=3.5))
    rows = [("C0", c[0], c[1], top, 60, "Ø60 SPIGOT"),
            ("C1", *pcd[0], top, 5.5, "4× Ø5,5 ON Ø96 ABOUT C0, AT 45°")] + \
           [("D1", *tubes[0], top, 12, "Ø12 GROUP TUBE"), ("D2", *tubes[1], top, 12, "Ø12 EXHAUST TUBE")] + \
           [(f"E{n + 1}", x, y, top, 4.5, "Ø4,5 SOLENOID") for n, (x, y) in enumerate(sol)] + \
           [(f"F{n + 1}", x, y, -r - t, 4.5, "Ø4,5 FOOT (TO BASE)") for n, (x, y) in enumerate(feet)] + \
           [("H*", 0, 0, 0, 0, f"2× Ø4,5 IN THE WALL (VALVE): Y {fmt(opv[0][0])} AND {fmt(opv[1][0])}, Z {fmt(opv[0][1])}"),
            ("J*", 0, 0, 0, 0, f"2× Ø4,5 IN THE WALL (SSR): Y {fmt(ssr[0][0])} AND {fmt(ssr[1][0])}, Z {fmt(ssr[0][1])}")]
    hole_table(p, rows, "top", (1, 2), (480, 370))
    notes_of(p).append(note("top", (-75, 60), "O", to=(0.0, 0.0, top)))
    flat_pattern(p, p.face(normal="-X", at=0.0), t, ("Y", "Z"), at=[(0, 104), None])
    b = ["wall"]
    sheet_drawing(p, t, [view("top", "Top", (110, 320), bodies=b), view("right", "Right", (250, 230), bodies=b),
                         view("flat", "Back", (110, 150), bodies=["flat"]), view("iso", "Isometric", (360, 260), scale=(1, 5), bodies=b)],
                  4, notes_at=(480, 110), fmt_="A2", extra=["4 RIVET NUTS M4 IN THE SIDE FLANGES"])
    return p


def cutout(p, id, normal, lo, hi, u0, v0, w, h, show_in):
    """A rectangular cut-out w x h through the sheet (laser), its corner (u0, v0) from the origin."""
    shop.block(p, id, normal, lo, hi, u0, u0 + w, v0, v0 + h, combine="Cut")
    if show_in:
        p.on_sheet(id + "_sketch", show_in=show_in)
    else:
        p.on_sheet(id + "_sketch", on_drawing=False)     # (in the part's hole table)
    p.on_sheet(id + "_plane", on_drawing=False)
    p.on_sheet(id, on_drawing=False)


# ---------------------------------------------------------------- the cover (top and sides)
COVER_W = 2 * (Y_SIDE - T_CASE - R_BEND(T_CASE))
COVER_AT = (X_BACK, -COVER_W / 2, Z_TOP - T_CASE)
TANK_OPENING = (-134.0, -90.0, 64.0, 142.0)     # x0, y0, along x, along y
FRONT_SCREWS = ((140.0, 270.0), (140.0, 350.0))    # (x, z) through the cover's sides into the front panel
BACK_SCREWS = ((-141.0, 80.0), (-141.0, 300.0))
SIDE_SCREWS = [(x, 15.0) for x in COVER_SCREWS_X] + [(x, 213.0) for x in SHELF_SCREWS_X] + \
    list(FRONT_SCREWS) + list(BACK_SCREWS)


def cover():
    """Cover: 1,0 stainless, the top and both sides bent from one sheet (a U); the tank's
    opening in the top; screwed at the sides to the base, the frame's shelf and both panels."""
    t, r = T_CASE, R_BEND(T_CASE)
    p = Part(material="Stainless 1.4301", title="COVER", file="cover.wpc")
    plate(p, "top", "XY", CASE_D, COVER_W, t)
    L = Z_TOP - t - 1.0 - r
    for k, y in enumerate((0.0, COVER_W)):
        flange(p, f"side{k + 1}", "Z", 0.0, "Y", y, L, t)
    x0, y0, w, h = TANK_OPENING
    ox, oy = x0 - COVER_AT[0], y0 - COVER_AT[1]
    cutout(p, "tank_opening", "Z", -1.0, t + 1.0, ox, oy, w, h, None)
    hole_table(p, [("T", ox + w / 2, oy, t, 0.0, f"CORNER X {fmt(ox)} Y {fmt(oy)}: TANK OPENING {fmt(w)} × {fmt(h)}")],
               "top", (1, 5), (470, 380), side="Top", title="OPENING (FROM ORIGIN O)")
    zl = lambda z: z - COVER_AT[2]
    pts = [(zl(z), x - X_BACK) for x, z in SIDE_SCREWS]
    for k, y in enumerate((-(t + r), COVER_W + t + r)):
        holes(p, f"screws{k + 1}", "Y", y, pts, 4.5, None, through=True, place_in=None)
        p.on_sheet(f"screws{k + 1}_place", on_drawing=False)
    p.on_sheet("screws2/callout", on_drawing=False)
    p.on_sheet("screws1/callout", at=(-40, -80))
    what = ["BASE", "BASE", "SHELF", "SHELF", "FRONT", "FRONT", "BACK", "BACK"]
    rows = [(f"S{n + 1}", v, -(t + r), u, 4.5, f"Ø4,5 TO {w} (Z FROM TOP {fmt(-u)})") for n, ((u, v), w) in enumerate(zip(pts, what))]
    hole_table(p, rows, "right", (1, 5), (470, 330), side="Right", title="SIDE HOLES, BOTH SIDES (X FROM O)")
    flat_pattern(p, p.face(normal="+Z", at=t), t, ("X", "Y"))
    b = ["top"]
    sheet_drawing(p, t, [view("top", "Top", (110, 300), bodies=b), view("right", "Right", (290, 300), bodies=b),
                         view("flat", "Top", (200, 120), bodies=["flat"]), view("iso", "Isometric", (470, 170), bodies=b)],
                  2, notes_at=(470, 100), fmt_="A2", scale=(1, 5),
                  extra=["OUTSIDE BRUSHED (GRAIN ALONG X), PROTECTIVE FILM ON"])
    return p


# ---------------------------------------------------------------- front and back panels
PANEL_W = 2 * (Y_IN - T_CASE - R_BEND(T_CASE))
FRONT_AT = (X_FRONT - T_CASE, -PANEL_W / 2, SHELF_Z)
FRONT_H = Z_TOP - T_CASE - 1.5 - SHELF_Z
PID_AT, PID_CUT = (70.0, 305.0), 45.0            # 48 x 48 controller, DIN 43700 cut-out 45 +0,6
SWITCH_AT = [(-75.0, 270.0), (-75.0, 330.0)]     # rocker switches, cut-out 30 x 22 (datasheet)
SWITCH_CUT = (30.0, 22.0)


def front():
    """Front panel over the brew bay: 1,0 stainless, its sides bent back and screwed through the
    cover's sides; the PID controller's and the two rocker switches' cut-outs."""
    t, r = T_CASE, R_BEND(T_CASE)
    p = Part(material="Stainless 1.4301", title="FRONT PANEL", file="front.wpc")
    plate(p, "panel", "YZ", PANEL_W, FRONT_H, t, show_in="front")
    for k, y in enumerate((0.0, PANEL_W)):
        flange(p, f"side{k + 1}", "X", 0.0, "Y", y, 15.0, t)
    loc = lambda y, z: (y - FRONT_AT[1], z - FRONT_AT[2])
    u, v = loc(*PID_AT)
    cutout(p, "pid", "X", -1.0, t + 1.0, u - PID_CUT / 2, v - PID_CUT / 2, PID_CUT, PID_CUT, None)
    sw = [loc(*a) for a in SWITCH_AT]
    cutout(p, "switch", "X", -1.0, t + 1.0, sw[0][0] - SWITCH_CUT[0] / 2, sw[0][1] - SWITCH_CUT[1] / 2, *SWITCH_CUT, None)
    rows = [("K1", t, u + PID_CUT / 2, v, 0.0, f"MIDDLE OF {fmt(PID_CUT)} × {fmt(PID_CUT)} +0,6 (PID)")] + \
           [(f"K{n + 2}", t, a + SWITCH_CUT[0] / 2, b, 0.0, f"MIDDLE OF {fmt(SWITCH_CUT[0])} × {fmt(SWITCH_CUT[1])} +0,3 (SWITCH)")
            for n, (a, b) in enumerate(sw)]
    hole_table(p, rows, "front", (1, 2), (300, 270), side="Front", title="CUT-OUTS (FROM ORIGIN O)")
    faces = p.faces(where=lambda f: f["name"].startswith("switch/") and f["flat"] and abs(f["normal"][2]) > 0.99)
    p.feature_pattern(faces[:1], 2, along=axis("Z"), spacing=SWITCH_AT[1][1] - SWITCH_AT[0][1], id="switches")
    p.on_sheet("switches", on_drawing=False)
    zs = [z - FRONT_AT[2] for _, z in FRONT_SCREWS]
    xs = X_FRONT - T_CASE - FRONT_SCREWS[0][0]
    for k, y in enumerate((-(t + r), PANEL_W + t + r)):
        holes(p, f"rivnut{k + 1}", "Y", y, [(z, -xs) for z in zs], RIVNUT_HOLE, None, through=True,
              place_in="right" if k == 0 else None)
    p.on_sheet("rivnut2/callout", on_drawing=False)
    flat_pattern(p, p.face(normal="+X", at=t), t, ("Y", "Z"))
    b = ["panel"]
    sheet_drawing(p, t, [view("front", "Front", (110, 200), bodies=b), projected("right", "front", "Right", 110, bodies=b),
                         view("flat", "Front", (110, 90), bodies=["flat"], scale=(1, 2)),
                         view("iso", "IsometricFrontLeft", (330, 230), scale=(1, 5), bodies=b)],
                  2, notes_at=(300, 140), extra=["4 RIVET NUTS M4 IN THE SIDE FLANGES (BOTH ALIKE)",
                                                 "CUT-OUTS +0,3/0 (PID 45 +0,6/0, DIN 43700)"])
    return p


BACK_AT_Z = T_BASE + R_BEND(T_CASE) + T_CASE
BACK_W = PANEL_W
BACK_AT = (X_BACK, -BACK_W / 2, BACK_AT_Z)
BACK_H = Z_TOP - T_CASE - 1.5 - BACK_AT_Z                    # 1,5 under the cover (clear of its bends)
IEC_AT, IEC_CUT = (85.0, 80.0), (28.0, 32.0)   # snap-in C14 inlet with fuse drawer: cut-out 28 x 32 (datasheet class)


def back():
    """Back panel: 1,0 stainless; its foot screwed to the base, its sides bent forward and
    screwed through the cover's sides; the mains inlet's cut-out and vents at the top."""
    t, r = T_CASE, R_BEND(T_CASE)
    p = Part(material="Stainless 1.4301", title="BACK PANEL", file="back.wpc")
    plate(p, "panel", "YZ", BACK_W, BACK_H, t, show_in="back")
    for k, y in enumerate((0.0, BACK_W)):
        flange(p, f"side{k + 1}", "X", t, "Y", y, 15.0, t)
    flange(p, "foot", "X", t, "Z", 0.0, 14.0, t)
    # The foot's two ends cut back 4, clear of the base's side-flange bends.
    for k, y0 in enumerate((-5.0, BACK_W - 4.0)):
        cutout(p, f"foot_end{k + 1}", "Z", -10.0, 0.0, t - 1.0, y0, 20.0, 9.0, None)
    loc = lambda y, z: (y - BACK_AT[1], z - BACK_AT[2])
    u, v = loc(*IEC_AT)
    cutout(p, "iec", "X", -1.0, t + 1.0, u - IEC_CUT[0] / 2, v - IEC_CUT[1] / 2, *IEC_CUT, None)
    # Vents: a slot 6 x 60 high on the back, eight of them 14 apart.
    sv = p.sketch(shop.plane(p, "X", t, "vent_plane"), id="vent_sk", on_drawing=False)
    p.on_sheet("vent_plane", on_drawing=False)
    sl = sv.slot("v", 40.0, BACK_H - 90.0, 54.0, 6.0, upright=True)
    c0, c1 = sl.points[0], sl.points[1]
    sv.vertical(c0, c1)
    sv.distance_u(sv.origin, c0, 40.0)
    sv.distance_v(sv.origin, c0, BACK_H - 90.0)
    p.cut(sv, through=True, id="vent")
    wall = p.faces(where=lambda f: f["name"].startswith("vent/") and not f["flat"])
    p.feature_pattern(wall[:1], 8, along=axis("Y"), spacing=14.0, id="vents")
    p.on_sheet("vents", on_drawing=False)
    zs = [z - BACK_AT[2] for _, z in BACK_SCREWS]
    for k, y in enumerate((-(t + r), BACK_W + t + r)):
        holes(p, f"rivnut{k + 1}", "Y", y, [(z, t + r + 7.0) for z in zs], RIVNUT_HOLE, None, through=True,
              place_in=None)
        p.on_sheet(f"rivnut{k + 1}_place", on_drawing=False)
    p.on_sheet("rivnut2/callout", on_drawing=False)
    p.on_sheet("rivnut1/callout", at=(25, -40))
    feet = [loc(sy * BACK_SCREWS_Y, 0.0)[0] for sy in (-1, 1)]
    holes(p, "foot_m4", "Z", -r - t, [(9.0, y) for y in feet], 4.5, None, through=True, place_in=None)
    p.on_sheet("foot_m4_place", on_drawing=False)
    p.on_sheet("foot_m4/callout", on_drawing=False)
    rows = [("K1", t, u, v + IEC_CUT[1] / 2, 0.0, f"MIDDLE OF {fmt(IEC_CUT[0])} × {fmt(IEC_CUT[1])} +0,2 (MAINS INLET)"),
            ("V*", 0, 0, 0, 0, f"8 SLOTS 6 × 60, 14 APART, FIRST AT Y 40, LOWER ENDS Z {fmt(BACK_H - 90 - 27)}"),
            ("R*", 0, 0, 0, 0, f"Ø6 RIVET NUTS IN BOTH SIDE FLANGES: Z {fmt(zs[0])} AND {fmt(zs[1])}, {fmt(t + r + 7)} FROM THE BACK"),
            ("F*", 0, 0, 0, 0, f"2× Ø4,5 IN THE FOOT: Y {fmt(feet[0])} AND {fmt(feet[1])}, {fmt(9)} FROM THE BACK")]
    hole_table(p, rows, "back", (1, 2), (150, 110), side="Back", title="CUT-OUTS AND HOLES (FROM ORIGIN O)")
    flat_pattern(p, p.face(normal="-X", at=0.0), t, ("Y", "Z"))
    b = ["panel"]
    sheet_drawing(p, t, [view("back", "Back", (120, 230), bodies=b), projected("right", "back", "Right", 110, bodies=b),
                         view("flat", "Front", (400, 230), bodies=["flat"]),
                         view("iso", "IsometricBackRight", (520, 330), scale=(1, 5), bodies=b)],
                  3, notes_at=(150, 50), fmt_="A2", extra=["4 RIVET NUTS M4 IN THE SIDE FLANGES (BOTH ALIKE)"])
    return p


def box(p, t, L, W, H, holes_fn=None):
    """A box bent up from one sheet: its floor L x W and four walls up to H outside; the four
    corners left open by the bends are TIG welded and ground (a watertight tray or tank)."""
    plate(p, "floor", "XY", L, W, t)
    Lw = H - t - R_BEND(t)
    flange(p, "wall1", "Z", t, "Y", 0.0, Lw, t)
    flange(p, "wall2", "Z", t, "Y", W, Lw, t)
    flange(p, "wall3", "Z", t, "X", 0.0, Lw, t)
    flange(p, "wall4", "Z", t, "X", L, Lw, t)
    return Lw


TANK_T = T_TRAY
TANK_AT = (TANK["x0"] + TANK_T + R_BEND(TANK_T), TANK["y0"] + TANK_T + R_BEND(TANK_T), T_BASE)


def tank():
    """Water tank, 1,9 l: 1,0 stainless bent up as a box, its four corners TIG welded; lifts out
    upwards through the cover's opening; the pump's suction hose and the valve's return hang in
    from the top."""
    t = TANK_T
    p = Part(material="Stainless 1.4301", title="WATER TANK", file="tank.wpc")
    L = TANK["x1"] - TANK["x0"] - 2 * (t + R_BEND(t))
    W = TANK["y1"] - TANK["y0"] - 2 * (t + R_BEND(t))
    box(p, t, L, W, TANK["h"])
    # Where the pump's suction hose (its filter on the floor) and the valve's return end.
    shop.port(p, "suction", (L / 2, 20.0, t + 8.0), (0, 0, 1), "silicone 5 x 9 + filter", 30.0)
    shop.port(p, "return", (L / 2, W - 20.0, TANK["h"] - 30.0), (0, 0, 1), "silicone 4 x 7", 20.0)
    flat_pattern(p, p.face(normal="-Z", at=0.0), t, ("X", "Y"))
    b = ["floor"]
    sheet_drawing(p, t, [view("top", "Top", (80, 230), bodies=b), projected("front", "top", "Below", 140, bodies=b),
                         projected("right", "front", "Right", 70, bodies=b),
                         view("flat", "Top", (330, 180), bodies=["flat"], scale=(1, 5)),
                         view("iso", "Isometric", (220, 220), scale=(1, 5), bodies=b)],
                  4, notes_at=(300, 95), extra=["4 CORNERS TIG WELDED, GROUND FLUSH; LEAK TEST FILLED 1 h",
                                                "CAPACITY 1,9 l"])
    return p


def tray():
    """Drip tray: 1,0 stainless bent up as a box, its corners TIG welded; slides in on the base
    under the group; the grate stands in it."""
    t = T_TRAY
    p = Part(material="Stainless 1.4301", title="DRIP TRAY", file="tray.wpc")
    L = TRAY["x1"] - TRAY["x0"] - 2 * (t + R_BEND(t))
    W = TRAY["y1"] - TRAY["y0"] - 2 * (t + R_BEND(t))
    box(p, t, L, W, TRAY["h"])
    ex = (EXHAUST_HOLE[0] - TRAY["x0"] - t - R_BEND(t), EXHAUST_HOLE[1] - TRAY["y0"] - t - R_BEND(t))
    shop.port(p, "drain", (ex[0], ex[1], TRAY["h"] - 4.0), (0, 0, 1), "silicone 6 x 9, loose", 10.0)
    flat_pattern(p, p.face(normal="-Z", at=0.0), t, ("X", "Y"))
    b = ["floor"]
    sheet_drawing(p, t, [view("top", "Top", (100, 200), bodies=b), projected("front", "top", "Below", 90, bodies=b),
                         view("flat", "Top", (290, 190), bodies=["flat"]),
                         view("iso", "Isometric", (100, 60), scale=(1, 5), bodies=b)],
                  4, notes_at=(300, 85), extra=["4 CORNERS TIG WELDED, GROUND FLUSH"])
    return p


GRATE_T = 1.5
GRATE_AT = (TRAY["x0"] + T_TRAY + 2.0 + GRATE_T + R_BEND(GRATE_T),
            TRAY["y0"] + T_TRAY + 2.0 + GRATE_T + R_BEND(GRATE_T), T_BASE + TRAY["h"] - GRATE_T)


def grate():
    """Drip-tray grate: 1,5 stainless, nine slots, its four edges bent down as legs that stand
    on the tray's floor."""
    t = GRATE_T
    p = Part(material="Stainless 1.4301", title="DRIP-TRAY GRATE", file="grate.wpc")
    L = TRAY["x1"] - TRAY["x0"] - 2 * (T_TRAY + 2.0 + t + R_BEND(t))
    W = TRAY["y1"] - TRAY["y0"] - 2 * (T_TRAY + 2.0 + t + R_BEND(t))
    plate(p, "plate", "XY", L, W, t)
    # Nine slots 5 wide across, 11 apart (one slot and a row of it).
    s = p.sketch("XY", id="slot_sk", show_in="top")
    sl = s.slot("s", 13.0, 15.0, W - 30.0, 5.0, upright=True)
    c0, c1 = sl.points[0], sl.points[1]
    s.vertical(c0, c1)
    s.distance_u(s.origin, c0, (L - 80.0) / 2)
    s.distance_v(s.origin, c0, 15.0)
    p.cut(s, through=True, id="slot")
    wall = p.faces(where=lambda f: f["name"].startswith("slot/") and not f["flat"])
    p.feature_pattern(wall[:1], 9, along=axis("X"), spacing=10.0, id="slots")
    p.on_sheet("slots", at=(-20, 40))
    leg = GRATE_AT[2] - (T_BASE + T_TRAY) - R_BEND(t)
    for k, (ax, at_) in enumerate((("Y", 0.0), ("Y", W), ("X", 0.0), ("X", L))):
        flange(p, f"leg{k + 1}", "Z", 0.0, ax, at_, leg, t)
    flat_pattern(p, p.face(normal="+Z", at=t), t, ("X", "Y"))
    b = ["plate"]
    sheet_drawing(p, t, [view("top", "Top", (100, 200), bodies=b), projected("front", "top", "Below", 90, bodies=b),
                         view("flat", "Top", (290, 190), bodies=["flat"]),
                         view("iso", "Isometric", (100, 60), scale=(1, 5), bodies=b)],
                  4, notes_at=(300, 85), extra=["SLOTS 5 WIDE, ENDS ROUND"])
    return p


LID_T = T_CASE
TANK_LID_AT = (TANK_OPENING[0] - 6.0 + LID_T + R_BEND(LID_T), TANK_OPENING[1] - 6.0, Z_TOP)


def tank_lid():
    """Tank lid: 1,0 stainless laid on the cover over the tank's opening (6 over it all round), a
    grip bent up at its back."""
    t = LID_T
    p = Part(material="Stainless 1.4301", title="TANK LID", file="tank_lid.wpc")
    L, W = TANK_OPENING[2] + 12.0 - t - R_BEND(t), TANK_OPENING[3] + 12.0
    plate(p, "plate", "XY", L, W, t)
    flange(p, "grip", "Z", t, "X", 0.0, 10.0, t)
    flat_pattern(p, p.face(normal="-Z", at=0.0), t, ("X", "Y"))
    b = ["plate"]
    sheet_drawing(p, t, [view("top", "Top", (100, 190), bodies=b), projected("front", "top", "Below", 80, bodies=b),
                         view("flat", "Top", (260, 190), bodies=["flat"]),
                         view("iso", "Isometric", (100, 60), scale=(1, 2), bodies=b)], 1,
                  notes_at=(300, 85), scale=(1, 1))
    return p


PB_T = T_SMALL
PB_L, PB_W = 40.0, 81.0         # its arms 84 apart inside: the pump's grommets 42 each side of its middle
PUMP_CY = -20.0                  # the pump's middle along y (its suction hose bends up inside the base)
PUMP_Z = 40.0                    # pump axis above the base's underside
PB_AT = (PUMP_X - PB_L / 2, PUMP_CY - PB_W / 2, T_BASE + 0.8)   # on the rivet nuts' heads
GROMMET_HOLE = 16.0              # rubber grommet 16 / 24 x 1,5 panel (bought) that holds a spigot of the pump


def pump_bracket():
    """Pump bracket: 1,5 stainless U; the pump hangs between its arms by its two spigots in
    rubber grommets (vibration); two M4 to the base."""
    t = PB_T
    p = Part(material="Stainless 1.4301", title="PUMP BRACKET", file="pump_bracket.wpc")
    W = PB_W
    plate(p, "plate", "XY", PB_L, W, t)
    arm = 50.0
    for k, y in enumerate((0.0, W)):
        flange(p, f"arm{k + 1}", "Z", t, "Y", y, arm, t)
    zl = PUMP_Z - PB_AT[2]
    for k, y in enumerate((-(t + R_BEND(t)), W + t + R_BEND(t))):
        holes(p, f"grommet{k + 1}", "Y", y, [(zl, PB_L / 2)], GROMMET_HOLE, None, through=True,
              place_in="right" if k == 0 else None)
    p.on_sheet("grommet2/callout", on_drawing=False)
    p.on_sheet("grommet1/callout", at=(-40, 50))
    # Each hole opened to the arm's top: the pump, its grommets on its spigots, drops in.
    top = t + R_BEND(t) + arm
    cutout(p, "slot", "Y", -(t + R_BEND(t)) - 1.0, W + t + R_BEND(t) + 1.0, zl, PB_L / 2 - GROMMET_HOLE / 2,
           top - zl + 1.0, GROMMET_HOLE, None)
    notes_of(p).append(note("right", (-20, -75), f"SLOT {fmt(GROMMET_HOLE)} WIDE FROM THE HOLE TO THE TOP, BOTH ARMS",
                            to=(PB_L / 2 + GROMMET_HOLE / 2, -(t + R_BEND(t)), zl + 8.0)))
    holes(p, "m4", "Z", t, [(PB_L / 2, y - PB_AT[1]) for y in PUMP_Y], 4.5, None, through=True, place_in="top")
    flat_pattern(p, p.face(normal="-Z", at=0.0), t, ("X", "Y"), at=[(0, -30), None])
    b = ["plate"]
    sheet_drawing(p, t, [view("top", "Top", (90, 190), bodies=b), view("right", "Right", (210, 190), bodies=b),
                         view("flat", "Top", (320, 190), bodies=["flat"], scale=(1, 2), caption_at=(30, -62)),
                         view("iso", "Isometric", (100, 70), scale=(1, 2), bodies=b)], 2,
                  notes_at=(300, 85), scale=(1, 1), extra=["2 RUBBER GROMMETS 16/24 FOR 1,5 PANEL"])
    return p


PARTS = {"base": base, "frame": frame, "cover": cover, "front": front, "back": back, "tank": tank, "tray": tray,
         "grate": grate, "tank_lid": tank_lid, "pump_bracket": pump_bracket}

"""The cylinder and what is on it: cylinder block, covers, gaskets, piston and rod, glands, steam chest
with its cover, slide valve, pipe unions."""
import math

from common import *  # noqa: F403
import dims as d

HALF = d.CYL_L / 2
Y_PASSAGE = 11.0                  # the steam passages' axis from the bore axis, towards the port face:
                                  # 1.5 wall to the bore (Ø16), 6.5 to the port face
PASSAGE_D = 3.0
NOTCH_DEPTH = d.CLEAR_END         # the notch that lets the passage into the bore, 3 deep (piston stops 3 short)
EXH_D = 4.0                       # exhaust hole from the exhaust port
Y_EXH_CROSS = 13.5                # exhaust cross hole, drilled from the top, tapped M5 for the union
CHEST_SCREWS = [(sx * 13.0, sz * 8.5) for sx in (-1, 1) for sz in (-1, 1)]   # (x, z) on the port face
SUPPORT_SCREWS = [(-13.0, 0.0), (13.0, 0.0)]                                    # (x, y) on the underside


def cylinder():
    """Cylinder block from cast-iron bar 40 x 40: bore Ø16 H7 (bored, then lapped), the port face with
    its three ports milled, the passages drilled straight (no angled drilling): one Ø3 from each end
    face to under its port, a Ø2.5 down from each port to meet it, a 3 wide notch at the end face
    that lets it into the bore; the exhaust down from the exhaust port, met by a cross hole tapped
    M5 for the exhaust union."""
    p = Part(material=CAST_IRON, title="CYLINDER", file="cylinder.wpc")
    s = p.sketch("YZ", id="section", show_in="end")          # u = y, v = z
    r = s.rect("b", d.CYL_Y0, -d.CYL_Z, d.CYL_Y1 - d.CYL_Y0, 2 * d.CYL_Z)
    ll, lr, ur, ul = r.points
    s.distance_u(ll, s.origin, -d.CYL_Y0, id="plain")
    s.distance_u(s.origin, lr, d.CYL_Y1, id="port", tol=0.05)    # the valve rod's height over the port face
    s.symmetric(lr, ur, "u")
    s.distance_v(lr, ur, 2 * d.CYL_Z, id="h")
    s.diameter(s.circle(s.origin, d.BORE / 2, "bore"), d.BORE, tol="H7", id="bore_d")
    p.extrude(s, d.CYL_L, symmetric=True, combine="NewBody", id="block")
    p.on_sheet("block/distance", show_in="port")
    # The ports, milled 1.5 deep in the port face with slot drills as wide as each port: on the port
    # face (normal +y) the sketch's u is -x, v is z.
    face, _ = shop.flat_face(p, "Y", d.CYL_Y1)
    q = p.sketch(face, id="ports", show_in="port")
    for name, x, w in (("steam_head", -d.X_STEAM_PORT, d.PORT_W), ("exhaust_port", 0.0, d.EXH_W),
                       ("steam_crank", d.X_STEAM_PORT, d.PORT_W)):
        sl = q.slot(name, -x, -(d.PORT_LEN - w) / 2, d.PORT_LEN - w, w, upright=True)
        c0, c1 = sl.points[0], sl.points[1]
        q.symmetric(c0, c1, "u")
        if abs(x) < 1e-9:
            q.vertical(q.origin, c0)
        elif name == "steam_head":
            q.distance_u(q.origin, c0, abs(x), id=f"{name}_x")
        else:
            q.distance_u(c0, q.origin, abs(x), id=f"{name}_x")
    p.cut(q, 1.5, id="port_slots")
    p.on_sheet("port_slots", show_in="secB", at=(40, 45))
    # The port holes, down from each steam port to the passage.
    holes(p, "port_hole", "Y", d.CYL_Y1, [(0, -d.X_STEAM_PORT), (0, d.X_STEAM_PORT)], d.PORT_W,
          d.CYL_Y1 - Y_PASSAGE, show_in="secA", plain=True)
    # At each end: the passage, its notch into the bore, the cover's four M3 holes. (Not one end and
    # a Mirror: the mirrored notch landed on the same end, turned over: see NOTES.)
    for end, sx in (("crank", 1.0), ("head", -1.0)):
        holes(p, f"passage_{end}", "X", sx * HALF, [(Y_PASSAGE, 0)], PASSAGE_D, HALF - d.X_STEAM_PORT,
              show_in="secA", plain=True)
        face, to = shop.flat_face(p, "X", sx * HALF)
        n = p.sketch(face, id=f"notch_{end}_sketch", show_in="end")
        u0, _ = to(6.0, 0.0)
        u1, _ = to(Y_PASSAGE, 0.0)
        sl = n.slot("n", u0, 0.0, abs(u1 - u0), PASSAGE_D) if sx > 0 else n.slot("n", u1, 0.0, abs(u1 - u0), PASSAGE_D)
        c_in, c_out = (sl.points[0], sl.points[1]) if sx > 0 else (sl.points[1], sl.points[0])
        n.horizontal(n.origin, sl.points[0])
        n.horizontal(sl.points[0], sl.points[1])
        if sx > 0:
            n.distance_u(n.origin, c_out, Y_PASSAGE, id="to_passage")
        else:
            n.distance_u(c_out, n.origin, Y_PASSAGE, id="to_passage")
        p.cut(n, NOTCH_DEPTH, id=f"notch_{end}")
        p.on_sheet(f"notch_{end}", show_in="secA")
        t = p.sketch(face, id=f"cover_taps_{end}_place", show_in="end")
        shop.place_on_circle(t, d.COVER_PCD / 2, [45, 135, 225, 315], "t")
        p.hole(t, shop.SCREW["M3"]["tap"], depth=6.0, id=f"cover_taps_{end}",
               **shop.deburred(dict(kind="Tapped", size="M3", thread_depth=4.5), 2.5, "Tapped", "M3"))
    # The exhaust: down from the exhaust port, a cross hole from the top meets it.
    holes(p, "exhaust", "Y", d.CYL_Y1, [(0, 0)], EXH_D, d.CYL_Y1 - 12.0, show_in="secB", plain=True)
    holes(p, "exhaust_cross", "Z", d.CYL_Z, [(0, Y_EXH_CROSS)], 3.3, d.CYL_Z + 2.0, show_in="secB", plain=True)
    tapped(p, "exhaust_tap", "Z", d.CYL_Z, [(0, Y_EXH_CROSS)], "M5", 7.0, show_in="secB", thread=6.0)
    p.on_sheet("exhaust_tap/callout", show_in="secB")
    # Steam chest screws (port face) and the two screws that hold it down (underside).
    tapped(p, "chest_taps", "Y", d.CYL_Y1, [(z, x) for x, z in CHEST_SCREWS], "M2.5", 7.0, show_in="port")
    tapped(p, "support_taps", "Z", -d.CYL_Z, SUPPORT_SCREWS, "M4", 6.0, show_in="bottom", thread=5.0)   # (its drill point 1.5 short of the bore)
    p.on_sheet("cover_taps_crank/callout", count=8)
    p.on_sheet("cover_taps_head/callout", on_drawing=False)
    p.on_sheet("cover_taps_head_place", on_drawing=False)
    p.on_sheet("passage_head_place", on_drawing=False)
    p.on_sheet("passage_head/callout", on_drawing=False)
    p.on_sheet("passage_crank/callout", count=2, show_in="secA")
    p.on_sheet("notch_head_sketch", on_drawing=False)
    p.on_sheet("notch_head", on_drawing=False)
    frame(p, "front", (HALF, 0, 0), x=(0, 1, 0), z=(1, 0, 0))        # crank-end face, on the bore's axis
    frame(p, "rear", (-HALF, 0, 0), x=(0, 1, 0), z=(-1, 0, 0))
    frame(p, "port_face", (0, d.CYL_Y1, 0), x=(1, 0, 0), z=(0, 1, 0))
    frame(p, "valve_slide", (0, d.CYL_Y1, 0), x=(0, 1, 0), z=(1, 0, 0))
    frame(p, "exhaust_seat", (0, Y_EXH_CROSS, d.CYL_Z), x=(1, 0, 0), z=(0, 0, 1))
    p.on_sheet("chest_taps_place/du", at=(0, -45))
    p.on_sheet("ports/d50", at=(-8, 0))
    p.on_sheet("ports/d59", at=(-76, 8))
    p.on_sheet("ports/steam_crank_x", at=(3, 45))
    p.on_sheet("block/distance", at=(0, -53))
    p.on_sheet("port_hole_place/d12", at=(0, -45))
    p.op("Section", id="A", along="Plane", plane=axis("Z"), offset=0.0)
    p.op("Section", id="B", along="Plane", plane=axis("X"), offset=0.0)
    milled_sheet(p, [view("port", "Right", (105, 100)), section_view("secA", "A", (105, 215), of="port"),
                     view("end", "Front", (240, 215)),
                     section_view("secB", "B", (360, 215), of="port", letter="B", caption_at=(0, -42)),
                     view("bottom", direction=(0, 0, -1), up=(0, 1, 0), at=(240, 100), style="HiddenDashed")],
                 (2, 1), notes=stock_note("A3", "CAST IRON EN-GJL-250 BAR 40 x 40 x 46",
                                                         "MILLED; BORE BORED AND LAPPED Ø16 H7"))
    return p


# Steam chest: along x from the valve's middle (the cylinder's), its inside 28 long between a 5 wall
# (head end) and a 9 wall (crank end, the valve rod's gland screws into it).
CH_X0 = -d.CHEST_IN_X / 2 - d.CHEST_WALL               # -19
CH_X1 = d.CHEST_IN_X / 2 + d.CHEST_GLAND_WALL          # 23
CH_Z = d.CHEST_IN_Z / 2 + d.CHEST_WALL                  # 11
VR_Y = d.VALVE_ROD_UP - d.GASKET                         # the valve rod's axis over the chest's face: 5.5
BOX = dict(spigot=2.0, flange=d.COVER_T, boss=d.BOX_L, boss_d=14.0, neck=4.0)   # front cover


def front_cover():
    """Front (crank-end) cylinder cover with its stuffing box, turned from cast iron: a Ø16 f7 spigot
    into the bore, the Ø32 flange with four Ø3.4 holes, a Ø14 boss bored Ø7 for the packing and
    tapped M8 for the gland, the rod's Ø4 E9 neck bush at the bottom of the box."""
    p = Part(material=CAST_IRON, title="FRONT CYLINDER COVER", file="front_cover.wpc")
    sp, fl, bl = BOX["spigot"], BOX["flange"], BOX["boss"]
    top = fl + bl
    prof = [(-sp, 2.0), (-sp, d.BORE / 2), (0, d.BORE / 2), (0, d.COVER_D / 2), (fl, d.COVER_D / 2), (fl, 7.0),
            (top, 7.0), (top, 3.4), (top - 6, 3.4), (top - 6, 3.5), (2.0, 3.5), (2.0, 2.0)]
    shop.revolve(p, "cover", prof, 0, tol={("d", d.BORE): "f7", ("d", 4.0): "E9"}, sharp=[(top - 6, 3.4)])
    p.op("Thread", "box_thread", face=topo(p.faces(surface="cylinder", radius=3.4)[0]))
    shop.bolt_circle(p, "screws", fl, d.COVER_PCD / 2, shop.SCREW["M3"]["clear"], 4, phase=45, through=True)
    frame(p, "inner", (0, 0, 0))
    frame(p, "box_end", (0, 0, top))
    frame(p, "screw_seat", (0, 0, fl), z=(0, 0, -1))
    turned_sheet(p, (2, 1), (140, 160), (320, 160),
                 notes=stock_note("A3", "CAST IRON EN-GJL-250 Ø35 BAR, TURNED", "SPIGOT, NECK AND THREAD IN ONE SETTING"))
    return p


def rear_cover():
    """Rear (head-end) cylinder cover, cast iron: Ø16 f7 spigot, Ø32 flange with four Ø3.4 holes, a
    Ø18 boss for looks and stiffness (clear of the screw heads)."""
    p = Part(material=CAST_IRON, title="REAR CYLINDER COVER", file="rear_cover.wpc")
    prof = [(-2.0, 0), (-2.0, d.BORE / 2), (0, d.BORE / 2), (0, d.COVER_D / 2), (d.COVER_T, d.COVER_D / 2),
            (d.COVER_T, 9.0), (d.COVER_T + 2.0, 9.0), (d.COVER_T + 2.0, 0)]
    shop.revolve(p, "cover", prof, 0, tol={("d", d.BORE): "f7"})
    shop.bolt_circle(p, "screws", d.COVER_T, d.COVER_PCD / 2, shop.SCREW["M3"]["clear"], 4, phase=45, through=True)
    frame(p, "inner", (0, 0, 0))
    frame(p, "screw_seat", (0, 0, d.COVER_T), z=(0, 0, -1))
    turned_sheet(p, (2, 1), (140, 160), (320, 160), notes=stock_note("A3", "CAST IRON EN-GJL-250 Ø35 BAR, TURNED"))
    return p


def _gland(name, title, size, spigot, af, head, bore, bore_tol="E9"):
    """A screwed gland nut: a hex head, a threaded spigot that presses the packing, bored for its rod.
    Turned from hexagon brass bar."""
    p = Part(material=BRASS, title=title, file=f"{name}.wpc")
    dia = float(size.lstrip("M"))
    s = p.sketch("XY", id="hex_sk", show_in="end")
    hx = s.polygon("hex", s.origin, 6, af)
    s.horizontal(hx.curves[0])
    p.extrude(s, head, combine="NewBody", flip=True, id="head")
    p.on_sheet("head", show_in="secA")
    sp = p.sketch("XY", id="spigot_sk", show_in="secA")
    sp.diameter(sp.circle(sp.origin, dia / 2, "spigot"), dia, on_drawing=False)
    p.extrude(sp, spigot, combine="Join", id="spigot")
    p.on_sheet("spigot", show_in="secA")
    p.op("Thread", "thread", face=topo(p.faces(surface="cylinder", radius=dia / 2)[0]))
    holes(p, "bore", "Z", spigot, [(0, 0)], bore, None, show_in="secA", through="all", tol=bore_tol)
    frame(p, "nose", (0, 0, spigot), z=(0, 0, -1))         # the end that presses the packing (into the box)
    frame(p, "under_head", (0, 0, 0), z=(0, 0, -1))
    p.op("Section", id="A", along="Plane", plane=axis("Y"), offset=0.0)
    milled_sheet(p, [section_view("secA", "A", (140, 160), of="end"), view("end", "Bottom", (300, 160))], (5, 1),
                 notes=stock_note("A3", f"BRASS CuZn39Pb3 HEXAGON {af:g} AF, TURNED"), made="turned")
    return p


def piston_rod_gland():
    """Piston rod gland nut: M8, 10 AF, bored Ø4 E9 (it guides the rod as well as packing it)."""
    return _gland("piston_rod_gland", "PISTON ROD GLAND", "M8", d.PRG_SPIGOT, 10.0, d.PRG_HEAD, 4.0)


def valve_rod_gland():
    """Valve rod gland nut: M6, 8 AF, bored Ø3 E9."""
    return _gland("valve_rod_gland", "VALVE ROD GLAND", "M6", 4.0, 8.0, 2.5, 3.0)


def cover_gasket():
    """Cylinder cover gasket: 0.5 fibre sheet, Ø32 / Ø16, four Ø3.4 holes. Cut with a punch set."""
    p = Part(material=GASKET, title="CYLINDER COVER GASKET", file="cover_gasket.wpc")
    s = p.sketch("XY", id="outline", show_in="end")
    s.diameter(s.circle(s.origin, d.COVER_D / 2, "o"), d.COVER_D)
    s.diameter(s.circle(s.origin, d.BORE / 2 + 0.25, "i"), d.BORE + 0.5)      # 0.25 clear of the cover's spigot
    p.extrude(s, d.GASKET, combine="NewBody", id="sheet")
    p.on_sheet("sheet", show_in="side")
    t = p.sketch(p.face(normal="+Z", at=d.GASKET), id="holes_place", show_in="end")
    shop.place_on_circle(t, d.COVER_PCD / 2, [45, 135, 225, 315], "h")
    p.hole(t, shop.SCREW["M3"]["clear"], id="holes")       # (punched: no edges to break)
    frame(p, "face", (0, 0, 0))
    milled_sheet(p, [view("end", "Top", (150, 160)), view("side", "Front", (290, 160))], (2, 1),
                 notes=stock_note("A3", "COMPRESSED FIBRE GASKET SHEET 0,5 (KLINGERSIL C-4400)", "PUNCHED"), made=None)
    return p


def chest_gasket():
    """Steam chest gasket (two: under the chest and under its cover): 0.5 fibre sheet, the chest's
    outline, its inside cut out, four Ø2.7 holes."""
    p = Part(material=GASKET, title="STEAM CHEST GASKET", file="chest_gasket.wpc")
    s = p.sketch("XZ" if False else "XY", id="outline", show_in="top")      # modelled flat; placed on the port face
    o = s.rect("o", CH_X0, -CH_Z, CH_X1 - CH_X0, 2 * CH_Z)
    i = s.rect("i", -d.CHEST_IN_X / 2, -d.CHEST_IN_Z / 2, d.CHEST_IN_X, d.CHEST_IN_Z)
    s.distance_u(o.points[0], s.origin, -CH_X0, id="x0")
    s.distance_u(o.points[0], o.points[1], CH_X1 - CH_X0, id="L")
    s.symmetric(o.points[0], o.points[3], "u")
    s.distance_v(o.points[0], o.points[3], 2 * CH_Z, id="W")
    s.symmetric(i.points[0], i.points[1], "v")
    s.symmetric(i.points[0], i.points[3], "u")
    s.distance_u(i.points[0], i.points[1], d.CHEST_IN_X, id="iL")
    s.distance_v(i.points[0], i.points[3], d.CHEST_IN_Z, id="iW")
    p.extrude(s, d.GASKET, combine="NewBody", id="sheet")
    p.on_sheet("sheet", show_in="front")
    holes(p, "holes", "Z", d.GASKET, [(x, z) for x, z in CHEST_SCREWS], shop.SCREW["M2.5"]["clear"], None,
          show_in="top", plain=True)
    frame(p, "face", (0, 0, 0))
    milled_sheet(p, [view("top", direction=(0, 0, 1), up=(0, 1, 0), at=(160, 170)), elevation("front", (160, 90))], (2, 1),
                 notes=stock_note("A3", "COMPRESSED FIBRE GASKET SHEET 0,5 (KLINGERSIL C-4400)", "CUT WITH A KNIFE ON A TEMPLATE"),
                 made=None)
    return p


def steam_chest():
    """Steam chest, brass: a frame 42 x 22 x 11, its inside 28 x 12 milled through (corners R3), four
    Ø2.7 holes for the M2.5 screws, the steam inlet tapped M5 through its top wall, the valve rod's
    stuffing box in its crank-end wall: tapped M6 for the gland, packing bore Ø4.8, neck Ø3 E9."""
    p = Part(material=BRASS, title="STEAM CHEST", file="steam_chest.wpc")
    T = d.CHEST_T
    s = p.sketch(shop.plane(p, "Y", 0, "face_plane"), id="outline", show_in="side")   # (u, v) = (z, x)
    o = s.rect("o", -CH_Z, CH_X0, 2 * CH_Z, CH_X1 - CH_X0)
    s.symmetric(o.points[0], o.points[1], "v")
    s.distance_u(o.points[0], o.points[1], 2 * CH_Z, id="W")
    s.distance_v(o.points[0], o.points[3], CH_X1 - CH_X0, id="L")
    s.distance_v(o.points[0], s.origin, -CH_X0, id="x0")
    p.extrude(s, T, combine="NewBody", id="frame")
    p.on_sheet("face_plane", on_drawing=False)
    p.on_sheet("frame", show_in="top")
    shop.rounded_box(p, "inside", "Y", 0, T, -d.CHEST_IN_Z / 2, d.CHEST_IN_Z / 2, -d.CHEST_IN_X / 2, d.CHEST_IN_X / 2, 3.0,
                     combine="Cut")
    p.on_sheet("inside_sketch", on_drawing=False)
    p.on_sheet("inside_plane", on_drawing=False)
    p.on_sheet("inside", on_drawing=False)
    p.dimension(p.face(normal="+X", at=-d.CHEST_IN_X / 2), p.face(normal="-X", at=d.CHEST_IN_X / 2), show_in="side",
                id="in_L")
    p.dimension(p.face(normal="+Z", at=-d.CHEST_IN_Z / 2), p.face(normal="-Z", at=d.CHEST_IN_Z / 2), show_in="side",
                id="in_W")
    holes(p, "screws", "Y", T, [(z, x) for x, z in CHEST_SCREWS], shop.SCREW["M2.5"]["clear"], None, show_in="side",
          through=True)
    tapped(p, "inlet", "Z", CH_Z, [(0, VR_Y)], "M5", None, show_in="top")
    # The valve rod's stuffing box, in the crank-end wall: neck, packing, thread.
    holes(p, "neck", "X", CH_X1, [(VR_Y, 0)], d.VALVE_ROD_D, None, show_in="end", through=True, tol="E9")
    holes(p, "packing", "X", CH_X1, [(VR_Y, 0)], 4.8, 7.0, show_in="end", plain=True)
    tapped(p, "gland_tap", "X", CH_X1, [(VR_Y, 0)], "M6", 5.0, show_in="end", thread=5.0)
    frame(p, "face", (0, 0, 0), x=(1, 0, 0), z=(0, -1, 0))        # on the gasket, towards the port face
    frame(p, "gland", (CH_X1, VR_Y, 0), x=(0, 1, 0), z=(1, 0, 0))
    frame(p, "inlet_seat", (0, VR_Y, CH_Z), x=(1, 0, 0), z=(0, 0, 1))
    p.on_sheet("outline/x0", at=(-23, 52))
    p.on_sheet("packing_place", on_drawing=False)
    p.on_sheet("gland_tap_place", on_drawing=False)
    p.on_sheet("in_L", at=(0, 45))
    milled_sheet(p, [elevation("side", (130, 175)), plan("top", (130, 260)), view("end", "Front", (290, 175))], (2, 1),
                 notes=stock_note("A3", "BRASS CuZn39Pb3 FLAT 25 x 12 x 45, MILLED", "INSIDE CORNERS R3"))
    return p


def chest_cover():
    """Steam chest cover, brass plate 3: the chest's outline, four Ø2.7 holes."""
    p = Part(material=BRASS, title="STEAM CHEST COVER", file="chest_cover.wpc")
    s = p.sketch(shop.plane(p, "Y", 0, "face_plane"), id="outline", show_in="side")
    o = s.rect("o", -CH_Z, CH_X0, 2 * CH_Z, CH_X1 - CH_X0)
    s.symmetric(o.points[0], o.points[1], "v")
    s.distance_u(o.points[0], o.points[1], 2 * CH_Z, id="W")
    s.distance_v(o.points[0], o.points[3], CH_X1 - CH_X0, id="L")
    s.distance_v(o.points[0], s.origin, -CH_X0, id="x0")
    p.extrude(s, d.CHEST_COVER_T, combine="NewBody", id="plate")
    p.on_sheet("face_plane", on_drawing=False)
    p.on_sheet("plate", show_in="top")
    holes(p, "screws", "Y", d.CHEST_COVER_T, [(z, x) for x, z in CHEST_SCREWS], shop.SCREW["M2.5"]["clear"], None,
          show_in="side", through=True)
    frame(p, "face", (0, 0, 0), x=(1, 0, 0), z=(0, -1, 0))
    frame(p, "screw_seat", (0, d.CHEST_COVER_T, 0), x=(1, 0, 0), z=(0, -1, 0))
    milled_sheet(p, [elevation("side", (150, 170)), plan("top", (150, 250)), view("iso", "Isometric", (320, 200))],
                 (2, 1), notes=stock_note("A3", "BRASS CuZn39Pb3 PLATE 3, MILLED"))
    return p


def union():
    """Pipe union for the steam inlet and the exhaust: M5 into the chest / cylinder, 7 AF hex, a Ø4
    spigot with a barb ridge for 3 mm bore silicone or PVC tube, bored Ø2.5. Brass hexagon bar."""
    p = Part(material=BRASS, title="PIPE UNION M5", file="union.wpc")
    s = p.sketch("XY", id="hex_sk", show_in="end")
    hx = s.polygon("hex", s.origin, 6, 7.0)
    s.horizontal(hx.curves[0])
    p.extrude(s, 4.0, combine="NewBody", id="hex")
    p.on_sheet("hex", show_in="secA")
    prof = [(4.0, 1.25), (4.0, 2.0), (9.0, 2.0), (9.0, 2.4), (10.0, 2.0), (12.0, 2.0), (12.0, 1.25)]
    sk = p.sketch("ZX", id="spigot_profile", show_in="secA")
    ax = sk.rotation_axis(sk.origin, (1, 0))
    sk.horizontal(ax)
    pts = [sk.point(z, r, f"q{k}") for k, (z, r) in enumerate(prof)]
    for k in range(len(pts)):
        sk.line(pts[k], pts[(k + 1) % len(pts)])
    sk.fix(*pts)
    p.revolve(sk, about=axis("Z"), combine="Join", id="spigot")
    p.dimension(p.face(normal="-Z", at=0.0), p.face(normal="+Z", at=12.0), show_in="secA", id="len")
    m = p.sketch("XY", id="thread_sk", show_in="secA")
    m.diameter(m.circle(m.origin, 2.5, "t"), 5.0, on_drawing=False)
    p.extrude(m, 5.0, flip=True, combine="Join", id="thread_part")
    p.on_sheet("thread_part", show_in="secA")
    p.op("Thread", "thread", face=topo(p.faces(surface="cylinder", radius=2.5)[0]))
    holes(p, "bore", "Z", 12.0, [(0, 0)], 2.5, None, show_in="secA", through="all", plain=True)
    frame(p, "seat", (0, 0, 0), z=(0, 0, -1))
    p.op("Section", id="A", along="Plane", plane=axis("Y"), offset=0.0)
    milled_sheet(p, [section_view("secA", "A", (140, 160), of="end"), view("end", "Top", (300, 160))], (5, 1),
                 notes=stock_note("A3", "BRASS CuZn39Pb3 HEXAGON 7 AF, TURNED", "SEAL THE THREAD WITH PTFE TAPE"),
                 made="turned")
    return p


PARTS = dict(steam_chest=steam_chest, chest_cover=chest_cover, union=union, cylinder=cylinder, front_cover=front_cover, rear_cover=rear_cover, piston_rod_gland=piston_rod_gland,
             valve_rod_gland=valve_rod_gland, cover_gasket=cover_gasket, chest_gasket=chest_gasket)

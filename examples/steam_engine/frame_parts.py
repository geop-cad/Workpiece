"""The frame: bedplate, cylinder support, crosshead guide. Milled parts, modelled with their own
datum corner or face at the origin (a shop's zero); dims.py says where each goes in the engine."""
from common import *  # noqa: F403
import dims as d

M3_CB = dict(kind="Counterbore", head=shop.SCREW["M3"]["cbd"], head_depth=shop.SCREW["M3"]["cb"])
M4_CB = dict(kind="Counterbore", head=shop.SCREW["M4"]["cbd"], head_depth=shop.SCREW["M4"]["cb"])

# Where the bedplate's holes are, in the engine's (world) x, y: each fastener's axis.
SUPPORT_HOLES = [(d.X_CYL_MID - 13.0, 0.0), (d.X_CYL_MID + 13.0, 0.0)]       # M4 x 35 into the cylinder
GUIDE_X = (d.GUIDE_X0 + d.GUIDE_X1) / 2
ACCESS_X = 9.0                     # guide: the crosshead pin's access hole, from the guide's middle
GUIDE_HOLES = [(GUIDE_X + sx * 15.0, sy * 6.0) for sx in (-1, 1) for sy in (-1, 1)]   # M3 into the guide
PED_Y = [d.Y_BUSH1 + d.PED_W / 2, d.Y_BUSH2 + d.PED_W / 2]
PED_HOLES = [(sx * 6.0, y) for y in PED_Y for sx in (-1, 1)]                  # M3 into the pedestals
MOUNT = 8.0                                                                    # mounting holes from the edges


def bedplate():
    """Aluminium plate 185 x 70 x 10 (sawn from 10 thick plate, faced both sides): counterbored M3
    from below for everything that stands on it, four Ø5.5 holes to bolt it to a base board."""
    p = Part(material=ALU, title="BEDPLATE", file="bedplate.wpc")
    L, W = d.BED_X1 - d.BED_X0, d.BED_Y1 - d.BED_Y0
    s = p.sketch("XY", id="outline", show_in="top")
    r = s.rect("b", 0, 0, L, W)
    s.coincident(r.points[0], s.origin)
    s.distance_u(r.points[0], r.points[1], L, id="L")
    s.distance_v(r.points[1], r.points[2], W, id="W")
    lay = Lay((0, L, 0, W))
    lay.add("outline/L", 0, 0, L, side="below")
    lay.add("outline/W", 1, 0, W, side="right")
    p.extrude(s, d.BED_T, combine="NewBody", id="plate")
    loc = lambda pts: [(x - d.BED_X0, y - d.BED_Y0) for x, y in pts]
    holes(p, "support", "Z", 0, loc(SUPPORT_HOLES), shop.SCREW["M4"]["clear"], None, show_in="top", from_first=True, lay=lay, through=True, **M4_CB)
    holes(p, "guide", "Z", 0, loc(GUIDE_HOLES), shop.SCREW["M3"]["clear"], None, show_in="top", from_first=True, lay=lay, through=True, **M3_CB)
    holes(p, "pedestal", "Z", 0, loc(PED_HOLES), shop.SCREW["M3"]["clear"], None, show_in="top", from_first=True, lay=lay, through=True, **M3_CB)
    holes(p, "mount", "Z", 0, [(MOUNT, MOUNT), (L - MOUNT, MOUNT), (MOUNT, W - MOUNT), (L - MOUNT, W - MOUNT)], 5.5,
          None, show_in="top", from_first=True, lay=lay, through=True)
    lay.apply(p)
    # Seats of the screws that go up from under the plate (on the counterbores' floors), z up the screw.
    frame(p, "cb_seat", (0, 0, M3_CB["head_depth"]), z=(0, 0, 1))
    # The callouts over the plate, each beside its own holes (model mm: x along, y across).
    for name, x, y in (("support", 40, W + 12), ("guide", 95, W + 22), ("pedestal", L + 32, W - 4)):
        p.on_sheet(f"{name}/callout", at=lay.to_sheet(x, y))
    p.on_sheet("mount/callout", at=lay.to_sheet(-28, -14), to=lay.to_sheet(MOUNT, MOUNT))
    # (The guide's holes across: beside them, inside the plate, not out at its edge 100 away.)
    gy = GUIDE_HOLES[0][1] - d.BED_Y0
    p.on_sheet("guide_place/d0v", at=lay.to_sheet(128, gy / 2))
    p.on_sheet("guide_place/d1v", at=lay.to_sheet(120, gy + 6))
    milled_sheet(p, [plan("top", (175, 180), style="HiddenDashed"), elevation("front", (175, 70)),
                     view("iso", "IsometricBelowFrontRight", (350, 250), scale=(1, 2))],
                 (1, 1), notes=stock_note("A3", "ALUMINIUM EN AW-6082 PLATE 10, SAWN 190 x 75", "FACED BOTH SIDES, MILLED", "ALL COUNTERBORES FROM BELOW"))
    return p


def cylinder_support():
    """Aluminium block under the cylinder: its height sets the cylinder's axis at H. Two M4 x 35
    screws from under the bedplate pass through it into the cylinder."""
    p = Part(material=ALU, title="CYLINDER SUPPORT", file="cylinder_support.wpc")
    h = d.H - d.CYL_Z
    s = p.sketch("XY", id="outline", show_in="top")
    r = s.rect("b", -17, -13, 34, 26)
    s.symmetric(r.points[0], r.points[1], "v")
    s.symmetric(r.points[1], r.points[2], "u")
    s.distance_u(r.points[0], r.points[1], 34)
    s.distance_v(r.points[1], r.points[2], 26)
    p.extrude(s, h, combine="NewBody", id="block")
    p.on_sheet("block/distance", show_in="front")
    # (the height, 24 = H - 16: toleranced, it sets the cylinder in line with the guide)
    holes(p, "screw", "Z", h, [(-13.0, 0.0), (13.0, 0.0)], shop.SCREW["M4"]["clear"], None, show_in="top", through=True)
    frame(p, "top", (0, 0, h))
    milled_sheet(p, [plan("top", (140, 190)), elevation("front", (140, 110)), view("iso", "Isometric", (300, 190))],
                 (2, 1), notes=stock_note("A3", "ALUMINIUM EN AW-6082 FLAT 40 x 25, MILLED", "HEIGHT 24 ±0,02 (FACE BOTH SIDES)"))
    return p


def guide():
    """Crosshead guide: a cast-iron block bored Ø12 H7 in line with the cylinder (bored in place on
    the bedplate with the cylinder support, through the cylinder's bore); a slot milled down from the
    top at its crank end lets the connecting rod swing; an oil hole over the crosshead."""
    p = Part(material=CAST_IRON, title="CROSSHEAD GUIDE", file="guide.wpc")
    L = d.GUIDE_X1 - d.GUIDE_X0                          # 44
    s = p.sketch("YZ", id="section", show_in="end")      # u = y, v = z
    r = s.rect("b", -d.GUIDE_W / 2, 0, d.GUIDE_W, d.GUIDE_TOP)
    s.symmetric(r.points[0], r.points[1], "v")
    s.horizontal(s.origin, r.points[0])
    s.distance_u(r.points[0], r.points[1], d.GUIDE_W)
    s.distance_v(r.points[1], r.points[2], d.GUIDE_TOP)
    c = s.point(0, d.H, "c")
    s.point_on(c, "v")
    s.distance_v(s.origin, c, d.H, tol=0.02, id="axis")      # the cylinder's axis height
    s.diameter(s.circle(c, d.XH_D / 2, "bore"), d.XH_D, tol="H7")
    p.extrude(s, L, symmetric=True, combine="NewBody", id="block")
    p.on_sheet("block/distance", show_in="top")
    # The rod's slot: 7 wide, from the top down to 8 under the axis, from the crank end 22 back.
    face, to = shop.flat_face(p, "Z", d.GUIDE_TOP)
    t = p.sketch(face, id="slot_sketch", show_in="top")
    sl = t.slot("s", 3.5, 0.0, 30.0, 7.0)
    t.horizontal(t.origin, sl.points[0])
    t.horizontal(sl.points[0], sl.points[1])
    t.distance_u(t.origin, sl.points[0], 3.5, id="slot_end")
    p.cut(t, d.GUIDE_TOP - (d.H - 8.0), id="slot")
    p.on_sheet("slot", show_in="secA")
    holes(p, "oil", "Z", d.GUIDE_TOP, [(-11.0, 0.0)], 1.5, d.GUIDE_TOP - d.H - d.XH_D / 2 + 0.5, show_in="top", plain=True)
    # The crosshead pin is pressed in (and out) through this hole, the crank at 60 deg.
    holes(p, "access", "Y", -d.GUIDE_W / 2, [(d.H, ACCESS_X)], 4.5, None, show_in="secA", through=True)
    tapped(p, "tap", "Z", 0, [(sx * 15.0, sy * 6.0) for sx in (-1, 1) for sy in (-1, 1)], "M3", 8.0, show_in="bottom")
    frame(p, "bore", (0, 0, d.H), x=(0, 1, 0), z=(1, 0, 0))
    p.on_sheet("access_place/d0u", at=(-9, 57))
    p.on_sheet("tap/callout", show_in="bottom", at=(-30, 28))
    p.op("Section", id="A", along="Plane", plane=axis("Y"), offset=0.0)
    milled_sheet(p, [plan("top", (120, 215)), section_view("secA", "A", (120, 120), of="top", caption_at=(0, -58)),
                     view("end", "Front", (250, 120)), view("bottom", direction=(0, 0, -1), up=(0, 1, 0), at=(250, 215), style="HiddenDashed"),
                     view("iso", "Isometric", (360, 200), scale=(1, 1))],
                 (2, 1), notes=stock_note("A3", "CAST IRON EN-GJL-250 BAR 50 x 25 x 46, MILLED",
                                                               "BORE Ø12 H7 IN PLACE, IN LINE", "WITH THE CYLINDER'S BORE"))
    return p


PARTS = dict(bedplate=bedplate, cylinder_support=cylinder_support, guide=guide)

"""The crankshaft line: crankshaft, crank web, crank pin, main bushes, pedestals, flywheel, eccentric
sheave. Turned parts are modelled about their own z (placed with z along world +y)."""
from common import *  # noqa: F403
import dims as d


def crankshaft():
    """Ø8 f7 journal, its end Ø10 s6 pressed into the crank web (the shoulder on the web's outer
    face sets the web square). From Ø10 silver steel, turned between centres."""
    p = Part(material=SILVER, title="CRANKSHAFT", file="crankshaft.wpc")
    L = d.SHAFT_END - d.Y_WEB0                           # 60.8
    prof = [(0, 0), (0, d.SHAFT_PRESS_D / 2), (d.WEB_T, d.SHAFT_PRESS_D / 2), (d.WEB_T, d.SHAFT_D / 2),
            (L, d.SHAFT_D / 2), (L, 0)]
    shop.revolve(p, "shaft", prof, 0, tol={("d", d.SHAFT_PRESS_D): "s6", ("d", d.SHAFT_D): "f7"})
    # The journal from the web outward: where it runs in the bushes, ground finish.
    j = p.faces(surface="cylinder", radius=d.SHAFT_D / 2, about="Z")
    p.surface_texture("Ra 0,8", on=topo(j[0]), show_in="secA")
    frame(p, "axis", (0, 0, 0))
    frame(p, "shoulder", (0, 0, d.WEB_T))
    frame(p, "sheave", (0, 0, d.Y_SHEAVE - d.Y_WEB0))
    frame(p, "fly", (0, 0, d.Y_FLY - d.Y_WEB0))
    turned_sheet(p, (2, 1), (190, 160), (360, 160),
                 notes=stock_note("A3", "SILVER STEEL Ø10 x 65", "TURNED BETWEEN CENTRES"))
    return p


def crank_web():
    """Ø36 x 6 disc crank: the shaft's Ø10 and the crank pin's Ø5 H7, 12 apart (the throw), both
    reamed in one setting on the mill. From Ø40 steel bar."""
    p = Part(material=STEEL, title="CRANK WEB", file="crank_web.wpc")
    prof = [(0, 0), (0, d.WEB_D / 2), (d.WEB_T, d.WEB_D / 2), (d.WEB_T, 0)]
    shop.revolve(p, "web", prof, 0)
    shop.holes_on(p, "shaft_hole", "Z", d.WEB_T, [(0, 0)], d.SHAFT_PRESS_D, None, through=True, tol="H7")
    hs = shop.holes_on(p, "pin_hole", "Z", d.WEB_T, [(d.R_CRANK, 0)], d.CRANKPIN_PRESS_D, None, through=True, tol="H7")
    frame(p, "shaft", (0, 0, d.WEB_T))           # on the outer face, where the shaft's shoulder sits
    frame(p, "pin", (d.R_CRANK, 0, 0))           # on the inner face, where the pin's shoulder sits
    frame(p, "rod_plane", (d.R_CRANK, 0, -(d.ROD_T / 2 + d.END_PLAY)))   # the connecting rod's middle plane
    turned_sheet(p, (2, 1), (150, 160), (320, 160), end="Top",
                 notes=stock_note("A3", "STEEL Ø40 x 8, TURNED", "BOTH HOLES REAMED IN ONE SETTING"))
    return p


def crank_pin():
    """Crank pin, silver steel: a Ø9 x 1.5 head that keeps the connecting rod on, Ø6 f7 running in the
    big-end bush, Ø5 s6 pressed into the web (from the rod's side, through the big end)."""
    p = Part(material=SILVER, title="CRANK PIN", file="crank_pin.wpc")
    head = 2.0
    run_l = d.ROD_T + 2 * d.END_PLAY                    # 5.4: the rod and its end play
    a, b = head + run_l, head + run_l + d.WEB_T
    prof = [(0, 0), (0, 4.5), (head, 4.5), (head, d.CRANKPIN_D / 2), (a, d.CRANKPIN_D / 2), (a, d.CRANKPIN_PRESS_D / 2),
            (b, d.CRANKPIN_PRESS_D / 2), (b, 0)]
    shop.revolve(p, "pin", prof, 0, tol={("d", d.CRANKPIN_D): "f7", ("d", d.CRANKPIN_PRESS_D): "s6"})
    frame(p, "shoulder", (0, 0, a))
    turned_sheet(p, (5, 1), (150, 150), (320, 150), notes=stock_note("A3", "SILVER STEEL Ø10 x 16, TURNED"))
    return p


def main_bush():
    """Bronze main bearing bush: Ø8 H7 bore (reamed after pressing in), Ø12 r6 pressed into the
    pedestal; an Ø1.5 oil hole drilled through the pedestal's after pressing."""
    p = Part(material=BRONZE, title="MAIN BEARING BUSH", file="main_bush.wpc")
    prof = [(0, d.SHAFT_D / 2), (0, d.BUSH_OD / 2), (d.BUSH_L, d.BUSH_OD / 2), (d.BUSH_L, d.SHAFT_D / 2)]
    shop.revolve(p, "bush", prof, 0, tol={("d", d.SHAFT_D): "H7", ("d", d.BUSH_OD): "r6"})
    frame(p, "face", (0, 0, 0))
    turned_sheet(p, (5, 1), (150, 150), (320, 150),
                 notes=stock_note("A3", "BRONZE CuSn7Zn4Pb7 Ø14 BAR, TURNED", "REAM Ø8 H7 AFTER PRESSING IN",
                                  "OIL HOLE Ø1,5: DRILL THROUGH THE PEDESTAL'S"))
    return p


def pedestal():
    """Main bearing pedestal, milled from brass flat 25 x 10: a foot, a column, a crown R9 about the
    shaft; the bush's seat Ø12 H7 bored through; an oil hole in the crown; two M3 from below."""
    p = Part(material=BRASS, title="MAIN BEARING PEDESTAL", file="pedestal.wpc")
    s = p.sketch("ZX", id="outline", show_in="secA")       # u = z (up), v = x (along the engine)
    along_z, along_x = s.horizontal, s.vertical               # (on ZX "horizontal" is along u = z)
    foot, col, r = 5.0, 9.0, 2.0                              # foot height, column half width, milled corner
    P = lambda name, u, v: s.point(u, v, name)
    p0, p1, p2 = P("p0", 0, -12), P("p1", 0, 12), P("p2", foot, 12)
    a1, a2, p4 = P("a1", foot, col + r), P("a2", foot + r, col), P("p4", d.H, col)
    p5, b2, b1, p7 = P("p5", d.H, -col), P("b2", foot + r, -col), P("b1", foot, -col - r), P("p7", foot, -12)
    k1, k2, c = P("k1", foot + r, col + r), P("k2", foot + r, -col - r), P("c", d.H, 0)
    l01, l12, l2a = s.line(p0, p1), s.line(p1, p2), s.line(p2, a1)
    f1 = s.arc(k1, a1, a2, "f1")
    la4 = s.line(a2, p4)
    s.arc(c, p4, p5, "crown", cw=True)
    l5b = s.line(p5, b2)
    f2 = s.arc(k2, b2, b1, "f2")
    lb7, l70 = s.line(b1, p7), s.line(p7, p0)
    along_z(p1, p2); along_x(p2, a1); along_z(a2, p4); along_z(p5, b2); along_x(b1, p7); along_z(p7, p0)
    s.tangent(l2a, f1); s.tangent(f1, la4); s.tangent(l5b, f2); s.tangent(f2, lb7)
    along_x(p4, c); along_x(c, p5)
    s.point_on(p0, "v")
    s.symmetric(p0, p1, "u")
    s.symmetric(p4, p5, "u")
    s.distance_v(p0, p1, 2 * 12)
    s.distance_v(b2, a2, 2 * col)
    s.distance_u(p0, p7, foot)
    along_x(p2, p7)
    s.radius(f1, r)
    s.equal(f1, f2)
    s.distance_u(s.origin, c, d.H, tol=0.02)                # the shaft height: the same as the cylinder's
    s.diameter(s.circle(c, d.BUSH_OD / 2, "seat"), d.BUSH_OD, tol="H7")   # the bush's seat, bored through
    p.extrude(s, d.PED_W, symmetric=True, combine="NewBody", id="body")
    # (From a plane 1 over the crown: a hole started on the plane that only touches the crown at its
    # top fails, see NOTES.)
    shop.holes_on(p, "oil", "Z", d.H + col + 1, [(0, 0)], 1.5, col + 1 - d.BUSH_OD / 2 + 0.5, plain=True)
    tapped(p, "tap", "Z", 0, [(-6, 0), (6, 0)], "M3", 8.0, show_in="bottom")
    p.on_sheet("oil/callout", show_in="secA")
    frame(p, "bore", (0, -d.PED_W / 2, d.H), z=(0, 1, 0))
    p.op("Section", id="A", along="Plane", plane=axis("Y"), offset=0.0)
    milled_sheet(p, [view("front", "Front", (110, 165)), section_view("secA", "A", (210, 165), of="front"),
                     projected("bottom", "secA", "Below", 85, style="HiddenDashed"), view("iso", "Isometric", (340, 220), scale=(1, 1))],
                 (2, 1), notes=stock_note("A3", "BRASS CuZn39Pb3 FLAT 25 x 10, MILLED"))
    return p


def flywheel():
    """Ø90 cast-iron flywheel: rim 7 x 12, a 4 thick web with six Ø14 lightening holes, a Ø20 hub
    with an M4 grub screw outboard of the rim. Turned from a cast-iron disc Ø95 x 22."""
    p = Part(material=CAST_IRON, title="FLYWHEEL", file="flywheel.wpc")
    R = d.FLYWHEEL_D / 2
    prof = [(0, 4), (0, 10), (6, 10), (6, 38), (2, 38), (2, R), (14, R), (14, 38), (10, 38), (10, 10),
            (20, 10), (20, 4)]
    shop.revolve(p, "wheel", prof, 0, tol={("d", d.SHAFT_D): "H7"}, big=True)
    shop.bolt_circle(p, "lighten", 6, 24, 14, 6, through=True, phase=30)
    shop.radial(p, "grub", 10, 17, 3.3, 6.5, 1, kind="Tapped", size="M4", thread_depth=6.5)   # threaded into the bore
    # The set screw's seat: the bottom of its hole, on the shaft (Ø8: 4 off the axis), z out along it.
    frame(p, "grub_seat", (d.SHAFT_D / 2, 0, 17), x=(0, 1, 0), z=(1, 0, 0))
    frame(p, "hub", (0, 0, 0))
    turned_sheet(p, (1, 1), (150, 160), (310, 160),
                 notes=stock_note("A3", "CAST IRON DISC Ø95 x 22, TURNED", "BALANCE STATICALLY"))
    return p


PARTS = dict(crankshaft=crankshaft, crank_web=crank_web, crank_pin=crank_pin, main_bush=main_bush,
             pedestal=pedestal, flywheel=flywheel)

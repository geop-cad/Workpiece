"""Bought parts: simple bodies with their datasheet's outline, mounting faces and holes where they
are, and the ports their wires or tubes plug into. No drawings (they are bought); each one's
origin is where it sits (stated per part)."""
from common import *  # noqa: F401,F403

from sheetmetal import SOL_PITCH, IEC_CUT, SWITCH_CUT, SSR_PITCH  # noqa: E402

BOUGHT = {}    # name: (maker / standard, designation) for the BOM


def _p(name, file, title, maker, designation, material="Plastic (bought)"):
    BOUGHT[file] = (maker, designation)
    return Part(material=material, title=title, file=file + ".wpc")


def box(p, id, x0, x1, y0, y1, z0, z1, first=False):
    shop.block(p, id, "Z", z0, z1, x0, x1, y0, y1, combine="NewBody" if first else "Join")


def cyl(p, id, normal, lo, hi, u, v, r, first=False):
    """A cylinder r along `normal` from lo to hi, its axis at (u, v) of the plane (PLANE_UV);
    (shop.cylinder leaves the circle's size free: NOTES.md)."""
    s = p.sketch(shop.plane(p, normal, lo, f"{id}_plane"), id=id + "_sketch", on_drawing=False)
    c = s.point(u, v, "c")
    s.fix(c)
    s.diameter(s.circle(c, r, "k"), 2 * r)
    p.extrude(s, hi - lo, id=id, combine="NewBody" if first else "Join")


def hexagon(p, id, across, z0, z1, first=True):
    """A hexagon `across` flats about the z axis, from z0 to z1, two of its sides along y."""
    s = p.sketch(shop.plane(p, "Z", z0, f"{id}_plane"), id=id + "_sk", on_drawing=False)
    h = s.polygon("h", s.origin, 6, across)
    s.horizontal(h.points[0], h.points[1])
    p.extrude(s, z1 - z0, combine="NewBody" if first else "Join", id=id)


def plain(p, id, prof):
    """A body turned from (z, r) corners about z, fixed where it is (shop.plain leaves its axis
    free to turn: NOTES.md)."""
    s = p.sketch("ZX", id=id + "_profile", on_drawing=False)
    ax = s.rotation_axis(s.origin, (1, 0))
    s.horizontal(ax)
    pts = [s.point(z, r, f"p{i}") for i, (z, r) in enumerate(prof)]
    for i in range(len(pts)):
        s.line(pts[i], pts[(i + 1) % len(pts)])
    s.fix(*pts)
    p.revolve(s, about=axis("Z"), combine="NewBody", id=id)


def heater():
    """Screw-in element 230 V 1000 W, G 1/2 boss, hex 27; origin on the lid's top face, z up."""
    p = _p("heater", "heater", "HEATING ELEMENT 1000 W", "screw-in element (e.g. Gaggia-type spare)",
           "230 V 1000 W, G 1/2 boss hex 27, Ø6 sheath, 90 mm immersion", "Copper")
    hexagon(p, "hex", 27.0, 0.0, 10.0)
    cyl(p, "boss", "Z", -16.0, 0.0, 0.0, 0.0, 9.2)           # the thread, as its tap drill's bore
    for k, y in enumerate((-5.5, 5.5)):
        cyl(p, f"leg{k}", "Z", -90.0, -16.0, 0.0, y, 3.0)
    box(p, "bend", -3.0, 3.0, -8.5, 8.5, -94.0, -90.0)
    for k, y in enumerate((-6.0, 6.0)):
        cyl(p, f"stud{k}", "Z", 10.0, 24.0, 0.0, y, 2.0)
    shop.port(p, "a", (-2.0, -6.0, 20.0), (-1, 0, 0), "M4 stud, ring lug", 8.0)
    shop.port(p, "b", (-2.0, 6.0, 20.0), (-1, 0, 0), "M4 stud, ring lug", 8.0)
    return p


def ksd301():
    """Thermal cut-out KSD301, 125 °C NC manual reset, 250 V 16 A; origin on the lid's top face
    under its middle, its screws along x 24 apart."""
    p = _p("ksd301", "ksd301", "THERMAL CUT-OUT KSD301 125 °C", "KSD301 (generic)", "125 °C NC, manual reset, 16 A 250 V")
    box(p, "flange", -15.5, 15.5, -6.0, 6.0, 0.0, 1.0, first=True)
    cyl(p, "cap", "Z", 1.0, 9.0, 0.0, 0.0, 8.5)
    cyl(p, "housing", "Z", 9.0, 18.0, 0.0, 0.0, 7.5)
    for k, y in enumerate((-4.0, 4.0)):
        box(p, f"tab{k}", -3.15, 3.15, y - 0.4, y + 0.4, 18.0, 26.0)
    shop.holes_on(p, "screw", "Z", 1.0, [(-KSD_PITCH / 2, 0.0), (KSD_PITCH / 2, 0.0)], 3.4, None, plain=True)
    shop.port(p, "a", (-3.5, -4.0, 22.0), (-1, 0, 0), "6.3 mm flag receptacle", 8.0)
    shop.port(p, "b", (-3.5, 4.0, 22.0), (-1, 0, 0), "6.3 mm flag receptacle", 8.0)
    return p


def thermocouple():
    """K-type thermocouple, M4 screw probe; origin on the lid's top face, z up."""
    p = _p("thermocouple", "thermocouple", "THERMOCOUPLE K M4", "K-type probe (generic)", "M4 x 6 screw tip, hex 7, 1 m lead")
    hexagon(p, "hex", 7.0, 0.0, 4.0)
    cyl(p, "sleeve", "Z", 4.0, 16.0, 0.0, 0.0, 2.5)
    shop.port(p, "lead", (-2.5, 0.0, 13.0), (-1, 0, 0), "thermocouple lead (right-angle exit)", 5.0)
    return p


def elbow():
    """Elbow compression fitting G 1/8 male x 6 mm tube, brass; origin on the face it seals on,
    z out; the tube leaves along +x."""
    p = _p("elbow", "elbow", "ELBOW G1/8 x 6", "compression elbow (generic)", "G 1/8 male x 6 mm tube 90°, brass", "Brass")
    hexagon(p, "hex", 14.0, 0.0, 8.0)
    box(p, "body", -6.0, 6.0, -6.0, 6.0, 8.0, 18.0)
    cyl(p, "nut", "X", 6.0, 12.0, 0.0, 13.0, 6.0)
    shop.port(p, "tube", (12.0, 0.0, 13.0), (1, 0, 0), "6 mm tube", 6.0)
    return p


def banjo():
    """Banjo fitting G 1/8 x 6 mm tube (a hollow bolt through a banjo eye that turns to any way);
    origin on the face it seals on, z out; the tube leaves along +x."""
    p = _p("banjo", "banjo", "BANJO G1/8 x 6", "banjo fitting (generic)", "G 1/8 hollow bolt, banjo eye for 6 mm tube, 2 bonded seals",
           "Brass")
    cyl(p, "eye", "Z", 0.0, 10.0, 0.0, 0.0, 8.0, first=True)
    hexagon(p, "head", 14.0, 10.0, 16.0, first=False)
    cyl(p, "spigot", "X", 8.0, 16.0, 0.0, 5.0, 4.0)
    shop.port(p, "tube", (16.0, 0.0, 5.0), (1, 0, 0), "6 mm tube", 6.0)
    return p


def pump():
    """Ulka EP5 vibratory pump 230 V 50 Hz 48 W; origin on its axis in the coil's middle, axis
    along y (inlet -y, outlet +y), 124 long over its fittings; held by its two Ø14 spigots in
    rubber grommets 42 each side of the coil's middle."""
    p = _p("pump", "pump", "PUMP ULKA EP5", "CEME / Ulka", "EP5 230 V 50 Hz 48 W, 15 bar")
    box(p, "coil", -25.0, 25.0, -25.0, 25.0, -25.0, 25.0, first=True)
    cyl(p, "body", "Y", 25.0, 38.0, 0.0, 0.0, 13.0)
    cyl(p, "spigot_out", "Y", 38.0, 56.0, 0.0, 0.0, 7.0)
    cyl(p, "nozzle", "Y", 56.0, 64.0, 0.0, 0.0, 6.0)
    cyl(p, "spigot_in", "Y", -45.0, -25.0, 0.0, 0.0, 7.0)
    cyl(p, "barb", "Y", -60.0, -45.0, 0.0, 0.0, 4.0)
    for k, x in enumerate((-8.0, 8.0)):
        box(p, f"tab{k}", x - 3.15, x + 3.15, -0.4, 0.4, 25.0, 33.0)
    shop.port(p, "inlet", (0.0, -60.0, 0.0), (0, -1, 0), "barb 8 mm, silicone 5 x 9", 6.0)
    shop.port(p, "outlet", (0.0, 64.0, 0.0), (0, 1, 0), "G 1/8 compression, 6 mm tube", 10.0)
    shop.port(p, "L", (-8.0, 0.0, 33.0), (0, 0, 1), "6.3 mm tab", 10.0)
    shop.port(p, "N", (8.0, 0.0, 33.0), (0, 0, 1), "6.3 mm tab", 10.0)
    return p


def opv():
    """Over-pressure valve, brass, set to 10 bar; origin on the face that sits on the frame's
    wall (looking +x in it), the block behind (-x): in (below), out and return (above)."""
    p = _p("opv", "opv", "OVER-PRESSURE VALVE 10 BAR", "espresso OPV (generic)", "brass, adjustable 8-14 bar, G 1/8 ports, return barb",
           "Brass")
    box(p, "block", -20.0, 0.0, -15.0, 15.0, -10.0, 10.0, first=True)
    cyl(p, "spring", "Y", 15.0, 40.0, 0.0, -10.0, 7.0)        # (on a Y plane: u = z, v = x)
    cyl(p, "in_nut", "Z", -22.0, -10.0, -10.0, -6.0, 6.0)
    cyl(p, "out_nut", "Z", 10.0, 22.0, -10.0, 0.0, 6.0)
    cyl(p, "ret", "Z", 10.0, 22.0, -10.0, 10.0, 3.0)
    shop.port(p, "in", (-10.0, -6.0, -22.0), (0, 0, -1), "6 mm tube", 10.0)
    shop.port(p, "out", (-10.0, 0.0, 22.0), (0, 0, 1), "6 mm tube", 10.0)
    shop.port(p, "return", (-10.0, 10.0, 22.0), (0, 0, 1), "barb 6 mm, silicone 4 x 7", 10.0)
    shop.holes_on(p, "m4", "X", 0.0, [(-9.0, 0.0), (9.0, 0.0)], 4.0, 8.0, kind="Tapped", size="M4", thread_depth=6.0)
    return p


def solenoid():
    """3-way solenoid valve 230 V AC 8 W, brass body; origin under its middle on the shelf, two
    M4 in its base 20 apart along x; in +y, out +x, the exhaust's spigot down through the shelf."""
    p = _p("solenoid", "solenoid", "SOLENOID VALVE 3-WAY", "CEME / Olab (generic)", "3-way NC, 230 V 50 Hz 8 W, G 1/8 ports")
    box(p, "body", -15.0, 15.0, -15.0, 15.0, 0.0, 20.0, first=True)
    box(p, "coil", -15.0, 15.0, -18.0, 18.0, 20.0, 56.0)
    for k, y in enumerate((-6.0, 6.0)):
        box(p, f"tab{k}", -3.15, 3.15, y - 0.4, y + 0.4, 56.0, 64.0)
    cyl(p, "in_nut", "Y", 15.0, 27.0, 10.0, 0.0, 6.0)          # (Y plane: u = z, v = x)
    cyl(p, "out_nut", "X", 15.0, 27.0, 0.0, 10.0, 6.0)
    cyl(p, "ex_spigot", "Z", -12.0, 0.0, 0.0, 8.0, 4.0)        # the exhaust, down through the shelf
    shop.port(p, "in", (0.0, 27.0, 10.0), (0, 1, 0), "6 mm tube", 10.0)
    shop.port(p, "out", (27.0, 0.0, 10.0), (1, 0, 0), "6 mm tube", 10.0)
    shop.port(p, "exhaust", (0.0, 8.0, -12.0), (0, 0, -1), "barb 8 mm, silicone 6 x 9", 10.0)
    shop.port(p, "L", (0.0, -6.0, 64.0), (0, 0, 1), "6.3 mm tab", 10.0)
    shop.port(p, "N", (0.0, 6.0, 64.0), (0, 0, 1), "6.3 mm tab", 10.0)
    shop.holes_on(p, "m4", "Z", 0.0, [(-SOL_PITCH / 2, 0.0), (SOL_PITCH / 2, 0.0)], 4.0, 8.0, kind="Tapped", size="M4",
                  thread_depth=6.0)
    return p


def iec_inlet():
    """IEC 60320 C14 inlet with fuse drawer (T 6,3 A 5x20), snap-in; origin on the back panel's
    outside face, x into the machine."""
    p = _p("iec_inlet", "iec_inlet", "MAINS INLET C14 + FUSE", "Schurter KM type (or equal)", "C14 snap-in, fuse drawer 5x20 T6,3A")
    box(p, "flange", -3.0, 0.0, -18.0, 18.0, -20.0, 20.0, first=True)
    box(p, "body", 0.0, 28.0, -IEC_CUT[0] / 2 + 0.2, IEC_CUT[0] / 2 - 0.2, -IEC_CUT[1] / 2 + 0.2, IEC_CUT[1] / 2 - 0.2)
    for k, (y, z) in enumerate(((-7.0, -6.0), (7.0, -6.0), (0.0, 7.0))):
        box(p, f"tab{k}", 28.0, 36.0, y - 3.15, y + 3.15, z - 0.4, z + 0.4)
    for name, (y, z) in zip(("L", "N", "PE"), ((-7.0, -6.0), (7.0, -6.0), (0.0, 7.0))):
        shop.port(p, name, (36.0, y, z), (1, 0, 0), "6.3 mm tab", 10.0)
    return p


def rocker():
    """Rocker switch KCD3 16(6) A 250 V, panel cut-out 30 x 22; origin on the front panel's outside
    face, x out of the machine."""
    p = _p("rocker", "rocker", "ROCKER SWITCH KCD3", "KCD3 (generic)", "1-pole on/off 16(6) A 250 V, cut-out 30 x 22")
    box(p, "bezel", 0.0, 4.0, -16.5, 16.5, -12.5, 12.5, first=True)
    box(p, "body", -28.0, 0.0, -SWITCH_CUT[0] / 2 + 0.2, SWITCH_CUT[0] / 2 - 0.2, -SWITCH_CUT[1] / 2 + 0.2,
        SWITCH_CUT[1] / 2 - 0.2)
    shop.port(p, "in", (-28.0, -6.0, 0.0), (-1, 0, 0), "6.3 mm tab", 10.0)
    shop.port(p, "out", (-28.0, 6.0, 0.0), (-1, 0, 0), "6.3 mm tab", 10.0)
    return p


def pid():
    """PID controller 48 x 48 (REX-C100 class), K input, SSR output; origin on the front panel's
    outside face, x out of the machine; its clamp not modelled."""
    p = _p("pid", "pid", "PID CONTROLLER 48x48", "RKC REX-C100 (or equal)", "48 x 48, 230 V, K input, SSR drive out")
    box(p, "bezel", 0.0, 8.0, -24.0, 24.0, -24.0, 24.0, first=True)
    box(p, "body", -100.0, 0.0, -22.2, 22.2, -22.2, 22.2)
    for name, (y, z) in zip(("L", "N", "SSR+", "SSR-", "TC+", "TC-"),
                            ((-15, 12), (-15, 4), (0, 12), (0, 4), (15, 12), (15, 4))):
        shop.port(p, name, (-100.0, float(y), float(z)), (-1, 0, 0), "screw terminal", 10.0)
    return p


def ssr():
    """Solid-state relay 25 A, 3-32 V DC control (Fotek SSR-25DA class); origin under its middle
    on the base, its two screws along x 47,6 apart."""
    p = _p("ssr", "ssr", "SOLID-STATE RELAY 25 A", "Fotek (or equal)", "SSR-25DA, 24-380 V AC, 3-32 V DC in")
    box(p, "body", -31.25, 31.25, -22.5, 22.5, 0.0, 23.0, first=True)
    shop.holes_on(p, "screw", "Z", 23.0, [(-SSR_PITCH / 2, 0.0), (SSR_PITCH / 2, 0.0)], 4.5, None, plain=True)
    for name, (x, y) in zip(("1", "2", "3", "4"), ((-12, -12), (-12, 12), (12, -12), (12, 12))):
        shop.port(p, name, (float(x), float(y), 23.0), (0, 0, 1), "M4 screw terminal", 10.0)
    return p


def wago():
    """Lever connector Wago 221-415 (5 ways, 4 mm²), on a 221-500 carrier stuck to the base; origin
    under its middle, its levers along x."""
    p = _p("wago", "wago", "WAGO 221-415", "Wago", "221-415 5-way + 221-500 carrier")
    box(p, "body", -15.0, 15.0, -9.5, 9.5, 0.0, 9.0, first=True)
    for k in range(5):
        shop.port(p, f"p{k + 1}", (-12.0 + 6.0 * k, -9.5, 4.5), (0, -1, 0), "lever clamp", 10.0)
    return p


def earth_stud():
    """Earth stud: M4 x 16 screw from below, a nut to the base, the lugs, a nut and a lock nut;
    origin on the base's top face, z up."""
    p = _p("earth_stud", "earth_stud", "EARTH STUD M4", "ISO 4762 / ISO 4032", "M4 x 16 A2, 3 nuts, toothed washer", "Steel")
    hexagon(p, "nut", 7.0, 0.0, 3.2)
    cyl(p, "stud", "Z", 3.2, 14.0, 0.0, 0.0, 2.0)
    for k, a in enumerate((0.0, 120.0, 240.0)):
        shop.port(p, f"pe{k + 1}", (0.0, 0.0, 6.0 + 2.0 * k), (math.cos(math.radians(a)), math.sin(math.radians(a)), 0),
                  "M4 ring lug", 8.0)
    return p


def shower_screen():
    """Shower screen Ø60 x 1,5, stainless (E61 size, flat); origin on its upper face, z up."""
    p = _p("shower_screen", "shower_screen", "SHOWER SCREEN Ø60", "E61-size spare", "Ø60 x 1,5 flat, stainless", "Stainless 1.4301")
    cyl(p, "disc", "Z", -SCREEN_T, 0.0, 0.0, 0.0, SCREEN_D / 2 - 0.5, first=True)   # (Ø59: clear of the recess's R0,4)
    return p


def gasket():
    """Group gasket 73 x 57 x 8 (E61 size), silicone/EPDM; origin on its upper face, z up."""
    p = _p("gasket", "gasket", "GROUP GASKET 73x57x8", "E61-size spare", "73 x 57 x 8, food-grade silicone", "EPDM")
    # (Drawn as it sits squeezed into the Ø72,5 bore, its upper outer edge rounded off 0,5 by the
    # seat's R0,4: the static check counts a rubber ring's square corner in a fillet.)
    plain(p, "ring", [(-GASKET[2], GASKET[1] / 2), (-GASKET[2], G_GASKET_BORE / 2), (-0.5, G_GASKET_BORE / 2),
                      (0.0, G_GASKET_BORE / 2 - 0.5), (0.0, GASKET[1] / 2)])
    return p


def basket():
    """58 mm double filter basket, stainless; origin on the underside of its rim, z up."""
    p = _p("basket", "basket", "FILTER BASKET 58 DOUBLE", "58 mm basket (generic)", "double, 18 g, stainless", "Stainless 1.4301")
    plain(p, "cup", [(1.0, 29.0), (1.0, 34.0), (0.0, 34.0), (0.0, 29.0), (-PF_DEPTH + 2.0, 29.0), (-PF_DEPTH + 2.0, 0.0),
               (-PF_DEPTH + 2.6, 0.0), (-PF_DEPTH + 2.6, 28.4), (0.0, 28.4), (1.0, 28.4)])
    return p


def rivnut():
    """M4 rivet nut, flat head Ø9 x 0,8, steel zinc, for 0,5-3 mm sheet in a Ø6 hole; origin on the
    sheet's face its head lies on, the shank down (-z), set (shank not shown swollen)."""
    p = _p("rivnut", "rivnut", "RIVET NUT M4", "rivet nut (generic)", "M4 flat head, steel zinc, grip 0,5-3", "Steel")
    plain(p, "nut", [(-9.0, 2.0), (-9.0, 2.95), (0.0, 2.95), (0.0, 4.5), (0.8, 4.5), (0.8, 2.0)])
    return p


PARTS = {f.__name__: f for f in (heater, ksd301, thermocouple, elbow, banjo, pump, opv, solenoid, iec_inlet, rocker,
                                 pid, ssr, wago, earth_stud, shower_screen, gasket, basket, rivnut)}

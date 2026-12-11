"""What moves: piston, piston rod, crosshead, connecting rod with its big-end bush, eccentric sheave,
strap and cap, eccentric rod, valve rod with its fork, slide valve."""
import math

from common import *  # noqa: F403
import dims as d

ROD_PIN_LOCAL = 11.0          # crosshead: pin from its head-end face (d.XH_PIN)


def piston():
    """Cast-iron piston Ø16 g6 x 12 (lapped to the bore: 0.006-0.035 clearance), two 1 x 0.5 grooves
    that hold oil and break up the leak path; tapped M3 through for the piston rod."""
    p = Part(material=CAST_IRON, title="PISTON", file="piston.wpc")
    R, L = d.BORE / 2, d.PISTON_L
    g = 0.5
    prof = [(0, 0), (0, R), (3.5, R), (3.5, R - g), (4.5, R - g), (4.5, R), (7.5, R), (7.5, R - g), (8.5, R - g),
            (8.5, R), (L, R), (L, 0)]
    shop.revolve(p, "piston", prof, 0, tol={("d", d.BORE, 0.0): "g6"},
                 sharp=[(3.5, R - g), (4.5, R - g), (7.5, R - g), (8.5, R - g)])
    tapped(p, "rod_tap", "Z", L, [(0, 0)], "M3", None)
    frame(p, "front", (0, 0, L))            # the crank-side face, where the rod's shoulder bears
    turned_sheet(p, (5, 1), (140, 150), (320, 150),
                 notes=stock_note("A3", "CAST IRON EN-GJL-250 Ø20 BAR, TURNED", "LAP TO THE BORE: CLEARANCE 0,006-0,035"))
    return p


def piston_rod():
    """Stainless piston rod Ø4 h8 (ground bar), M3 at both ends: into the piston up to the Ø4
    shoulder, into the crosshead with a lock nut (which sets the piston's clearance at both ends)."""
    p = Part(material=STAINLESS, title="PISTON ROD", file="piston_rod.wpc", sectioned=False)
    a, b, L = d.PISTON_L, d.PISTON_ROD_L - d.ROD_THREAD_XH, d.PISTON_ROD_L
    prof = [(0, 0), (0, 1.5), (a, 1.5), (a, d.ROD_D / 2), (b, d.ROD_D / 2), (b, 1.5), (L, 1.5), (L, 0)]
    shop.revolve(p, "rod", prof, 0, tol={("d", d.ROD_D): "h8"})
    for k, f in enumerate(p.faces(surface="cylinder", radius=1.5)):
        p.op("Thread", f"thread{k}", face=topo(f))
    rodf = p.faces(surface="cylinder", radius=d.ROD_D / 2)
    p.surface_texture("Ra 0,4", on=topo(rodf[0]), show_in="secA")
    frame(p, "piston", (0, 0, a))                 # the shoulder on the piston's front face
    frame(p, "xh_end", (0, 0, L))                 # its end, in the crosshead
    turned_sheet(p, (2, 1), (190, 150), (370, 150),
                 notes=stock_note("A3", "STAINLESS 1.4305 GROUND BAR Ø4 h8, TURNED", "Ø4 POLISHED (RUNS IN THE GLAND)"))
    return p


def crosshead():
    """Crosshead: a Ø12 f7 slipper in the guide's Ø12 H7 bore, slotted 5.2 for the rod's small end,
    cross-drilled Ø4 H7 for the pin (a Ø4 m6 dowel pressed in), tapped M3 for the piston rod."""
    p = Part(material=STEEL, title="CROSSHEAD", file="crosshead.wpc")
    R, L = d.XH_D / 2, d.XH_L
    shop.revolve(p, "body", [(0, 0), (0, R), (L, R), (L, 0)], 0, tol={("d", d.XH_D): "f7"})
    s = p.sketch("ZX", id="slot_sketch", show_in="secA")      # u = z (along the crosshead), v = x
    floor = ROD_PIN_LOCAL - 5.0
    r = s.rect("s", floor, -R - 1, L + 1 - floor, 2 * R + 2)
    s.distance_u(s.origin, r.points[0], floor, id="floor")
    s.symmetric(r.points[0], r.points[3], "u")
    # (the cutter's run past the crosshead's end and outside: no numbers of the drawing)
    s.distance_u(r.points[0], r.points[1], L + 1 - floor, on_drawing=False)
    s.distance_v(r.points[1], r.points[2], 2 * R + 2, on_drawing=False)
    p.extrude(s, d.ROD_T + 0.2, symmetric=True, combine="Cut", id="slot")
    p.on_sheet("slot", show_in="end")
    holes(p, "pin_hole", "Y", R + 1, [(ROD_PIN_LOCAL, 0)], d.XH_PIN_D, None, show_in="secA", through="all", tol="H7")
    tapped(p, "rod_tap", "Z", 0, [(0, 0)], "M3", floor - 0.5)
    frame(p, "axis", (0, 0, 0), x=(0, 1, 0))
    frame(p, "pin", (0, 0, ROD_PIN_LOCAL), x=(1, 0, 0), z=(0, 1, 0))
    frame(p, "pin_seat", (0, -R, ROD_PIN_LOCAL), x=(1, 0, 0), z=(0, 1, 0))    # the dowel's end, flush
    frame(p, "nut_seat", (0, 0, 0), x=(1, 0, 0), z=(0, 0, 1))                # lock nut on the head-end face
    frame(p, "rod_end", (0, 0, d.ROD_IN_XH), z=(0, 0, 1))
    p.on_sheet("rod_tap/callout", show_in="bot")
    turned_sheet(p, (5, 1), (140, 150), (320, 210), end="Top", more=[view("bot", "Bottom", (320, 95))],
                 notes=stock_note("A3", "STEEL 11SMnPb30 Ø14 BAR, TURNED, SLOT MILLED"))
    return p


def big_end_bush():
    """Bronze big-end bush Ø9 r6 pressed into the rod, Ø6 H7 reamed after pressing."""
    p = Part(material=BRONZE, title="BIG END BUSH", file="big_end_bush.wpc")
    prof = [(0, d.CRANKPIN_D / 2), (0, 4.5), (d.ROD_T, 4.5), (d.ROD_T, d.CRANKPIN_D / 2)]
    shop.revolve(p, "bush", prof, 0, tol={("d", d.CRANKPIN_D): "H7", ("d", 9.0): "r6"})
    frame(p, "mid", (0, 0, d.ROD_T / 2))
    turned_sheet(p, (5, 1), (140, 150), (320, 150),
                 notes=stock_note("A3", "BRONZE CuSn7Zn4Pb7 Ø10 BAR, TURNED", "REAM Ø6 H7 AFTER PRESSING IN"))
    return p


def conrod():
    """Connecting rod, 60 centres, milled from 5 mm steel flat: the big end Ø16 bored Ø9 H7 for its
    bronze bush, the small end Ø9 bored Ø4 E8 to run on the crosshead's dowel, the shank tapered."""
    p = Part(material=STEEL, title="CONNECTING ROD", file="conrod.wpc")
    s = p.sketch("XY", id="outline", show_in="top")
    Rb, Rs, L = 8.0, 4.5, d.L_ROD
    cb, cs = s.origin, s.point(-L, 0, "cs")
    s.horizontal(cb, cs)
    s.distance(cs, cb, L, id="centres", tol=0.05)
    # The outline: the big boss's arc, a line tangent to both bosses, the small boss's arc, a line.
    ang = math.asin((Rb - Rs) / L)
    pb1 = s.point(Rb * math.sin(ang), Rb * math.cos(ang), "pb1")
    ps1 = s.point(-L + Rs * math.sin(ang), Rs * math.cos(ang), "ps1")
    ps2 = s.point(-L + Rs * math.sin(ang), -Rs * math.cos(ang), "ps2")
    pb2 = s.point(Rb * math.sin(ang), -Rb * math.cos(ang), "pb2")
    big = s.arc(cb, pb2, pb1, "big")
    l1 = s.line(pb1, ps1, "l1")
    small = s.arc(cs, ps1, ps2, "small")
    l2 = s.line(ps2, pb2, "l2")
    s.tangent(l1, big); s.tangent(l1, small); s.tangent(l2, small); s.tangent(l2, big)
    s.radius(big, Rb, id="rb")
    s.radius(small, Rs, id="rs")
    s.diameter(s.circle(cb, 4.5, "bush_seat"), 9.0, tol="H7", id="seat")
    s.diameter(s.circle(cs, d.XH_PIN_D / 2, "pin_bore"), d.XH_PIN_D, tol="E8", id="pin")
    p.extrude(s, d.ROD_T, symmetric=True, combine="NewBody", id="rod")
    p.on_sheet("rod/distance", show_in="front")
    # Oil hole into the big end (through the bush after pressing), from the top.
    holes(p, "oil", "Y", Rb + 1.0, [(0, 0)], 1.5, 1.0 + Rb - 4.5 + 0.5, show_in="top", plain=True)
    frame(p, "big", (0, 0, 0), z=(0, 0, -1))
    frame(p, "small", (-L, 0, 0), z=(0, 0, -1))
    frame(p, "bush", (0, 0, 0), z=(0, 0, -1))
    milled_sheet(p, [view("top", "Top", (160, 180), scale=(2, 1)), projected("front", "top", "Right", 120),
                     view("iso", "Isometric", (330, 230), scale=(1, 1))],
                 (2, 1), notes=stock_note("A3", "STEEL 11SMnPb30 FLAT 20 x 5, MILLED", "OUTLINE BY ROTARY TABLE AND DRO"))
    return p


def eccentric_sheave():
    """Eccentric sheave: a Ø20 f7 disc 3.5 off the shaft's axis (the throw) between two Ø25 flanges
    that keep the strap on, and a hub with an M3 grub screw that holds it on the shaft at its angle of
    advance (set on the engine). Turned in two settings: the hub and bore true, then the disc and
    flanges on a 3.5 offset (four-jaw chuck)."""
    p = Part(material=STEEL, title="ECCENTRIC SHEAVE", file="eccentric_sheave.wpc")
    e, f, w = d.THROW, d.SHEAVE_FLANGE, d.STRAP_W
    s = p.sketch("XY", id="flange_sk", show_in="end")
    c = s.point(e, 0, "c")
    s.horizontal(s.origin, c)
    s.distance_u(s.origin, c, e, tol=0.02, id="throw")
    s.diameter(s.circle(c, 12.5, "flange"), 25.0, id="flange_d")
    p.extrude(s, f, combine="NewBody", id="flange1")
    s2 = p.sketch(shop.plane(p, "Z", f, "disc_plane"), id="disc_sk", show_in="secA")
    c2 = s2.point(e, 0, "c")
    s2.horizontal(s2.origin, c2)
    s2.distance_u(s2.origin, c2, e, on_drawing=False)
    s2.diameter(s2.circle(c2, d.SHEAVE_D / 2, "disc"), d.SHEAVE_D, tol="f7", id="disc_d")
    p.extrude(s2, w, combine="Join", id="disc")
    p.on_sheet("disc_plane", on_drawing=False)
    s3 = p.sketch(shop.plane(p, "Z", f + w, "flange2_plane"), id="flange2_sk", show_in="end")
    c3 = s3.point(e, 0, "c")
    s3.horizontal(s3.origin, c3)
    s3.distance_u(s3.origin, c3, e, on_drawing=False)
    s3.diameter(s3.circle(c3, 12.5, "flange"), 25.0, on_drawing=False)
    p.extrude(s3, f, combine="Join", id="flange2")
    p.on_sheet("flange2_plane", on_drawing=False)
    hub0 = 2 * f + w
    s4 = p.sketch(shop.plane(p, "Z", hub0, "hub_plane"), id="hub_sk", show_in="secA")
    s4.diameter(s4.circle(s4.origin, 7.0, "hub"), 14.0, id="hub_d")
    p.extrude(s4, d.SHEAVE_HUB_L, combine="Join", id="hub")
    p.on_sheet("hub_plane", on_drawing=False)
    holes(p, "bore", "Z", hub0 + d.SHEAVE_HUB_L, [(0, 0)], d.SHAFT_D, None, show_in="end", through="all", tol="H7")
    shop.radial(p, "grub", -7.0, hub0 + d.SHEAVE_HUB_L / 2, 2.5, 3.5, 1, kind="Tapped", size="M3", thread_depth=3.0)
    # The set screw's seat: the bottom of its hole, on the shaft, z out along it.
    frame(p, "grub_seat", (-d.SHAFT_D / 2, 0, hub0 + d.SHEAVE_HUB_L / 2), x=(0, 1, 0), z=(-1, 0, 0))
    # The frame on the shaft: its x is where the crank points when the eccentric (+x here) leads the
    # crank by 90 + advance in the engine's turning (it runs over: see valve.py).
    lead = math.radians(90.0 + d.ADVANCE)
    frame(p, "bore_frame", (0, 0, 0), x=(math.cos(lead), -math.sin(lead), 0))
    # (Its x along the world's +x at crank angle 0, where the strap is snapped to it: the strap's rod
    # then starts out pointing at the valve, on the right branch of the valve gear's loop.)
    frame(p, "disc_mid", (e, 0, f + w / 2), x=(math.cos(lead), -math.sin(lead), 0))
    p.op("Section", id="A", along="Plane", plane=axis("Y"), offset=0.0)
    p.on_sheet("grub/callout", show_in="side")
    milled_sheet(p, [view("end", "Top", (305, 165)), section_view("secA", "A", (130, 215), of="end"),
                     view("side", "Back", (130, 100))], (5, 1),
                 notes=stock_note("A3", "STEEL 11SMnPb30 Ø28 BAR, TURNED", "DISC AND FLANGES ON 3,5 OFFSET (4-JAW)"),
                 made="turned")
    return p


STRAP_R = d.STRAP_OD / 2          # 14
BORE_R = d.SHEAVE_D / 2            # 10
LUG = 18.5                         # lugs reach out to here (across), each 4 thick along the rod
LUG_T = 4.0
LUG_SCREW = 15.5                   # the two M2.5 screws, from the middle
BOSS_W, BOSS_X = 8.0, 19.0         # the rod's boss: 8 wide, out to 19 from the middle
STRAP_T = d.STRAP_W - 0.2          # 4.8: in the sheave's 5 wide groove, 0.1 side play each side


def _strap_outline(p, half, id):
    """Half the strap (half = -1: the rod's side, with its boss; +1 the cap) in the XY plane (the
    ring's axis is z), the bore's half in it."""
    s = p.sketch("XY", id=id, show_in="top")
    k = half
    xi = math.sqrt(STRAP_R ** 2 - LUG_T ** 2)                       # where the lug meets the ring
    yb = math.sqrt(STRAP_R ** 2 - (BOSS_W / 2) ** 2)                 # where the boss meets the ring
    P = lambda n, x, y: s.point(x, y, n)
    a0, a1, a2 = P("a0", 0, LUG), P("a1", k * LUG_T, LUG), P("a2", k * LUG_T, xi)
    b0, b1 = P("b1", 0, -LUG), P("b0", k * LUG_T, -LUG)
    b2 = P("b2", k * LUG_T, -xi)
    i0, i1 = P("i0", 0, -BORE_R), P("i1", 0, BORE_R)
    o = s.origin
    s.line(a0, a1); s.line(a1, a2)
    if half < 0:
        c0, c1, c2, c3 = P("c0", -yb, BOSS_W / 2), P("c1", -BOSS_X, BOSS_W / 2), P("c2", -BOSS_X, -BOSS_W / 2), P("c3", -yb, -BOSS_W / 2)
        r1 = s.arc(o, a2, c0, "ring1")
        s.line(c0, c1); s.line(c1, c2); s.line(c2, c3)
        r2 = s.arc(o, c3, b2, "ring2")
        s.horizontal(c0, c1); s.vertical(c1, c2); s.horizontal(c2, c3)
        s.symmetric(c0, c3, "u")
        s.distance_v(c3, c0, BOSS_W, id="boss_w")
        s.distance_u(c1, o, BOSS_X, id="boss_x")
    else:
        r1 = s.arc(o, b2, a2, "ring1")
    s.line(b2, b0); s.line(b0, b1); s.line(b1, i0)
    bore = s.arc(o, i0, i1, "bore", cw=half < 0)
    s.line(i1, a0)
    s.horizontal(a0, a1); s.vertical(a1, a2); s.vertical(b2, b0); s.horizontal(b0, b1)
    s.vertical(b1, i0); s.vertical(i1, a0)
    s.symmetric(a0, b1, "u")
    s.symmetric(a1, b0, "u")
    s.point_on(a0, "v")
    s.distance_v(b1, a0, 2 * LUG, id="lugs")
    (s.distance_u(a0, a1, LUG_T, id="lug_t") if half > 0 else s.distance_u(a1, a0, LUG_T, id="lug_t"))
    s.radius(r1, STRAP_R, id="ring_r")
    s.diameter(bore, d.SHEAVE_D, tol="H7", id="bore_d")
    return s


def eccentric_strap():
    """Eccentric strap (the rod's half), bronze: bored Ø20 H7 with its cap screwed on (the two halves
    are faced, screwed together, then bored as one), two lugs tapped M2.5 for the cap's screws, a boss
    tapped M4 for the eccentric rod."""
    p = Part(material=BRONZE, title="ECCENTRIC STRAP", file="eccentric_strap.wpc")
    s = _strap_outline(p, -1, "outline")
    p.extrude(s, STRAP_T, symmetric=True, combine="NewBody", id="strap")
    tapped(p, "lug_taps", "X", -LUG_T, [(LUG_SCREW, 0), (-LUG_SCREW, 0)], "M2.5", None, show_in="side")
    tapped(p, "rod_tap", "X", -BOSS_X, [(0, 0)], "M4", 7.0, show_in="side", thread=6.0)
    frame(p, "centre", (0, 0, 0))
    frame(p, "split", (0, 0, 0), x=(0, 1, 0), z=(1, 0, 0))
    frame(p, "rod_end", (-BOSS_X + 6.0, 0, 0), x=(0, 1, 0), z=(-1, 0, 0))    # the rod's end, 6 in
    frame(p, "nut_seat", (-BOSS_X, 0, 0), x=(0, 1, 0), z=(1, 0, 0))
    p.on_sheet("outline/boss_w", at=(-75, 0))
    p.on_sheet("strap/distance", show_in="side", at=(-48, 0))
    milled_sheet(p, [plan("top", (150, 170)), view("side", "Back", (320, 120), scale=(2, 1)),
                     view("iso", "Isometric", (340, 255), scale=(1, 1))], (5, 1),
                 notes=stock_note("A3", "BRONZE CuSn7Zn4Pb7 FLAT 40 x 5, MILLED",
                                                         "BORE WITH ITS CAP SCREWED ON"))
    return p


def eccentric_cap():
    """Eccentric strap's cap, bronze: the ring's other half, two Ø2.7 holes for the M2.5 screws."""
    p = Part(material=BRONZE, title="ECCENTRIC STRAP CAP", file="eccentric_cap.wpc")
    s = _strap_outline(p, +1, "outline")
    p.extrude(s, STRAP_T, symmetric=True, combine="NewBody", id="cap")
    holes(p, "screw", "X", LUG_T, [(LUG_SCREW, 0), (-LUG_SCREW, 0)], shop.SCREW["M2.5"]["clear"], None,
          show_in="side", through=True)
    frame(p, "split", (0, 0, 0), x=(0, 1, 0), z=(1, 0, 0))
    frame(p, "screw_seat", (LUG_T, LUG_SCREW, 0), x=(0, 1, 0), z=(-1, 0, 0))
    p.on_sheet("cap/distance", show_in="side", at=(-48, 0))
    milled_sheet(p, [plan("top", (150, 170)), view("side", "Front", (320, 120), scale=(2, 1)),
                     view("iso", "Isometric", (340, 255), scale=(1, 1))], (5, 1),
                 notes=stock_note("A3", "BRONZE CuSn7Zn4Pb7 FLAT 40 x 5, MILLED", "BORE WITH THE STRAP (ITS PAIR)"))
    return p


# Valve gear along x, from the valve's middle (at mid travel: X_CYL_MID): the rod's end inside the
# chest, the valve, the gland, the fork.
CHEST_X1 = d.CHEST_IN_X / 2 + d.CHEST_GLAND_WALL      # the chest's crank-end face from the valve's middle: 23
VR_END = -10.0                      # the valve rod's inner end (0.5 past its nut; 0.5 short of the chest wall at full travel)
VR_THREAD_END = 12.0                # M2.5 for the valve's nuts up to here
FORK_PIN = d.X_FORK_PIN - d.X_CYL_MID          # 44.5
FORK_BACK = 15.0                    # the fork reaches back from its pin (its slot 11 deep: the eccentric
                                    # rod's eye goes in 6.5 short of its place, see assembly.py)
FORK_SLOT = 11.0
VR_IN_FORK = 4.0
VR_LEN = FORK_PIN - FORK_BACK + VR_IN_FORK - VR_END     # 49.5
ECC_EYE = 72.0                      # eccentric rod: eye from its strap end
ECC_ROD_END_X = -13.0               # world x of the eccentric rod's strap end (6 into the strap's boss)


def valve_rod():
    """Valve rod, stainless Ø3 h8: M2.5 at its inner end for the valve's two nuts, M3 at its outer end
    into the fork (with a lock nut: the valve is set by turning the rod in the fork)."""
    p = Part(material=STAINLESS, title="VALVE ROD", file="valve_rod.wpc", sectioned=False)
    a, L = VR_THREAD_END - VR_END, VR_LEN
    g1 = L - 10.0
    prof = [(0, 0), (0, 1.25), (a, 1.25), (a, 1.5), (g1 - 1, 1.5), (g1 - 1, 1.2), (g1, 1.2), (g1, 1.5), (L, 1.5), (L, 0)]
    shop.revolve(p, "rod", prof, 0, tol={("d", d.VALVE_ROD_D, a): "h8"}, sharp=[(g1 - 1, 1.2), (g1, 1.2)])
    p.op("Thread", "thread_valve", face=topo(p.faces(surface="cylinder", radius=1.25)[0]))
    p.op("Thread", "thread_fork", face=topo(p.faces(surface="cylinder", radius=1.5, where=lambda f: f["middle"][2] > g1)[0]))
    frame(p, "valve", (0, 0, -VR_END))
    frame(p, "slide0", (0, 0, -VR_END + CHEST_X1), x=(0, 1, 0))     # at the gland's face with the valve centred
    frame(p, "fork_end", (0, 0, L))
    turned_sheet(p, (2, 1), (200, 160), (380, 160),
                 notes=stock_note("A3", "STAINLESS 1.4305 GROUND BAR Ø3 h8, TURNED"))
    return p


def valve_rod_fork():
    """Valve rod fork, steel: slotted 3.2 for the eccentric rod's eye, cross-drilled Ø3 H7 for its pin
    (a Ø3 m6 dowel, pressed in), tapped M3 for the valve rod."""
    p = Part(material=STEEL, title="VALVE ROD FORK", file="valve_rod_fork.wpc")
    shop.block(p, "body", "X", -FORK_BACK, 4.0, -4.0, 4.0, -4.0, 4.0, combine="NewBody")
    s = p.sketch("XY", id="slot_sketch", show_in="top")
    r = s.rect("s", -FORK_SLOT, -1.6, FORK_SLOT + 5.0, 3.2)
    s.symmetric(r.points[0], r.points[3], "u")
    s.distance_u(r.points[0], s.origin, FORK_SLOT, id="slot_depth")
    s.distance_v(r.points[0], r.points[3], 3.2, id="slot_w")
    s.distance_u(r.points[0], r.points[1], FORK_SLOT + 5.0, on_drawing=False)
    p.extrude(s, 10.0, symmetric=True, combine="Cut", id="slot")
    p.on_sheet("slot", on_drawing=False)
    holes(p, "pin_hole", "Y", 4.0, [(0, 0)], 3.0, None, show_in="front", through="all", tol="H7")
    tapped(p, "rod_tap", "X", -FORK_BACK, [(0, 0)], "M3", None, show_in="end")    # through into the slot
    frame(p, "pin", (0, 0, 0), x=(1, 0, 0), z=(0, 1, 0))
    frame(p, "pin_seat", (0, -4.0, 0), x=(1, 0, 0), z=(0, 1, 0))
    frame(p, "rod_end", (-FORK_BACK + VR_IN_FORK, 0, 0), x=(0, 0, -1), z=(1, 0, 0))
    frame(p, "nut_seat", (-FORK_BACK, 0, 0), x=(0, 0, -1), z=(1, 0, 0))
    p.on_sheet("slot_sketch/slot_w", at=(55, 0))
    p.on_sheet("body_sketch/d19", at=(-65, 0))
    p.on_sheet("body_sketch/d22", at=(-60, -10))
    milled_sheet(p, [plan("top", (130, 190)), elevation("front", (130, 100)), view("end", "Back", (260, 190)),
                     view("iso", "Isometric", (350, 230), scale=(2, 1))], (5, 1),
                 notes=stock_note("A3", "STEEL 11SMnPb30 SQUARE 8, MILLED"))
    return p


def slide_valve():
    """Slide valve, bronze: 15 long (laps 1.25 over the 2.5 ports), its exhaust cavity 7.5 x 7 x 3
    milled from the face, drilled Ø2.7 lengthwise for the valve rod (nuts either side drive it and
    let it lift off the face). Face lapped flat on the port face."""
    p = Part(material=BRONZE, title="SLIDE VALVE", file="slide_valve.wpc")
    L, W, Hh = d.VALVE_L, d.VALVE_W, d.VALVE_H
    shop.block(p, "body", "Y", 0, Hh, -W / 2, W / 2, -L / 2, L / 2, combine="NewBody")   # (u, v) = (z, x)
    s = p.sketch(shop.plane(p, "Y", 0, "face_plane"), id="cavity_sketch", show_in="face")
    r = s.rect("c", -3.5, -d.VALVE_CAVITY / 2, 7.0, d.VALVE_CAVITY)
    s.symmetric(r.points[0], r.points[1], "v")
    s.symmetric(r.points[0], r.points[3], "u")
    s.distance_u(r.points[0], r.points[1], 7.0, id="cav_w")
    s.distance_v(r.points[0], r.points[3], d.VALVE_CAVITY, id="cav_l", tol=0.05)
    p.extrude(s, 3.0, combine="Cut", id="cavity")
    p.on_sheet("face_plane", on_drawing=False)
    p.on_sheet("cavity", show_in="secA")
    holes(p, "rod_hole", "X", L / 2, [(d.VALVE_ROD_UP, 0)], 2.7, None, show_in="end", through="all")
    frame(p, "rod", (0, d.VALVE_ROD_UP, 0), x=(0, 0, -1), z=(1, 0, 0))
    frame(p, "slide", (0, 0, 0), x=(0, 1, 0), z=(1, 0, 0))
    frame(p, "nut_a", (-L / 2, d.VALVE_ROD_UP, 0), x=(0, 0, -1), z=(1, 0, 0))    # nut seats: z into the nut
    frame(p, "nut_b", (L / 2, d.VALVE_ROD_UP, 0), x=(0, 0, -1), z=(-1, 0, 0))
    p.op("Section", id="A", along="Plane", plane=axis("Z"), offset=0.0)
    milled_sheet(p, [plan("side", (120, 200)), elevation("face", (120, 95)), view("end", "Front", (270, 200)),
                     section_view("secA", "A", (270, 95), of="end", caption_at=(-40, 0))], (5, 1),
                 notes=stock_note("A3", "BRONZE CuSn7Zn4Pb7 FLAT 10 x 10, MILLED", "FACE LAPPED FLAT"))
    return p


def eccentric_rod():
    """Eccentric rod: Ø5 steel, M4 into the strap's boss up to its shoulder, its eye Ø8 milled to 3
    thick and drilled Ø3 E8 for the fork's pin. Turned from Ø8 bar, the eye's flats milled."""
    p = Part(material=STEEL, title="ECCENTRIC ROD", file="eccentric_rod.wpc")
    e = ECC_EYE
    prof = [(0, 0), (0, 2.0), (6, 2.0), (6, 2.5), (e - 4, 2.5), (e - 4, 4.0), (e + 4, 4.0), (e + 4, 0)]
    shop.revolve(p, "rod", prof, 0)
    p.op("Thread", "thread", face=topo(p.faces(surface="cylinder", radius=2.0)[0]))
    for side, lo, hi in (("flat_a", 1.5, 6.0), ("flat_b", -6.0, -1.5)):
        shop.block(p, side, "Y", lo, hi, e - 14, e + 6, -6.0, 6.0, combine="Cut")    # 10 of flat past the eye: it goes into the fork from above, 6.5 short
        for k in (side + "_sketch", side, side + "_plane"):
            p.on_sheet(k, on_drawing=False)
    p.dimension(p.face(normal="+Y", at=1.5), p.face(normal="-Y", at=-1.5), show_in="end", id="eye_t")
    holes(p, "eye", "Y", 1.5, [(e, 0)], 3.0, None, show_in="secA", through="all", tol="E8")
    frame(p, "strap_end", (0, 0, 0), x=(-1, 0, 0))
    frame(p, "eye_frame", (0, 0, e), x=(0, 0, -1), z=(0, 1, 0))    # x towards the strap
    p.on_sheet("eye/callout", show_in="front")
    p.on_sheet("rod_profile/d39", at=(0, -20))          # the shank's Ø5, up its length, clear of the thread's Ø4
    turned_sheet(p, (2, 1), (110, 165), (330, 165), more=[view("front", "Right", (220, 165))],
                 notes=stock_note("A3", "STEEL 11SMnPb30 Ø8 BAR, TURNED", "EYE FLATS MILLED 3 THICK"))
    return p


PARTS = dict(valve_rod=valve_rod, valve_rod_fork=valve_rod_fork, slide_valve=slide_valve, eccentric_rod=eccentric_rod,
             eccentric_strap=eccentric_strap, eccentric_cap=eccentric_cap, eccentric_sheave=eccentric_sheave, piston=piston, piston_rod=piston_rod, crosshead=crosshead, big_end_bush=big_end_bush, conrod=conrod)

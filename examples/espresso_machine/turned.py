"""The turned parts: boiler, lid, group head, portafilter body, handle, spout, foot, dip tube.
Each function returns the Part with its drawing; `espresso_machine.py <name>` builds one alone."""
from common import *  # noqa: F401,F403

EDGE_BREAKS = "UNLESS STATED: EDGES BROKEN 0,3 x 45°"


def boiler():
    """Boiler body: Ø110 CW614N bar, turned; water bore Ø70 H8 the lid's O-ring seals in,
    M76x1,5 for the lid, a floor flange that clamps the frame's shelf onto the group head."""
    p = Part(material="Brass CW614N", title="BOILER BODY", file="boiler.wpc")
    top = B_H
    thr = top - B_THREAD_L
    rel = thr - B_RELIEF_L
    core = round(B_THREAD - 1.0825 * B_PITCH, 1)   # M76x1,5 core (ISO 965), turned before the thread is cut
    # (The bore is modelled at the thread's major Ø76, where the lid's thread meets it: the
    # assembly check counts a modelled core under the lid's thread as a clash: NOTES.md.)
    prof = [(-B_SPIGOT_H, 0), (-B_SPIGOT_H, B_SPIGOT_D / 2), (0, B_SPIGOT_D / 2), (0, B_FLANGE_D / 2),
            (B_FLANGE_T, B_FLANGE_D / 2), (B_FLANGE_T, B_OD / 2), (top, B_OD / 2), (top, B_THREAD / 2),
            (thr, B_THREAD / 2), (thr, B_RELIEF_D / 2), (rel, B_RELIEF_D / 2), (rel, B_BORE / 2),
            (B_FLANGE_T, B_BORE / 2), (B_FLANGE_T, 0)]
    shop.revolve(p, "body", prof, datum_z=0, chain={thr: top, rel: thr},
                 tol={("d", B_BORE): "H8", ("z", -B_SPIGOT_H): 0.02, ("d", B_SPIGOT_D): "h11"})
    notes_of(p).append(note("secA", (-30, 82), f"M76×1,5-6H × {fmt(B_THREAD_L)} DEEP: TURN CORE Ø{fmt(core)}, CUT THE THREAD",
                            to=(B_THREAD / 2, 0, top - 5)))
    # Four Ø5,5 through the flange for the group's M5 screws, on the Ø96 pitch circle at 45°.
    shop.bolt_circle(p, "screw", B_FLANGE_T, GROUP_PCD / 2, 5.5, 4, phase=45.0, through=True)
    # Earth: M4 into the flange's top at the back (-x), for the protective-earth lug.
    tapped(p, "earth", "Z", B_FLANGE_T, [(-GROUP_PCD / 2, 0.0)], "M4", 6.0, 9.0, "end", (-45, 62),
           (-GROUP_PCD / 2 - 2, 0, B_FLANGE_T), extra="(PE)", place_in="secA")
    shop.port(p, "pe", (-GROUP_PCD / 2, 0.0, B_FLANGE_T + 3.0), (0, 0, 1), "M4 ring lug", 8.0)
    notes_of(p).extend([
        stock_line("MATERIAL CW614N (CuZn39Pb3) EN 12164, Ø110 BAR"),
        stock_line("HYDROSTATIC TEST 15 BAR, 10 MIN, WITH LID: NO LEAK"),
        stock_line("BORE Ø70 H8 Ra 0,8 WHERE THE O-RING RUNS; NO SCORES ALONG"),
    ])
    p.surface_texture("Ra 0,8", on=p.face(surface="cylinder", radius=B_BORE / 2), show_in="secA", at=(60, 10))
    shop.sheet(p, (1, 1), (120, 170), (310, 170), notes=sheet_notes(p))
    return p


def lid():
    """Boiler lid: screwed into the body (M76x1,5), sealed by a 66x2 EPDM O-ring in a radial gland
    under the thread; the heating element, the inlet (with its dip tube), the outlet, the
    thermocouple and the thermal cut-out all on its top. Local z = 0 at the flange's underside
    (the body's top face)."""
    p = Part(material="Brass CW614N", title="BOILER LID", file="lid.wpc")
    f = LID_FLANGE_T
    rel, thr, seal = -B_RELIEF_L, -B_THREAD_L, -LID_IN
    g0, g1 = -GLAND_FROM_TOP, -GLAND_FROM_TOP - GLAND_W
    ceil = f - LID_PLATE
    prof = [(f, 0), (f, B_OD / 2), (0, B_OD / 2), (0, 36.5), (rel, 36.5), (rel, B_THREAD / 2), (thr, B_THREAD / 2),
            (thr, B_BORE / 2), (g0, B_BORE / 2), (g0, GLAND_ROOT / 2), (g1, GLAND_ROOT / 2), (g1, B_BORE / 2),
            (seal, B_BORE / 2), (seal, LID_POCKET_D / 2), (ceil, LID_POCKET_D / 2), (ceil, 0)]
    shop.revolve(p, "lid", prof, datum_z=0, chain={g1: g0, seal: 0, ceil: f},
                 tol={("d", B_BORE): "f7", ("d", GLAND_ROOT): "h9", ("z", g1): (0.2, 0)},
                 sharp=[(g0, GLAND_ROOT / 2), (g1, GLAND_ROOT / 2)])
    top = f
    # M76x1,5 on the outside of the spigot (custom: past the table's M64; the face is the major Ø).
    p.op("Thread", "lid_thread", face=p.face(surface="cylinder", radius=B_THREAD / 2), custom=True, pitch=B_PITCH,
         depth=0.92)
    # The element's G 1/2 through the plate into the pocket.
    tapped(p, "heater", "Z", top, [LID_PORTS["heater"]], G12["d"], 14.0, LID_PLATE + 1, "secA", (-62, 72),
           (G12["d"] / 2, 0, top - 4), pitch=G12["pitch"], name="G 1/2", extra="THRU")
    # Outlet: G 1/8 for the compression fitting, Ø4 on through.
    io = [LID_PORTS["inlet"], LID_PORTS["outlet"]]
    tapped(p, "ports", "Z", top, io, G18["d"], 6.5, 8.0, "secA", (62, 72),
           (-PORT_R - G18["d"] / 2, 0, top - 3), pitch=G18["pitch"], name="G 1/8", count=2)
    holes(p, "port_bore", "Z", top, io, 4.0, None, through=True,
          words=("secA", (-62, -62), "2× Ø4 THRU", (PORT_R + 2, 0, -2)), place_in=None)
    p.on_sheet("port_bore_place", on_drawing=False)      # (where the G 1/8 are: said there)
    # The dip tube's seat: Ø6 H7 from the pocket's ceiling, 8 up to the Ø4's shoulder.
    holes(p, "dip_seat", "Z", ceil, [LID_PORTS["inlet"]], 6.0, 8.0, tol="H7", point=180,
          words=("secA", (55, -62), "Ø6 H7 × 8 DEEP, FLAT (DIP TUBE)", (-PORT_R - 3, 0, ceil + 4)), place_in=None)
    p.on_sheet("dip_seat_place", on_drawing=False)
    # Thermocouple M4 and the cut-out's two M3, blind in the plate.
    tapped(p, "tc", "Z", top, [TC_AT], "M4", 6.0, 9.0, "end", (-45, -76), (TC_AT[0], TC_AT[1] - 2, top), extra="(THERMOCOUPLE)")
    ksd = [(KSD_AT[0] - KSD_PITCH / 2, KSD_AT[1]), (KSD_AT[0] + KSD_PITCH / 2, KSD_AT[1])]
    tapped(p, "ksd", "Z", top, ksd, "M3", 5.0, 7.0, "end", (45, 70), (ksd[1][0] + 1.5, ksd[1][1], top), count=2,
           extra="(CUT-OUT)")
    # Two Ø6 x 5 holes for the pin spanner, on the diagonal.
    holes(p, "spanner", "Z", top, [(-SPANNER_XY, SPANNER_XY), (SPANNER_XY, -SPANNER_XY)], 6.0, 5.0, point=180)
    p.on_sheet("spanner/callout", at=(58, 46))
    notes_of(p).extend([
        note("secA", (-58, -48), "O-RING 66×2 EPDM 70", to=(GLAND_ROOT / 2 + 0.5, 0, (g0 + g1) / 2)),
        stock_line("MATERIAL CW614N (CuZn39Pb3) EN 12164, Ø90 BAR"),
        stock_line("TOP FACE Ra 1,6: THE FITTINGS' BONDED SEALS SEAT ON IT"),
        stock_line("SEAL SPIGOT Ø70 f7 AND GROOVE Ra 0,8; LEAD-IN CHAMFER 15° x 1,5"),
    ])
    shop.sheet(p, (2, 1), (120, 180), (330, 180), end_scale=(1, 1), end_caption_at=(32, -52), 
               notes=sheet_notes(p))
    return p


def group():
    """Group head: Ø110 CW614N bar, turned; bayonet for a 58 mm portafilter (a lip with two
    milled entry notches, an inside groove the ears turn in), the 73 x 57 x 8 gasket's seat, the
    shower screen's recess and a dispersion chamber fed from a side G 1/8 port. Hangs under the
    frame's shelf on the boiler's four M5. Local z = 0 at its mouth."""
    p = Part(material="Brass CW614N", title="GROUP HEAD", file="group.wpc")
    r_in, r_g, r_gk = G_BORE / 2, G_GROOVE_D / 2, G_GASKET_BORE / 2
    z_l, z_g, z_k = G_LIP, G_LIP + G_GROOVE, G_GASKET_Z
    z_s = z_k + GASKET[2]
    z_d = z_s + SCREEN_T
    z_c = z_d + G_DISP_H
    zf = G_H - G_FLANGE_T
    prof = [(0, r_in), (0, G_SKIRT_D / 2), (zf, G_SKIRT_D / 2), (zf, G_FLANGE_D / 2), (G_H, G_FLANGE_D / 2),
            (G_H, 0), (z_c, 0), (z_c, G_DISP_D / 2), (z_d, G_DISP_D / 2), (z_d, SCREEN_D / 2), (z_s, SCREEN_D / 2),
            (z_s, r_gk), (z_k, r_gk), (z_k, r_in), (z_g, r_in), (z_g, r_g), (z_l, r_g), (z_l, r_in)]
    shop.revolve(p, "group", prof, datum_z=0, chain={z_g: z_l, z_s: z_k, z_d: z_s, z_c: z_d},
                 tol={("d", G_GASKET_BORE): (0.1, 0), ("d", SCREEN_D): (0.2, 0), ("z", z_k): 0.05,
                      ("z", z_l): (0.1, 0)})
    # The two entry notches through the lip: a 50° sector out to R45,5 milled from the mouth
    # (Ø8 end mill: R4 in its corners), then the second by a half turn.
    s = p.sketch("XY", id="notch_sk", show_in="end")
    a0, a1 = math.radians(G_NOTCH_AT - G_NOTCH_DEG / 2), math.radians(G_NOTCH_AT + G_NOTCH_DEG / 2)
    q0 = s.point(G_NOTCH_R * math.cos(a0), G_NOTCH_R * math.sin(a0), "q0")
    q1 = s.point(G_NOTCH_R * math.cos(a1), G_NOTCH_R * math.sin(a1), "q1")
    c = s.point(0, 0, "c")
    s.coincident(c, s.origin)
    l0, l1 = s.line(c, q0, "l0"), s.line(q1, c, "l1")
    arc = s.arc(c, q0, q1, "rim")
    s.radius(arc, G_NOTCH_R, at=(-30, -62))
    s.angle("u", l0, G_NOTCH_AT - G_NOTCH_DEG / 2)
    s.angle(l0, s.line(c, q1, "l1r", construction=True), G_NOTCH_DEG)
    p.extrude(s, G_LIP, combine="Cut", id="notch")
    faces = p.faces(where=lambda f: f["name"].startswith("notch/") and not f["flat"])
    p.feature_pattern(faces[:1], 2, about=axis("Z"), id="notches")
    walls = p.edges(where=lambda e: e["straight"] and abs(e["from"][2] - e["to"][2]) > 1
                    and abs(math.hypot(*e["middle"][:2]) - G_NOTCH_R) < 0.01 and e["middle"][2] < G_LIP)
    p.fillet(walls, 4.0, id="notch_r", tangent=False)
    # The four M5 the boiler's screws go into, from the top face.
    tapped_circle(p, "screw", G_H, GROUP_PCD, GROUP_SCREW, 4, 45.0, 10.0, 13.0, "top", (20, -66),
                  (GROUP_PCD / 2 * math.cos(math.radians(135)), GROUP_PCD / 2 * math.sin(math.radians(135)) + 2.5, G_H))
    # The brew water's way: a spot face and G 1/8 from the -y side, Ø4 on to the axis, Ø4 down
    # into the dispersion chamber.
    # (A milled flat 16 x 16, 1,5 deep, for the fitting's bonded seal.)
    shop.block(p, "spot", "Y", -G_SKIRT_D / 2 - 1.0, -G_SKIRT_D / 2 + 2.5, G_PORT_Z - 10.0, G_PORT_Z + 10.0, -10.0, 10.0,
               combine="Cut")
    p.on_sheet("spot_sketch", on_drawing=False)
    p.on_sheet("spot", on_drawing=False)
    p.on_sheet("spot_plane", on_drawing=False)
    notes_of(p).append(note("left", (-60, 30), "MILLED FLAT 20 × 20, 2,5 DEEP", to=(-10.0, -G_SKIRT_D / 2 + 2.5, G_PORT_Z - 4)))
    tapped(p, "inlet", "Y", -G_SKIRT_D / 2 + 2.5, [(G_PORT_Z, 0.0)], G18["d"], 7.0, 8.0, "left", (55, 40),
           (0, -G_SKIRT_D / 2 + 2.5, G_PORT_Z + 5), pitch=G18["pitch"], name="G 1/8", place_in="left")
    holes(p, "feed", "Y", -G_SKIRT_D / 2 + 10.5, [(G_PORT_Z, 0.0)], 4.0, G_SKIRT_D / 2 - 10.5 - G_DISP_D / 2 + 1.0,
          place_in=None)
    p.on_sheet("feed_place", on_drawing=False)       # (the spot face's 30,5 says where it runs)
    p.on_sheet("feed/callout", at=(-45, 64))
    notes_of(p).extend([
        stock_line("MATERIAL CW614N (CuZn39Pb3) EN 12164, Ø110 BAR"),
        stock_line("NOTCHES MILLED Ø8 END MILL FROM THE MOUTH; RAMPS NOT CUT (FLAT LIP)"),
        stock_line("BLOW OUT ALL BORES; NO BURR WHERE THE WATER RUNS"),
    ])
    p.on_sheet("screw_place", show_in="top")
    shop.sheet(p, (2, 1), (160, 280), (390, 300), end="Bottom", place={"group_profile/d77": (0, -6)}, end_scale=(1, 1), notes=sheet_notes(p), fmt="A2",

               more=[view("top", "Top", (505, 300), scale=(1, 1), caption_at=(-40, -62)), view("left", "Left", (390, 160), scale=(1, 1))])
    return p


def sector_cut(p, id, z, r0, r1, a_mid, width, depth, show_in, at=None):
    """A cut between the radii r0 and r1, `width` degrees about the angle a_mid, `depth` down
    from the plane z (an annular sector: what a mill leaves of a flange)."""
    s = p.sketch(shop.plane(p, "Z", z, f"{id}_plane"), id=id + "_sk", show_in=show_in)
    p.on_sheet(id + "_plane", on_drawing=False)
    a0, a1 = math.radians(a_mid - width / 2), math.radians(a_mid + width / 2)
    pt = lambda r, a, n: s.point(r * math.cos(a), r * math.sin(a), n)
    i0, i1, o0, o1 = pt(r0, a0, "i0"), pt(r0, a1, "i1"), pt(r1, a0, "o0"), pt(r1, a1, "o1")
    c = s.origin
    inner, outer = s.arc(c, i0, i1, "inner"), s.arc(c, o0, o1, "outer")
    side0, side1 = s.line(i0, o0, "side0"), s.line(i1, o1, "side1")
    s.radius(inner, r0, on_drawing=False)
    s.radius(outer, r1, at=at)
    ray0 = s.line(c, i0, "ray0", construction=True)
    s.collinear(ray0, side0)
    ray1 = s.line(c, i1, "ray1", construction=True)
    s.collinear(ray1, side1)
    s.angle("u", ray0, (a_mid - width / 2) % 360) if (a_mid - width / 2) % 360 < 180 else s.angle(ray0, "u", 360 - (a_mid - width / 2) % 360)
    s.angle(ray0, ray1, width)
    p.extrude(s, depth, combine="Cut", flip=True, id=id)
    return s


def portafilter():
    """Portafilter body: Ø95 CW614N bar, turned, the ears milled from its flange; a 58 mm
    basket (bought) sits in its bore on the rim; the handle screws to a spot face on its floor,
    the spout into its M10x1. Local z = 0 at the rim, the cup below."""
    p = Part(material="Brass CW614N", title="PORTAFILTER BODY", file="portafilter.wpc")
    r_b, r_c = PF_BORE / 2, PF_CUP_D / 2
    ze0, ze1 = -(PF_RIM_Z - (G_LIP + PF_EAR_T) + 0.0), None
    # The ears' top 8 below the rim: they seat on the group's lip when the rim meets the gasket.
    e_top = -(PF_RIM_Z - G_LIP - PF_EAR_T)
    e_bot = e_top - PF_EAR_T
    floor, bottom = -PF_DEPTH, -PF_DEPTH - PF_FLOOR
    boss = bottom - 6.0
    prof = [(0, r_b), (0, r_c), (e_top, r_c), (e_top, PF_EAR_R), (e_bot, PF_EAR_R), (e_bot, r_c), (bottom, r_c),
            (bottom, 10.0), (boss, 10.0), (boss, 0), (floor, 0), (floor, r_b)]
    shop.revolve(p, "body", prof, datum_z=0, chain={e_bot: e_top},
                 tol={("d", PF_BORE): (0.2, 0), ("z", e_top): 0.05, ("d", 2 * PF_EAR_R): (0, -0.2)},
                 sharp=[(e_top, r_c), (e_bot, r_c)])   # (milled away there but at the ears)
    # The flange milled away but for two ears (at ±x), 40° wide: two 140° sectors.
    cut = 180.0 - PF_EAR_DEG
    sector_cut(p, "ear_cut", e_top + 0.0, r_c, PF_EAR_R + 2, 90.0, cut, PF_EAR_T + 1, "end", at=(55, -40))
    faces = p.faces(where=lambda f: f["name"].startswith("ear_cut/") and not f["flat"])
    p.feature_pattern(faces[:1], 2, about=axis("Z"), id="ear_cuts")
    corners = p.edges(where=lambda e: e["straight"] and abs(e["from"][2] - e["to"][2]) > 1
                      and abs(math.hypot(*e["middle"][:2]) - r_c) < 0.01 and e_bot < e["middle"][2] < e_top)
    p.fillet(corners, 3.0, id="ear_r", tangent=False)
    # The handle's seat: a flat at +y, and M8 into the floor.
    hz = -PF_HANDLE_Z
    # (A flat 2,5 deep across the floor's height, 22 wide: milled, the handle's end sits on it.)
    shop.block(p, "flat", "Y", r_c - 2.5, r_c + 1.0, bottom - 4.0, floor + 4.0, -11.0, 11.0, combine="Cut")
    p.on_sheet("flat_sketch", on_drawing=False)
    p.on_sheet("flat", on_drawing=False)
    p.on_sheet("flat_plane", on_drawing=False)
    p.on_sheet("ear_cut", on_drawing=False)
    notes_of(p).append(note("right", (-62, 30), f"MILLED FLAT 22 × 22, {fmt(r_c - 2.5)} FROM AXIS, ON THE M8", to=(-11, r_c - 2.5, floor - 3)))
    tapped(p, "handle", "Y", r_c - 2.5, [(hz, 0.0)], "M8", 14.0, 17.0, "right", (62, 34), (0, r_c - 2.5, hz + 4),
           place_in="right")
    # The spout's M10x1 from below and the Ø5 the coffee runs out by.
    shop.holes_on(p, "spout", "Z", boss, [(0.0, 0.0)], 10.0, 10.0, kind="Tapped", size="M10", fine="1", thread_depth=8.0)
    p.on_sheet("spout/callout", on_drawing=False)
    p.on_sheet("spout_place", on_drawing=False)
    
    holes(p, "outlet", "Z", floor, [(0.0, 0.0)], 5.0, None, through=True, place_in=None,
          words=("secA", (-70, -30), "Ø5 THRU", (-2.5, 0, floor - 4)))
    notes_of(p).extend([
        stock_line("CW614N EN 12164, Ø95 BAR; CHROME PLATED AFTER"),
        stock_line("EARS MILLED, Ø6 END MILL (R3 IN THE CORNERS)"),
    ])
    p.on_sheet("ear_cut_sk/d18", on_drawing=False)     # (the cut's outside is air)
    shop.sheet(p, (1, 1), (120, 185), (300, 195), notes=sheet_notes(p), caption_at=(0, -75),

               more=[view("right", "Right", (300, 85))])
    return p


def handle():
    """Portafilter handle: POM bar Ø35, turned; held to the body's flat by an M8 x 80 socket
    screw from its far end. Local z = 0 its end on the body, along its axis."""
    p = Part(material="POM", title="PORTAFILTER HANDLE", file="handle.wpc")
    cb = HANDLE_L - HANDLE_CB
    prof = [(0, 4.25), (0, 11), (10, 11), (60, 16), (100, 16), (HANDLE_L, 13), (HANDLE_L, 7), (cb, 7), (cb, 4.25)]
    shop.revolve(p, "handle", prof, datum_z=0, chain={cb: HANDLE_L}, sharp=[(100, 16), (60, 16), (10, 11)])
    notes_of(p).extend([stock_line("POM-C (ACETAL) BAR Ø35, BLACK"),
                        stock_line("Ø8,5 AND Ø14 DRILLED FROM THE ENDS; SCREW M8×80 ISO 4762 A2")])
    shop.sheet(p, (1, 1), (150, 175), (330, 175), notes=sheet_notes(p), caption_at=(45, -62))
    return p


def spout():
    """Single spout: CW614N Ø16 bar, turned; M10x1 into the portafilter's floor. Local z = 0 at
    its collar's top face."""
    p = Part(material="Brass CW614N", title="SPOUT", file="spout.wpc")
    # (The thread's length is drawn at its core Ø9: as the portafilter's M10x1 bore is modelled
    # at its tap drill, the assembly check would count a Ø10 in it as a clash: NOTES.md.)
    prof = [(8, 2), (8, 4.5), (0, 4.5), (0, 8), (-4, 8), (-20, 4), (-20, 2)]
    shop.revolve(p, "spout", prof, datum_z=0, sharp=[(-4, 8)])
    notes_of(p).extend([note("secA", (40, 22), "M10×1-6g (SHOWN AT ITS CORE Ø9)", to=(4.5, 0, 5)),stock_line("CW614N Ø16 BAR; CHROME PLATED; COLLAR KNURLED RAA 0,8")])
    shop.sheet(p, (2, 1), (120, 170), (300, 170), notes=sheet_notes(p))
    return p


def foot():
    """Foot: POM Ø32 bar, turned; screwed to the base from inside by an M5. Local z = 0 its
    face on the base, z down... its tread at z = -FOOT_H."""
    p = Part(material="POM", title="FOOT", file="foot.wpc")
    prof = [(0, 0), (0, FOOT_D / 2), (-FOOT_H, FOOT_D / 2 - 2), (-FOOT_H, 0)]
    shop.revolve(p, "foot", prof, datum_z=0)
    tapped(p, "m5", "Z", 0.0, [(0.0, 0.0)], "M5", 10.0, 12.0, "secA", (40, 22), (2.5, 0, -1), place_in=None)
    p.on_sheet("m5_place", on_drawing=False)
    notes_of(p).append(stock_line("POM-C BAR Ø32, BLACK; 4 OFF"))
    shop.sheet(p, (2, 1), (120, 170), (300, 170), notes=sheet_notes(p))
    return p


def dip_tube():
    """Dip tube: stainless tube 6 x 1 (EN 10217-7, 1.4404), cut and deburred, pressed and
    Loctite-638-retained into the lid's Ø6 H7. Local z = 0 its top end, down."""
    p = Part(material="Stainless 1.4301", title="DIP TUBE", file="dip_tube.wpc")
    prof = [(0, 2), (0, 3), (-DIP_L, 3), (-DIP_L, 2)]
    shop.revolve(p, "tube", prof, datum_z=0, breaks=False)
    notes_of(p).extend([stock_line("TUBE 6 × 1, 1.4404, EN 10217-7; CUT SQUARE, DEBURR IN AND OUT"),
                        stock_line("OD 6 h9 (TUBE AS DRAWN) INTO THE LID'S Ø6 H7, LOCTITE 638")])
    shop.sheet(p, (1, 1), (150, 180), (330, 180), notes=sheet_notes(p), caption_at=(0, -40), turn=90)
    return p


PARTS = {"boiler": boiler, "lid": lid, "group": group, "portafilter": portafilter, "handle": handle,
         "spout": spout, "foot": foot, "dip_tube": dip_tube}

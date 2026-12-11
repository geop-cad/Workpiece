"""The 3D-printed parts: PETG, 0.4 nozzle, 0.2 layers, 4 perimeters, 40 % gyroid. Each lies on the print bed
as drawn (its -z face down) unless its sheet says otherwise; walls at least 1.6 (4 lines), holes printed to
size and cleaned with the drill named."""
from workpiece import Part, shop, view, projected, note, topo, axis
import design as D
import common as C
import shop_ext

MOUNT_BOLT_SQ = 32.0        # motor mount to firewall: 4 x M3 on a 32 square
MOUNT_FLANGE = 44.0         # its flange, square
MOUNT_T = 4.0               # flange and front plate
MOUNT_L = 30.0              # firewall to the motor's face (clears the motor's bell and its circlip)
MOUNT_OD, MOUNT_ID = 36.0, 27.0       # the motor screws' heads (Ø5,5 at r 9,5) clear the bore
MOTOR_HOLES = ((8.0, 0.0), (-8.0, 0.0), (0.0, 9.5), (0.0, -9.5))     # the motor's M3 cross pattern 16 / 19
HORN_H = 15.0               # a horn's hole above its base's underside (the surface)
HORN_H_TALL = 22.0          # the rudder's (its rod passes the fuselage's tail close by)
HORN_BASE = (22.0, 8.0, 1.5)
TRAY_Z = -70.0              # fuselage servo tray's top (the servos' mounting plane)
TRAY_X = (D.X_LE + 112.0, D.X_LE + 164.0)     # clear behind F2 for the battery to go down in front of it
SERVO_Y = (-8.0, 8.0)       # elevator servo left of the middle, rudder servo right (their shafts)
PRINT = "PETG, FDM 0,2 LAYERS, 4 PERIMETERS, 40 % GYROID INFILL"


def printed_sheet(p, views, scale, more, qty, fmt="A3", tol="±0,2 (PRINTED)"):
    p.drawing(views=views, scale=scale, format=fmt, id="drawing", general_tolerance=tol,
              notes=C.cut_notes(fmt, PRINT, more[0], list(more[1:]) + [f"QTY {qty} PER AEROPLANE"], process=None))


def motor_mount():
    """Motor mount: a square flange on the firewall (4 x M3 on a 32 square), a tube that stands the motor 30
    off the firewall, a front plate with the motor's M3 cross pattern and a hole for its leads."""
    p = Part(material="PETG", file="motor_mount.wpc", title="MOTOR MOUNT")
    h = MOUNT_FLANGE / 2
    s = p.sketch("XY", id="flange_outline", show_in="top")
    r = s.rect("f", -h, -h, MOUNT_FLANGE, MOUNT_FLANGE)
    s.symmetric(r.points[0], r.points[1], "v"); s.symmetric(r.points[1], r.points[2], "u")
    s.distance_u(r.points[0], r.points[1], MOUNT_FLANGE, id="w")
    s.distance_v(r.points[1], r.points[2], MOUNT_FLANGE, id="h")
    p.extrude(s, MOUNT_T, combine="NewBody", id="flange")
    shop_ext.tube(p, "tube", MOUNT_T, MOUNT_L, MOUNT_OD, MOUNT_ID)
    t = p.sketch(shop.plane(p, "Z", MOUNT_L - MOUNT_T, "front_plane"), id="front_outline", show_in="top")
    c = t.circle(t.origin, MOUNT_OD / 2, "o")
    t.diameter("o", MOUNT_OD, on_drawing=False)
    p.extrude(t, MOUNT_T, id="front")
    p.on_sheet("front", show_in="secA")
    p.on_sheet("front_plane", on_drawing=False)
    # Holes: the flange's four (M3 clearance), the motor's four, the leads' hole.
    hq = MOUNT_BOLT_SQ / 2
    shop.holes_on(p, "flange_holes", "Z", MOUNT_T, [(-hq, -hq), (hq, -hq), (hq, hq), (-hq, hq)], 3.4, None,
                  through=True, plain=True)
    shop.holes_on(p, "motor_holes", "Z", MOUNT_L, list(MOTOR_HOLES), 3.4, None, through=True, plain=True)
    shop.holes_on(p, "lead_hole", "Z", MOUNT_L, [(0.0, 0.0)], 12.0, None, through=True, plain=True)
    shop.holes_on(p, "back_bore", "Z", 0.0, [(0.0, 0.0)], MOUNT_ID, MOUNT_T, plain=True, point=180)
    rep = p.probe()
    corners = rep.edges(where=lambda e: e["straight"] and abs(e["from"][2] - e["to"][2]) > 1 and
                        abs(abs(e["middle"][0]) - h) < 1e-6 and abs(abs(e["middle"][1]) - h) < 1e-6)
    p.fillet(corners, 4.0, id="corners")
    p.op("Section", "A", along="Plane", plane=axis("X"))
    from workpiece import section_view
    printed_sheet(p, [view("top", "Top", (120, 190)), section_view("secA", "A", (270, 190), of="top"),
                      view("iso", "Isometric", (330, 85))], (1, 1),
                  ["PRINT FLANGE DOWN; NO SUPPORT", "MOTOR SCREWED ON (4x M3 x 6 FROM INSIDE THE TUBE) BEFORE IT GOES ON",
                   "THE FIREWALL: 4x M3 x 12 + WASHERS, NYLOC NUTS BEHIND THE FIREWALL"], 1)
    return p


def three_views(top_at=(110, 200), d=80, iso_at=(320, 90), iso_scale=None, right=True):
    v = [view("top", "Top", top_at), projected("front", "top", "Below", d)]
    if right:
        v.append(projected("right", "front", "Right", d))
    v.append(view("iso", "Isometric", iso_at, scale=iso_scale))
    return v


def servo_cut(p, id, normal, at, u0, v0, along_u=True, show_in="top"):
    """A servo's opening through a plate (its case 22,8 x 12,6 plus 0,5 a side) and the two pilot holes
    Ø1,6 for its tab screws, 28 apart; (u0, v0) the case's middle; `along_u`: its length along u."""
    import bought
    m = bought.SERVO
    L, W = m["l"] + 1.0, m["w"] + 1.0          # 0,5 clear a side
    lu, lv = (L, W) if along_u else (W, L)
    shop.block(p, id, normal, at - 20, at + 20, u0 - lu / 2, u0 + lu / 2, v0 - lv / 2, v0 + lv / 2, combine="Cut")
    p.on_sheet(id, on_drawing=False)
    k = m["hole_pitch"] / 2
    pts = [(u0 - k, v0), (u0 + k, v0)] if along_u else [(u0, v0 - k), (u0, v0 + k)]
    shop.holes_on(p, id + "_pilot", normal, at, pts, 1.6, None, through=True, plain=True)


def servo_tray():
    """Fuselage servo tray: a bridge between the sides behind the wing's spar, its top 3 thick at z = -70
    with the elevator and rudder servos' openings, two legs standing on the bottom (glued to it and to the
    sides). Modelled where it goes (aircraft axes)."""
    p = Part(material="PETG", file="servo_tray.wpc", title="SERVO TRAY")
    x0, x1 = TRAY_X
    L, H = x1 - x0, TRAY_Z - D.Z_BOTTOM            # its own frame: origin at the front bottom middle
    w = D.floor_to(D.inner_half_width(x1)) - 0.3
    shop.block(p, "top", "Z", H - 3.0, H, 0.0, L, -w, w, combine="NewBody")
    shop.block(p, "leg_front", "X", 0.0, 3.0, -w, w, 0.0, H - 3.0)
    shop.block(p, "leg_back", "X", L - 3.0, L, -w, w, 0.0, H - 3.0)
    import bought
    for name, y in (("elevator", SERVO_Y[0]), ("rudder", SERVO_Y[1])):
        servo_cut(p, f"{name}_cut", "Z", H, servo_x() - x0 + bought.SERVO["l"] / 2 - bought.SERVO["shaft_off"], y)
    p.on_sheet("leg_back_sketch/d19", on_drawing=False)
    p.on_sheet("leg_back_sketch/d21", on_drawing=False)
    p.on_sheet("leg_front_sketch/d21", on_drawing=False)
    p.on_sheet("top_sketch/d20", at=(0, -52))
    p.on_sheet("leg_front_sketch/d19", on_drawing=False)
    printed_sheet(p, three_views((120, 210), 75, (330, 90)), (1, 1),
                  ["PRINT UPSIDE DOWN (TOP ON THE BED); NO SUPPORT",
                   "SERVOS FROM ABOVE, 2x 2,2 x 8 TAPPING SCREWS EACH (WITH THE SERVOS)",
                   "GLUED (EPOXY) TO THE BOTTOM AND THE SIDES"], 1)
    return p


def servo_x():
    """The fuselage servos' shafts: 12 behind the tray's front."""
    return TRAY_X[0] + 12.0


def horn(h=HORN_H, file="horn.wpc", title="CONTROL HORN", qty=3):
    """Control horn: a base glued (and screwed, 2x M2) to the surface, a web standing up with the ball stud's
    hole `h` above the surface, near the hinge line. Frame: origin on the base's underside at its front edge,
    x aft, z up, the web in the x-z plane."""
    HORN_H = h
    p = Part(material="PETG", file=file, title=title)
    L, W, T = HORN_BASE
    shop.block(p, "base", "Z", 0.0, T, 0.0, L, -W / 2, W / 2, combine="NewBody")
    # The web (on XZ: u = z, v = x): from the base up to the hole's boss, 1,5 thick about y = 0.
    s = p.sketch(shop.plane(p, "Y", -0.75, "web_plane"), id="web_outline", show_in="right")
    q = [(T, 1.0), (T, L - 1.0), (HORN_H + 3.0, 1.0), (HORN_H + 3.0, -2.0), (HORN_H - 3.0, -2.0)]
    names, lines, known = C.plate(s, q, prefix="w")
    p.extrude(s, 1.5, id="web")
    p.on_sheet("web_plane", on_drawing=False)
    p.on_sheet("web", show_in="top")
    shop.holes_on(p, "clevis_hole", "Y", 0.75, [(HORN_H, -0.5)], 2.1, None, through=True, plain=True)
    shop.holes_on(p, "screw_holes", "Z", T, [(4.0, 0.0), (L - 4.0, 0.0)], 2.2, None, through=True, plain=True)
    shop_ext.frame(p, "hole", (-0.5, 0.0, HORN_H), ((1, 0, 0), (0, 0, 1), (0, -1, 0)))
    p.on_sheet("clevis_hole/callout", show_in="right", at=(25, 30))
    p.on_sheet("screw_holes/callout", at=(32, -26))
    printed_sheet(p, three_views((90, 210), 60, (330, 120)), (2, 1),
                  ["PRINT ON ITS SIDE (WEB FLAT ON THE BED); CLEAN THE HOLE WITH A 2,1 DRILL",
                   "THE BALL STUD'S HOLE (M2) NEAR THE HINGE LINE"], qty)
    return p


def horn_tall():
    """The rudder's horn: the same, its hole 22 up."""
    return horn(HORN_H_TALL, "horn_tall.wpc", "CONTROL HORN, TALL (RUDDER)", 1)


def gear_strap():
    """Gear strap: clamps the gear wire to the bottom, its groove Ø3,2 on the wire, two M3 screws."""
    p = Part(material="PETG", file="gear_strap.wpc", title="GEAR STRAP")
    L, W, H = 2 * D.GEAR_SCREW_DX + 8.0, 10.0, 5.0
    shop.block(p, "strap", "Z", 0.0, H, -L / 2, L / 2, -W / 2, W / 2, combine="NewBody")
    r = (D.GEAR_WIRE + 0.4) / 2                     # the wire's channel (0,2 clear): its axis 1,5 in, open to the face
    s = shop.block(p, "channel", "Y", -W / 2 - 1, W / 2 + 1, 0.0, D.GEAR_WIRE / 2, -r, r, combine="Cut")
    p.on_sheet("channel", on_drawing=False)
    for n in ("d19", "d20", "d21", "d22"):
        p.on_sheet(f"channel_sketch/{n}", on_drawing=False)
    shop_ext.cylinder(p, "groove", "Y", -W / 2 - 1, W / 2 + 1, D.GEAR_WIRE / 2, 0.0, r, combine="Cut", show_in="right")
    shop.holes_on(p, "screws", "Z", H, [(-D.GEAR_SCREW_DX, 0.0), (D.GEAR_SCREW_DX, 0.0)], 3.4, None,
                  through=True, plain=True)
    printed_sheet(p, three_views((110, 200), 50, (320, 110)), (2, 1),
                  ["PRINT TOP DOWN; THE GROOVE UP, NO SUPPORT", "WIRE CHANNEL: 3,4 WIDE, ITS ROUND BOTTOM R1,7 AT 1,5 DEEP",
                   "2x M3 x 16 SCREWS, NYLOC NUTS INSIDE"], 2)
    return p


def aileron_mount():
    """Aileron servo tray: a plate between ribs 5 and 6 (its ends glued to them, with flanges up their faces),
    the servo hanging shaft down through its opening, the tabs flush with the wing's bottom. Its own frame:
    origin at the bay's inner rib face, wing x and z (y outboard)."""
    p = Part(material="PETG", file="aileron_mount.wpc", title="AILERON SERVO TRAY")
    y0 = D.RIB_Y[4] + D.RIB_T / 2 + 0.1                     # (placed there: the bay's inner rib face + 0,1)
    bay = D.RIB_Y[5] - D.RIB_T / 2 - 0.1 - y0               # 0,1 clear each end (glued)
    L, t, fh, ft = 44.0, 2.5, 11.5, 2.0                      # its own frame: origin at its front inner lower corner
    shop.block(p, "plate", "Z", 0.0, t, 0.0, L, 0.0, bay, combine="NewBody")
    s = p.sketch("ZX", id="flanges", show_in="front")
    r = s.rect("f", t, 0.0, fh, L)
    s.distance_u(r.points[0], r.points[1], fh, id="h")
    s.distance_v(r.points[1], r.points[2], L, id="w", on_drawing=False)
    s.distance_u(s.origin, r.points[0], t, on_drawing=False)
    s.horizontal(s.origin, r.points[0])
    p.extrude(s, ft, id="flange_in")
    p.feature_mirror([p.probe().faces(where=lambda f: f["name"].startswith("flange_in/"))[0]],
                     shop.plane(p, "Y", bay / 2, "mid_plane"), id="flange_out")
    p.on_sheet("mid_plane", on_drawing=False)
    import bought
    m = bought.SERVO
    servo_cut(p, "servo_cut", "Z", t, D.AIL_SERVO[0] - (D.AIL_SERVO[0] - L / 2),
              D.AIL_SERVO[1] - y0 - (m["l"] / 2 - m["shaft_off"]), along_u=False)
    printed_sheet(p, three_views((110, 200), 70, (330, 90)), (1, 1),
                  ["PRINT PLATE DOWN; NO SUPPORT", "GLUED BETWEEN RIBS 5 AND 6, ITS UNDERSIDE 2,5 ABOVE THE WING'S BOTTOM",
                   "SERVO SHAFT DOWN, 2x 2,2 x 8 TAPPING SCREWS"], 2)
    return p


def bolt_block():
    """Wing bolt block: glued between the sides under the bolt plate; two M5 heat-set inserts (hole Ø6,4)
    take the nylon wing bolts. Its frame: aircraft axes, origin at x = its front face, z = its top."""
    p = Part(material="PETG", file="bolt_block.wpc", title="WING BOLT BLOCK")
    L, H = 30.0, 22.0
    xc = D.X_LE + D.BOLT_X
    w = D.floor_to(D.inner_half_width(xc + L / 2)) - 0.2
    shop.block(p, "block", "Z", -H, 0.0, 0.0, L, -w, w, combine="NewBody")
    shop.holes_on(p, "inserts", "Z", 0.0, [(L / 2, -D.BOLT_Y), (L / 2, D.BOLT_Y)], 6.4, 18.0, plain=True)
    printed_sheet(p, three_views((110, 200), 60, (320, 100)), (1, 1),
                  ["PRINT TOP UP, 100 % INFILL ROUND THE INSERTS (6 PERIMETERS)",
                   "M5 HEAT-SET INSERTS (OD 6,4, 8 LONG) PRESSED IN HOT, FLUSH",
                   "GLUED BETWEEN THE SIDES, ITS TOP 3 BELOW THE SADDLE (UNDER THE BOLT PLATE)"], 1)
    return p


def dowel_block():
    """Wing dowel block: between the middle ribs behind the leading edge, the dowel's Ø6 bore along x."""
    p = Part(material="PETG", file="dowel_block.wpc", title="WING DOWEL BLOCK")
    w = D.RIB_Y[0] - D.RIB_T / 2 - 0.1
    x0, x1, z0, z1 = D.LE_DEPTH, D.LE_DEPTH + 20.0, 2.5, 14.0
    shop.block(p, "block", "X", x0, x1, -w, w, z0, z1, combine="NewBody")
    shop.holes_on(p, "bore", "X", x0, [(0.0, D.DOWEL_Z)], D.DOWEL_D, 15.0, plain=True, point=180)
    p.on_sheet("bore/callout", show_in="back")
    printed_sheet(p, three_views((110, 200), 60, (320, 100), right=False) + [view("back", "Back", (240, 140))], (2, 1),
                  ["PRINT FRONT FACE DOWN (BORE UPRIGHT); NO SUPPORT",
                   "GLUED BETWEEN THE MIDDLE RIBS AND TO THE LEADING EDGE; DOWEL EPOXIED IN"], 1)
    return p


def tail_skid():
    """Tail skid: a wedge glued under the rear bottom near the tail post, worn on grass and tarmac."""
    p = Part(material="PETG", file="tail_skid.wpc", title="TAIL SKID")
    s = p.sketch("YZ", id="outline", show_in="front")
    q = [(0.0, 0.0), (40.0, 0.0), (40.0, -14.0), (30.0, -14.0)]
    names, lines, known = C.plate(s, q, prefix="k")
    p.extrude(s, 8.0, symmetric=True, combine="NewBody", id="skid")
    printed_sheet(p, three_views((110, 200), 50, (320, 100), right=False), (2, 1),
                  ["PRINT ON ITS SIDE; NO SUPPORT", "GLUED (EPOXY) UNDER THE REAR BOTTOM, ITS BACK 10 AHEAD OF THE TAIL POST"], 1)
    return p


PARTS = {"motor_mount": motor_mount, "servo_tray": servo_tray, "horn": horn, "horn_tall": horn_tall, "gear_strap": gear_strap,
         "aileron_mount": aileron_mount, "bolt_block": bolt_block, "dowel_block": dowel_block, "tail_skid": tail_skid}

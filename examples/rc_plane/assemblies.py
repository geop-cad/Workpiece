"""The sub-assemblies and the aeroplane."""
import math
from workpiece import Part, anchor, mate, datum, topo, view, placed
import design as D
import common as C
import parts_wing as W
import linkage as K
import shop_ext

TURN_SPAN = (0, 0, -90)
import os as _os

# Drives: every one at 0 (neutral) in the saved files; RC_AT="elevator=21,rudder=-21" sets them for a check.
AT = {k: float(v) for k, v in (kv.split("=") for kv in _os.environ.get("RC_AT", "").split(",") if kv)}
MOTION = []          # (file, step id, lo, hi, what) for motion.json
ROD_END = {}         # each arm's frame its rod is on
SNAP = {}            # a linkage's stud axis (parent axes): the way its ball link goes on


def throw_of(name):
    """A surface's full throw (deg), as calc.py works it out (servo ±40 deg, arm 10, the horn's lever)."""
    if name.startswith("aileron"):
        side = name[-1]
        return K.throw(K.ARM_R["aileron"], K.horn_aileron(side)[1], (D.X_HINGE + D.HINGE_GAP / 2, 0.0, D.WEB_H / 2),
                       (0, 1, 0), h=K.HORN_HEIGHT["aileron"])[0]
    if name == "elevator":
        return K.throw(K.ARM_R["elevator"], K.horn_elevator()[1], (D.X_ELEV_HINGE, 0.0, D.Z_STAB + D.TAIL_T / 2),
                       (0, 1, 0), h=K.HORN_HEIGHT["elevator"])[0]
    return K.throw(K.ARM_R["rudder"], K.horn_rudder()[1], (D.X_RUDDER_HINGE, 0.0, 0.0), (0, 0, 1),
                   h=K.HORN_HEIGHT["rudder"])[0]


def limits_of(name):
    t = round(throw_of(name) + 0.05, 1)
    return (-t, t)


POSITIVE = {"move_aileron_r": "trailing edge up", "move_aileron_l": "trailing edge up",
            "move_elevator": "trailing edge down (nose down)", "move_rudder": "trailing edge to the right (nose right)",
            "prop": "turns about the motor's axis"}


def drive(a, file, id, joint, lo, hi, what):
    a.op("Drive", id, joint=joint, at=AT.get(id, 0.0))
    MOTION.append(dict(file=file, step=id, joint=joint, range_deg=[lo, hi], positive=POSITIVE[id], moves=what))


def linkage_parts(a, parts, name, servo_id, arm_id, servo, arm, start, horn_world, horn_path, shaft, rod_end="rod_end"):
    """Servo (fixed), its arm on a revolute joint on the servo's shaft, the pushrod + clevis between a ball
    joint on the arm and a cylindrical joint on the horn's pin: it follows the surface."""
    a.add_part(parts["servo"], id=servo_id, **K.place(servo), approach=(0, 0, 1))
    a.add_part(parts["servo_arm"], id=arm_id, **K.place(arm), approach=(0, 0, 1),
               mates=[mate(anchor(datum(shaft), "Datum", instance=servo_id), anchor(datum("pivot"), "Datum"), "Revolute")])
    ROD_END[arm_id] = rod_end
    return K.rod_asm(parts, name, start, horn_world, arm, K.HORN_HEIGHT[name.split("_")[0]])


def stud_and_nut(a, parts, surface_id, nut_way=None):
    """The ball stud through the link's housing and the horn's hole, fastened to the surface; its nut."""
    fast = lambda frame, own: [mate(anchor(datum(frame), "Datum", instance=surface_id), anchor(datum(own), "Datum"))]
    # (Each comes in square to the surface first, then along its own axis: the frames' y is the horn's z.)
    a.add_part(parts["ball_stud"], id=f"{surface_id}_stud", mates=fast("ball", "ball"),
               approach=[(0, 40, 15), (0, 0, 15)])
    a.add_part(parts["stud_nut"], id=f"{surface_id}_nut", mates=fast("nut_at", "face"),
               approach=nut_way or [(0, -40, 15), (0, 0, 15)])


def link_rod(a, rod_part, rod_pose, id, arm_id, horn_path, approach):
    """`approach` "snap": in square to the rod along the stud's axis (the link snapped on to the ball)."""
    if approach == "snap":
        approach = tuple(30.0 * v for v in K.inverse_vec(rod_pose, SNAP[id]))
    a.add_part(rod_part, id=id, **K.place(rod_pose), approach=approach,
               mates=[mate(anchor(datum(ROD_END.get(arm_id, "rod_end")), "Datum", instance=arm_id), anchor(datum("a"), "Datum"), "Ball"),
                      mate(anchor(datum("ball"), "Datum", instance=horn_path), anchor(datum("b"), "Datum"), "Ball")])     # a part drawn on YZ in chord coordinates: its x (thickness, span) along -y


def wing(parts):
    """The wing, in its own frame: x aft from the aerofoil's nose, y to starboard, z up from the flat
    bottom; placed with its nose at the fuselage's X_LE. Both halves alike: each part runs along the
    span from where it is placed toward -y."""
    a = Part(file="wing.wpc", title="WING")
    rib = parts["rib"]
    # Ribs: 9 a side, pitch 72 (a part pattern along the span: in the rib's own frame -x is +y).
    a.add_part(rib, id="rib_r", at=(0, D.RIB_Y[0] + D.RIB_T / 2, 0), euler=TURN_SPAN)
    a.op("PatternPart", "ribs_r", of="rib_r", count=D.N_RIBS, step={"rotation": [0, 0, 0, 1], "translation": [-D.RIB_PITCH, 0, 0]})
    a.add_part(rib, id="rib_l", at=(0, -D.RIB_Y[-1] + D.RIB_T / 2, 0), euler=TURN_SPAN)
    a.op("PatternPart", "ribs_l", of="rib_l", count=D.N_RIBS, step={"rotation": [0, 0, 0, 1], "translation": [-D.RIB_PITCH, 0, 0]})
    for side, y in (("r", D.HALF_SPAN), ("l", 0.0)):
        a.add_part(parts["spar"], id=f"spar_{side}", at=(0, y, 0), euler=TURN_SPAN)
    a.add_part(parts["joiner"], id="joiner", at=(0, 0, 0), euler=TURN_SPAN)
    for side, y in (("r", D.HALF_SPAN), ("l", 0.0)):
        a.add_part(parts["leading_edge"], id=f"le_{side}", at=(0, y, 0), euler=TURN_SPAN)
        a.add_part(parts["web"], id=f"web_{side}", at=(0, y, 0), euler=TURN_SPAN)
    a.add_part(parts["trailing_edge"], id="te_r", at=(0, D.AILERON_Y0, 0), euler=TURN_SPAN)
    a.add_part(parts["trailing_edge"], id="te_l", at=(0, 0, 0), euler=TURN_SPAN)
    # Ailerons: hinged on the web's hinge line (revolute), the right one from the tip inward, the left one
    # from its inner end outward (its own x from -301 to -590: the left web's x from 301).
    hinge = lambda inst: anchor(datum("hinge"), "Datum", instance=inst)
    a.add_part(surface(parts, "aileron", "r"), id="aileron_r",
               mates=[mate(hinge("web_r"), anchor(datum("hinge"), "Datum"), "Revolute", angle=limits_of("aileron_r"))])
    a.add_part(surface(parts, "aileron", "l"), id="aileron_l",
               mates=[mate(hinge("web_l"), anchor(datum("hinge"), "Datum"), "Revolute",
                           offset=(0, 0, D.AILERON_Y0 + D.AILERON_GAP), angle=limits_of("aileron_l"))])
    # The centre: dowel block, bolt plate; then the holes drilled through what is glued up (the dowel's
    # through the leading edges' joint, the bolts' through the trailing edges, the plate as the guide).
    a.add_part(parts["dowel_block"], id="dowel_block")
    a.add_part(parts["bolt_plate"], id="bolt_plate", at=(0, 0, -3.0), euler=(0, -90, 0))
    s = a.sketch("YZ", id="drill_dowel", on_drawing=False)
    c = s.point(0.0, D.DOWEL_Z, "c"); s.fix(c); s.circle(c, D.DOWEL_D / 2 + 0.1, "d"); s.radius("d", D.DOWEL_D / 2 + 0.1)
    a.extrude(s, D.LE_DEPTH + 1.0, combine="NewBody", flip=False, id="dowel_drill")
    s = a.sketch("XY", id="drill_bolts", on_drawing=False)
    for k, y in enumerate((-D.BOLT_Y, D.BOLT_Y)):
        c = s.point(D.BOLT_X, y, f"c{k}"); s.fix(c); s.circle(c, 2.75, f"b{k}"); s.radius(f"b{k}", 2.75)
    a.extrude(s, 20.0, combine="NewBody", id="bolt_drill")
    a.op("CutParts", "drilled", tools=[topo("dowel_drill"), topo("bolt_drill")])
    a.add_part(parts["dowel"], id="dowel", at=(-13.0, 0, D.DOWEL_Z), euler=(0, 90, 0))
    # Aileron servos: tray between ribs 5 and 6, servo shaft down, arm outboard, rod and clevis to the horn.
    y0 = D.RIB_Y[4] + D.RIB_T / 2 + 0.1
    x0 = D.AIL_SERVO[0] - 22.0
    a.add_part(parts["aileron_mount"], id="ail_tray_r", at=(x0, y0, D.AIL_TRAY_Z))
    a.add_part(parts["aileron_mount"], id="ail_tray_l", at=(x0 + 44.0, -y0, D.AIL_TRAY_Z), euler=(0, 0, 180))
    for side in ("r", "l"):
        servo, arm, start = K.aileron_servo(side)
        rod_part, rod = linkage_parts(a, parts, f"aileron_{side}", f"ail_servo_{side}", f"ail_arm_{side}", servo, arm,
                                      start, K.horn_aileron(side)[1], [f"aileron_{side}"], "shaft_b")
        link_rod(a, rod_part, rod, f"ail_link_{side}", f"ail_arm_{side}", [f"aileron_{side}"], (0, 0, 1))
        stud_and_nut(a, parts, f"aileron_{side}")
    for side in ("r", "l"):
        lo, hi = limits_of(f"aileron_{side}")
        drive(a, "wing.wpc", f"move_aileron_{side}", f"aileron_{side}", lo, hi,
              f"{'right' if side == 'r' else 'left'} aileron (its horn, pushrod and servo arm follow)")
    a.instructions("WING", per_page=4)
    return a


HINGES = {"aileron": ((0.0, D.X_HINGE + D.HINGE_GAP / 2, D.WEB_H / 2), ((0, 1, 0), (0, 0, 1), (1, 0, 0)))}


def surface(parts, name, side=""):
    """A control surface with its horn (a sub-assembly in the surface's own frame), and its hinge frame."""
    import parts_tail as T
    import parts_print as PP
    hinges = dict(HINGES, elevator=T.STAB_HINGE, rudder=T.FIN_HINGE)
    horn = {"aileron": lambda: K.horn_aileron(side), "elevator": K.horn_elevator, "rudder": K.horn_rudder}[name]()
    hh = K.HORN_HEIGHT[name]
    a = Part(file=f"{name}{'_' + side if side else ''}_asm.wpc", title=f"{name.upper()} WITH HORN")
    # The tail surfaces' sub-assemblies have their origin on the hinge line (their parts placed from it): with it
    # 750 away, as the parts' own frames have it, a linkage on them does not solve (see the notes).
    H = hinges[name]
    if name in ("elevator", "rudder"):
        o, R = H
        to = lambda pose: (tuple(K.dot(R[i], K.sub(pose[0], o)) for i in range(3)),
                           tuple(tuple(K.dot(R[i], c) for i in range(3)) for c in pose[1]))
    else:
        to = lambda pose: pose
    a.add_part(parts[name], id=name, **K.place(to(((0.0, 0.0, 0.0), ((1, 0, 0), (0, 1, 0), (0, 0, 1))))))
    a.add_part(parts["horn_tall" if name == "rudder" else "horn"], id="horn", **K.place(to(horn[0])))
    # Where the ball stud goes (through the horn's hole) and its nut (on the web's far face): frames; the stud
    # and nut go in after the pushrod's ball link is held over the hole (see `stud_and_nut`).
    SI = K.stud_in_horn(hh)
    stud = (K.apply(horn[0], SI[0]), tuple(K.vec(horn[0], c) for c in SI[1]))
    shop_ext.frame(a, "ball", *to(stud))
    nut_o = K.apply(horn[0], (-0.5, 0.75, hh))
    nut_R = tuple(K.vec(horn[0], c) for c in ((1, 0, 0), (0, 0, -1), (0, 1, 0)))
    shop_ext.frame(a, "nut_at", *to((nut_o, nut_R)))
    shop_ext.frame(a, "hinge", *to(H))
    return a




def side_pose(sign):
    """A side's place: its middle plane along the taper, its front edge at x = 0 (sign +1 right, -1 left)."""
    y = D.HALF_W0 - D.SKIN_T / 2 / D.COS_T
    return dict(at=(0, sign * y, 0), euler=(0, 0, -90 - sign * D.TAPER))


def fuselage(parts):
    """The fuselage in the aircraft's frame, in the order it is built: the right side flat on the bench, the
    formers' tabs into its slots, the left side onto them; the bottoms, the hardware that goes in while the
    top is open, the decks, the tail, the gear, the battery last."""
    import parts_fuse as F
    import bought as B
    import parts_print as PP
    a = Part(file="fuselage.wpc", title="FUSELAGE")
    from_left, from_above, from_below, from_front = (0, -1, 0), (0, 0, 1), (0, 0, -1), (-1, 0, 0)
    a.add_part(parts["f1"], id="f1", at=(0, 0, 0), approach=from_left)
    # The motor on its mount (a sub-assembly), bolted to the firewall; nuts and washers behind it.
    mount = ((0.0, 0.0, D.THRUST_Z), MOUNT[1])
    a.add_part(mount_asm(parts), id="motor_unit", **K.place(mount), approach=(0, 0, 1))
    h = PP.MOUNT_BOLT_SQ / 2
    axis_x = ((0.0, 0.0, D.THRUST_Z), (1.0, 0.0, 0.0))
    for kind, length, w, id, way in (("SocketScrew", 12, PP.MOUNT_T, "fw_screw", None),
                                     ("Washer", None, -3.0, "fw_washer", None),
                                     ("HexNut", None, -3.5, "fw_nut", None)):
        seat = K.apply(MOUNT, (-h, -h, w))
        std(a, kind, "M3", length, id, seat, (1, 0, 0))
        a.op("PatternPart", id + "s", of=id, count=4, step=K.turn_step(std_pose(kind, seat, (1, 0, 0)), *axis_x, 90.0))
    a.add_part(parts["side_r"], id="side_r", **side_pose(1), approach=(-1, 0, 0))
    for f in ("f2", "f3", "f4", "f5"):
        a.add_part(parts[f], id=f, at=(D.X_F[f.upper()], 0, 0), approach=from_left)
    a.add_part(parts["side_l"], id="side_l", **side_pose(-1), approach=(1, 0, 0))
    a.add_part(parts["bottom_front"], id="bottom_front", **F.deck_pose(0.0, D.Z_BOTTOM, 0.0, True), approach=(-1, 0, 0))
    a.add_part(parts["bottom_rear"], id="bottom_rear", **F.deck_pose(D.X_BOTTOM_KINK, D.Z_BOTTOM, D.SLOPE_REAR, True),
               approach=(-1, 0, 0))
    a.add_part(parts["top_deck"], id="top_deck", **F.deck_pose(D.X_DECK, D.Z_DECK, 0.0, False), approach=(1, 0, 0))
    # The propeller on the motor's shaft: a revolute joint (the Drive `prop` turns it).
    a.add_part(parts["propeller"], id="propeller", **K.place(((-PP.MOUNT_L - 33.0, 0.0, D.THRUST_Z), MOUNT[1])),
               approach=(0, 0, 1), mates=[mate(anchor(datum("shaft"), "Datum", instance=["motor_unit", "motor"]),
                                                anchor(datum("bore"), "Datum"), "Revolute", offset=(0, 0, 33.0))])
    xe = 60.0
    ye = D.floor_to(D.inner_half_width(xe + B.ESC["l"] / 2)) - 0.2
    a.add_part(parts["esc"], id="esc", at=(xe, ye, -58.0), euler=(90, 0, 0), approach=(0, 1, 0))
    xr = RX_X
    yr = -(D.floor_to(D.inner_half_width(xr + B.RX["l"] / 2)) - 0.2)
    a.add_part(parts["receiver"], id="receiver", at=(xr, yr, RX_Z), euler=(-90, 0, 0), approach=(0, -1, 0))
    a.add_part(parts["nose_deck"], id="nose_deck", **F.deck_pose(0.0, D.Z_NOSE_TOP, D.SLOPE_NOSE, False),
               approach=(1, 0, 0))
    # Radio: the receiver on the left side's inside in the nose bay, the servos in their tray, arms, rods.
    a.add_part(parts["servo_tray"], id="servo_tray", at=(PP.TRAY_X[0], 0, D.Z_BOTTOM), approach=from_above)
    a.add_part(parts["bolt_block"], id="bolt_block", at=(D.X_LE + D.BOLT_X - 15.0, 0, -3.0), approach=from_above)
    tail(a, parts)
    rods = {}
    for name, horn in (("elevator", K.horn_elevator()), ("rudder", K.horn_rudder())):
        servo, arm, start = K.fuselage_servo(name)
        rods[name] = linkage_parts(a, parts, name, f"{name}_servo", f"{name}_arm", servo, arm, start, horn[1],
                                   [name], "shaft_l" if name == "elevator" else "shaft_r",
                                   "rod_end" if name == "elevator" else "rod_end_13")
    for name in ("elevator", "rudder"):
        rod_part, rod = rods[name]
        # In through its exit from behind along itself, the last 25 parallel to the horn's web (the ball link's
        # housing slides past it, 1 clear); the stud through the link and the horn, its nut.
        hx = K.inverse_vec(rod, K.vec(K.horn_elevator()[1] if name == "elevator" else K.horn_rudder()[1], (1, 0, 0)))
        link_rod(a, rod_part, rod, f"{name}_link", f"{name}_arm", [name], [(0, 0, 300), tuple(25 * v for v in hx)])
        stud_and_nut(a, parts, name, nut_way=[(40, 0, 5), (0, 0, 5)] if name == "elevator" else None)
    for name in ("elevator", "rudder"):
        lo, hi = limits_of(name)
        drive(a, "fuselage.wpc", f"move_{name}", name, lo, hi,
              f"{name} (its horn, pushrod and servo arm follow)")
    drive(a, "fuselage.wpc", "prop", "propeller", -180.0, 180.0, "propeller about the motor's shaft (free: any angle)")
    gear(a, parts)
    # The battery last: lowered into the saddle behind F2, slid forward through F2's opening over the gear's
    # nuts, and down onto the floor of the nose bay.
    a.add_part(parts["lipo"], id="lipo", at=(D.X_BATT + B.LIPO["l"] / 2, 0, D.Z_BOTTOM))
    back = D.X_F["F2"] + 3.5 - D.X_BATT
    a.approach("lipo", (back, 0, 150), (back, 0, 11.0), (0, 0, 11.0))
    a.instructions("FUSELAGE", per_page=4)
    return a


RX_X, RX_Z = 85.0, -36.0      # receiver: on the left side's inside in the nose bay, over the battery


def mount_asm(parts):
    """The motor on its mount, in the mount's frame (z forward): the motor screwed on from inside the tube."""
    import parts_print as PP
    a = Part(file="motor_unit.wpc", title="MOTOR ON ITS MOUNT")
    a.add_part(parts["motor_mount"], id="mount")
    a.add_part(parts["motor"], id="motor", at=(0, 0, PP.MOUNT_L))
    u, v = PP.MOTOR_HOLES[0]
    std(a, "SocketScrew", "M3", 6, "motor_screw", (u, v, PP.MOUNT_L - PP.MOUNT_T), (0, 0, 1))
    pose = std_pose("SocketScrew", (u, v, PP.MOUNT_L - PP.MOUNT_T), (0, 0, 1))
    a.op("PatternPart", "motor_screws", of="motor_screw", count=2,
         step=K.turn_step(pose, (0, 0, 0), (0, 0, 1), 180.0))
    u, v = PP.MOTOR_HOLES[2]
    std(a, "SocketScrew", "M3", 6, "motor_screw_b", (u, v, PP.MOUNT_L - PP.MOUNT_T), (0, 0, 1))
    pose = std_pose("SocketScrew", (u, v, PP.MOUNT_L - PP.MOUNT_T), (0, 0, 1))
    a.op("PatternPart", "motor_screws_b", of="motor_screw_b", count=2,
         step=K.turn_step(pose, (0, 0, 0), (0, 0, 1), 180.0))
    return a


def std_pose(kind, seat, shank):
    z = K.norm(shank) if kind in ("HexNut", "Washer") else tuple(-v for v in K.norm(shank))
    x = K.norm(K.cross((0, 0, 1) if abs(z[2]) < 0.9 else (1, 0, 0), z))
    return (seat, (x, K.cross(z, x), z))


def std(a, kind, size, length, id, seat, shank, approach=None):
    """A standard part at `seat` (a point), its shank (a screw's) or its body (a nut's, a washer's) along
    `shank`: a screw's own z points back up its shank, a nut's or a washer's along it."""
    a.standard_part(kind, size, length, id=id, approach=approach, **K.place(std_pose(kind, seat, shank)))


MOUNT = ((0.0, 0.0, D.THRUST_Z), ((0, -1, 0), (0, 0, 1), (-1, 0, 0)))     # motor mount's frame: z forward


def strap_asm(parts):
    """A gear strap with its two M3 x 16 screws, in the strap's frame (its flat face on z = 0: placed turned
    over under the bottom); the nyloc nuts go on inside."""
    a = Part(file="gear_strap_asm.wpc", title="GEAR STRAP WITH SCREWS")
    a.add_part(parts["gear_strap"], id="strap")
    dx = D.GEAR_SCREW_DX
    std(a, "SocketScrew", "M3", 16, "screw", (-dx, 0.0, 5.0), (0, 0, -1))
    a.op("PatternPart", "screws", of="screw", count=2,
         step=K.move_step(std_pose("SocketScrew", (-dx, 0.0, 5.0), (0, 0, -1)), (2 * dx, 0, 0)))
    return a


def gear(a, parts):
    """Main gear: the wire under the front bottom, two printed straps with 2 x M3 x 16 each (nyloc nuts
    inside), the wheels on the axles held by collars; the tail skid under the rear bottom."""
    import bought as B
    zw = D.Z_BOTTOM - D.SKIN_T - D.GEAR_WIRE / 2
    a.add_part(parts["gear_wire"], id="gear_wire", at=(D.X_GEAR, 0, zw), approach=(0, 0, -1))
    strap = strap_asm(parts)
    for k, y in enumerate((-D.GEAR_STRAP_Y, D.GEAR_STRAP_Y)):
        a.add_part(strap, id=f"gear_strap{k}", at=(D.X_GEAR, y, D.Z_BOTTOM - D.SKIN_T), euler=(180, 0, 0),
                   approach=(0, 0, 1))
    seat = (D.X_GEAR - D.GEAR_SCREW_DX, -D.GEAR_STRAP_Y, D.Z_BOTTOM)
    std(a, "HexNut", "M3", None, "gear_nut", seat, (0, 0, 1), approach=(0, 0, 1))
    a.op("PatternPart", "gear_nuts", of="gear_nut", count=4,
         step=K.turn_step(std_pose("HexNut", seat, (0, 0, 1)), (D.X_GEAR, 0, 0), (0, 0, 1), 90.0))
    za = D.Z_GROUND + D.WHEEL_D / 2
    hub = B.WHEEL["hub_w"]
    for s, name in ((1, "r"), (-1, "l")):
        a.add_part(parts["wheel"], id=f"wheel_{name}", at=(D.X_GEAR, s * D.GEAR_TRACK / 2, za), euler=(-90 * s, 0, 0),
                   approach=(0, 0, 1))
        a.add_part(parts["collar"], id=f"collar_{name}", at=(D.X_GEAR, s * (D.GEAR_TRACK / 2 + hub / 2), za),
                   euler=(-90 * s, 0, 0), approach=(0, 0, 1))
    ar = math.radians(D.SLOPE_REAR)
    d, n = (math.cos(ar), 0.0, math.sin(ar)), (-math.sin(ar), 0.0, math.cos(ar))
    xs = 740.0
    o = K.add((xs, 0.0, D.bottom_z(xs)), n, -D.SKIN_T)
    a.add_part(parts["tail_skid"], id="tail_skid", **K.place((o, ((0, -1, 0), d, n))), approach=(0, 0, -1))


def tail(a, parts):
    """Stab on the rear deck, fin through it, elevator and rudder (each with its horn) on revolute hinges."""
    hinge = lambda inst: anchor(datum("hinge"), "Datum", instance=inst)
    a.add_part(parts["stab"], id="stab", at=(0, 0, D.Z_STAB), euler=(0, -90, 0), approach=(1, 0, 0))
    a.add_part(parts["fin"], id="fin", euler=(0, 0, -90), approach=(0, 0, 1))
    a.add_part(surface(parts, "elevator"), id="elevator", approach=(-1, 0, 0),
               mates=[mate(hinge("stab"), anchor(datum("hinge"), "Datum"), "Revolute", angle=limits_of("elevator"))])
    a.add_part(surface(parts, "rudder"), id="rudder", approach=(0, 1, 0),
               mates=[mate(hinge("fin"), anchor(datum("hinge"), "Datum"), "Revolute", angle=limits_of("rudder"))])


def aeroplane(parts, subs):
    """The aeroplane: the wing on the fuselage's saddle (its dowel into F2), held by two nylon M5 x 30 bolts
    into the bolt block's inserts; then the wiring."""
    a = Part(file="rc_plane.wpc", title="RC TRAINER 1180")
    a.add_part(subs["fuselage"], id="fuselage")
    a.add_part(subs["wing"], id="wing", at=(D.X_LE, 0, 0), approach=[(14.0, 0, 60.0), (14.0, 0, 0)])
    zt = D.WEB_H - (D.WEB_H - D.TE_T) * (D.BOLT_X - 4.0 - D.X_HINGE) / (D.CHORD - D.X_HINGE)   # the TE's top, uphill
    seat = (D.X_LE + D.BOLT_X, -D.BOLT_Y, round(zt, 2))
    std(a, "HexScrew", "M5", 30, "wing_bolt", seat, (0, 0, -1))
    a.op("PatternPart", "wing_bolts", of="wing_bolt", count=2,
         step=K.move_step(std_pose("HexScrew", seat, (0, 0, -1)), (0, 2 * D.BOLT_Y, 0)))
    import wiring
    wiring.cables(a)
    a.instructions("RC TRAINER 1180: FINAL ASSEMBLY", per_page=4, notes={
        "wing": "Lower the wing onto the saddle 14 behind its place, slide it forward until the dowel is in F2",
        "wing_bolt": "Nylon M5 x 30 through the trailing edge and the bolt plate into the inserts; finger tight",
        "w_batt": "Battery lead: XT60 to the ESC, under the receiver; strap the battery with the velcro"})
    # General arrangement: plan, side, front, a pictorial; the overall sizes, the CG and the data.
    a.dimension(placed(["wing", "le_l"], topo("le/end")), placed(["wing", "le_r"], topo("le/start")), show_in="plan",
                id="span", at=(-110, 58))
    a.dimension(placed(["fuselage", "propeller"], topo("hub/side/e13")),
                placed(["fuselage", "rudder", "rudder"], topo("sheet/side/e15")), show_in="side", id="length", at=(0, -70))
    a.drawing(views=[view("side", "Left", (290, 400), scale=(1, 5)), view("plan", "Top", (290, 190), scale=(1, 5)),
                     view("front", "Front", (620, 400), scale=(1, 5)), view("iso", "IsometricFrontLeft", (620, 200), scale=(1, 10))],
              scale=(1, 5), format="A1", id="drawing", parts_list=False, general_tolerance=None,
              notes=ga_notes())
    return a


def ga_notes():
    """The aeroplane's data on its sheet (from calc.json, written by calc.py from the model's masses)."""
    import json, os, shop_ext  # noqa
    from workpiece import shop
    try:
        c = json.load(open(os.path.join(C.HERE, "calc.json")))
    except OSError:
        return []
    t = c["throws"]
    lines = ["DATA (calc.py, from the model's mass properties + film and glue)",
             f"SPAN 1180, WING AREA {C.fmt(c['wing_area_dm2'])} dm2, CLARK Y, CHORD 210 (MAC), ASPECT {C.fmt(c['aspect'])}",
             f"ALL-UP MASS {c['auw_g']:.0f} g WITH 3S 2200 BATTERY; WING LOADING {C.fmt(c['wing_loading_g_dm2'], 1)} g/dm2",
             f"CG {c['x_cg']:.0f} AFT OF THE FIREWALL = {C.fmt(c['cg_percent_mac'], 1)} % MAC ({c['x_cg'] - D.X_LE:.0f} BEHIND THE LEADING EDGE)",
             f"BATTERY FRONT {D.X_BATT:.0f} BEHIND THE FIREWALL FOR THAT CG",
             f"TAIL VOLUMES: HORIZONTAL {C.fmt(c['V_h'], 2)}, VERTICAL {C.fmt(c['V_v'], 3)}",
             f"STATIC THRUST ~{c['thrust_g']:.0f} g: THRUST / WEIGHT {C.fmt(c['thrust_to_weight'])}; STALL ~{C.fmt(c['stall_ms'], 1)} m/s",
             f"THROWS (SERVO ±40 DEG): AILERON ±{C.fmt(t['aileron']['deg'], 0)} DEG ({C.fmt(t['aileron']['te_mm'], 0)} mm), "
             f"ELEVATOR ±{C.fmt(t['elevator']['deg'], 0)} DEG ({C.fmt(t['elevator']['te_mm'], 0)} mm), "
             f"RUDDER ±{C.fmt(t['rudder']['deg'], 0)} DEG ({C.fmt(t['rudder']['te_mm'], 0)} mm)",
             "LOW RATE (±25 DEG AT THE SERVO): ABOUT 2/3 OF THESE",
             "RX: CH1 RIGHT AILERON, CH2 ELEVATOR, CH3 THROTTLE (ESC, BEC), CH4 RUDDER, CH5 LEFT AILERON (MIXED)"]
    from workpiece import note
    cg = note("side", (-20, 75), f"CG {C.fmt(c['cg_percent_mac'], 0)} % MAC", height=5.0, to=(c["x_cg"], 0.0, c["z_cg"]))
    return shop.notes_block(lines, 470.0, 150.0, height=5.0, wrap=300.0) + [cg]




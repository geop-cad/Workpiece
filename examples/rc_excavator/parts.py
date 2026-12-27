"""The made parts of the excavator: the undercarriage with its gear bays, the slew ring, the tracks,
the turret with its house and cab, the arm in three prints, and the two links that work the boom and
the bucket."""
import math
from common import *


def base():
    """The undercarriage: two 5-thick side walls between the tracks, each carrying its track's motor
    flush on its inside face (the pinion out in the open beyond the wall, meshing the spur on the drum
    axle, which turns in the wall itself, greased), the idler's and the road wheels' screws through it,
    the slew motor's shelf across the middle, and the top plate the ring stands on. Its origin is on
    the ground under the slew axis."""
    p = Part(auto_dimension=True, material="PETG graphite", title="UNDERCARRIAGE", file="base.wpc")
    # The left wall, drawn on its underside, and its mirror joined to it.
    s = p.sketch(datum(p.plane("Z", 10, id="wall_bottom")), id="wall_sketch")
    outline(s, "o", [(-75, 31), (-75, 36), (70, 36), (70, 31)])
    p.extrude(s, 34, id="wall")
    p.mirror("wall", "Y", join=True, id="other_wall")
    # The floor: one plate behind the motors, one across the front clear of the right motor's can,
    # the slew motor hanging through its hole.
    s = p.sketch(datum(p.plane("Z", 12, id="underside")), id="floor_sketch")
    outline(s, "rear", [(-75, -31), (-52, -31), (-52, 31), (-75, 31)])
    outline(s, "front", [(-22, -31), (24, -31), (24, 0), (70, 0), (70, 31), (-22, 31)])
    p.extrude(s, 4, id="floor")
    s = p.sketch(datum("underside"), id="floor_hole_sketch")
    circle(s, 12.8, 12.8, 28)
    p.cut(s, 4, id="slew_motor_hole")
    # The top plate, with the ring's clearing in its middle.
    s = p.sketch(datum(p.plane("Z", 44, id="plate")), id="plate_sketch")
    outline(s, "o", [(-75, -36), (70, -36), (70, 36), (-75, 36)])
    p.extrude(s, 4, id="top")
    s = p.sketch(datum("plate"), id="plate_hole_sketch")
    circle(s, 0, 0, 64)
    p.cut(s, 4, id="ring_clearing")
    # The slew motor's shelf: a plate across the box, west of the right motor's can, the motor
    # hung under it by its two screws.
    s = p.sketch(datum(p.plane("Z", 35.5, id="shelf")), id="shelf_sketch")
    outline(s, "o", [(1, -31), (24, -31), (24, 31), (1, 31)])
    p.extrude(s, 4, id="slew_shelf")
    s = p.sketch(datum(p.plane("Z", 39.5, id="shelf_top")), id="shelf_boss_sketch")
    circle(s, 12.8, 12.8, 6.4)
    p.cut(s, 4, id="slew_boss_hole")
    s = p.sketch(datum("shelf_top"), id="shelf_screw_sketch")
    circle(s, 12.8, 21.3, 2.7), circle(s, 12.8, 4.3, 2.7)
    p.cut(s, 4, id="slew_motor_holes")
    # The road wheels' screws: through either wall, their heads in counterbores inside. The right's
    # drive is at the front, so its idler and motor holes stand the other way round in x.
    for tag, ky, journal_x, idler_x, motor_x in (("l", 1, DRUM_AXLE_X, IDLER_X, MOTOR_X),
                                                 ("r", -1, IDLER_X, DRUM_AXLE_X, -MOTOR_X)):
        face = datum(p.plane("Y", ky * 31, id=f"inner_{tag}"))
        s = p.sketch(face, id=f"wheel_hole_sketch_{tag}")
        dots(s, [(WHEEL_Z, x) for x in ROAD_X])
        p.hole(s, 5.2, depth=5, kind="Counterbore", head=9, head_depth=4, id=f"wheel_holes_{tag}")
        s = p.sketch(face, id=f"journal_sketch_{tag}")
        circle(s, DRUM_Z, journal_x, 5.4)
        p.cut(s, 5, flip=ky < 0, id=f"axle_journal_{tag}")
        s = p.sketch(face, id=f"motor_boss_sketch_{tag}")
        circle(s, 26, motor_x, 6.4)
        p.cut(s, 5, flip=ky < 0, id=f"motor_boss_hole_{tag}")
        s = p.sketch(face, id=f"motor_screw_sketch_{tag}")
        dots(s, [(26, motor_x + 8.5), (26, motor_x - 8.5)])
        p.hole(s, 2.7, depth=5, id=f"motor_screw_holes_{tag}")
        s = p.sketch(face, id=f"idler_sketch_{tag}")
        dots(s, [(DRUM_Z, idler_x)])
        p.hole(s, 5.2, depth=5, kind="Counterbore", head=9, head_depth=4, id=f"idler_hole_{tag}")
    p.fillet(upright_edges(p, [(-75, 31), (-75, 36), (70, 31), (70, 36)]), 1.5, id="wall_noses")
    return p


def ring():
    """The slew ring: printed flat, glued to the top plate. The turret's skirt rides its bore and its
    floor rests on its face. Its origin is on the ground under the slew axis."""
    p = Part(auto_dimension=True, material="PETG graphite", title="SLEW RING", file="ring.wpc")
    s = p.sketch(datum(p.plane("Z", RING_TOP - 11, id="under")), id="ring_sketch")
    circle(s, 0, 0, 71), circle(s, 0, 0, 64)
    p.extrude(s, 11, "NewBody", id="ring")
    return p


def band():
    """A track: a loop of TPU, stretched over its wheels at the build, its outside lugged. Drawn about
    the middle of its own straight; its origin is on the ground under the band's centre."""
    p = Part(auto_dimension=True, material="TPU black", title="TRACK BAND", file="band.wpc")

    def stadium(s, r, name):
        cf, cr = s.point(26, 55), s.point(26, -55)
        t1, t2 = s.point(26 + r, -55), s.point(26 + r, 55)
        b2, b1 = s.point(26 - r, 55), s.point(26 - r, -55)
        s.line(t1, t2, name + "top"), s.arc(cf, b2, t2, name + "front", cw=True)
        s.line(b2, b1, name + "bottom"), s.arc(cr, t1, b1, name + "rear", cw=True)
        s.radius(name + "front", r), s.radius(name + "rear", r)
        s.distance_u(s.origin, cf, 26), s.distance_v(s.origin, cf, 55)
        s.symmetric(cf, cr, "u")
        s.distance_v(s.origin, t2, 55), s.distance_v(s.origin, b2, 55)
        s.symmetric(t2, t1, "u"), s.symmetric(b2, b1, "u")

    s = p.sketch("ZX", id="outer_sketch")
    stadium(s, 26, "o")
    p.extrude(s, 2 * BAND_HALF, "NewBody", symmetric=True, id="loop")
    s = p.sketch("ZX", id="inner_sketch")
    stadium(s, DRUM_R, "i")
    p.cut(s, through=True, symmetric=True, id="hollow")
    # The lugs it stands on: one sketch, made all at once.
    s = p.sketch(datum(p.plane("Z", -3, id="lug_plane")), id="lug_sketch")
    for k in range(11):
        x = -46.5 + 9.3 * k
        outline(s, f"lug{k}", [(x - 3, -BAND_HALF), (x + 3, -BAND_HALF), (x + 3, BAND_HALF), (x - 3, BAND_HALF)])
    p.extrude(s, 3, id="lugs")
    return p


def drum(title, file, knurled):
    """A wheel of the track: flanged to keep the band on, Ø5.2 bored (the drive drum's bore is the
    axle's press fit; the idler runs loose on its screw). The drive drum's hub and web stand clear
    of its gear train: their bore passes over the spur's teeth, and a slot cut through their rim
    lets the pinion and the motor's shaft reach it; the tread begins beyond the gears. Its origin
    is the centre of its inboard end; its axis is its own y."""
    p = Part(auto_dimension=True, material="PETG graphite", title=title, file=file)
    s = p.sketch("YZ", id="profile")
    ax = s.rotation_axis(s.origin, (1, 0))
    s.horizontal(ax)
    if knurled:
        a, b, c, d, e, f, g, h, i, j, k = (s.point(u, v) for u, v in
            ((0.0, 16.0), (0.0, 23.0), (2.5, 23.0), (2.5, 20.0), (48.5, 20.0), (48.5, 23.0),
             (51.0, 23.0), (51.0, 2.6), (12.5, 2.6), (12.5, 16.0), (2.5, 16.0)))
        loop = (a, b, c, d, e, f, g, h, i, j, k, a)
        s.point_on(a, "v")
        s.vertical(a, b), s.horizontal(b, c), s.vertical(c, d), s.horizontal(d, e)
        s.vertical(e, f), s.horizontal(f, g), s.vertical(g, h), s.horizontal(h, i)
        s.vertical(i, j), s.horizontal(j, k), s.horizontal(k, a)
        s.diameter_about(a, ax, 32), s.diameter_about(b, ax, 46)
        s.diameter_about(d, ax, 2 * DRUM_R), s.diameter_about(h, ax, 5.2)
        s.distance_u(a, c, 2.5), s.distance_u(a, i, 12.5)
        s.distance_u(a, e, 48.5), s.distance_u(a, g, 51.0)
    else:
        w = 35.0
        a, b, c, d, e, f = (s.point(u, v) for u, v in
            ((0.0, 2.6), (0.0, 23.0), (2.5, 23.0), (2.5, DRUM_R), (w, DRUM_R), (w, 2.6)))
        loop = (a, b, c, d, e, f, a)
        s.point_on(a, "v")
        s.vertical(a, b), s.horizontal(b, c), s.vertical(c, d), s.horizontal(d, e), s.vertical(e, f)
        s.horizontal(f, a)
        s.diameter_about(a, ax, 5.2), s.diameter_about(b, ax, 46), s.diameter_about(d, ax, 2 * DRUM_R)
        s.distance_u(a, c, 2.5), s.distance_u(a, e, w)
    for p0, p1 in zip(loop, loop[1:]):
        s.line(p0, p1)
    p.revolve(s, combine="NewBody", id="drum")
    if knurled:
        # The slot through the hub's and the web's rim: the pinion and the motor's shaft pass.
        s = p.sketch("ZX", id="slot_sketch")
        outline(s, "slot", [(-7.5, 10.5), (7.5, 10.5), (7.5, 25.5), (-7.5, 25.5)])
        p.cut(s, 6.2, id="pinion_slot")
        # The knurl: eight grooves along the tread, one sketch, cut at once.
        s = p.sketch(datum(p.plane("Y", 12.5, id="tread_start")), id="knurl_sketch")
        for k in range(8):
            a_ = math.tau * k / 8
            middle_rect(s, f"k{k}", 18.9 * math.sin(a_), 18.9 * math.cos(a_), 2.6, 2.2)
        p.cut(s, 36, id="grooves")
    return p


def drive_drum():
    return drum("DRIVE DRUM", "drive_drum.wpc", True)


def idler():
    return drum("IDLER DRUM", "idler.wpc", False)


def road_wheel():
    """One of the three wheels a side rides on, loose on its screw. Its origin is the middle of its
    own width; its axis is its own y."""
    p = Part(auto_dimension=True, material="PETG graphite", title="ROAD WHEEL", file="road_wheel.wpc")
    s = p.sketch("YZ", id="profile")
    ax = s.rotation_axis(s.origin, (1, 0))
    s.horizontal(ax)
    a = s.point(0, 2.6)
    b = s.point(0, WHEEL_R)
    c = s.point(20, WHEEL_R)
    d = s.point(20, 2.6)
    for p0, p1 in ((a, b), (b, c), (c, d), (d, a)):
        s.line(p0, p1)
    s.point_on(a, "v")
    s.vertical(a, b), s.horizontal(b, c), s.vertical(c, d), s.horizontal(d, a)
    s.diameter_about(a, ax, 5.2), s.diameter_about(b, ax, 2 * WHEEL_R)
    s.distance_u(a, d, 20)
    p.revolve(s, combine="NewBody", id="wheel")
    return p


def axle():
    p = Part(auto_dimension=True, material="Steel", title="THREADED ROD M5 x 72", file="axle.wpc")
    s = p.sketch("ZX", id="round")
    s.diameter(s.circle(s.origin, 2.5), 5)
    p.extrude(s, 72, "NewBody", symmetric=True, id="rod")
    p.chamfer(p.edges(straight=False), 0.5, id="ends")
    return p


def turret():
    """The house: its floor rests on the ring, its skirt riding the ring's bore and a pin below
    carrying the slew's spur. At its front right the cab; between the cab and the ears the boom
    swings between the deck stays open, as a hot rod's: the pack, the board and the controllers
    lie in the open, their wires short and seen, as a hot rod's are. Its origin is on its deck,
    above the slew axis."""
    p = Part(auto_dimension=True, material="PETG yellow", title="TURRET", file="turret.wpc")
    # The floor, its corners cut clear of the tracks as it swings.
    s = p.sketch(datum(p.plane("Z", -3, id="floor_under")), id="floor_sketch")
    outline(s, "o", [(-85, 62), (-67, 80), (37, 80), (55, 62), (55, -62), (37, -80), (-67, -80), (-85, -62)])
    p.extrude(s, 3, id="floor")
    # The skirt and the pin below it.
    s = p.sketch(datum(p.plane("Z", -10, id="skirt_under")), id="skirt_sketch")
    circle(s, 0, 0, 63), circle(s, 0, 0, 55)
    p.extrude(s, 7, id="skirt")
    s = p.sketch(datum(p.plane("Z", -18, id="pin_under")), id="pin_sketch")
    circle(s, 0, 0, 5)
    p.extrude(s, 15, id="pin")
    # The wire hole: the tracks' motor leads drop through the floor, beside the skirt.
    s = p.sketch(datum(p.plane("Z", -3, id="wire_under")), id="wire_hole_sketch")
    circle(s, 0, -19, 16)
    p.cut(s, 3, id="wire_hole")
    # The cab, at the front right, with its windows.
    s = p.sketch("XY", id="cab_sketch")
    outline(s, "front", [(52, 72), (55, 72), (55, 22), (52, 22)])
    outline(s, "back", [(36, 72), (39, 72), (39, 22), (36, 22)])
    outline(s, "out", [(36, 75), (55, 75), (55, 72), (36, 72)])
    outline(s, "in", [(36, 25), (55, 25), (55, 22), (36, 22)])
    p.extrude(s, CAB_Z, id="cab")
    s = p.sketch(datum(p.plane("Z", CAB_Z, id="cab_top")), id="cab_roof_sketch")
    outline(s, "o", [(36, 75), (55, 75), (55, 22), (36, 22)])
    p.extrude(s, 3, id="cab_roof")
    s = p.sketch(datum(p.plane("X", 55, id="cab_front")), id="cab_window_sketch")
    outline(s, "screen", [(32, 6), (66, 6), (66, 26), (32, 26)])
    p.cut(s, 3, flip=True, id="cab_screen")
    s = p.sketch(datum(p.plane("Y", 75, id="cab_side")), id="cab_side_sketch")
    outline(s, "window", [(6, 40), (26, 40), (26, 50), (6, 50)])
    p.cut(s, 3, flip=True, id="cab_window")
    # The ears the boom swings between, and their pivot.
    s = p.sketch(datum(p.plane("Y", 15.5, id="ear_in")), id="ear_sketch")
    outline(s, "o", [(18, EAR_X - 6), (EAR_Z + 12, EAR_X - 6), (EAR_Z + 12, EAR_X + 6), (18, EAR_X + 6)])
    p.extrude(s, 3, id="ear")
    s = p.sketch(datum(p.plane("Y", 18.5, id="ear_out")), id="ear_hole_sketch")
    dots(s, [(EAR_Z, EAR_X)])
    p.hole(s, 5.2, depth=3, id="ear_hole")
    p.feature_mirror([p.faces(of="ear")[0], p.faces(of="ear_hole")[0]], "Y", id="other_ear")
    return p


def boom():
    """The boom: a tapering beam from its pivot, with the ears of the stick's pivot at its tip, the
    lug of its own link at its side and the stick's servo taped on its back. Its origin is its
    pivot, its x along it, its z up."""
    p = Part(auto_dimension=True, material="PETG yellow", title="BOOM", file="boom.wpc")
    s = p.sketch("ZX", id="beam_sketch")
    outline(s, "o", [(-15, -18), (-10, 135), (10, 135), (15, -18)])
    p.extrude(s, 26, "NewBody", symmetric=True, id="beam")
    s = p.sketch(datum(p.plane("Y", 13, id="pivot_out")), id="pivot_hole_sketch")
    dots(s, [(0, 0)])
    p.hole(s, 5.2, depth=26, id="pivot_hole")
    p.fillet(upright_edges(p, [(-18, -15), (-18, 15)], axis_=1), 6, id="boss_ends")
    # The stick's pivot: small ears at the tip, clear of the stick's lug as it swings.
    s = p.sketch(datum("pivot_out"), id="tip_sketch")
    outline(s, "o", [(-5.5, 127), (-5.5, 149), (5.5, 149), (5.5, 127)])
    p.extrude(s, 5, id="tip_ear")
    s = p.sketch(datum(p.plane("Y", 18, id="tip_out")), id="tip_hole_sketch")
    dots(s, [(0, BOOM_L)])
    p.hole(s, 5.2, depth=5, id="tip_hole")
    p.feature_mirror([p.faces(of="tip_ear")[0], p.faces(of="tip_hole")[0]], "Y", id="other_tip")
    # The lug of its link, at its side behind the pivot.
    s = p.sketch(datum(p.plane("Y", -21, id="lug_out")), id="lug_sketch")
    circle(s, -14.14, -14.14, 10)
    p.extrude(s, 8, id="lug")
    s = p.sketch(datum("lug_out"), id="lug_hole_sketch")
    dots(s, [(-14.14, -14.14)])
    p.hole(s, 2.1, depth=8, kind="Tapped", size="M2.5", thread_depth=6, id="lug_hole")
    return p


def stick():
    """The stick: a beam from its pivot at the boom's tip, the bucket between ears at its own, the lug
    of its pushrod at its side and the bucket's servo taped on its back. Its origin is its pivot."""
    p = Part(auto_dimension=True, material="PETG yellow", title="STICK", file="stick.wpc")
    s = p.sketch("ZX", id="beam_sketch")
    outline(s, "o", [(-6.5, -6.5), (-6, 87), (6, 87), (6.5, -6.5)])
    p.extrude(s, 22, "NewBody", symmetric=True, id="beam")
    s = p.sketch(datum(p.plane("Y", 11, id="pivot_out")), id="pivot_hole_sketch")
    dots(s, [(0, 0)])
    p.hole(s, 5.2, depth=22, id="pivot_hole")
    p.fillet(upright_edges(p, [(-6.5, -6.5), (-6.5, 6.5)], axis_=1), 5, id="boss_ends")
    # The bucket's pivot: small ears at the tip, its screw through them and the bucket between.
    s = p.sketch(datum("pivot_out"), id="tip_sketch")
    outline(s, "o", [(-6, 86), (-6, 98), (6, 98), (6, 86)])
    p.extrude(s, 8, id="tip_ear")
    s = p.sketch(datum(p.plane("Y", 19, id="tip_out")), id="tip_hole_sketch")
    dots(s, [(0, STICK_L)])
    p.hole(s, 5.2, depth=8, id="tip_hole")
    # The lug of its pushrod: a tab on the beam's side, fore of its pivot and clear of the boom.
    s = p.sketch(datum(p.plane("Y", 9, id="lug_under")), id="lug_sketch")
    outline(s, "support", [(0.5, 8), (0.5, 12), (2, 12), (2, 8)])
    p.extrude(s, 9.2, id="lug")
    s = p.sketch(datum(p.plane("Y", 18, id="tab_under")), id="tab_sketch")
    circle(s, -2.78, 15.76, 10)
    p.extrude(s, 2, id="lug_tab")
    s = p.sketch(datum("tab_under"), id="lug_hole_sketch")
    dots(s, [(-2.78, 15.76)])
    p.hole(s, 1.7, depth=2, id="lug_hole")
    return p


def bucket():
    """The bucket: a scoop 26 wide between the stick's ears, its hinge bossed at its back, the lug of
    its link at its side. Its origin is its hinge, its x out of the stick, its z up."""
    p = Part(auto_dimension=True, material="PETG yellow", title="BUCKET", file="bucket.wpc")
    s = p.sketch("ZX", id="scoop_sketch")
    outline(s, "o", [(10, 8), (2, 54), (-16, 54), (-40, 38), (-48, 10), (-38, -18), (-28, -14), (-10, -10)])
    circle(s, 0, 0, 14)
    p.extrude(s, 22, "NewBody", symmetric=True, id="scoop")
    s = p.sketch("ZX", id="hollow_sketch")
    outline(s, "h", [(6, 8), (-2, 50), (-16, 50), (-36, 34), (-44, 10), (-34, -14), (-24, -10), (-12, -6)])
    p.cut(s, through=True, symmetric=True, id="hollow")
    s = p.sketch(datum(p.plane("Y", 11, id="pivot_out")), id="pivot_hole_sketch")
    dots(s, [(0, 0)])
    p.hole(s, 5.2, depth=22, id="pivot_hole")
    # The lug of its link: a boss on the scoop's side, up and out of the stick's ears' way.
    s = p.sketch(datum(p.plane("Y", 9, id="lug_under")), id="lug_sketch")
    circle(s, 13.86, 8.0, 16)
    p.extrude(s, 8, id="lug")
    s = p.sketch(datum(p.plane("Y", 17, id="lug_face")), id="lug_hole_sketch")
    dots(s, [(13.86, 8.0)])
    p.hole(s, 2.1, depth=8, kind="Tapped", size="M2.5", thread_depth=6, id="lug_hole")
    return p


def link(length, name):
    """A printed link, pin to pin: the boom's and the bucket's, each as long as its servo stands from
    its joint. Its origin is the one pin, its x towards the other, its own z the pins' way."""
    p = Part(auto_dimension=True, material="PETG graphite", title=name.upper(), file=name + ".wpc")
    s = p.sketch("XY", id="bar_sketch")
    outline(s, "bar", [(0, -4.5), (length, -4.5), (length, 4.5), (0, 4.5)])
    circle(s, 0, 0, 9), circle(s, length, 0, 9)
    p.extrude(s, 4, "NewBody", id="bar")
    s = p.sketch("XY", id="hole_sketch")
    dots(s, [(0, 0), (length, 0)])
    p.hole(s, 2.6, id="pin_holes")
    return p


def strap():
    """The hook-and-loop strap, as it lies round the battery and the floor: a band over the pack,
    open at its bottom, where the pack stands on the deck."""
    p = Part(auto_dimension=True, material="Webbing", title="STRAP 18 mm", file="strap.wpc")
    s = p.sketch("ZX", id="loop_sketch")
    outline(s, "out", [(0.0, -16.7), (0.0, 16.7), (23.2, 16.7), (23.2, -16.7)])
    p.extrude(s, 18, "NewBody", symmetric=True, id="loop")
    s = p.sketch("ZX", id="hollow_sketch")
    outline(s, "in", [(-3.0, -15.2), (-3.0, 15.2), (21.7, 15.2), (21.7, -15.2)])
    p.cut(s, 18, symmetric=True, id="hollow")
    p.fillet(upright_edges(p, [(-16.7, 0.0), (16.7, 0.0), (-16.7, 23.2), (16.7, 23.2)], axis_=1), 1.4, id="corners")
    return p


PARTS = dict(base=base, ring=ring, band=band, drive_drum=drive_drum, idler=idler, road_wheel=road_wheel,
             axle=axle, turret=turret, boom=boom, stick=stick, bucket=bucket, strap=strap)

if __name__ == "__main__":
    materials()
    out = os.environ.get("OUT", HERE)
    for name in sys.argv[1:] or PARTS:
        q = PARTS[name]()
        r = q.build(os.path.join(out, name + ".wpc"), render=True, pictures=True)
        print(name, "ok" if r.ok else r.errors, len(r.bodies), "bodies", round(r.mass_total or 0, 4), "kg")
        r.show()

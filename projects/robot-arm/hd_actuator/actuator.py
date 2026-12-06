"""Robot-arm joint actuator built from bought parts: a Harmonic Drive SHD-25-50-2SH gear unit, a
TQ-RoboDrive ILM-E70x10 frameless motor kit and a Synapticon SOMANET Circulo 7 servo drive with its
two magnetic encoder rings, on SKF bearings, Smalley spiral rings, a radial shaft seal and O-rings.

One frame for everything: the axis is Z, the output faces +Z, and z = 0 is the gear unit's rear
mounting face (the face of its outer ring that the housing's front face meets).

Bought, as their makers' STEP files (see README.md for every number's source):
  SHD-25-50-2SH-MHC.stp       Harmonic Drive (CADENAS): the unit, and its wave generator turning
                              with the input shaft
  ILM-E70X10 ... .step        TQ-RoboDrive: the stator with its PCB, and the rotor
  SOMANET_Circulo_7.STEP      Synapticon (Onshape): the drive, and its two encoder rings
Standard (the catalogue): SKF 61808-2RS1, 61804-2RS1, Smalley DNS-40, DNS-20, DNH-52, radial shaft
  seal 84x94x5 (DIN 3760 AS), O-rings 75x2 (ISO 3601-1), ISO 4762 screws.
Designed here: housing, rear bulkhead, rear cover, seal carrier (the static link's mount: both
  links bolt on from the front), input shaft, output flange, output tube, encoder carrier, encoder
  hub. Each has a manufacturing drawing (its .wpc's drawing step).

Built as it is put together: subassemblies (input shaft, bulkhead, output tube, seal carrier) and
the actuator's steps in the order of the assembly instructions, each part and then its screws.
The input shaft and the output turn about Z, tied 51 : 1 by the gear (flexspline fixed, circular
spline out: the same sense).

Run:  python3 actuator.py           (writes the .wpc files next to this script)
"""
import math, os, sys
try:
    import workpiece  # noqa: F401
except ImportError:  # a source checkout: the package's sources
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "hosts", "python"))
from workpiece import (Part, anchor, mate, seat, axis, datum, view, section_view, note, material, detail_view,
                       balloon, topo)

HERE = os.path.dirname(os.path.abspath(__file__))
at = lambda name: os.path.join(HERE, name)
HD_STEP = "SHD-25-50-2SH-MHC.stp"
C7_STEP = "SOMANET_Circulo_7.STEP"
ILM_STEP = "ILM-E70X10 SERVO KIT PCB INFO REV.0100.step"

# ------------------------------------------------------------------------------------------------
# Numbers of the bought parts (mm), each from its maker's drawing or STEP: see README.md.
# ------------------------------------------------------------------------------------------------
# Harmonic Drive SHD-25-2SH (catalogue table 271-1; the STEP agrees): outer ring Ø110 h7 (J),
# rear face z 0 .. front face z 20, circular spline (the output, CRB inner ring) Ø84 h6 (A) to its
# face at z 22 (D); 12 x Ø4.5 on PCD 102 (O) through the outer ring; 12 x M4 x 6 on PCD 76 (T) in
# the circular spline's face; the wave generator's bore Ø24 H7 (C), z 15.25 .. 21.6 (I = 21.6),
# 4 x M3 on PCD 30 (Q); four M3 bolts that hold the unit together stand 3 out of the rear face on
# PCD 102 at 15 + 90k degrees; the O-ring it comes with stands 1.35 out of the rear face.
HD_J, HD_A, HD_D, HD_E1 = 110.0, 84.0, 22.0, 20.0
HD_O, HD_T, HD_WG = 102.0, 76.0, (15.25, 21.6)
# TQ ILM-E70x10 (drawing 329468.0100 and its STEP, axis X): the stator's lamination stack Ø69
# (js8, pressed into the housing's U6) from x -11.4 (A side, its mounting edge) to 0, winding heads
# Ø67.2 for 4.5 each side, the PCB behind the B side (x 4.5 .. 7.5, inside Ø67.4); the rotor Ø42 H8
# / Ø48.53 from x -11.8 to 0.4 (0.4 past the stack each side). Placed A side forward, its mounting
# edge on the housing's shoulder at z ZS: z = ZS - 11.4 - x.
ZS = -6.0
ILM_Z = ZS - 11.4                # where the STEP's x = 0 lands
ROTOR_FRONT = ZS + 0.4           # the rotor's front face, on the shaft's Ø44 shoulder
R_HEADS = 34.0                   # the recess for the A-side winding heads (Ø67.2): Ø68
# Synapticon Circulo 7, as its STEP has it (its axis Y, the heatsink's top at y 0): the heatsink's
# pads, its mounting face, at y -21.25; 3 blind holes Ø3 x 6 at R33.85 (40, 163.7 and 203.4
# degrees, from x towards z: tapped M3, screwed into from the bulkhead's side); the board's
# underside at y -19.29; the inner (output) ring Ø20 / Ø33 at y -24.19 .. -20.69, the outer
# (motor) ring Ø35 / Ø48 at -24.49 .. -20.99; 36.1 high over the connectors with their plugs.
# Placed with its mounting face on the bulkhead's rear face at z ZM: z = ZM - 21.25 - y.
ZM = -46.0
C7_Y = lambda y: ZM - 21.25 - y
RING_IN = (C7_Y(-20.69), C7_Y(-24.19))    # the inner ring's back face (toward the board), front face
RING_OUT = (C7_Y(-20.99), C7_Y(-24.49))   # the outer ring's
C7_HOLES = (40.0, 163.7, 203.4)
# The bulkhead's screws into the housing (R36.5), where the heatsink leaves room over their heads
# for a key (from 70 to 150 and from 210 to 265 degrees): driven after the Circulo is on.
BULK_ANGLES = (90.0, 130.0, 225.0, 250.0)
# Behind the 61808 (z -30 .. -37): the DNS-40's groove, a 0.6 notch, the encoder carrier's glued
# seat on the shaft's Ø40 to the shaft's end, which it stops against, 0.66 in front of the ring.
CARRIER_FRONT = -37 - 1.75 - 0.6
SHAFT_END = RING_OUT[1] + 0.66
# Spiral ring grooves (DIN 471 / 472): diameter, width; DIN 471's land in front of a groove for a
# 20 shaft is 1.5 at least: 2 here.
G20, G40, G52 = (19.0, 1.3), (37.5, 1.85), (55.0, 2.15)
SHAFT_FRONT = 31.3 + 2.0
# The output face stands 8 in front of the static mounting face (the seal carrier's): room for the
# static link's flange (up to 6 thick, aluminium) and 2 of running clearance.
STATIC_FACE = 32.0
OUT_FACE = STATIC_FACE + 8.0
TUBE_FRONT = 36.0                 # the output tube's front end, against the output flange's lip
WEB_BACK = SHAFT_FRONT + 0.5      # the output flange's web, 0.5 in front of the shaft's end
HUB = (RING_IN[1] + 1, RING_IN[0])       # the encoder hub: its shoulder's front face, its back face
BULK_R = 40.5                    # the bulkhead's outside, the cover's bore
COVER_END = ZM - 36.1 - 6        # the cover's inside end: 6 over the Circulo's plugs
COVER_R = BULK_R + 2
COVER_SCREW_Z = -40.5

# ------------------------------------------------------------------------------------------------
# Materials (densities in kg/m³): the alloys the parts are made of, as the parts list names them.
# Their finishes are colours given to the bodies (`finish`).
# ------------------------------------------------------------------------------------------------
AL6082 = "EN AW-6082 T6"      # housing, bulkhead, cover (black anodized)
AL7075 = "EN AW-7075 T6"      # seal carrier, encoder carrier, encoder hub (clear anodized); output
                              # flange (hard anodized: the seal runs on it)
STEEL_QT = "42CrMo4 +QT"      # input shaft
STAINLESS = "1.4301"          # output tube
material(HERE, AL6082, 2700, like="Aluminium")
material(HERE, AL7075, 2810, like="Aluminium")
material(HERE, STEEL_QT, 7850, like="Steel")
material(HERE, STAINLESS, 8000, like="Stainless steel")
BLACK_ANODIZED, HARD_ANODIZED, PINK_ANODIZED = (38, 38, 42), (74, 70, 62), (214, 47, 100)


def finish(part, body, colour):
    """The body's finish, as its colour over its material's (an anodized coat)."""
    part.op("Appearance", body + "_finish", of=[topo(body)], colour=list(colour))


# ------------------------------------------------------------------------------------------------
# Turned parts: a closed half profile on ZX (u = z, v = radius), turned about Z, dimensioned as a
# turner and an inspector read it: every axial position from the part's datum face (the face it is
# located by), or — where a feature belongs to another face — from that one (a ring's groove from
# the bearing's shoulder, its width from its flank); every diameter once, with its fit where it
# fits something. The sketch's own origin holds nothing: the datum face is pinned by a construction
# line, not a dimension.
# ------------------------------------------------------------------------------------------------
def turned(part, id, prof, datum_z, chain=None, tol=None, show_in=None):
    """`prof` [(z, r)], dimensioned from the face z = `datum_z`; `chain` {z: z_ref} dimensions a
    face from another; `tol` {("z", z): tol, ("d", diameter): tol} gives tolerances (a class "H7",
    ±0.05 as 0.05, deviations (0.1, 0)). Lines between corners that share a z or a radius are held
    vertical or horizontal, each z and diameter given once: no freedom left."""
    chain, tol = dict(chain or {}), dict(tol or {})
    s = part.sketch("ZX", id=id, show_in=show_in)
    ax = s.rotation_axis(s.origin, (1, 0))
    s.horizontal(ax)
    pts = [s.point(z, r, f"p{i}") for i, (z, r) in enumerate(prof)]
    n = len(pts)
    same_z, same_r = list(range(n)), list(range(n))

    def root(of, i):
        while of[i] != i:
            i = of[i]
        return i

    for i in range(n):
        j = (i + 1) % n
        line = s.line(pts[i], pts[j])
        (z0, r0), (z1, r1) = prof[i], prof[j]
        if abs(z0 - z1) < 1e-9:
            s.vertical(line)
            same_z[root(same_z, j)] = root(same_z, i)
        elif abs(r0 - r1) < 1e-9:
            s.horizontal(line)
            same_r[root(same_r, j)] = root(same_r, i)
    # A face's point, by its z: (the first of its group).
    at_z = {}
    for i, (z, _) in enumerate(prof):
        at_z.setdefault(round(z, 6), pts[root(same_z, i)])
    key = lambda z: round(z, 6)
    assert key(datum_z) in at_z, (id, "datum face", datum_z)
    # The datum face pinned where it is, by a fixed construction line through it.
    a, b = s.point(datum_z, -1.0, "datum_a"), s.point(datum_z, 1.0, "datum_b")
    s.fix(a, b)
    s.point_on(at_z[key(datum_z)], s.line(a, b, "datum_face", construction=True))
    for i, ((z, r), q) in enumerate(zip(prof, pts)):
        if root(same_z, i) == i:
            first = at_z[key(z)]
            if q != first:
                # (Another face at a z given already: level with it.)
                s.vertical(first, q)
            elif key(z) != key(datum_z):
                ref = chain.get(key(z), datum_z)
                p_ref = at_z[key(ref)]
                how = {"tol": tol[("z", key(z))]} if ("z", key(z)) in tol else {}
                if z > ref:
                    s.distance_u(p_ref, q, z - ref, **how)
                else:
                    s.distance_u(q, p_ref, ref - z, **how)
        if root(same_r, i) == i:
            if abs(r) < 1e-9:
                s.point_on(q, ax)
            else:
                d = round(2 * r, 3)
                # (A fit is of one seat: ("d", Ø, z) names the face of that diameter that has a
                # corner at z; ("d", Ø) every face of it.)
                zs = {key(prof[k][0]) for k in range(n) if root(same_r, k) == i}
                said = [v for k, v in tol.items() if k[0] == "d" and abs(k[1] - d) < 1e-6
                        and (len(k) == 2 or key(k[2]) in zs)]
                how = {"tol": said[0]} if said else {}
                s.diameter_about(q, ax, 2 * r, **how)
    return s


def edge_breaks(prof, sharp=()):
    """The corners of a (z, r) profile, each with what it gets: an outside corner a chamfer to
    deburr it (0.5 x 45°, 0.3 where a side next to it is short), an inside corner the fillet the
    tool leaves (R0.2: under the edges of the bearings, seals and rings that sit in it, and under
    the 0.3 chamfer of what fits into it). Corners with a side under 0.8 get nothing, and so do
    those `sharp` names (z, r): a spiral ring's groove, a seat for what has a sharp corner."""
    n = len(prof)
    area = sum(prof[i][0] * prof[(i + 1) % n][1] - prof[(i + 1) % n][0] * prof[i][1] for i in range(n))
    breaks = []
    for i in range(n):
        (z0, r0), (z1, r1), (z2, r2) = prof[i - 1], prof[i], prof[(i + 1) % n]
        cross = (z1 - z0) * (r2 - r1) - (r1 - r0) * (z2 - z1)
        side = min(math.hypot(z1 - z0, r1 - r0), math.hypot(z2 - z1, r2 - r1))
        if abs(cross) < 1e-9 or side < 0.8 or r1 < 1e-6:
            continue
        if any(abs(z1 - z) < 1e-6 and abs(r1 - r) < 1e-6 for z, r in sharp):
            continue
        outside = (cross > 0) == (area > 0)
        if outside:
            breaks.append(("chamfer", 0.5 if side >= 3 else 0.3, (z1, r1)))
        else:
            breaks.append(("fillet", 0.2, (z1, r1)))
    return breaks


def thinnest(prof):
    """The thinnest wall of a (z, r) profile: the least distance between two of its sides that do
    not meet, and where (a wall turned thinner than about 2 bends or breaks off in the making)."""
    def gap(p, a, b):
        (px, py), (ax, ay), (bx, by) = p, a, b
        dx, dy = bx - ax, by - ay
        t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / max(dx * dx + dy * dy, 1e-12)))
        return math.hypot(px - ax - t * dx, py - ay - t * dy)
    n, best = len(prof), (math.inf, None)
    area = sum(prof[i][0] * prof[(i + 1) % n][1] - prof[(i + 1) % n][0] * prof[i][1] for i in range(n))

    def out(i):
        # The side's outward normal (the profile turned whichever way).
        (z0, r0), (z1, r1) = prof[i], prof[(i + 1) % n]
        dz, dr = z1 - z0, r1 - r0
        length = math.hypot(dz, dr) or 1.0
        return (dr / length, -dz / length) if area > 0 else (-dr / length, dz / length)

    for i in range(n):
        for j in range(i + 2, n):
            if i == 0 and j == n - 1:
                continue
            # (A wall is between sides that face away from each other: not a step's.)
            (ni, mi), (nj, mj) = out(i), out(j)
            if ni * nj + mi * mj > -0.5:
                continue
            a, b, c, d = prof[i], prof[(i + 1) % n], prof[j], prof[(j + 1) % n]
            w = min(gap(a, c, d), gap(b, c, d), gap(c, a, b), gap(d, a, b))
            # (Across the material, along the normal: not two faces in one plane.)
            mid = lambda p, q: ((p[0] + q[0]) / 2, (p[1] + q[1]) / 2)
            (pz, pr), (qz, qr) = mid(a, b), mid(c, d)
            along = (qz - pz) * ni + (qr - pr) * mi
            if along > -0.5 * math.hypot(qz - pz, qr - pr):
                # (Not two faces in one plane, nor the two sides of a groove, which face each other
                # across air: the other side is behind this one, inside the material.)
                continue
            if w < best[0]:
                best = (w, (a, b, c, d))
    return best


def revolve(part, id, prof, datum_z, chain=None, tol=None, combine="NewBody", breaks=True, sharp=()):
    """Turns `prof` (dimensioned as `turned` says) and breaks its edges (`edge_breaks`); says so if
    a wall of it is thinner than 2."""
    wall, where = thinnest(prof)
    if breaks and wall < 2.0:
        print(f"thin wall: {part.file} {id}: {wall:.2f} mm between {where[:2]} and {where[2:]}")
    sketch = turned(part, id + "_profile", prof, datum_z, chain, tol, show_in="secA")
    part.revolve(sketch, about=axis("Z"), combine=combine, id=id)
    if not breaks:
        return
    rep = part.build(at(part.file))
    groups = {}
    for kind, size, (z, r) in edge_breaks(prof, sharp):
        found = rep.edges(where=lambda e: not e["straight"] and abs(e["middle"][2] - z) < 1e-4
                          and abs(math.hypot(e["middle"][0], e["middle"][1]) - r) < 1e-4)
        groups.setdefault((kind, size), []).extend(found)
    for (kind, size), edges in sorted(groups.items()):
        if not edges:
            continue
        name = f"{id}_{kind}{str(size).replace('.', '_')}"
        if kind == "chamfer":
            part.chamfer(edges, size, id=name, tangent=False)
        else:
            part.fillet(edges, size, id=name, tangent=False)




_planes = {}


def plane_at(part, z, id):
    """The datum plane z = const of a part, made once."""
    key = (part.file, round(z, 6))
    if key not in _planes:
        part.plane("Z", z, id=id + "_plane")
        # (A plane to sketch holes on, at a face: its offset is no number of the drawing's.)
        part.on_sheet(id + "_plane", on_drawing=False)
        _planes[key] = id + "_plane"
    return datum(_planes[key])


def place_on_circle(s, r, phases, name):
    """Dots on the pitch circle Ø2r about the part's axis (the sketch's origin), at `phases`
    degrees from x (one, or a list): dimensioned by the circle's diameter and each one's angle,
    as a drawing gives a bolt circle."""
    phases = [phases] if isinstance(phases, (int, float)) else list(phases)
    pcd = s.circle(s.origin, r, name + "_pcd", construction=True)
    s.diameter(pcd, 2 * r)
    dots = []
    for k, phase in enumerate(phases):
        a = math.radians(phase)
        d = s.dot(r * math.cos(a), r * math.sin(a), f"{name}{k}")
        s.point_on(d, pcd)
        turn = phase % 360.0
        if min(turn, abs(turn - 180.0), 360.0 - turn) < 1e-9:
            s.horizontal(s.origin, d)
        else:
            # (Counter-clockwise from +x up to 180°; past it, from -x: the angle between two lines
            # is read up to 180° only.)
            back = turn > 180.0
            ref = s.point(-r if back else r, 0.0, f"{name}{k}_x")
            s.fix(ref)
            s.angle(s.line(s.origin, ref, f"{name}{k}_xline", construction=True),
                    s.line(s.origin, d, f"{name}{k}_spoke", construction=True), turn - 180.0 if back else turn)
        dots.append(d)
    return dots


def bolt_circle(part, id, z, r, dia, count, phase=0.0, depth=None, kind=None, size=None,
                thread_depth=None, cb=None, tol=None, angles=None):
    """`count` holes Ø`dia` on the pitch circle Ø2r about Z, from the plane z = const into the part
    (one hole and a circular pattern; or one hole at each of `angles`). kind "Tapped" (size,
    thread_depth) or "Counterbore" (cb = (Ø, depth)); tol the bore's (a dowel hole's "H7")."""
    s = part.sketch(plane_at(part, z, id), id=id + "_place", show_in="end")
    place_on_circle(s, r, angles if angles else phase, "h")
    how = {}
    if kind == "Tapped":
        how = dict(kind="Tapped", size=size, thread_depth=thread_depth)
    elif kind == "Counterbore":
        how = dict(kind="Counterbore", head=cb[0], head_depth=cb[1])
    if depth is not None:
        how["depth"] = depth
    if tol is not None:
        how["tol"] = tol
    part.hole(s, dia, id=id, **how)
    rep = part.build(at(part.file))
    faces = rep.faces(where=lambda f: f["name"].startswith(id + "/") and not f["flat"])
    if count > 1:
        part.feature_pattern(faces, count, about=axis("Z"), id=id + "_pattern")
    return rep


def check_z(part, id, z_lo, z_hi):
    """Fails unless every face a hole step `id` made lies within z_lo .. z_hi (a cut from a datum
    plane goes the way the kernel picks: see the first actuator's README)."""
    rep = part.build(at(part.file))
    zs = []
    rep.faces(where=lambda f: f["name"].startswith(id + "/") and zs.append(f["middle"][2]))
    assert zs and min(zs) >= z_lo - 1.5 and max(zs) <= z_hi + 1.5, (id, min(zs), max(zs))   # (drill tips)


def radial(part, id, x, z, dia, depth, count, **how):
    """`count` radial holes Ø`dia` at z, from a plane in air at x = const into the part."""
    part.plane("X", x, id=id + "_plane")
    part.on_sheet(id + "_plane", on_drawing=False)
    s = part.sketch(datum(id + "_plane"), id=id + "_place")
    d = s.dot(0, z, "h")         # on the plane x = const: (u, v) = (y, z)
    s.fix(d)
    part.hole(s, dia, id=id, depth=depth, **how)
    rep = part.build(at(part.file))
    faces = rep.faces(where=lambda f: f["name"].startswith(id + "/") and not f["flat"])
    part.feature_pattern(faces, count, about=axis("Z"), id=id + "_pattern")


def sheet(part, scale, sec_at, end_at, end="Top", notes=(), fmt="A3", turn=0.0, caption_at=None):
    """The part's manufacturing drawing: its section through the axis (the profile's plane, where
    its dimensions stand true) and the view along its axis (the holes' circles), ISO 2768-mK for
    what has no tolerance of its own."""
    part.op("Section", id="A", along="Plane", plane=axis("Y"))
    part.drawing(views=[section_view("secA", "A", sec_at, turn=turn, caption_at=caption_at), view("end", end, end_at)],
                 scale=scale, format=fmt,
                 id="drawing", general_tolerance="ISO 2768-mK", notes=list(notes))


# ------------------------------------------------------------------------------------------------
# Housing (EN AW-6082 T6, black anodized). Datum: its front face (z 0), which the gear unit sits on.
# The gear unit's Ø110 h7 in a Ø110 H7 pilot, 12 x M4 from the front through its outer ring; the
# stator pressed into Ø69 U6 (TQ's fit for its js8) against the shoulder 6 behind the datum, a Ø68
# recess in front for its winding heads (which also clears the flexspline: Harmonic Drive asks
# Ø66 x 1.5 free behind the rear face); a Ø80 H7 recess at the back for the bulkhead, its stop 28.5
# from the datum. Ø113 behind the pilot: 2 round the pockets for the unit's own M3 heads; Ø88 over
# the recess: 4 round it. The arm's static link bolts on the seal carrier in front, not here.
# ------------------------------------------------------------------------------------------------
housing = Part(material=AL6082, title="HOUSING", file="housing.wpc")
revolve(housing, "housing", [(6, 55), (6, 59), (0, 59), (0, 56.5), (-14, 56.5), (-14, 39), (-22, 39), (-22, 44),
                             (-33, 44), (-33, 40), (-28.5, 40), (-28.5, 34.5), (ZS, 34.5), (ZS, R_HEADS),
                             (0, R_HEADS), (0, 55)], 0,
        tol={("d", 110.0): "H7", ("d", 69.0): "U6", ("d", 80.0): "H7", ("z", ZS): 0.05, ("z", -28.5): 0.05,
             ("z", 6.0): (0.1, 0.0)},
        sharp=[(ZS, 34.5)])
finish(housing, "housing", BLACK_ANODIZED)
bolt_circle(housing, "hd_taps", 0, HD_O / 2, 3.3, 12, depth=13, kind="Tapped", size="M4", thread_depth=11)
check_z(housing, "hd_taps", -13, 0)
bolt_circle(housing, "bolt_pockets", 0, HD_O / 2, 7, 4, phase=15, depth=3.5)     # the unit's own M3 heads
check_z(housing, "bolt_pockets", -3.5, 0)
bolt_circle(housing, "bulk_taps", -28.5, 36.5, 2.05, 1, angles=BULK_ANGLES, depth=8, kind="Tapped", size="M2.5",
            thread_depth=6.5)
check_z(housing, "bulk_taps", -28.5, -20.5)
sheet(housing, (1, 1), (120, 170), (300, 180))

# ------------------------------------------------------------------------------------------------
# Seal carrier (EN AW-7075 T6, clear anodized). Datum: its back face (z 20), on the gear unit's
# outer ring. Clamped there by the unit's 12 M4 screws (with flange sealant, as Harmonic Drive asks
# of mating faces; their heads counterbored); holds the 84 x 94 x 5 seal Harmonic Drive specifies
# in Ø94 H8 (DIN 3760), pressed in from behind against a lip, its lip running on the output
# flange's Ø84; and is what the arm's static link bolts to: 8 x M5 through its 8 thick rim on PCD
# 117, 2 dowel holes Ø4 H7, its Ø124 h7 to centre on, its front face 12 ±0.05 from the datum.
# ------------------------------------------------------------------------------------------------
carrier = Part(material=AL7075, title="SEAL CARRIER", file="seal_carrier.wpc")
revolve(carrier, "carrier", [(HD_E1, 47), (HD_E1, 55.5), (24, 55.5), (24, 62), (STATIC_FACE, 62), (STATIC_FACE, 44),
                             (27.5, 44), (27.5, 47)], HD_E1,
        tol={("d", 94.0): "H8", ("d", 124.0): "h7", ("z", STATIC_FACE): 0.05, ("z", 27.5): (0.1, 0.0)},
        sharp=[(27.5, 47)])
finish(carrier, "carrier", (200, 203, 208))
bolt_circle(carrier, "hd_holes", STATIC_FACE, HD_O / 2, 4.5, 12, depth=12, kind="Counterbore", cb=(8, 4))
check_z(carrier, "hd_holes", HD_E1, STATIC_FACE)
bolt_circle(carrier, "link_taps", STATIC_FACE, 58.5, 4.2, 8, phase=15, depth=8, kind="Tapped", size="M5", thread_depth=8)
carrier.on_sheet("link_taps/callout", show_in="end", at=(70, -55))
check_z(carrier, "link_taps", 24, STATIC_FACE)
bolt_circle(carrier, "link_dowels", STATIC_FACE, 58.5, 4, 2, phase=37.5, depth=8, tol="H7")
check_z(carrier, "link_dowels", 24, STATIC_FACE)
sheet(carrier, (1, 1), (110, 170), (290, 180))

# ------------------------------------------------------------------------------------------------
# Input shaft (42CrMo4 +QT). Datum: the 61808's shoulder (z -30), the end of the Ø42, by which the
# shaft is located. From it the wave generator's flange face, 45.25 ±0.03 (what places the wave
# generator in the flexspline), the rotor's shoulder 24.4 ±0.1, the 61804's shoulder; each spiral
# ring's groove from its bearing's face (7 +0.1, the bearing's width) and its width from its flank.
# Fits: the bearings' seats Ø40 k5 and Ø20 k5 (their inner rings turn under the load), the rotor's
# Ø42 f7 (glued in its Ø42 H8: Loctite 638's gap), the wave generator's Ø24 h6 (its bore is H7), the
# glued encoder carrier's Ø40 k5 (its bore F8). Bore Ø15 for the output tube from the front, Ø32
# from the back; a Ø24 neck behind the flange leaves room for the M3 heads and an L-key.
# ------------------------------------------------------------------------------------------------
shaft = Part(material=STEEL_QT, title="INPUT SHAFT", file="input_shaft.wpc")
revolve(shaft, "shaft", [(SHAFT_FRONT, 7.5), (SHAFT_FRONT, 10), (31.3, 10), (31.3, G20[0] / 2), (30, G20[0] / 2),
                         (30, 10), (23, 10), (23, 12), (HD_WG[0], 12), (HD_WG[0], 18), (11.25, 18), (11.25, 12),
                         (1, 12), (1, 18), (-4.8, 18), (-4.8, 22), (ROTOR_FRONT, 22), (ROTOR_FRONT, 21), (-30, 21),
                         (-30, 20), (-37, 20), (-37, G40[0] / 2), (-37 - G40[1], G40[0] / 2), (-37 - G40[1], 20),
                         (SHAFT_END, 20), (SHAFT_END, 16), (-2, 16), (-2, 7.5)], -30,
        chain={30.0: 23.0, 31.3: 30.0, -37 - G40[1]: -37.0, 11.25: HD_WG[0], SHAFT_FRONT: 31.3},
        tol={("z", HD_WG[0]): 0.03, ("z", ROTOR_FRONT): 0.1, ("z", 30.0): (0.1, 0.0), ("z", 31.3): "H13",
             ("z", -37.0): (0.1, 0.0), ("z", -37 - G40[1]): "H13",
             ("d", 40.0, -30.0): "k5", ("d", 40.0, SHAFT_END): "k5", ("d", 20.0, 23.0): "k5", ("d", 42.0): "f7",
             ("d", 24.0, HD_WG[0]): "h6",
             ("d", G20[0]): "h11", ("d", G40[0]): "h12"},
        sharp=[(31.3, 10), (31.3, G20[0] / 2), (30, G20[0] / 2), (30, 10),
               (-37, 20), (-37, G40[0] / 2), (-37 - G40[1], G40[0] / 2), (-37 - G40[1], 20)])
bolt_circle(shaft, "wg_holes", HD_WG[0], 15, 3.4, 4, depth=4)
check_z(shaft, "wg_holes", 11.25, HD_WG[0])
sheet(shaft, (2, 1), (130, 180), (330, 180), turn=90.0)

# ------------------------------------------------------------------------------------------------
# Output flange (EN AW-7075 T6, hard anodized). Datum: its back face (z 22), on the circular
# spline's face, held by 12 x M4 x 12 into its threads (the gear unit's O-ring seals the joint).
# The seal's lip runs on its Ø84 h11 (DIN 3760; ground, Ra 0.4: at most 0.3 m/s at 69 rpm); the
# 61804's outer ring floats in Ø32 H7; the next link centres on its Ø66 h7 and bolts to 8 x M5 on
# PCD 52, on a face 18 ±0.05 from the datum (8 in front of the static link's); the output tube is
# glued (Loctite 638) in its Ø13 H8 against a lip. A ring round an open pocket, for the weight; a
# recess on its back clears what the gear unit has there.
# ------------------------------------------------------------------------------------------------
out = Part(material=AL7075, title="OUTPUT FLANGE", file="output_flange.wpc")
revolve(out, "flange", [(23.7, 16), (23.7, 33.3), (HD_D, 33.3), (HD_D, 42), (29, 42), (29, 33), (OUT_FACE, 33),
                        (OUT_FACE, 21.5), (TUBE_FRONT + 1, 21.5), (TUBE_FRONT + 1, 4.5), (TUBE_FRONT, 4.5),
                        (TUBE_FRONT, 6.5), (WEB_BACK, 6.5), (WEB_BACK, 14), (30.5, 14), (30.5, 16)], HD_D,
        tol={("d", 84.0): "h11", ("d", 32.0): "H7", ("d", 66.0): "h7", ("d", 13.0): "H8", ("z", OUT_FACE): 0.05},
        sharp=[])
finish(out, "flange", HARD_ANODIZED)
bolt_circle(out, "cs_holes", 29, HD_T / 2, 4.5, 12, depth=7)
check_z(out, "cs_holes", HD_D, 29)
bolt_circle(out, "user_taps", OUT_FACE, 26, 4.2, 8, phase=22.5, depth=7.5, kind="Tapped", size="M5", thread_depth=6)
check_z(out, "user_taps", OUT_FACE - 7.5, OUT_FACE)
sheet(out, (2, 1), (115, 170), (300, 170), caption_at=(-110, 0))

# Output tube (1.4301). Datum: its front end (against the output flange's lip). It carries the
# output encoder ring's hub to the back (Ø9 free for cables): in from behind with the hub on its
# end before the Circulo goes on, its front end glued into the output flange as the flange goes on.
# Ø13 f7 and Ø12 f7 for the glue (Ø13 H8, Ø12 H8); the hub's shoulder 0.1 either way, which places
# the inner ring against the board.
tube = Part(material=STAINLESS, title="OUTPUT TUBE", file="output_tube.wpc")
revolve(tube, "tube", [(HUB[1], 4.5), (HUB[1], 6), (HUB[0], 6), (HUB[0], 6.5), (TUBE_FRONT, 6.5), (TUBE_FRONT, 4.5)],
        TUBE_FRONT, tol={("d", 13.0): "f7", ("d", 12.0): "f7", ("z", HUB[0]): 0.1})
sheet(tube, (2, 1), (130, 190), (320, 190), turn=90.0)

# Encoder hub (EN AW-7075, clear anodized). Datum: its front face, on the tube's shoulder. The inner
# (output) ring glued on Ø20 f7 (its bore H7) against the shoulder 1 ±0.05 behind the datum; the
# hub glued on the tube in Ø12 H8.
hub = Part(material=AL7075, title="ENCODER HUB", file="encoder_hub.wpc")
revolve(hub, "hub", [(HUB[1], 6), (HUB[1], 10), (RING_IN[1], 10), (RING_IN[1], 12), (HUB[0], 12), (HUB[0], 6)], HUB[0],
        tol={("d", 20.0): "f7", ("d", 12.0): "H8", ("z", RING_IN[1]): 0.05})
finish(hub, "hub", (200, 203, 208))
sheet(hub, (5, 1), (120, 170), (300, 180))

# Encoder carrier (EN AW-7075, clear anodized). Datum: its inner shoulder, against the shaft's end.
# Glued (Loctite 638) on the shaft's Ø40 k5 in Ø40 F8, a 0.6 notch clear of the DNS-40 (the bearing
# is held by the shaft and the ring, never through the glue); the Circulo's outer (motor) ring
# glued in a Ø48 H8 pocket at its back, its floor 0.66 behind the datum.
enc = Part(material=AL7075, title="ENCODER CARRIER", file="encoder_carrier.wpc")
revolve(enc, "carrier", [(CARRIER_FRONT, 20), (CARRIER_FRONT, 22.5), (-40.6, 22.5), (-40.6, 26),
                         (RING_OUT[0], 26), (RING_OUT[0], 24), (RING_OUT[1], 24), (RING_OUT[1], 17),
                         (SHAFT_END, 17), (SHAFT_END, 20)], SHAFT_END,
        tol={("d", 40.0): "F8", ("d", 48.0): "H8", ("z", RING_OUT[1]): 0.05})
finish(enc, "carrier", (200, 203, 208))
sheet(enc, (2, 1), (120, 170), (300, 180))

# ------------------------------------------------------------------------------------------------
# Rear bulkhead (EN AW-6082 T6, black anodized). Datum: its front face (z -28.5), against the
# housing's stop. Its spigot Ø80 f7 in the housing's recess (O-ring 75 x 2); the 61808 in Ø52 J7
# against a lip 1.5 ±0.05 behind the datum, a DNH-52 behind it (its groove 7 +0.1 from the lip,
# the bearing's width); the Circulo 7 on its rear face, 17.5 ±0.05 from the datum (its thermal
# interface and functional earth, as Synapticon asks; what places the encoder rings against the
# board), held by 3 x M3 x 16 from the front, counterbored (screwed on before the bulkhead goes in);
# 4 x M2.5 x 20 into the housing, counterbored in the rear face where the heatsink leaves a key
# room; Ø81 h9 for the cover's skirt (its O-ring 75 x 2 in a groove here), 3 radial M3 for it.
# ------------------------------------------------------------------------------------------------
bulk = Part(material=AL6082, title="REAR BULKHEAD", file="bulkhead.wpc")
revolve(bulk, "bulkhead", [(-28.5, 23), (-28.5, 40), (-29.4, 40), (-29.4, 38.4), (-32.1, 38.4), (-32.1, 40),
                           (-33.2, 40), (-33.2, BULK_R), (-35.2, BULK_R), (-35.2, 38.9), (-37.9, 38.9), (-37.9, BULK_R),
                           (ZM, BULK_R), (ZM, 26.5), (-37 - G52[1], 26.5),
                           (-37 - G52[1], G52[0] / 2), (-37, G52[0] / 2), (-37, 26), (-30, 26), (-30, 23)], -28.5,
        chain={-37.0: -30.0, -37 - G52[1]: -37.0},
        tol={("d", 52.0): "J7", ("d", 80.0): "f7", ("d", 81.0): "h9", ("d", G52[0]): "H12",
             ("z", -30.0): 0.05, ("z", -37.0): (0.1, 0.0), ("z", -37 - G52[1]): "H13", ("z", ZM): 0.05},
        sharp=[(-37 - G52[1], 26.5), (-37 - G52[1], G52[0] / 2), (-37, G52[0] / 2), (-37, 26)])
finish(bulk, "bulkhead", BLACK_ANODIZED)
bolt_circle(bulk, "housing_holes", ZM, 36.5, 2.7, 1, angles=BULK_ANGLES, kind="Counterbore", cb=(4.5, 2.6))
check_z(bulk, "housing_holes", ZM, -28.5)
# (Sketched 1 in front of the front face, in air: from the face itself the cut can go either way.)
s = bulk.sketch(plane_at(bulk, -27.5, "circulo"), id="circulo_holes_place", show_in="end")
place_on_circle(s, 33.85, C7_HOLES, "h")
bulk.hole(s, 3.4, id="circulo_holes", kind="Counterbore", head=6.5, head_depth=6.5, depth=-ZM - 27.5 + 1)
check_z(bulk, "circulo_holes", ZM, -28.5)
# Phase and sensor wires from the stator's PCB to the Circulo: three passages Ø3 on R31.4.
bolt_circle(bulk, "wire_passages", -28.5, 31.4, 3.0, 1, angles=(150, 180, 225))
check_z(bulk, "wire_passages", ZM, -28.5)
radial(bulk, "cover_taps", BULK_R + 0.5, COVER_SCREW_Z, 2.5, 6, 3, kind="Tapped", size="M3", thread_depth=5)
sheet(bulk, (2, 1), (110, 160), (300, 170))

# Rear cover (EN AW-6082 T6, black anodized, 2 thick). Datum: its front face, on the housing. Its
# skirt Ø81 H9 over the bulkhead (sealed by the O-ring on the bulkhead), 3 radial M3; room for the
# Circulo's connectors and their cables, the hollow's exit in the middle.
cover = Part(material=AL6082, title="REAR COVER", file="rear_cover.wpc")
revolve(cover, "cover", [(-33, BULK_R), (-33, COVER_R), (COVER_END - 2.5, COVER_R), (COVER_END - 2.5, 8),
                         (COVER_END, 8), (COVER_END, BULK_R)], -33, tol={("d", 81.0): "H9"})
finish(cover, "cover", BLACK_ANODIZED)
radial(cover, "cover_holes", COVER_R + 0.5, COVER_SCREW_Z, 3.4, 4, 3)
# The cover's screws stand on frames at its holes, z out of the cover (a screw's seat: under its
# head, z into it).
for k in range(3):
    a = math.radians(120 * k)
    h = math.radians(90) / 2
    qy = [0.0, math.sin(h), 0.0, math.cos(h)]
    qz = [0.0, 0.0, math.sin(a / 2), math.cos(a / 2)]
    q = [qz[3] * qy[0] + qz[0] * qy[3] + qz[1] * qy[2] - qz[2] * qy[1],
         qz[3] * qy[1] - qz[0] * qy[2] + qz[1] * qy[3] + qz[2] * qy[0],
         qz[3] * qy[2] + qz[0] * qy[1] - qz[1] * qy[0] + qz[2] * qy[3],
         qz[3] * qy[3] - qz[0] * qy[0] - qz[1] * qy[1] - qz[2] * qy[2]]
    cover.op("AddFrame", f"screw_seat{k}", mode="AtPose",
             pose={"rotation": q, "translation": [COVER_R * math.cos(a), COVER_R * math.sin(a), COVER_SCREW_Z]})
for k in range(3):
    cover.on_sheet(f"screw_seat{k}", on_drawing=False)   # (frames for the screws, not the drawing's)
sheet(cover, (2, 1), (110, 165), (300, 170))

# ------------------------------------------------------------------------------------------------
# The makers' STEP files, each read by parts of its own that give its bodies their materials and,
# for what turns, bring it into the actuator's frame (a Transform step), so that it is held by its
# origin on what turns it.
# ------------------------------------------------------------------------------------------------
def step_part(title, file, path, made_of, looks=(), moves=()):
    """A part reading the STEP file `path`: its bodies given `looks` [(bodies, material)], each
    moved by `moves` [(body, how)] (a Transform step's arguments)."""
    part = Part(material=made_of, title=title, file=file)
    part.op("ImportStep", "step", path=path)
    for k, (bodies, name) in enumerate(looks):
        part.op("Appearance", f"material{k + 1}", of=[topo(b) for b in bodies], material=name)
    for k, (body, how) in enumerate(moves):
        part.op("Transform", f"place{k + 1}", body=topo(body), **how)
    return part


# Harmonic Drive's model is solid where the unit is not (the CADENAS model fills it): its outer unit
# (body 4) gets the density that makes the whole the catalogue's 0.91 kg; the wave generator (body
# 1), the flexspline's rim (body 3) and the cover disc (body 2) are steel. Its axis X, turned onto Z.
HD_SOLID = "SHD-25 unit (as modelled, solid)"
material(HERE, HD_SOLID, round((0.91e9 - 7850 * (16484.6 + 2724.9 + 12291.0)) / 119800.0), like="Steel")
HD_POSE = dict(at=(0, 0, 0), euler=(0, -90, 0))
hd_unit = step_part("HARMONIC DRIVE SHD-25-50-2SH", "shd25_50_2sh.wpc", HD_STEP, "Steel",
                    looks=[(["step/body4"], HD_SOLID)])
hd_wg = step_part("SHD-25 WAVE GENERATOR (OF THE UNIT)", "shd25_wave_generator.wpc", HD_STEP, "Steel",
                  moves=[("step", dict(motion="Rotate", axis=axis("Y"), angle=-90.0))])
HD_UNIT_BODIES = ["step/body2", "step/body3", "step/body4"]

# TQ's: the stator (body 15) with its PCB (body 21) and the parts on it, the rotor (body 43). Masses
# from TQ's kit: stator 183 g, rotor 37 g. Its axis X, turned onto Z, A side forward.
ILM_ROTOR = "step/body43"
ILM_BODIES = ["step"] + [f"step/body{k}" for k in range(2, 61)]
material(HERE, "ILM-E70x10 stator", round(0.183e9 / 34900.5), (168, 104, 58), metallic=0.6, roughness=0.4)
material(HERE, "ILM-E70x10 rotor", round(0.037e9 / 5664.4), (96, 98, 106), metallic=0.8, roughness=0.35)
material(HERE, "FR4", 1850, (30, 96, 52), roughness=0.55)
ILM_POSE = dict(at=(0, 0, ILM_Z), euler=(0, 90, 0))
ilm_stator = step_part("TQ ILM-E70x10 STATOR", "ilm_e70x10_stator.wpc", ILM_STEP, "ILM-E70x10 stator",
                       looks=[(["step/body21"], "FR4")])
ilm_rotor = step_part("TQ ILM-E70x10 ROTOR", "ilm_e70x10_rotor.wpc", ILM_STEP, "ILM-E70x10 rotor",
                      moves=[(ILM_ROTOR, dict(motion="Rotate", axis=axis("Y"), angle=90.0)),
                             (ILM_ROTOR, dict(motion="Move", by=[0.0, 0.0, ILM_Z]))])

# Synapticon's: the heatsink (1), the M2 screws, the three boards (16, 26, 53), the parts on them,
# the inner ring (19) and the outer ring (33). The boards are heavy-copper FR4 in black solder mask,
# the parts given the density that makes the drive Synapticon's 92 g; the rings Synapticon's 13.3 g
# and 19.6 g. The heatsink anodized pink-red, as Synapticon's photos show it. Its axis Y onto Z.
C7_BODY = {"heatsink": "step", "ring_in": "step/body19", "ring_out": "step/body33"}
C7_SCREWS = [f"step/body{k}" for k in (2, 3, 4, 5, 6, 17, 18)]
C7_BOARDS = [f"step/body{k}" for k in (16, 26, 53)]
C7_DRIVE = [n for n in ["step"] + [f"step/body{k}" for k in range(2, 60)] if n not in (C7_BODY["ring_in"], C7_BODY["ring_out"])]
C7_PARTS = [n for n in C7_DRIVE if n not in [C7_BODY["heatsink"]] + C7_SCREWS + C7_BOARDS]
material(HERE, "FR4, heavy copper", 2500, (24, 22, 26), roughness=0.55)
material(HERE, "Electronic parts (Circulo 7)", round((92.0e3 - 2.7 * 15998.6 - 2.5 * 9644.7 - 7.85 * 235.3) / 2992.5 * 1e3),
         (34, 34, 38), metallic=0.1, roughness=0.5)
material(HERE, "C7 ring, inner", round(13.339e6 / 1853.0), (30, 30, 34), metallic=0.5, roughness=0.4)
material(HERE, "C7 ring, outer", round(19.621e6 / 2910.0), (30, 30, 34), metallic=0.5, roughness=0.4)
C7_POSE = dict(at=(0, 0, ZM - 21.25), euler=(-90, 0, 0))
c7_drive = step_part("SYNAPTICON SOMANET CIRCULO 7", "circulo7.wpc", C7_STEP, AL6082,
                     looks=[(C7_SCREWS, "Steel"), (C7_BOARDS, "FR4, heavy copper"),
                            (C7_PARTS, "Electronic parts (Circulo 7)")])
finish(c7_drive, C7_BODY["heatsink"], PINK_ANODIZED)
C7_MOVES = lambda body: [(body, dict(motion="Rotate", axis=axis("X"), angle=-90.0)),
                         (body, dict(motion="Move", by=[0.0, 0.0, ZM - 21.25]))]
c7_inner = step_part("CIRCULO 7 INNER RING (OUTPUT)", "circulo7_ring_inner.wpc", C7_STEP, "C7 ring, inner",
                     moves=C7_MOVES(C7_BODY["ring_in"]))
c7_outer = step_part("CIRCULO 7 OUTER RING (MOTOR)", "circulo7_ring_outer.wpc", C7_STEP, "C7 ring, outer",
                     moves=C7_MOVES(C7_BODY["ring_out"]))

# ------------------------------------------------------------------------------------------------
# Assembling. Every made part is modelled where it sits and held by its origin (fastened) on what
# holds it, or turning about Z (revolute) for what turns; the makers' parts likewise, or where
# their makers put them (fixed, for what stands). Standard parts stand on their seats.
# ------------------------------------------------------------------------------------------------
origin = lambda instance=None: anchor(datum("origin"), "Datum", instance=instance)


def about_z(pose, degrees):
    """A part pattern's step (in the copy's own frame) that turns it `degrees` about the world Z."""
    def mul(a, b):
        (ax, ay, az, aw), (bx, by, bz, bw) = a, b
        return [aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
                aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz]
    def turn(q, v):
        return mul(mul(q, [*v, 0.0]), [-q[0], -q[1], -q[2], q[3]])[:3]
    q, p = pose["rotation"], pose["at"]
    inv = [-q[0], -q[1], -q[2], q[3]]
    h = math.radians(degrees) / 2
    r = [0.0, 0.0, math.sin(h), math.cos(h)]
    moved = turn(r, p)
    return {"rotation": mul(mul(inv, r), q), "translation": turn(inv, [m - a for m, a in zip(moved, p)])}


def std(asm, kind, size, id, onto, z, flip=False, detail=None, length=None, offset=(0.0, 0.0)):
    """A standard part on its seat, on `onto`'s axis (or off it by `offset`) at z."""
    asm.standard_part(kind, size, length, id=id, detail=detail,
                      mates=[mate(origin(onto), seat(), offset=(offset[0], offset[1], z), flip_with=flip)])


def screws(asm, id, size, length, onto, z, back, count, r, phase, angles=None):
    """Screws on a circle: the first at `phase`, the rest a part pattern of it (or one at each of
    `angles`). `back`: its head toward -z."""
    a = math.radians(phase)
    std(asm, "SocketScrew", size, id, onto, z, flip=back, length=length, offset=(r * math.cos(a), r * math.sin(a)))
    if angles:
        for k, b in enumerate(angles, 1):
            b = math.radians(b)
            std(asm, "SocketScrew", size, f"{id}_{k}", onto, z, flip=back, length=length,
                offset=(r * math.cos(b), r * math.sin(b)))
    elif count > 1:
        pose = asm.build(at(asm.file or "actuator.wpc")).placed_part(id)["pose"]
        asm.op("PatternPart", id + "s", of=id, count=count, step=about_z(pose, 360 / count))


# Subassembly: the input shaft — the rotor glued on, the 61808 pressed on against the Ø42's end and
# held by its DNS-40. (The rest that turns with it goes on in the actuator, in its turn.)
shaft_asm = Part(title="INPUT SHAFT ASSEMBLY", file="input_shaft_asm.wpc")
shaft_asm.add_part(shaft, id="input_shaft")
shaft_asm.add_part(ilm_rotor, id="rotor", bodies=[ILM_ROTOR], mates=[mate(origin("input_shaft"), origin())])
std(shaft_asm, "Bearing", "61808", "b_rear", "input_shaft", -37, detail="Full")
std(shaft_asm, "ShaftRing", "40", "ring_rear_inner", "input_shaft", -37, flip=True)     # behind the 61808

# Subassembly: the bulkhead with its two O-rings (the spigot's, the cover's).
bulk_asm = Part(title="REAR BULKHEAD ASSEMBLY", file="bulkhead_asm.wpc")
bulk_asm.add_part(bulk, id="bulkhead")
std(bulk_asm, "ORing", "75x2", "oring_bulkhead", "bulkhead", -32.1 + 0.35)
std(bulk_asm, "ORing", "75x2", "oring_cover", "bulkhead", -37.9 + 0.35)

# Subassembly: the output tube with the encoder hub and the inner encoder ring glued on its end.
tube_asm = Part(title="OUTPUT TUBE ASSEMBLY", file="output_tube_asm.wpc")
tube_asm.add_part(tube, id="output_tube")
tube_asm.add_part(hub, id="encoder_hub", mates=[mate(origin("output_tube"), origin())])
tube_asm.add_part(c7_inner, id="output_ring", bodies=[C7_BODY["ring_in"]], mates=[mate(origin("output_tube"), origin())])

# Subassembly: the housing with the stator pressed in from behind against its shoulder.
housing_asm = Part(title="HOUSING ASSEMBLY", file="housing_asm.wpc")
housing_asm.add_part(housing, id="housing")
housing_asm.add_part(ilm_stator, id="stator", bodies=[b for b in ILM_BODIES if b != ILM_ROTOR], **ILM_POSE)

# Subassembly: the seal carrier with the seal pressed in, its lip toward the gear.
carrier_asm = Part(title="SEAL CARRIER ASSEMBLY", file="seal_carrier_asm.wpc")
carrier_asm.add_part(carrier, id="seal_carrier")
std(carrier_asm, "ShaftSeal", "84x94x5", "seal", "seal_carrier", 27.5, flip=True, detail="Full")

# ------------------------------------------------------------------------------------------------
# The actuator, step by step as it is put together (README "Assembly order").
# ------------------------------------------------------------------------------------------------
asm = Part(title="HARMONIC DRIVE ACTUATOR SHD-25 / ILM-E70 / CIRCULO 7", file="actuator.wpc")
# 1. The rear module, built outside the housing (the Circulo is screwed on from the bulkhead's
# front): the bulkhead assembly; the input shaft assembly in it (its 61808 against the bulkhead's
# lip), the DNH-52 behind the bearing; the encoder carrier with the motor ring glued on; the output
# tube assembly slid into the shaft from behind; the Circulo, then its screws from the bulkhead's
# front; the wave generator, then its screws.
asm.add_part(bulk_asm, id="bulkhead_asm")
asm.add_part(shaft_asm, id="input_shaft_asm",
             mates=[mate(origin("bulkhead_asm"), origin(), "Revolute", angle=(0, 360))])
std(asm, "HousingRing", "52", "ring_rear_outer", "bulkhead_asm", -37, flip=True)   # behind the 61808
asm.add_part(enc, id="encoder_carrier", mates=[mate(origin("input_shaft_asm"), origin())])
asm.add_part(c7_outer, id="motor_ring", bodies=[C7_BODY["ring_out"]], mates=[mate(origin("input_shaft_asm"), origin())])
asm.add_part(tube_asm, id="output_tube_asm", mates=[mate(origin("bulkhead_asm"), origin(), "Revolute")])
asm.add_part(c7_drive, id="circulo", bodies=C7_DRIVE, **C7_POSE)
screws(asm, "circulo_screw", "M3", 16, "bulkhead_asm", -32, False, 3, 33.85, C7_HOLES[0], angles=C7_HOLES[1:])
asm.add_part(hd_wg, id="wave_generator", bodies=["step"], mates=[mate(origin("input_shaft_asm"), origin())])
screws(asm, "wg_screw", "M3", 10, "input_shaft_asm", 11.25, True, 4, 15, 0)
# 2. The module into the housing assembly's recess (the stator pressed in already), the rotor
# through the stator; its screws through the heatsink's gaps.
asm.add_part(housing_asm, id="housing_asm", mates=[mate(origin("bulkhead_asm"), origin())])
screws(asm, "bulk_screw", "M2.5", 20, "bulkhead_asm", ZM + 2.6, True, 4, 36.5, BULK_ANGLES[0], angles=BULK_ANGLES[1:])
# 3. The gear unit into its pilot; 4. the seal carrier on it, the unit's 12 screws through both.
asm.add_part(hd_unit, id="harmonic_drive", bodies=HD_UNIT_BODIES, **HD_POSE)
asm.add_part(carrier_asm, id="seal_carrier_asm", mates=[mate(origin("housing_asm"), origin())])
screws(asm, "hd_screw", "M4", 40, "housing_asm", 28, False, 12, HD_O / 2, 0)
# 5. The 61804 and its DNS-20 on the shaft, the output flange on the circular spline (the tube
# glued into it as it goes on), its 12 screws.
std(asm, "Bearing", "61804", "b_front", "input_shaft_asm", 23, detail="Full")
std(asm, "ShaftRing", "20", "ring_front_inner", "input_shaft_asm", 30)
asm.add_part(out, id="output", mates=[mate(origin("housing_asm"), origin(), "Revolute")])
screws(asm, "cs_screw", "M4", 12, "output", 29, False, 12, HD_T / 2, 0)
# The gear: the output turns 1/51 of the input, the same way; the tube is glued to the output.
asm.op("Mechanism", "reduction", kind={"Gear": {"ratio": 1 / 51}}, a="input_shaft_asm", b="output")
asm.op("Mechanism", "tube_glued", kind={"Gear": {"ratio": 1.0}}, a="output", b="output_tube_asm")
# 6. The rear cover, its 3 screws.
asm.add_part(cover, id="cover", mates=[mate(origin("housing_asm"), origin())])
for k in range(3):
    asm.standard_part("SocketScrew", "M3", 6, id=f"cover_screw{k}",
                      mates=[mate(anchor(datum(f"screw_seat{k}"), "Datum", instance="cover"), seat())])

asm.op("Section", id="A", along="Plane", plane=axis("X"), offset=0.2)
VIEW_Z = (COVER_END - 2.5 + OUT_FACE) / 2          # model z at the middle of the section view
# Balloons on the section: (placed part, a point of it in the cut (y, z)): what stands on the
# left, what turns on the right.
LEFT = [("seal_carrier_asm", (-59.5, 26)), ("harmonic_drive", (-54.3, 10)), ("hd_screw", (-51, 4)),
        ("housing_asm", (-57, -8)), ("bulkhead_asm", (-33, -36)), ("ring_rear_outer", (-25.5, -38)),
        ("circulo", (-34, -60)), ("cover", (-41.5, -70))]
RIGHT = [("output", (30, 31)), ("ring_front_inner", (11, 30.6)), ("b_front", (14, 26.5)), ("cs_screw", (38, 25)),
         ("wave_generator", (25, 18)), ("wg_screw", (15, 10)), ("output_tube_asm", (5.5, 0)),
         ("input_shaft_asm", (17, -12)), ("encoder_carrier", (25, -42)), ("motor_ring", (21, -42.5))]
balloons = []
for column, x in ((LEFT, -82), (RIGHT, 82)):
    # Each balloon level with what it points at, then pushed apart to 9 mm, within the column.
    column = sorted(column, key=lambda c: -c[1][1])
    ys = [z - VIEW_Z for _, (_, z) in column]
    for _ in range(200):
        for i in range(1, len(ys)):
            if ys[i - 1] - ys[i] < 9.0:
                push = (9.0 - (ys[i - 1] - ys[i])) / 2
                ys[i - 1] += push
                ys[i] -= push
        ys = [min(66.0, max(-66.0, y)) for y in ys]
    for (inst, (y, z)), yb in zip(column, ys):
        balloons.append(balloon(inst, "secA", (x, yb), to=(y, z - VIEW_Z)))
asm.drawing(views=[section_view("secA", "A", (112, 168)), view("iso", "IsometricFrontLeft", (62, 58), scale=(1, 2), caption_at=(0, -42)),
                   detail_view("detE", "secA", (19.0, -40.0 - VIEW_Z), 11.0, (162, 52), scale=(2, 1), letter="E")],
            scale=(1, 1), format="A3", id="drawing", parts_list=True, balloons=balloons,
            notes=[note(None, (112, 281), "GEAR: HARMONIC DRIVE SHD-25-50-2SH, i = 51 (FLEXSPLINE FIXED)"),
                   note(None, (112, 274), "MOTOR: TQ-ROBODRIVE ILM-E70x10 SERVO KIT"),
                   note(None, (112, 267), "DRIVE + 2 ENCODERS: SYNAPTICON SOMANET CIRCULO 7")])

# The assembly instructions: a picture after each step, four to an A4 page; what goes in at the
# back seen from below.
FROM_BELOW = "IsometricBelowFrontLeft"
asm.instructions(title="HARMONIC DRIVE ACTUATOR SHD-25 / ILM-E70 / CIRCULO 7", per_page=4, drawn="Shaded",
                 cameras={id: FROM_BELOW for id in ("ring_rear_outer", "encoder_carrier", "motor_ring", "output_tube_asm",
                                                    "circulo", "bulk_screw", "cover", "cover_screw0")},
                 id="instructions")

# What is made here, each with its manufacturing drawing.
MADE = [housing, carrier, shaft, out, tube, hub, enc, bulk, cover]

if __name__ == "__main__":
    for part in MADE:
        made = part.build(at(part.file), render=True)
        for d in made.drawings:
            print(f"{part.file}: drawing {d['id']}: {d['dimensions_shown']} dimensions, "
                  f"{d['dimensions_missing']} missing, problems {d['problems']}")
    rep = asm.build(at("actuator.wpc"), render=at("render.png"))
    rep.show()

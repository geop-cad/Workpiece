"""Shop features: parts said as a shop makes them, on top of `workpiece.Part`.

    from workpiece import Part, shop

A turned part from its (z, r) profile, dimensioned from its datum face, its edges broken
(`shop.revolve`); blocks, cylinders and rounded boxes on a plane (`shop.block`, ...); holes on a
face by where they are (`shop.holes_on`), on a pitch circle (`shop.bolt_circle`), radial
(`shop.radial`), each deburred; a turned part's drawing with its fits' run-out tolerances
(`shop.sheet`); screws on a circle (`shop.screws`); frames and cable ports (`shop.frame`,
`shop.port`). Each builds the part so far where it has to look at it (`Part.probe`): with the
build server that is the steps added since the last look.

Lengths are millimetres. A plane is named by its normal ("X", "Y", "Z") and offset; a sketch on
it has (u, v) = `PLANE_UV[normal]`.
"""
from __future__ import annotations

import math
import re

from . import anchor, axis, datum, mate, note, seat, section_view, topo, view

X, Y, Z = (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)
PLANE_UV = {"X": ("Y", "Z"), "Y": ("Z", "X"), "Z": ("X", "Y")}   # what a plane's sketch (u, v) are

# ISO 4762 socket head cap screws: thread Ø, clearance hole (ISO 273 medium), tap drill, head Ø,
# counterbore Ø and depth.
SCREW = {"M2.5": dict(d=2.5, clear=2.7, tap=2.05, head=4.5, cbd=4.5, cb=2.6),
         "M3": dict(d=3.0, clear=3.4, tap=2.5, head=5.5, cbd=6.5, cb=3.2),
         "M4": dict(d=4.0, clear=4.5, tap=3.3, head=7.0, cbd=8.0, cb=4.0),
         "M5": dict(d=5.0, clear=5.5, tap=4.2, head=8.5, cbd=10.0, cb=5.0),
         "M6": dict(d=6.0, clear=6.6, tap=5.0, head=10.0, cbd=11.0, cb=6.0),
         "M8": dict(d=8.0, clear=9.0, tap=6.8, head=13.0, cbd=15.0, cb=8.0),
         "M10": dict(d=10.0, clear=11.0, tap=8.5, head=16.0, cbd=18.0, cb=10.0)}
LENGTHS = (6, 8, 10, 12, 16, 20, 25, 30, 35, 40, 45, 50, 55, 60, 70, 80)
# Deep groove ball bearings (ISO 15): bore, outside Ø, width.
BEARING = {"623": (3, 10, 4), "624": (4, 13, 5), "625": (5, 16, 5), "626": (6, 19, 6), "608": (8, 22, 7),
           "6000": (10, 26, 8), "6001": (12, 28, 8), "6002": (15, 32, 9), "6003": (17, 35, 10),
           "6004": (20, 42, 12), "6005": (25, 47, 12), "6200": (10, 30, 9), "6201": (12, 32, 10),
           "6202": (15, 35, 11), "61801": (12, 21, 5), "61802": (15, 24, 5), "61804": (20, 32, 7),
           "61806": (30, 42, 7), "61808": (40, 52, 7), "61810": (50, 65, 7), "61905": (25, 42, 9)}
# (Beside the title block, left of it at the bottom of the sheet: sheet millimetres from the lower
# left corner.)
EDGE_NOTE_AT = {"A3": (168, 20), "A2": (350, 20), "A1": (588, 20), "A4": (64, 70)}


def _kept(part, what):
    """What is kept of a Part, on the Part itself (two Parts of one file each have their own)."""
    return part.__dict__.setdefault("_shop_" + what, {})


origin = lambda instance=None: anchor(datum("origin"), "Datum", instance=instance)


def text_width(text, height=3.5):
    """About how wide `text` prints on a sheet, in millimetres (the sheet's lettering)."""
    narrow, wide = "il.,:;'|!I1 ()[]/jtfr°", "mwMW@%ØQOGDNHU"
    em = sum(0.28 if c in narrow else 0.80 if c in wide else 0.67 if c.isupper() or c.isdigit() else 0.54
             for c in text)
    return em * height / 0.718


def notes_block(lines, left, top, height=3.5, view=None, wrap=None):
    """Lines of words as one block with a straight left edge: its upper left corner at (left,
    top) — millimetres from the sheet's lower left corner, or from the middle of `view` — each
    line under the last; `wrap` (mm): longer lines are broken at spaces. For `p.drawing(notes=
    [...])`: stock and process notes, a table's rows."""
    rows = []
    for line in lines:
        words, row = line.split(" "), ""
        for word in words:
            if wrap and row and text_width(row + " " + word, height) > wrap:
                rows.append(row)
                row = "  " + word
            else:
                row = (row + " " + word) if row else word
        rows.append(row)
    pitch = height * 1.6
    return [note(view, (left + text_width(row, height) / 2, top - height / 2 - k * pitch), row, height=height)
            for k, row in enumerate(rows)]


def stock_notes(fmt, *lines, made="turned", height=3.5, edges=True):
    """The notes every part drawing has, stacked beside the title block: `lines` (stock, process,
    finish: "STOCK: Ø45 x 30 EN AW-6082", "TURNED, THEN MILLED IN ONE CLAMPING") over the edge
    notes (`edge_notes`); `made=None`: no edge notes; `edges=False`: the lines alone, stacked
    over where `sheet` / `sheet_of` put the edge notes themselves."""
    x, y = EDGE_NOTE_AT[fmt]
    below = edge_notes(fmt, made) if made else []
    # (Left of the title block: from the sheet's frame as far as the block.)
    left, right = 16.0, {"A4": 190.0, "A3": 228.0, "A2": 402.0, "A1": 649.0}.get(fmt, 228.0)
    rows = []
    for line in lines:
        rows += notes_block([line], 0, 0, height, wrap=right - left - 6)
    top = y + height * 1.6 * (len(below) + len(rows)) + height
    rows = notes_block([r["text"] for r in rows], left + 4, top, height)
    return rows + (below if edges else [])


def probe(part):
    """The part built so far (`Part.probe`)."""
    return part.probe()


def finish(part, body, colour):
    """The body's finish, as its colour over its material's (an anodized coat)."""
    part.op("Appearance", body + "_finish", of=[topo(body)], colour=list(colour))




def vol(prof):
    """The volume (mm³) a closed (z, r) profile sweeps turned about Z (Pappus)."""
    n = len(prof)
    return abs(2 * math.pi / 6 * sum((prof[i][0] * prof[(i + 1) % n][1] - prof[(i + 1) % n][0] * prof[i][1])
                                     * (prof[i][1] + prof[(i + 1) % n][1]) for i in range(n)))


def std_length(at_least):
    """The shortest ISO 4762 screw of at least `at_least`."""
    return next(n for n in LENGTHS if n >= at_least - 1e-9)


def turned(part, id, prof, datum_z, chain=None, tol=None, show_in=None, plane="ZX"):
    """`prof` [(z, r)], dimensioned from the face z = `datum_z`; `chain` {z: z_ref} dimensions a
    face from another; `tol` {("z", z): tol, ("d", diameter): tol} gives tolerances (a class "H7",
    ±0.05 as 0.05, deviations (0.1, 0)). Lines between corners that share a z or a radius are held
    vertical or horizontal, each z and diameter given once: no freedom left."""
    key = lambda z: round(z, 6)
    chain = {key(k): key(v) for k, v in (chain or {}).items()}
    tol = {((k[0], key(k[1])) + tuple(key(x) for x in k[2:])) if k[0] == "z" else k: v for k, v in (tol or {}).items()}
    s = part.sketch(plane, id=id, show_in=show_in)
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
        at_z.setdefault(key(z), pts[root(same_z, i)])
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
                ref = chain.get(key(z), key(datum_z))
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


def edge_breaks(prof, sharp=(), free=None):
    """The corners of a (z, r) profile, each with what it gets: an outside corner a chamfer to
    deburr it (0.5 x 45°; 0.3 where a side next to it is shorter than 1.2), an inside corner the
    round the turning tool leaves: R0.4, a standard insert's nose, cheap and under the 0.5
    chamfer of what fits into it; R0.2 only where a bearing's ring sits (its corner is as small
    as r 0.3). Corners with a side under 0.8 get nothing, and so do those `sharp` names (z, r): a
    spiral ring's groove, a seat for what has a sharp corner. `free`: the radii nothing fits at
    (a set; those of the part's fits are left out of it): an inside corner there, where nothing
    sits in it, is rounded as big as its sides take — R0.8, R1.6 or R3 for a side of 4, 8 or 15
    at least — as a big part's is, for its strength and the tool's life."""
    bearing_r = {x / 2 for d, D, _ in BEARING.values() for x in (d, D)}
    on_bearing = lambda r: any(abs(r - b) < 1e-6 for b in bearing_r)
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
            breaks.append(("chamfer", 0.5 if side >= 1.2 else 0.3, (z1, r1)))
        else:
            # (The seat's wall is the side along the axis: the one of the two at the same radius.)
            seat = (abs(r0 - r1) < 1e-9 and on_bearing(r1)) or (abs(r2 - r1) < 1e-9 and on_bearing(r1))
            size = 0.2 if seat else 0.4
            if free is not None and not seat and not any(abs(r1 - f) < 1e-6 for f in free):
                size = next((big for least, big in ((15.0, 3.0), (8.0, 1.6), (4.0, 0.8)) if side >= least), size)
            breaks.append(("fillet", size, (z1, r1)))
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


def revolve(part, id, prof, datum_z, chain=None, tol=None, combine="NewBody", breaks=True, sharp=(), big=False):
    """Turns `prof` (dimensioned as `turned` says) and breaks its edges (`edge_breaks`); says so if
    a wall of it is thinner than 2."""
    wall, where = thinnest(prof)
    if breaks and wall < 2.0:
        print(f"thin wall: {part.file} {id}: {wall:.2f} mm between {where[:2]} and {where[2:]}")
    sketch = turned(part, id + "_profile", prof, datum_z, chain, tol, show_in="secA")
    part.__dict__.setdefault("_turned", []).extend(prof)
    part.revolve(sketch, about=axis("Z"), combine=combine, id=id)
    # (Its fits, for its geometric tolerances: `sheet` puts them on its drawing.)
    for k, v in (tol or {}).items():
        if k[0] == "d" and isinstance(v, str):
            fits = part.__dict__.setdefault("_fits", [])
            fits.append((float(k[1]), k[2] if len(k) > 2 else None, v))
    if not breaks:
        return
    rep = probe(part)
    groups = {}
    # (A big part's free inside corners rounded big: `big`; the radii its fits are at stay R0.4.)
    fitted = {float(k[1]) / 2 for k, v in (tol or {}).items() if k[0] == "d" and isinstance(v, str)}
    for kind, size, (z, r) in edge_breaks(prof, sharp, fitted if big else None):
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
        # (What the sheet's edge note says of every edge is not said again at each: only a
        # break of another size has its own dimension.)
        if (kind, size) in (("chamfer", 0.5), ("fillet", 0.4)):
            part.on_sheet(name, on_drawing=False)


def plain(part, id, prof):
    """A body turned from `prof` (z, r) about Z, its sketch fixed where it is (a bought part's
    outline, which no drawing of ours dimensions)."""
    s = part.sketch("ZX", id=id + "_profile")
    s.horizontal(s.rotation_axis(s.origin, (1, 0)))
    pts = [s.point(z, r, f"p{i}") for i, (z, r) in enumerate(prof)]
    for i in range(len(pts)):
        s.line(pts[i], pts[(i + 1) % len(pts)])
    s.fix(*pts)
    part.revolve(s, about=axis("Z"), combine="NewBody", id=id)
    part.on_sheet(id + "_profile", on_drawing=False)


def plane_at(part, z, id):
    """The datum plane z = const of a part, made once."""
    _planes, key = _kept(part, 'planes'), round(z, 6)
    if key not in _planes:
        part.plane("Z", z, id=id + "_plane")
        # (A plane to sketch holes on, at a face: its offset is no number of the drawing's.)
        part.on_sheet(id + "_plane", on_drawing=False)
        _planes[key] = id + "_plane"
    return datum(_planes[key])


def place_on_circle(s, r, phases, name, angle_at=None, through=None):
    """Dots on the pitch circle Ø2r about the part's axis (the sketch's origin), at `phases`
    degrees from x (one, or a list): dimensioned by the circle's diameter and each one's angle,
    as a drawing gives a bolt circle. `through`: the rim (an edge's name) of a hole already on
    that circle — the circle then goes through its centre, its diameter said once, there."""
    phases = [phases] if isinstance(phases, (int, float)) else list(phases)
    pcd = s.circle(s.origin, r, name + "_pcd", construction=True)
    if through:
        s.project(name + "_same", through)
        s.point_on(name + "_same_center", pcd)
    else:
        s.diameter(pcd, 2 * r)
    dots = []
    for k, phase in enumerate(phases):
        a = math.radians(phase)
        d = s.dot(r * math.cos(a), r * math.sin(a), f"{name}{k}")
        s.point_on(d, pcd)
        turn = phase % 360.0
        # (From the nearest of the sketch's axes, ±x or ±y: an angle of 45° at most, its arc small
        # and beside the hole, as a drawing turns a bolt circle.)
        base = round(turn / 90.0) * 90.0 % 360.0
        off = (turn - base + 180.0) % 360.0 - 180.0
        if abs(off) < 1e-9:
            if base in (0.0, 180.0):
                s.horizontal(s.origin, d)
            else:
                s.vertical(s.origin, d)
        else:
            b = math.radians(base)
            ref = s.point(r * math.cos(b), r * math.sin(b), f"{name}{k}_x")
            s.fix(ref)
            # (An angle is measured counterclockwise from its first line to its second: from the
            # axis to the spoke where the hole is ahead of it, from the spoke to the axis where it
            # is behind — else the hole lands on the axis's other side, as one at 250° did at 290°.)
            xline = s.line(s.origin, ref, f"{name}{k}_xline", construction=True)
            spoke = s.line(s.origin, d, f"{name}{k}_spoke", construction=True)
            first, second = (xline, spoke) if off > 0 else (spoke, xline)
            s.angle(first, second, abs(off), **({"at": angle_at} if angle_at is not None and k == 0 else {}))
        dots.append(d)
    return dots


def flat_face(part, normal, offset):
    """The part's flat face at `normal` ("X", "Y", "Z") = offset, to sketch on (no plane to make,
    no offset to say twice), and how a point (u, v) of a sketch on the origin's plane square to
    `normal` is said on it (a face's sketch has the face's own axes: see `Part.plane`); None
    where it has none there."""
    i, found = "XYZ".index(normal), []
    probe(part).faces(where=lambda f: f["surface"] == "plane" and abs(abs(f["normal"][i]) - 1.0) < 1e-6
                      and abs(f["middle"][i] - offset) < 1e-6 and found.append((f["name"], f["normal"][i] > 0)))
    if not found:
        return None
    name, out = found[0]
    to = {("Z", True): lambda u, v: (u, v), ("Z", False): lambda u, v: (u, -v),
          ("X", True): lambda u, v: (u, v), ("X", False): lambda u, v: (-u, v),
          ("Y", True): lambda u, v: (-v, u), ("Y", False): lambda u, v: (v, u)}[(normal, out)]
    return topo(name), to


def rim_of(part, hole, normal, offset):
    """The rim of the hole step `hole` (its first hole's) in the plane `normal` = offset: an
    edge's name, for another hole pattern on the same pitch circle (`place_on_circle`)."""
    i, found = "XYZ".index(normal), []
    probe(part).edges(where=lambda e: e["name"].startswith(hole + "/") and not e["straight"]
                      and abs(e["middle"][i] - offset) < 1e-6 and found.append(e["name"]))
    assert found, ("no rim of the hole", part.file, hole)
    return sorted(found, key=len)[0]


def deburred(how, dia, kind=None, size=None, through=False):
    """A hole's mouth broken 0.3 x 45° (a tapped one's countersunk to just over its thread), its
    far end too where it goes through: no burr left where a screw or a pin goes in, or a cable."""
    by = 0.3
    if kind == "Tapped" and size in SCREW:
        by = round((SCREW[size]["d"] - dia) / 2 + 0.1, 2)
    how.update(deburr="Both" if through else "Entry", chamfer=by)
    if through:
        # (Through the wall it starts in; `through="all"`: through every wall on its way.)
        how.pop("depth", None)
        if through != "all":
            how["next"] = True
    return how


def bolt_circle(part, id, z, r, dia, count, phase=0.0, depth=None, kind=None, size=None,
                thread_depth=None, cb=None, tol=None, angles=None, through=False, same_as=None):
    """`count` holes Ø`dia` on the pitch circle Ø2r about Z, from the face at z = const into the
    part (one hole and a circular pattern; or one hole at each of `angles`), sketched on that face
    (on a plane where there is none). kind "Tapped" (size, thread_depth) or "Counterbore" (cb =
    (Ø, depth)); tol the bore's (a dowel hole's "H7"); `through`: through the wall, its far end
    deburred too; `same_as`: a hole step on the same pitch circle (its diameter is said there)."""
    on = flat_face(part, "Z", z)
    ref, to = on if on else (plane_at(part, z, id), lambda u, v: (u, v))
    turned_to = lambda a: math.degrees(math.atan2(*reversed(to(math.cos(math.radians(a)), math.sin(math.radians(a)))))) % 360.0
    rim = rim_of(part, same_as, "Z", z) if same_as else None
    s = part.sketch(ref, id=id + "_place", show_in="end")
    place_on_circle(s, r, [turned_to(a) for a in angles] if angles else turned_to(phase), "h", through=rim)
    how = {}
    if kind == "Tapped":
        how = dict(kind="Tapped", size=size, thread_depth=thread_depth)
    elif kind == "Counterbore":
        how = dict(kind="Counterbore", head=cb[0], head_depth=cb[1])
    if depth is not None:
        how["depth"] = depth
    if tol is not None:
        how["tol"] = tol
    part.hole(s, dia, id=id, **deburred(how, dia, kind, size, through))
    rep = probe(part)
    faces = rep.faces(where=lambda f: f["name"].startswith(id + "/") and not f["flat"])
    if count > 1:
        part.feature_pattern(faces, count, about=axis("Z"), id=id + "_pattern")
    return rep


def radial(part, id, x, z, dia, depth, count, **how):
    """`count` radial holes Ø`dia` at z, from a plane in air at x = const into the part."""
    part.plane("X", x, id=id + "_plane")
    part.on_sheet(id + "_plane", on_drawing=False)
    s = part.sketch(datum(id + "_plane"), id=id + "_place")
    d = s.dot(0, z, "h")         # on the plane x = const: (u, v) = (y, z)
    s.fix(d)
    part.hole(s, dia, id=id, **deburred(dict(how, depth=depth), dia, how.get("kind"), how.get("size")))
    rep = probe(part)
    faces = rep.faces(where=lambda f: f["name"].startswith(id + "/") and not f["flat"])
    if count > 1:
        part.feature_pattern(faces, count, about=axis("Z"), id=id + "_pattern")


def fit_grade(fit):
    """The IT grade of an ISO fit ("H7" 7, "k5" 5), None for what is not one."""
    m = re.fullmatch(r"([A-Za-z]{1,2})(\d{1,2})", fit)
    return int(m.group(2)) if m else None


def fits_gdt(part, at=None):
    """A turned part's geometric tolerances (ISO 1101), from its fits: the finest of its seats
    (the first of those as fine) is datum A, every other seat of IT 8 or finer runs true to it
    (circular run-out 0,01 for IT 5-6, 0,02 for IT 7, 0,03 for IT 8): bearings, seals and spigots
    on one axis, as the turner holds them in one clamping."""
    fits = [(d, z, f, fit_grade(f)) for d, z, f in part.__dict__.get("_fits", [])]
    fits = [x for x in fits if x[3] is not None and x[3] <= 8]
    # (Not where its datums are said already, by what made it.)
    if len(fits) < 2 or any(isinstance(step, dict) and step.get("op") == "DatumFeature" for step in part._steps):
        return
    rep = probe(part)
    def face(d, z):
        found = [f for b in rep.bodies for f in b["faces"] if f["surface"] == "cylinder"
                 and abs(math.hypot(f["middle"][0], f["middle"][1]) - d / 2) < 0.02]
        if z is not None:
            found.sort(key=lambda f: abs(f["middle"][2] - z))
        return found[0]["name"] if found else None
    datum = min(fits, key=lambda x: x[3])
    a = face(datum[0], datum[1])
    if a is None:
        return
    at = at or {}
    part.datum_feature("A", on=topo(a), show_in="secA", at=at.get("datum"))
    for d, z, f, grade in fits:
        if (d, z, f) == datum[:3]:
            continue
        name = face(d, z)
        if name is None or name == a:
            continue
        value = 0.01 if grade <= 6 else 0.02 if grade == 7 else 0.03
        part.geometric_tolerance("CircularRunout", value, on=topo(name), datums=["A"], show_in="secA",
                                 at=at.get((d, z)) or at.get(d))


def edge_notes(fmt, made="turned"):
    """What the model leaves sharp, said once for the sheet: outside edges broken, inside corners
    as the tool leaves them (a turned corner the insert's nose, a milled one the cutter's radius;
    a welded box's corners as welded)."""
    x, y = EDGE_NOTE_AT[fmt]
    inside = {"turned": "INSIDE CORNERS R0,4 MAX", "milled": "INSIDE CORNERS R3 MAX (MILLED)"}.get(made)
    edges = note(None, (x, y + (5.5 if inside else 0.0)),
                 "UNLESS STATED: EDGES BROKEN 0,5 x 45°" if made == "turned" else "UNLESS STATED: EDGES BROKEN 0,3 x 45°",
                 height=3.5)
    return [edges] + ([note(None, (x, y), inside, height=3.5)] if inside else [])


def sheet(part, scale, sec_at, end_at, end="Top", notes=(), fmt="A3", turn=0.0, caption_at=None,
          end_scale=None, end_caption_at=None, place=None, gdt_at=None, more=()):
    """The part's manufacturing drawing: its section through the axis (the profile's plane, where
    its dimensions stand true) and the view along its axis (the holes' circles), ISO 2768-mK for
    what has no tolerance of its own. end_scale draws the end view at a scale of its own (its
    caption then says so, at end_caption_at); `place` puts the texts of the dimensions it names
    where the drawing's own layout crowds them: {name: (x, y)}, millimetres on the sheet from
    the middle of the view they stand in."""
    for name, where in (place or {}).items():
        # (Where its text stands, or that and where its leader ends.)
        at, to = (where[0], where[1]) if isinstance(where[0], (tuple, list)) else (where, None)
        part.on_sheet(name, at=at, to=to)
    fits_gdt(part, gdt_at)
    prof = part.__dict__.get("_turned")
    if caption_at is None and prof and not turn:
        # (Over the diameters stacked above the section: half of them stand there, a row each.)
        s = (scale[0] / scale[1]) if isinstance(scale, (tuple, list)) else float(scale)
        zs, rs = [z for z, _ in prof], {round(r, 3) for _, r in prof if r > 1e-6}
        caption_at = (0.0, (max(zs) - min(zs)) / 2 * s + 8.0 * ((len(rs) + 1) // 2 + 1) + 20.0)
    part.op("Section", id="A", along="Plane", plane=axis("Y"))
    # (`more`: views beside the two, for what neither shows: a hole in the wall's far side.)
    part.drawing(views=[section_view("secA", "A", sec_at, turn=turn, caption_at=caption_at),
                        view("end", end, end_at, scale=end_scale, caption_at=end_caption_at)] + list(more),
                 scale=scale, format=fmt,
                 id="drawing", general_tolerance="ISO 2768-mK", notes=list(notes) + edge_notes(fmt))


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


def std(asm, kind, size, id, onto, z, flip=False, detail=None, length=None, offset=(0.0, 0.0), approach=None):
    """A standard part on its seat, on `onto`'s axis (or off it by `offset`) at z; `approach` the
    way it goes in, where it is not straight along one of its axes (see `Part.approach`)."""
    asm.standard_part(kind, size, length, id=id, detail=detail, approach=approach,
                      mates=[mate(origin(onto), seat(), offset=(offset[0], offset[1], z), flip_with=flip)])


def screws(asm, id, size, length, onto, z, back, count, r, phase, angles=None, approach=None):
    """Screws on a circle: the first at `phase`, the rest a part pattern of it (or one at each of
    `angles`). `back`: its head toward -z. `approach`: the first one's way in (see `std`)."""
    a = math.radians(phase)
    std(asm, "SocketScrew", size, id, onto, z, flip=back, length=length, offset=(r * math.cos(a), r * math.sin(a)),
        approach=approach)
    if angles:
        for k, b in enumerate(angles, 1):
            b = math.radians(b)
            std(asm, "SocketScrew", size, f"{id}_{k}", onto, z, flip=back, length=length,
                offset=(r * math.cos(b), r * math.sin(b)))
    elif count > 1:
        pose = asm.probe().placed_part(id)["pose"]
        asm.op("PatternPart", id + "s", of=id, count=count, step=about_z(pose, 360 / count))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return sum(p * q for p, q in zip(a, b))


def add(a, b, k=1.0):
    return tuple(p + k * q for p, q in zip(a, b))


def rot(x, z):
    """The rotation whose x and z go to `x` and `z` (unit, at right angles)."""
    return (tuple(x), cross(z, x), tuple(z))


def apply(r, v):
    return tuple(r[0][i] * v[0] + r[1][i] * v[1] + r[2][i] * v[2] for i in range(3))


def inverse_apply(r, v):
    return tuple(dot(r[i], v) for i in range(3))


def quaternion(r):
    """[x, y, z, w] of the rotation r (columns)."""
    m = [[r[c][row] for c in range(3)] for row in range(3)]
    t = m[0][0] + m[1][1] + m[2][2]
    if t > 0:
        s = math.sqrt(t + 1.0) * 2
        q = [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    elif m[0][0] > m[1][1] and m[0][0] > m[2][2]:
        s = math.sqrt(1.0 + m[0][0] - m[1][1] - m[2][2]) * 2
        q = [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    elif m[1][1] > m[2][2]:
        s = math.sqrt(1.0 + m[1][1] - m[0][0] - m[2][2]) * 2
        q = [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    else:
        s = math.sqrt(1.0 + m[2][2] - m[0][0] - m[1][1]) * 2
        q = [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    return [round(v, 12) for v in q]


def frame(part, name, origin, r):
    """A frame of the part (a datum for mates): at `origin`, turned by `r`."""
    part.op("AddFrame", name, mode="AtPose", pose={"rotation": quaternion(r), "translation": [float(v) for v in origin]})
    part.on_sheet(name, on_drawing=False)


def plane(part, normal, offset, id):
    _offsets, key = _kept(part, 'offsets'), (normal, round(offset, 6))
    if key not in _offsets:
        part.plane(normal, offset, id=id)
        _offsets[key] = id
    return datum(_offsets[key])


def surface(part, normal, offset, id):
    """What a hole at `normal` = offset is sketched on, and how a point (u, v: PLANE_UV) is said
    there: the part's flat face at it (`flat_face`: no plane to make, its offset said twice);
    a plane where there is none (a hole into a round wall, from the air beside it)."""
    on = flat_face(part, normal, offset)
    if on:
        return on
    ref = plane(part, normal, offset, f"{id}_plane")
    part.on_sheet(_kept(part, 'offsets')[(normal, round(offset, 6))], on_drawing=False)
    return ref, (lambda u, v: (u, v))


def block(part, id, normal, lo, hi, u0, u1, v0, v1, combine="Join"):
    """A block: (u0..u1, v0..v1) on the plane `normal` = lo (its sketch's u, v: PLANE_UV), to `hi`."""
    s = part.sketch(plane(part, normal, lo, f"{id}_plane"), id=id + "_sketch")
    r = s.rect(id, u0, v0, u1 - u0, v1 - v0)
    ll, lr, ur, ul = r.points
    s.distance_u(ll, lr, u1 - u0)
    s.distance_v(ll, ul, v1 - v0)
    o = s.origin
    if abs(u0) < 1e-9:
        s.vertical(o, ll)
    elif u0 > 0:
        s.distance_u(o, ll, u0)
    else:
        s.distance_u(ll, o, -u0)
    if abs(v0) < 1e-9:
        s.horizontal(o, ll)
    elif v0 > 0:
        s.distance_v(o, ll, v0)
    else:
        s.distance_v(ll, o, -v0)
    part.extrude(s, distance=hi - lo, combine=combine, id=id)
    return s


def see_through(part, body, opacity=35):
    """The body drawn see-through in the editor (a shell: what it holds shows)."""
    part.op("Appearance", f"{body}_see_through", of=[topo(body)], opacity=opacity)


def holes_on(part, id, normal, offset, at_uv, dia, depth, **how):
    """Holes Ø`dia` at the points `at_uv` (u, v: PLANE_UV) of the plane `normal` = offset, `depth`
    deep into the part."""
    ref, to = surface(part, normal, offset, id)
    s = part.sketch(ref, id=id + "_place")
    # Each hole from the part's origin, across and up (a shop's zero): a coordinate said once,
    # the holes that share it level with the first.
    us, vs = {}, {}
    for k, (u, v) in enumerate(at_uv):
        u, v = to(u, v)
        d = s.dot(u, v, f"h{k}")
        for value, seen, level, zero, distance in ((u, us, s.vertical, s.vertical, s.distance_u),
                                                   (v, vs, s.horizontal, s.horizontal, s.distance_v)):
            key = round(value, 6)
            if key in seen:
                level(seen[key], d)
            elif abs(value) < 1e-9:
                zero(s.origin, d)
            elif value > 0:
                distance(s.origin, d, value)
            else:
                distance(d, s.origin, -value)
            seen.setdefault(key, d)
    through, plain = how.pop("through", False), how.pop("plain", False)
    how = dict(how, depth=depth)
    part.hole(s, dia, id=id, **(how if plain else deburred(how, dia, how.get("kind"), how.get("size"), through)))
    return s


def sheet_of(part, views, scale, fmt="A3", notes=(), made="milled"):
    part.drawing(views=views, scale=scale, format=fmt, id="drawing", general_tolerance="ISO 2768-mK",
                 notes=list(notes) + (edge_notes(fmt, made) if made else []))


def cylinder(part, id, normal, lo, hi, u, v, r, combine="Join"):
    """A cylinder R`r` along `normal` from its plane at `lo` to `hi`, its axis at (u, v) of the
    plane (PLANE_UV)."""
    s = part.sketch(plane(part, normal, lo, f"{id}_plane"), id=id + "_sketch")
    c = s.point(u, v, "c")
    s.fix(c)
    s.diameter(s.circle(c, r, "k"), 2 * r)
    part.extrude(s, hi - lo, id=id, combine=combine)


def rounded_box(part, id, normal, lo, hi, u0, u1, v0, v1, r, combine="Join"):
    """A box (u0..u1, v0..v1) on the plane `normal` = lo to `hi`, its edges along `normal` rounded
    R`r` (as far as its sides allow)."""
    s = part.sketch(plane(part, normal, lo, f"{id}_plane"), id=id + "_sketch")
    r = min(r, (u1 - u0) / 2 - 1.0, (v1 - v0) / 2 - 1.0)
    at = [(u0 + r, v0), (u1 - r, v0), (u1, v0 + r), (u1, v1 - r), (u1 - r, v1), (u0 + r, v1), (u0, v1 - r), (u0, v0 + r)]
    p = [s.point(u, v, f"p{k}") for k, (u, v) in enumerate(at)]
    c = [s.point(u, v, f"c{k}") for k, (u, v) in enumerate(((u1 - r, v0 + r), (u1 - r, v1 - r), (u0 + r, v1 - r),
                                                            (u0 + r, v0 + r)))]
    for n in p + c:
        s.fix(n)
    for k in range(4):
        s.line(p[2 * k], p[2 * k + 1])
        s.arc(c[k], p[2 * k + 1], p[(2 * k + 2) % 8])
    part.extrude(s, hi - lo, id=id, combine=combine)


def port(part, name, origin, d, connector, lead):
    """A port of the part (where a cable plugs in): a frame at `origin`, its z along `d` (the
    way the cable leaves), and the port."""
    ref = X if abs(dot(d, X)) < 0.9 else Y
    x = cross(ref, d)
    n = math.sqrt(dot(x, x))
    frame(part, f"{name}_at", origin, rot(tuple(v / n for v in x), d))
    part.op("Port", name, at=anchor(datum(f"{name}_at"), "Datum"), connector=connector, lead=float(lead))
    part.on_sheet(name, on_drawing=False)

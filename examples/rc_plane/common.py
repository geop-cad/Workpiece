"""What every part of rc_plane shares: where files go, the materials, the checks, and the helpers the
Workpiece library does not have (an outline through table points, the notes of a cutting drawing)."""
import os
import sys
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
from workpiece import material, note, shop
note = note

HERE = os.path.dirname(os.path.abspath(__file__))

# Densities (kg/m3): balsa medium grade 160; lite-ply (poplar) 3 mm 450; birch aircraft ply 680;
# PETG printed as 0,6 of solid (see below); carbon pultruded
# tube 1550; music wire (spring steel) 7850; beech dowel 720; nylon 66 1140.
MATERIALS = {
    "Balsa": (160, (222, 196, 150)),
    "Balsa (light)": (120, (230, 208, 165)),   # light grade for the tail: every gram there costs three in the nose
    "Lite-ply": (450, (214, 186, 140)),
    "Birch ply": (680, (196, 160, 110)),
    "PETG": (760, (235, 120, 30)),      # printed: 4 perimeters + 40 % gyroid weigh about 60 % of solid PETG (1270)
    "Carbon fibre": (1550, (40, 40, 44)),
    "Music wire": (7850, (150, 150, 158)),
    "Beech": (720, (200, 150, 100)),
    "Nylon": (1140, (240, 240, 230)),
}
BOUGHT = {}   # bought parts: name -> (effective density so the body weighs what the datasheet says, colour)


def materials():
    for name, (rho, colour) in MATERIALS.items():
        material(HERE, name, rho, colour)
    for name, (rho, colour) in BOUGHT.items():
        material(HERE, name, rho, colour)


def out(name):
    return os.path.join(HERE, name + ".wpc")


def log(text):
    """A line for NOTES.md (the friction log), with the time."""
    stamp = time.strftime("%H:%M")
    with open(os.path.join(HERE, "NOTES.md"), "a") as f:
        f.write(f"- {stamp} {text}\n")


def check(part, name, render=True):
    render = render and os.environ.get("FAST") is None
    t = time.time()
    try:
        problems = part.verify(out(name), render=render)
    except RuntimeError as e:                  # (verify's way-in check raises when a part clashes)
        import subprocess
        done = subprocess.run(["../../target/release/workpiece", "check", out(name)], capture_output=True, text=True)
        problems = [l for l in done.stdout.splitlines() if l.startswith("clash")] or [str(e)]
        print("\n".join(problems))
    print(f"{name}: {len(problems)} problem(s), {time.time() - t:.1f} s")
    return problems


def outline(s, pts, prefix="q", fix=True):
    """A closed outline through (u, v) points, end to end; fixed where `fix` (table points)."""
    names = [s.point(u, v, f"{prefix}{k}") for k, (u, v) in enumerate(pts)]
    lines = [s.line(names[k], names[(k + 1) % len(names)], f"{prefix}l{k}") for k in range(len(names))]
    if fix:
        s.fix(*names)
    return names, lines


def cut_notes(fmt, material_line, grain, more=(), process="LASER CUT, KERF COMPENSATED; EDGES AS CUT"):
    """The stock / process notes of a drawing, stacked beside the title block (shop.stock_notes)."""
    lines = [material_line, grain] + ([process] if process else []) + list(more)
    # (shop.stock_notes centres a 150 wide block at x 168 on A3: its long lines run onto the title block;
    # so the block starts at the frame's left edge instead, wrapped short of the title block.)
    wrap = {"A4": 100.0, "A3": 195.0, "A2": 330.0}[fmt]
    n = len(shop.notes_block(lines, 0, 0, wrap=wrap))
    return shop.notes_block(lines, 24.0, 14.0 + 3.5 * 1.6 * n, wrap=wrap)


def left(x, y, text, height=3.5, view=None):
    """One line of words with its left end at x (shop.notes_block)."""
    return shop.notes_block([text], x, y + height / 2, height=height, view=view)[0]


def table(x, y, rows, widths, height=2.5, view=None):
    """A table of words: one left-aligned notes_block per column, `widths[k]` mm apart, its upper left corner
    at (x, y)."""
    notes, cx = [], x
    for k in range(len(rows[0])):
        notes += shop.notes_block([str(r[k]) for r in rows], cx, y, height=height, view=view)
        cx += widths[k]
    return notes


def fmt(v, d=2):
    return f"{v:.{d}f}".replace(".", ",")


def plate(s, pts, prefix="p", datum=0, known=None, dims=True, show_in=None, decimals=None):
    """A closed outline through (u, v) points, dimensioned as a shop dimensions a flat part: from one datum
    corner (`datum`, put on the sketch's origin), every distinct u and v once (a baseline), points that share
    one with a point already placed held level or plumb with it; lines along u or v are held so.
    `known` {value: point} per axis carries points placed before (another outline's) to share with.
    Returns the point names and the line names."""
    names = [s.point(u, v, f"{prefix}{k}") for k, (u, v) in enumerate(pts)]
    n = len(names)
    lines = [s.line(names[k], names[(k + 1) % n], f"{prefix}l{k}") for k in range(n)]
    eq = lambda a, b: abs(a - b) < 1e-6
    det = [[False, False] for _ in range(n)]
    for k in range(n):
        j = (k + 1) % n
        if eq(pts[k][1], pts[j][1]):
            s.horizontal(lines[k])
        elif eq(pts[k][0], pts[j][0]):
            s.vertical(lines[k])
    known = known if known is not None else {"u": {}, "v": {}}
    d = names[datum]
    if "origin" not in known:
        s.fix(d)                       # the datum corner where it is; everything else measured from it
        known["origin"] = pts[datum]
        known["datum"] = d
    du, dv = known["origin"]
    order = list(range(datum, n)) + list(range(0, datum))
    for k in order:
        for axis, idx, same, dist in (("u", 0, s.vertical, s.distance_u), ("v", 1, s.horizontal, s.distance_v)):
            prev, nxt = (k - 1) % n, (k + 1) % n
            done = (prev in order[:order.index(k)] and eq(pts[prev][idx], pts[k][idx])
                    and (eq(pts[prev][1 - idx], pts[k][1 - idx]) is False))
            if k == order[-1] and eq(pts[nxt][idx], pts[k][idx]) and not eq(pts[nxt][1 - idx], pts[k][1 - idx]):
                done = True
            if (k == datum and "placed" not in known) or done:
                continue
            key = round(pts[k][idx], 6)
            if key in known[axis]:
                same(known[axis][key], names[k])
            else:
                o = (du, dv)[idx]
                kw = {"show_in": show_in} if show_in else {}
                if decimals is not None:
                    kw["decimals"] = decimals
                if not dims:
                    kw["on_drawing"] = False
                base = known["datum"]
                if eq(pts[k][idx], o):
                    same(base, names[k])
                elif pts[k][idx] > o:
                    dist(base, names[k], pts[k][idx] - o, **kw)
                else:
                    dist(names[k], base, o - pts[k][idx], **kw)
            known[axis].setdefault(key, names[k])
    known[ "u"].setdefault(round(pts[datum][0], 6), d)
    known["v"].setdefault(round(pts[datum][1], 6), d)
    known["placed"] = True
    return names, lines, known


def symmetric_plate(s, pts, prefix="p", decimals=1):
    """A closed outline symmetric about the sketch's v axis, dimensioned as a symmetric part is: each width
    once, across (left point to its mirror image), each height once from the first point (its lower left
    corner, fixed); the right half held by symmetry. Lines along u or v on the left half are held so.
    Returns the names, the lines and `known` (as `plate` returns it, for holes dimensioned from the corner)."""
    names = [s.point(u, v, f"{prefix}{k}") for k, (u, v) in enumerate(pts)]
    n = len(names)
    lines = [s.line(names[k], names[(k + 1) % n], f"{prefix}l{k}") for k in range(n)]
    eq = lambda a, b: abs(a - b) < 1e-6
    mirror = {}
    for k, (u, v) in enumerate(pts):
        if u < -1e-9:
            j = next(j for j, (u2, v2) in enumerate(pts) if eq(u2, -u) and eq(v2, v))
            mirror[k] = j
    # (Its lower left corner's height from the sketch's origin, the part's own datum: not a drawing number.)
    v0 = pts[0][1]
    (s.distance_v(names[0], s.origin, -v0, on_drawing=False) if v0 < 0 else s.distance_v(s.origin, names[0], v0, on_drawing=False))
    known = {"u": {}, "v": {}, "origin": pts[0], "datum": names[0], "placed": True}
    widths, heights = {round(-pts[0][0], 6): names[0]}, {round(pts[0][1], 6): names[0]}
    s.symmetric(names[0], names[mirror[0]], "v")
    s.distance_u(names[0], names[mirror[0]], -2 * pts[0][0], decimals=decimals, id=f"{prefix}w0")
    left = [k for k in range(1, n) if k in mirror]
    for k in left:
        u, v = pts[k]
        s.symmetric(names[k], names[mirror[k]], "v")
        prev = k - 1
        by_line_u = prev in mirror and eq(pts[prev][0], u) and not eq(pts[prev][1], v)
        by_line_v = prev in mirror and eq(pts[prev][1], v) and not eq(pts[prev][0], u)
        if by_line_u:
            s.vertical(lines[prev])
        elif round(-u, 6) in widths:
            s.vertical(widths[round(-u, 6)], names[k])
        else:
            s.distance_u(names[k], names[mirror[k]], -2 * u, decimals=decimals, id=f"{prefix}w{k}")
        widths.setdefault(round(-u, 6), names[k])
        if by_line_v:
            s.horizontal(lines[prev])
        elif round(v, 6) in heights:
            s.horizontal(heights[round(v, 6)], names[k])
        else:
            s.distance_v(names[0], names[k], v - pts[0][1], decimals=decimals, id=f"{prefix}h{k}")
        heights.setdefault(round(v, 6), names[k])
    for k, (u, v) in enumerate(pts):
        known["u"].setdefault(round(u, 6), names[k])
        known["v"].setdefault(round(v, 6), names[k])
    return names, lines, known

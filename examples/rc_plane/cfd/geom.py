"""The aeroplane's outer shape (covered, as it flies) as closed STL solids, from examples/rc_plane/design.py.
Aircraft axes: x aft from the firewall, y to starboard, z up; metres. Left out: propeller, motor, landing
gear, pushrods and horns."""
import sys, math, numpy as np
import os
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import design as D

MM = 1e-3

def ear_clip(poly):
    """Triangles (index triples) of a simple polygon given counter-clockwise."""
    pts = [tuple(p) for p in poly]
    idx = list(range(len(pts)))
    def area2(a, b, c): return (b[0]-a[0])*(c[1]-a[1]) - (b[1]-a[1])*(c[0]-a[0])
    if sum(area2((0, 0), pts[i], pts[(i+1) % len(pts)]) for i in range(len(pts))) < 0:
        idx.reverse()
    tris = []
    guard = 0
    while len(idx) > 3 and guard < 100000:
        guard += 1
        n = len(idx)
        for k in range(n):
            i, j, l = idx[k-1], idx[k], idx[(k+1) % n]
            a, b, c = pts[i], pts[j], pts[l]
            if area2(a, b, c) <= 1e-18: continue
            inside = False
            for m in idx:
                if m in (i, j, l): continue
                p = pts[m]
                if area2(a, b, p) >= 0 and area2(b, c, p) >= 0 and area2(c, a, p) >= 0:
                    inside = True; break
            if inside: continue
            tris.append((i, j, l)); idx.pop(k); break
        else:
            break
    if len(idx) == 3: tris.append(tuple(idx))
    return tris

def prism(poly2d, lo, hi, place):
    """A closed solid: `poly2d` swept from `lo` to `hi` along the third axis; `place(u, v, w)` gives xyz."""
    tris = ear_clip(poly2d)
    out = []
    n = len(poly2d)
    P = lambda k, w: np.array(place(poly2d[k][0], poly2d[k][1], w))
    for (i, j, l) in tris:
        out.append((P(i, lo), P(l, lo), P(j, lo)))
        out.append((P(i, hi), P(j, hi), P(l, hi)))
    for k in range(n):
        a, b = k, (k + 1) % n
        out.append((P(a, lo), P(b, lo), P(b, hi)))
        out.append((P(a, lo), P(b, hi), P(a, hi)))
    return fix(out)

def fix(tris):
    """Normals outward: flipped as a whole if the solid's signed volume is negative."""
    vol = sum(np.dot(a, np.cross(b, c)) for a, b, c in tris) / 6
    return tris if vol > 0 else [(a, c, b) for a, b, c in tris]

def rotate(tris, origin, axis, deg):
    o = np.array(origin); k = np.array(axis, float); k /= np.linalg.norm(k); t = math.radians(deg)
    def r(p):
        v = p - o
        return o + v*math.cos(t) + np.cross(k, v)*math.sin(t) + k*np.dot(k, v)*(1-math.cos(t))
    return [(r(a), r(b), r(c)) for a, b, c in tris]

def write(name, tris, path):
    with open(path, "w") as f:
        f.write(f"solid {name}\n")
        for a, b, c in tris:
            n = np.cross(b - a, c - a); l = np.linalg.norm(n); n = n / l if l > 0 else n
            f.write(f" facet normal {n[0]:.6e} {n[1]:.6e} {n[2]:.6e}\n  outer loop\n")
            for p in (a, b, c): f.write(f"   vertex {p[0]:.7e} {p[1]:.7e} {p[2]:.7e}\n")
            f.write("  endloop\n endfacet\n")
        f.write(f"endsolid {name}\n")

def aerofoil(n=60):
    """Clark Y outline, (x, z) in mm from the nose, the flat underside on z = 0; counter-clockwise."""
    xs = [100 * (1 - math.cos(math.pi * k / n)) / 2 for k in range(n + 1)]
    up = [(x * D.CHORD / 100, D.upper(x) * D.CHORD / 100) for x in xs]
    lo = [(x * D.CHORD / 100, D.lower(x) * D.CHORD / 100) for x in xs]
    return lo[:-1] + [(D.CHORD, 0.0), (D.CHORD, D.TE_T)] + up[::-1][1:-1]

def build(folder, elevator=0.0, rudder=0.0, aileron=0.0):
    """Writes the solids into `folder`. Deflections in degrees: elevator and aileron positive trailing edge
    down (the right aileron down, the left up by the same); rudder positive trailing edge to starboard."""
    xz = lambda u, v, w: ((D.X_LE + u) * MM, w * MM, v * MM)          # (chordwise, height) swept along y
    foil = aerofoil()
    hinge = D.X_HINGE
    solids = {}
    if aileron == 0.0:
        solids["wing"] = prism(foil, -D.HALF_SPAN, D.HALF_SPAN, xz)
    else:
        front = [p for p in foil if p[0] <= hinge]
        zu, zl = D.upper(100 * hinge / D.CHORD) * D.CHORD / 100, 0.0
        # the fixed wing: whole section inboard, the front part outboard; the ailerons: the rear part, turned
        cut = lambda keep: sorted_section(foil, hinge, keep, zu, zl)
        solids["wing"] = (prism(foil, -D.AILERON_Y0, D.AILERON_Y0, xz)
                          + prism(cut("front"), D.AILERON_Y0, D.HALF_SPAN, xz)
                          + prism(cut("front"), -D.HALF_SPAN, -D.AILERON_Y0, xz))
        axis_at = ((D.X_LE + hinge) * MM, 0.0, zu * MM)      # hinged at the top skin (film hinge)
        right = prism(cut("rear"), D.AILERON_Y0 + 1, D.HALF_SPAN, xz)
        left = prism(cut("rear"), -D.HALF_SPAN, -D.AILERON_Y0 - 1, xz)
        # about +y a positive turn takes the trailing edge (aft, +x) down
        solids["aileron"] = rotate(right, axis_at, (0, 1, 0), aileron) + rotate(left, axis_at, (0, 1, 0), -aileron)
    # fuselage: rectangles at stations, lofted
    def top(x):
        if x <= D.X_F["F2"]: return D.Z_NOSE_TOP + (D.F2_TOP - D.Z_NOSE_TOP) * x / D.X_F["F2"]
        if x <= D.X_DECK: return 0.0
        return D.Z_DECK + D.SKIN_T
    stations = [0.0, 60.0, 120.0, D.X_F["F2"], D.X_F["F2"] + 0.01, D.X_DECK, D.X_DECK + 0.01, D.X_BOTTOM_KINK, 450.0, 545.0, 650.0, 745.0, D.FUSE_L]
    rings = []
    for x in stations:
        w = D.half_width(x); t = top(x); b = D.bottom_z(x)
        rings.append([np.array((x, -w, b)) * MM, np.array((x, w, b)) * MM, np.array((x, w, t)) * MM, np.array((x, -w, t)) * MM])
    fus = []
    for r0, r1 in zip(rings, rings[1:]):
        for k in range(4):
            a, b, c, d = r0[k], r0[(k + 1) % 4], r1[(k + 1) % 4], r1[k]
            fus += [(a, b, c), (a, c, d)]
    fus += [(rings[0][0], rings[0][2], rings[0][1]), (rings[0][0], rings[0][3], rings[0][2])]
    fus += [(rings[-1][0], rings[-1][1], rings[-1][2]), (rings[-1][0], rings[-1][2], rings[-1][3])]
    solids["fuselage"] = fix(fus)
    # tail: flat sheet
    xy = lambda u, v, w: (u * MM, v * MM, w * MM)
    z0, z1 = D.Z_STAB, D.Z_STAB + D.TAIL_T
    solids["stab"] = prism(D.STAB_PLAN, z0, z1, xy)
    elev = prism(D.ELEV_PLAN, z0, z1, xy)
    solids["elevator"] = rotate(elev, (D.X_ELEV_HINGE * MM, 0, (z0 + z1) / 2 * MM), (0, 1, 0), elevator)
    side = lambda u, v, w: (u * MM, w * MM, v * MM)
    solids["fin"] = prism(D.FIN_SIDE, -D.TAIL_T / 2, D.TAIL_T / 2, side)
    rud = prism(D.RUDDER_SIDE, -D.TAIL_T / 2, D.TAIL_T / 2, side)
    # about +z a positive turn takes the trailing edge (aft, +x) to +y: starboard
    solids["rudder"] = rotate(rud, (D.X_RUDDER_HINGE * MM, 0, 0), (0, 0, 1), rudder)
    import os
    os.makedirs(folder, exist_ok=True)
    for name, tris in solids.items():
        write(name, tris, f"{folder}/{name}.stl")
    return list(solids)

def sorted_section(foil, hinge, keep, zu, zl):
    if keep == "front":
        pts = [p for p in foil if p[0] < hinge - 1e-9]
        # foil runs lower surface nose->tail, then back along the upper: insert the cut where it leaves and returns
        lower = [p for p in pts if p in foil[:foil.index(max(foil, key=lambda q: (q[0], -q[1])))+1]]
        k = max(i for i, p in enumerate(foil) if p[1] == 0.0 and p[0] < hinge)
        low = foil[:k + 1]; upp = [p for p in foil[k + 1:] if p[0] < hinge]
        return low + [(hinge, zl), (hinge, zu)] + upp
    k = max(i for i, p in enumerate(foil) if p[1] == 0.0 and p[0] < hinge)
    rear = [p for p in foil[k + 1:] if p[0] > hinge + 1.0]
    return [(hinge + 1.0, zl)] + rear + [(hinge + 1.0, zu)]

if __name__ == "__main__":
    import json
    print(build(sys.argv[1], *(float(v) for v in sys.argv[2:5])))

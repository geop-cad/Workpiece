"""The forces on the aeroplane from a finished case: post.py <case> <time> -> a dict of force (N), moment about
the centre of gravity (N m), by patch. Pressure and wall shear are summed over the wall faces here (this
build's own force function does not run)."""
import re, sys, os, json, numpy as np
RHO, NU = 1.225, 1.5e-5
CG = np.array((0.2451, 0.0, -0.0436))

def body(path):
    s = open(path).read()
    return s

def list_of(s, start=0):
    """The first `N ( ... )` list after `start`: (N, text between its brackets, end index)."""
    m = re.compile(r"\n(\d+)\s*\n?\(").search(s, start)
    n = int(m.group(1)); i = m.end()
    depth, j = 1, i
    # the matching bracket: lists of tuples nest one deep, so scan
    j = s.index("\n)", i)
    return n, s[i:j], j

def vectors(text, n):
    a = np.array(text.replace("(", " ").replace(")", " ").split(), dtype=float)
    return a.reshape(n, -1)

def mesh(case):
    pm = f"{case}/constant/polyMesh"
    n, t, _ = list_of(body(f"{pm}/points")); pts = vectors(t, n)
    n, t, _ = list_of(body(f"{pm}/faces"))
    faces = [np.array(l[l.index("(") + 1:l.index(")")].split(), dtype=int) for l in t.strip().split("\n")]
    n, t, _ = list_of(body(f"{pm}/owner")); owner = np.array(t.split(), dtype=int)
    n, t, _ = list_of(body(f"{pm}/neighbour")); neigh = np.array(t.split(), dtype=int)
    b = body(f"{pm}/boundary")
    patches = {}
    for m in re.finditer(r"(\w+)\s*\{[^}]*?nFaces\s+(\d+);\s*startFace\s+(\d+);", b):
        patches[m.group(1)] = (int(m.group(3)), int(m.group(2)))
    return pts, faces, owner, neigh, patches

def face_geometry(pts, faces, which):
    """Centres and area vectors of the faces `which` (triangle fans about the vertex mean)."""
    C = np.zeros((len(which), 3)); S = np.zeros((len(which), 3))
    for k, f in enumerate(which):
        p = pts[faces[f]]
        c0 = p.mean(0)
        a = np.zeros(3); cc = np.zeros(3); at = 0.0
        for i in range(len(p)):
            q0, q1 = p[i], p[(i + 1) % len(p)]
            n = 0.5 * np.cross(q0 - c0, q1 - c0)
            an = np.linalg.norm(n)
            a += n; cc += an * (q0 + q1 + c0) / 3; at += an
        S[k] = a; C[k] = cc / at if at > 0 else c0
    return C, S

def field(case, time, name):
    s = body(f"{case}/{time}/{name}")
    i = s.index("internalField")
    n, t, j = list_of(s, i)
    internal = vectors(t, n)
    return internal, s[j:]

def patch_values(rest, patch, n):
    m = re.search(r"\n\s*" + patch + r"\s*\{(.*?)\n\s*\}", rest, re.S)
    blk = m.group(1)
    if "nonuniform" in blk:
        k, t, _ = list_of("\n" + blk[blk.index("nonuniform"):].split(">", 1)[1])
        return vectors(t, k)
    u = re.search(r"value\s+uniform\s+([^;]+);", blk)
    v = np.array(u.group(1).replace("(", " ").replace(")", " ").split(), dtype=float)
    return np.tile(v, (n, 1))

def forces(case, time):
    pts, faces, owner, neigh, patches = mesh(case)
    names = open(f"{case}/names").read().split()
    half = open(f"{case}/half").read() == "1"
    p, _ = field(case, time, "p"); p = p[:, 0]
    U, _ = field(case, time, "U")
    _, nut_rest = field(case, time, "nut")
    # cell centres of the cells at the walls: the mean of their faces' vertex means (near enough for a distance)
    wall_faces = {n: np.arange(*[patches[n][0], patches[n][0] + patches[n][1]]) for n in names}
    cells = np.unique(np.concatenate([owner[f] for f in wall_faces.values()]))
    fc = np.array([pts[f].mean(0) for f in faces])
    sums = np.zeros((owner.max() + 1, 3)); cnt = np.zeros(owner.max() + 1)
    np.add.at(sums, owner, fc); np.add.at(cnt, owner, 1)
    np.add.at(sums, neigh, fc[:len(neigh)]); np.add.at(cnt, neigh, 1)
    cc = sums / cnt[:, None]
    out = {}
    total_f = np.zeros(3); total_m = np.zeros(3)
    for n in names:
        w = wall_faces[n]
        C, S = face_geometry(pts, faces, w)
        A = np.linalg.norm(S, axis=1); nrm = S / A[:, None]          # out of the fluid: into the body
        o = owner[w]
        fp = RHO * p[o][:, None] * S
        d = np.abs(np.einsum("ij,ij->i", C - cc[o], nrm)).clip(1e-7)
        ut = U[o] - np.einsum("ij,ij->i", U[o], nrm)[:, None] * nrm
        nut = patch_values(nut_rest, n, len(w))[:, 0]
        fv = RHO * (NU + nut)[:, None] * ut / d[:, None] * A[:, None]
        f = fp + fv
        m = np.cross(C - CG, f)
        F, M, Fv = f.sum(0), m.sum(0), fv.sum(0)
        if half:
            F = F * np.array((2, 0, 2)); M = M * np.array((0, 2, 0)); Fv = Fv * np.array((2, 0, 2))
        out[n] = {"force": F.tolist(), "moment": M.tolist(), "viscous": Fv.tolist()}
        total_f += F; total_m += M
    out["total"] = {"force": total_f.tolist(), "moment": total_m.tolist()}
    return out

if __name__ == "__main__":
    r = forces(sys.argv[1], sys.argv[2])
    print(json.dumps(r["total"]))


def surface(case, time):
    """The wall faces' centres, areas and pressure coefficients (for a picture)."""
    pts, faces, owner, neigh, patches = mesh(case)
    names = open(f"{case}/names").read().split()
    p, _ = field(case, time, "p"); p = p[:, 0]
    C, A, P = [], [], []
    for n in names:
        w = np.arange(patches[n][0], patches[n][0] + patches[n][1])
        c, s = face_geometry(pts, faces, w)
        C.append(c); A.append(s); P.append(p[owner[w]] / (0.5 * 12.0 ** 2))
    return np.concatenate(C), np.concatenate(A), np.concatenate(P)

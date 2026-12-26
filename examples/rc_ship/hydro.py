"""The hull in the water, out of its solids: `hull_stern.wpc` and `hull_bow.wpc` are exported as
meshes and cut into thin frames; what counts is their outside (the hull is dry within)."""
import os, struct, subprocess, tempfile
import numpy as np

RHO = 1.0e-3                     # fresh water, g/mm3


def mesh(path):
    """The triangles of a part's solids, (n, 3, 3)."""
    from workpiece._bin import command_line
    with tempfile.TemporaryDirectory() as folder:
        out = os.path.join(folder, "part.stl")
        subprocess.run([command_line(), "export", path, "-o", out], check=True, capture_output=True)
        data = open(out, "rb").read()
    n = struct.unpack("<I", data[80:84])[0]
    rows = np.frombuffer(data[84:], dtype=np.dtype([("f", "<f4", 12), ("a", "<u2")]), count=n)
    return rows["f"][:, 3:].reshape(-1, 3, 3).astype(float)


def volume(triangles):
    return float(np.einsum("ij,ij->i", triangles[:, 0], np.cross(triangles[:, 1], triangles[:, 2])).sum() / 6)


class Hull:
    """Half breadths of the outside, by frame (x) and height (z)."""

    def __init__(self, paths, dx=2.0, dz=1.0, top=80.0):
        self.x, self.z = np.arange(dx / 2, 416, dx), np.arange(dz / 2, top, dz)
        self.dx, self.dz = dx, dz
        self.y = np.zeros((len(self.x), len(self.z)))
        for t in map(mesh, paths):
            for i, x in enumerate(self.x):
                hit = t[(t[:, :, 0].min(1) < x) & (t[:, :, 0].max(1) > x)]
                if not len(hit):
                    continue
                # Where the frame's plane cuts each triangle: a segment (y, z), (y, z).
                a, b = hit, np.roll(hit, -1, axis=1)
                da, db = a[:, :, 0] - x, b[:, :, 0] - x
                cut = (da * db) < 0
                share = np.where(cut, da / np.where(cut, da - db, 1), 0)[..., None]
                p = (a + (b - a) * share)[cut][:, 1:].reshape(-1, 2, 2)
                for j, z in enumerate(self.z):
                    c = (p[:, 0, 1] - z) * (p[:, 1, 1] - z) < 0
                    if c.any():
                        q = p[c]
                        s = (z - q[:, 0, 1]) / (q[:, 1, 1] - q[:, 0, 1])
                        self.y[i, j] = max(self.y[i, j], np.abs(q[:, 0, 0] + s * (q[:, 1, 0] - q[:, 0, 0])).max())

    def at(self, draught, trim=0.0):
        """Afloat at a level draught (at x = 205; `trim`: mm down at the bow per mm along):
        displacement (g), centre of buoyancy (x, z), BM across and along, waterplane."""
        level = draught + trim * (self.x - 205.0)
        wet = np.clip((level[:, None] - self.z[None] + self.dz / 2) / self.dz, 0, 1)
        dv = 2 * self.y * wet * self.dx * self.dz
        v = dv.sum()
        xb, zb = (dv.sum(1) * self.x).sum() / v, (dv.sum(0) * self.z).sum() / v
        b = np.array([np.interp(l, self.z, row) for l, row in zip(level, self.y)])
        area = (2 * b * self.dx).sum()
        xf = (2 * b * self.x * self.dx).sum() / area
        return dict(mass=v * RHO, x=xb, z=zb, bm=(2 / 3 * b ** 3 * self.dx).sum() / v,
                    bml=(2 * b * (self.x - xf) ** 2 * self.dx).sum() / v, area=area, xf=xf,
                    length=self.x[b > 0].max() - self.x[b > 0].min(), beam=2 * b.max())

    def afloat(self, mass, x):
        """The draught and trim at which it carries `mass` with its centre at `x`."""
        draught, trim = 50.0, 0.0
        for _ in range(60):
            h = self.at(draught, trim)
            trim += 0.7 * (x - h["x"]) / (h["bml"])
            draught += 0.7 * (mass - h["mass"]) / (h["area"] * RHO)
        return draught, trim, self.at(draught, trim)

"""A picture of the pressure on the aeroplane's upper side, seen from above: cp.py <tag> <out.png>"""
import sys, numpy as np
import matplotlib; matplotlib.use("Agg")
import matplotlib.pyplot as plt
d = np.load(f"results/{sys.argv[1]}.surface.npz")
C, A, P = d["C"], d["A"], d["P"]
n = A / np.linalg.norm(A, axis=1)[:, None]
top = n[:, 2] < -0.3                      # area vectors point into the body: upper faces have them downward
x, y, p = C[top, 0], C[top, 1], P[top]
sz = np.linalg.norm(A[top], axis=1)
x = np.concatenate([x, x]); y = np.concatenate([y, -y]); p = np.concatenate([p, p]); sz = np.concatenate([sz, sz])     # the half model, mirrored
fig, ax = plt.subplots(figsize=(7.2, 5.4), dpi=170)
s = ax.scatter(y, -x, c=p, s=(sz / sz.min()).clip(1, 16) * 0.35, marker="s", cmap="RdBu", vmin=-1.6, vmax=1.0, linewidths=0, rasterized=True)
ax.set_aspect("equal"); ax.axis("off")
cb = fig.colorbar(s, ax=ax, shrink=0.6, pad=0.02); cb.set_label("pressure coefficient (red: suction, blue: pressure)")
cb.outline.set_visible(False)
fig.savefig(sys.argv[2], bbox_inches="tight", facecolor="white")

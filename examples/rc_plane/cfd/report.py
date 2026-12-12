"""The aeroplane's stability, control and performance from the runs in results/, as numbers (report.json)
and plots (plots/*.png)."""
import json, math, os, numpy as np
import matplotlib; matplotlib.use("Agg")
import matplotlib.pyplot as plt
from analyze import load, RHO, S, C, B, W, XCG, XLE, V

os.makedirs("plots", exist_ok=True)
INK, ACC, WEAK, RED = "#1f2430", "#1d4ed8", "#6b7280", "#b91c1c"
plt.rcParams.update({"font.size": 11, "axes.spines.top": False, "axes.spines.right": False, "axes.edgecolor": WEAK,
                     "axes.labelcolor": INK, "xtick.color": WEAK, "ytick.color": WEAK, "axes.grid": True,
                     "grid.color": "#e5e7eb", "grid.linewidth": 0.8, "figure.dpi": 150, "savefig.bbox": "tight"})

sweep = sorted((load(t) for t in ["v2_a-2", "v2_a2", "v2_a5", "v2_a9", "v2_a12"]), key=lambda r: r["alpha"])
al = np.array([r["alpha"] for r in sweep]); CL = np.array([r["CL"] for r in sweep])
CD = np.array([r["CD"] for r in sweep]); Cm = np.array([r["Cm"] for r in sweep])
lin = al <= 5.5
CLa, CL0 = np.polyfit(al[lin], CL[lin], 1)            # per degree
Cma, Cm0 = np.polyfit(al[lin], Cm[lin], 1)
margin = -Cma / CLa                                   # static margin, fraction of the chord
x_np = XCG + margin * C * 1000                        # neutral point, mm aft of the firewall
np_mac = (x_np - XLE) / (C * 1000) * 100
# the polar in the attached range: CD = CD0 + k CL^2
k, CD0 = np.polyfit(CL[lin] ** 2, CD[lin], 1)
CLmax = CL.max()

up, dn, base = load("v2eup_a2"), load("v2edn_a2"), next(r for r in sweep if r["alpha"] == 2)
Cm_de = (dn["Cm"] - up["Cm"]) / 30.0                  # per degree, trailing edge down positive
CL_de = (dn["CL"] - up["CL"]) / 30.0
Cm_de_up = (up["Cm"] - base["Cm"]) / -15.0

def trim(v, aft=0.0):
    """Angle of attack and elevator (deg) that carry the weight at speed v with no pitching moment; `aft`:
    with the centre of gravity that many mm further aft than simulated (the moment moves with the lift)."""
    q = 0.5 * RHO * v * v
    s = aft / (C * 1000)
    A = np.array([[CLa, CL_de], [Cma + s * CLa, Cm_de + s * CL_de]]); b = np.array([W / (q * S) - CL0, -(Cm0 + s * CL0)])
    a, de = np.linalg.solve(A, b)
    return a, de, W / (q * S)

AFT = 249.2 - XCG          # the battery moved to the back of its bay: the model's new centre of gravity
v_stall = math.sqrt(2 * W / (RHO * S * CLmax))
v_stall_hand = math.sqrt(2 * W / (RHO * S * 1.2))
vs = np.linspace(max(v_stall, 7.5), 22, 60)
tr = np.array([trim(v) for v in vs])
cl = tr[:, 2]; cd = CD0 + k * cl ** 2
drag = 0.5 * RHO * vs ** 2 * S * cd
power = drag * vs
ld = cl / cd
i_ld, i_p = ld.argmax(), power.argmin()

side = load("full_b6"); rud = load("frud_a2"); ail = load("fail_a2")
Cn_b, Cl_b, CY_b = side["Cn"] / 6, side["Cl"] / 6, side["CY"] / 6          # per degree of sideslip
Cn_dr, Cl_dr = rud["Cn"] / 15, rud["Cl"] / 15
Cl_da, Cn_da = ail["Cl"] / 15, ail["Cn"] / 15
# roll: damping of a rectangular wing from its lift slope (strip theory), and the steady rate at full aileron
Clp = -(CLa * 180 / math.pi) / 6 * (1 + 3 * 1.0) / (1 + 1.0) / 2      # -a/6 * (1+3λ)/(1+λ) / 2 ... λ = 1 -> -a/6
Clp = -(CLa * 180 / math.pi) / 6
throws = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "calc.json")))["throws"]
roll_rate = lambda v: abs(Cl_da * throws["aileron"]["deg"] / Clp) * 2 * v / B * 180 / math.pi     # deg/s
slip_per_rudder = -Cn_dr / Cn_b                                           # deg of sideslip held per deg of rudder

out = dict(
    speed_ms=V, reynolds=round(V * C / 1.5e-5),
    CL_alpha_per_deg=round(CLa, 4), CL_alpha_per_rad=round(CLa * 180 / math.pi, 2), CL0=round(CL0, 3),
    Cm_alpha_per_deg=round(Cma, 4), Cm0=round(Cm0, 3), static_margin_percent=round(100 * margin, 1),
    neutral_point_percent_mac=round(np_mac, 1), cg_percent_mac=round((XCG - XLE) / (C * 1000) * 100, 1),
    CD0=round(CD0, 4), k=round(k, 4), oswald=round(1 / (math.pi * (B * B / S) * k), 2), CLmax_cfd=round(CLmax, 2),
    stall_ms_cfd=round(v_stall, 1), stall_ms_at_CL_1_2=round(v_stall_hand, 1),
    best_glide=dict(ratio=round(ld[i_ld], 1), speed_ms=round(vs[i_ld], 1), sink_ms=round(vs[i_ld] / ld[i_ld], 2)),
    min_power=dict(speed_ms=round(vs[i_p], 1), watts=round(power[i_p], 1), sink_ms=round(power[i_p] / W, 2)),
    cruise_12=dict(alpha=round(trim(12)[0], 1), elevator=round(trim(12)[1], 1), CL=round(trim(12)[2], 2),
                   drag_N=round(float(np.interp(12, vs, drag)), 2), power_W=round(float(np.interp(12, vs, power)), 1)),
    elevator=dict(Cm_per_deg=round(Cm_de, 4), CL_per_deg=round(CL_de, 4), Cm_per_deg_up_only=round(Cm_de_up, 4),
                  to_trim_at_stall=round(trim(v_stall)[1], 1), throw_deg=throws["elevator"]["deg"]),
    lateral=dict(Cn_beta_per_deg=round(Cn_b, 5), Cl_beta_per_deg=round(Cl_b, 5), CY_beta_per_deg=round(CY_b, 4),
                 Cn_rudder_per_deg=round(Cn_dr, 5), Cl_aileron_per_deg=round(Cl_da, 5), Cn_aileron_per_deg=round(Cn_da, 5),
                 Cl_p=round(Clp, 3), roll_rate_deg_s_at_12=round(roll_rate(12)), sideslip_per_deg_rudder=round(slip_per_rudder, 2)),
    cg_moved=dict(aft_mm=AFT, cg_percent_mac=round((XCG + AFT - XLE) / (C * 1000) * 100, 1),
                  static_margin_percent=round(100 * margin - AFT / (C * 10), 1),
                  elevator_at_12=round(trim(12, AFT)[1], 1), elevator_at_stall=round(trim(v_stall, AFT)[1], 1),
                  elevator_at_8=round(trim(8, AFT)[1], 1), elevator_at_8_before=round(trim(8)[1], 1),
                  neutral_trim_speed_before=round(math.sqrt(2 * W / (RHO * S * (-(Cm0 - Cma / CLa * CL0) / (Cma / CLa)))), 1)),
    drift={r["alpha"]: {k_: round(v_, 4) for k_, v_ in r["drift"].items()} for r in sweep},
)
json.dump(out, open("report.json", "w"), indent=1)
print(json.dumps(out, indent=1))

# ---- plots
fig, ax = plt.subplots(1, 2, figsize=(9.2, 3.6))
a_fit = np.linspace(al.min(), 6, 10)
ax[0].plot(a_fit, CL0 + CLa * a_fit, color=WEAK, lw=1, ls="--")
ax[0].plot(al, CL, "o-", color=ACC, lw=2)
ax[0].set_xlabel("angle of attack of the fuselage (°)"); ax[0].set_ylabel("lift coefficient")
ax[0].set_title("Lift", loc="left", color=INK, fontsize=12, fontweight="bold")
ax[1].axhline(0, color=WEAK, lw=0.8)
ax[1].plot(a_fit, Cm0 + Cma * a_fit, color=WEAK, lw=1, ls="--")
ax[1].plot(al, Cm, "o-", color=ACC, lw=2)
ax[1].set_xlabel("angle of attack of the fuselage (°)"); ax[1].set_ylabel("pitching moment coefficient")
ax[1].set_title("Pitch about the CG: falling = stable", loc="left", color=INK, fontsize=12, fontweight="bold")
fig.tight_layout(); fig.savefig("plots/lift_pitch.png"); plt.close(fig)

fig, ax = plt.subplots(1, 2, figsize=(9.2, 3.6))
ax[0].plot(vs, drag, color=ACC, lw=2)
ax[0].axvline(v_stall, color=RED, lw=1, ls=":"); ax[0].text(v_stall + 0.15, drag.max() * 0.97, "stall (CFD)", color=RED, fontsize=9, va="top")
ax[0].plot(vs[i_ld], drag[i_ld], "o", color=INK); ax[0].annotate(f"best glide {ld[i_ld]:.1f} : 1\nat {vs[i_ld]:.1f} m/s", (vs[i_ld], drag[i_ld]), textcoords="offset points", xytext=(10, 14), fontsize=9, color=INK)
ax[0].set_xlabel("speed (m/s)"); ax[0].set_ylabel("drag in level flight (N)"); ax[0].set_ylim(0, None)
ax[0].set_title("Drag", loc="left", color=INK, fontsize=12, fontweight="bold")
ax[1].plot(vs, power, color=ACC, lw=2)
ax[1].plot(vs[i_p], power[i_p], "o", color=INK); ax[1].annotate(f"least power {power[i_p]:.0f} W\nat {vs[i_p]:.1f} m/s", (vs[i_p], power[i_p]), textcoords="offset points", xytext=(10, 14), fontsize=9, color=INK)
ax[1].axvline(v_stall, color=RED, lw=1, ls=":")
ax[1].set_xlabel("speed (m/s)"); ax[1].set_ylabel("power to hold level flight (W, at the airframe)"); ax[1].set_ylim(0, None)
ax[1].set_title("Power required", loc="left", color=INK, fontsize=12, fontweight="bold")
fig.tight_layout(); fig.savefig("plots/drag_power.png"); plt.close(fig)

fig, ax = plt.subplots(figsize=(4.8, 3.6))
ax.axhline(0, color=WEAK, lw=0.8)
ax.plot(vs, tr[:, 1], color=WEAK, lw=1.6, ls="--", label="CG at 28 % (as first designed)")
ax.plot(vs, [trim(v, AFT)[1] for v in vs], color=ACC, lw=2, label="CG at 30 % (battery moved aft)")
ax.legend(frameon=False, fontsize=9, loc="center right")
ax.axhspan(-throws["elevator"]["deg"], -30, color=RED, alpha=0.08, lw=0)
ax.set_ylim(min(-throws["elevator"]["deg"] - 2, tr[:, 1].min() - 2), max(4, tr[:, 1].max() + 2))
ax.text(vs[-1], -throws["elevator"]["deg"] + 0.5, "full up elevator below here", color=RED, fontsize=9, ha="right", va="bottom")
ax.set_xlabel("speed (m/s)"); ax.set_ylabel("elevator to trim (°, up is negative)")
ax.set_title("Elevator needed to fly level", loc="left", color=INK, fontsize=12, fontweight="bold")
fig.tight_layout(); fig.savefig("plots/trim.png"); plt.close(fig)

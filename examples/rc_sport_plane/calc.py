"""The sums a builder does, from the built model: mass and balance, neutral point, stall, thrust, currents, throws.

    python3 calc.py          # after rc_sport_plane.py; prints the table and writes calc.json

Printed and cut parts are weighed as modelled. Bought components are weighed by what such parts weigh with their
leads (WEIGHED below), not by the library's outline times a density, which is far off for a battery or a controller.
"""
import json, math, os
from common import HERE
import pod as P
import tail as T
import wing as W

WEIGHED = {"motor": 56.0, "esc": 30.0, "battery": 180.0, "receiver": 15.0, "servo": 9.0, "propeller": 14.0}      # g
EXTRAS = [("servo leads, plugs", 14.0, 40.0), ("glue, tape", 8.0, -80.0)]           # g, and where along x
RHO, G = 1.225, 9.81
CL_MAX = 1.15            # flat-bottomed section, 12 %, at Reynolds numbers about 1e5
THRUST_G, AMPS = 720.0, 13.0      # static, 2212 about 1000 rpm/V, 9x6, 11.1 V (typical of makers' tables; not measured)
SPAN = 2 * (2 * W.PANEL)


def surfaces():
    c0, c1 = 200.0, 140.0
    inner, outer = W.PANEL * c0, W.PANEL * (c0 + c1) / 2          # one half; the round tip taken off below
    tip = 80.0 ** 2 * (1 - math.pi / 4)
    S = 2 * (inner + outer - tip)
    taper = c1 / c0
    mac_o = 2 / 3 * c0 * (1 + taper + taper ** 2) / (1 + taper)
    mac = (inner * c0 + outer * mac_o) / (inner + outer)
    ac = -W.TE + 0.75 * mac                                       # (the trailing edge is straight)
    root, end = 100.0, 75.0
    St = T.SPAN * (root + end) / 2 - 35.0 ** 2 * (1 - math.pi / 4)
    mac_t = 2 / 3 * root * (1 + 0.75 + 0.5625) / 1.75
    return S, mac, ac, St, mac_t


def main():
    raw = json.load(open(os.path.join(HERE, ".workpiece-built", "rc_sport_plane.wpc.json")))
    raw = raw.get("raw", raw)
    rows = []
    for p in raw["placed"]:
        if not p.get("bodies") or not p.get("mass"):
            continue
        vol = sum(b["volume"] for b in p["bodies"])
        c = [sum(b["centre"][k] * b["volume"] for b in p["bodies"]) / vol for k in range(3)]
        name = p["name"].split("/")[-1]
        m = next((v for k, v in WEIGHED.items() if name == k or (k == "servo" and name.endswith("_servo"))), p["mass"] * 1000)
        rows.append((p["name"], m, c[0], c[2]))
    for n, m, x in EXTRAS:
        rows.append((n, m, x, -15.0))
    M = sum(r[1] for r in rows)
    x = sum(r[1] * r[2] for r in rows) / M
    z = sum(r[1] * r[3] for r in rows) / M
    S, mac, ac, St, mac_t = surfaces()
    Sh, arm = 2 * St, ac - (T.PIVOT_X - 70 + 0.75 * mac_t)
    Sv, arm_v = St, ac - (T.FIN_X - 70 + 0.75 * mac_t)
    Vh, Vv = Sh * arm / (S * mac), Sv * arm_v / (S * SPAN)
    slope = lambda A: 2 * math.pi * A / (2 + math.sqrt(4 + A * A * 1.0))
    AR, ARt = SPAN ** 2 / S, (2 * T.SPAN + 7) ** 2 / Sh
    downwash = 2 * slope(AR) / (math.pi * AR)
    np = 0.25 + 0.9 * Vh * slope(ARt) / slope(AR) * (1 - downwash)
    cg = (ac + 0.25 * mac - x) / mac
    stall = math.sqrt(2 * M / 1000 * G / (RHO * S * 1e-6 * CL_MAX))
    pitch_speed = 6 * 0.0254 * 8500 / 60
    batt = next(r for r in rows if r[0] == "battery")
    want = np - 0.10
    # Bending: 5 g, half the lift on each half wing, its middle 45 % out.
    M_root = 5 * M / 1000 * G / 2 * 0.45 * SPAN / 2
    W_tube = math.pi / 32 * (10 ** 4 - 8 ** 4) / 10
    hover = dict(
        mass_g=round(M), cg_x_mm=round(x, 1), cg_z_mm=round(z, 1), cg_percent_mac=round(100 * cg, 1),
        neutral_point_percent_mac=round(100 * np, 1), static_margin_percent=round(100 * (np - cg), 1),
        battery_x_mm=round(batt[2], 1), battery_x_for_10_percent_margin=round(batt[2] + (ac + (0.25 - want) * mac - x) * M / batt[1], 1),
        span_mm=round(SPAN), wing_area_dm2=round(S / 1e4, 2), mean_chord_mm=round(mac, 1), aspect=round(AR, 2),
        wing_loading_g_dm2=round(M / (S / 1e4), 1), stall_m_s=round(stall, 1), pitch_speed_m_s=round(pitch_speed, 1),
        tail_area_dm2=round(Sh / 1e4, 2), tail_volume=round(Vh, 2), fin_volume=round(Vv, 3),
        thrust_to_weight=round(THRUST_G / M, 2), full_throttle_A=AMPS,
        minutes_full=round(2.2 * 0.8 / AMPS * 60, 1), minutes_mixed=round(2.2 * 0.8 / (0.4 * AMPS) * 60, 1),
        spar_stress_at_5g_MPa=round(M_root / W_tube, 0))
    for k, v in hover.items():
        print(f"{k:34} {v}")
    groups = {}
    for n, m, *_ in rows:
        groups[n] = groups.get(n, 0) + m
    for n, m, xx, _ in sorted(rows, key=lambda r: -r[1])[:22]:
        print(f"  {n:34} {m:6.1f} g  at x {xx:7.1f}")
    json.dump(hover, open(os.path.join(HERE, "calc.json"), "w"), indent=1)
    return hover


if __name__ == "__main__":
    main()

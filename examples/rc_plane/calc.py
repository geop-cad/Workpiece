"""The numbers that say whether it flies: from the built model's mass properties (each placed part's bodies,
their volumes and centres, weighed by their materials) plus what the model does not hold (covering, glue,
CA hinges). Run after `python3 rc_plane.py plane`; writes calc.json and prints the table for the README."""
import json
import math
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import design as D
import bought as B
import linkage as K
import parts_print as PP

# Not in the model (g, and where its weight acts, x / z aircraft): iron-on film 60 g/m2 (wing both faces + 10 %
# overlaps, tail, fuselage), glue (aliphatic + CA + epoxy, by experience about 6 % of the airframe), CA hinges,
# servo extension leads' plugs, velcro battery strap.
WING_FILM = 2 * D.S_WING / 100 * 1.1 * 60
TAIL_FILM = 2 * (D.S_STAB + D.S_FIN) / 100 * 1.1 * 60
FUSE_FILM = 0.20 * 60
EXTRAS = [("film, wing", WING_FILM, D.X_LE + 0.42 * D.CHORD, 8.0),
          ("film, tail", TAIL_FILM, 720.0, 20.0),
          ("film, fuselage", FUSE_FILM, 380.0, -45.0),
          ("glue (airframe)", 30.0, 330.0, -30.0),
          ("CA hinges (12)", 2.0, 600.0, 0.0),
          ("velcro strap, extension plugs", 6.0, 90.0, -70.0)]

THRUST_G = 880.0          # static thrust, 2212 1000 KV, APC 10x4.7SF, 3S (makers' test tables: 850 - 920 g at 17 A)
CL_MAX = 1.2              # Clark Y at Re 1.5e5, flaps none
RHO = 1.225


def mass_properties(report_json):
    raw = json.load(open(report_json))
    raw = raw.get("raw", raw)
    total, mx, mz = 0.0, 0.0, 0.0
    rows = []
    for p in raw["placed"]:
        m = p.get("mass") or 0.0
        if not m or not p.get("bodies"):
            continue
        vol = sum(b["volume"] for b in p["bodies"]) or 1.0
        for b in p["bodies"]:
            mb = m * b["volume"] / vol * 1000.0
            total += mb
            mx += mb * b["centre"][0]
            mz += mb * b["centre"][2]
        rows.append((p["name"], m * 1000.0, sum(b["centre"][0] * b["volume"] for b in p["bodies"]) / vol))
    return total, mx, mz, rows, raw


def main(report_json):
    m_model, mx, mz, rows, raw = mass_properties(report_json)
    m_extra = sum(e[1] for e in EXTRAS)
    mx += sum(e[1] * e[2] for e in EXTRAS)
    mz += sum(e[1] * e[3] for e in EXTRAS)
    M = m_model + m_extra
    xcg, zcg = mx / M, mz / M
    cg_mac = (xcg - D.X_LE) / D.MAC
    # The battery's place for the target CG (it slides in its bay: X_BATT 4 .. 40).
    batt = B.LIPO["mass"]
    x_batt_target = D.X_BATT + (D.X_CG_TARGET - xcg) * M / batt
    loading = M / D.S_WING
    v_stall = math.sqrt(2 * M / 1000 * 9.81 / (RHO * D.S_WING / 100 * CL_MAX))
    tw = THRUST_G / M
    # Gear: the mains' contact ahead of the CG (tip-back angle), the three-point attitude, prop clearance.
    x_axle, z_ground = D.X_GEAR, D.Z_GROUND
    tipback = math.degrees(math.atan((xcg - x_axle) / (zcg - z_ground)))
    skid_x, skid_z = 760.0, D.bottom_z(760.0) - 3.0 - 14.0
    attitude = math.degrees(math.atan((skid_z - z_ground) / (skid_x - x_axle)))
    prop_clear = (D.THRUST_Z - B.PROP["d"] / 2) - z_ground
    # Throws: each surface's deflection for ±40 deg at the servo (the arm's 10 mm hole).
    throws = {}
    for name, horn, hinge_pt, hinge_ax, chord in (
            ("aileron", K.horn_aileron("r")[1], (D.X_HINGE + D.HINGE_GAP / 2, 0.0, D.WEB_H / 2), (0, 1, 0), D.CHORD - D.X_HINGE),
            ("elevator", K.horn_elevator()[1], (D.X_ELEV_HINGE, 0.0, D.Z_STAB + D.TAIL_T / 2), (0, 1, 0), D.ELEV_CHORD),
            ("rudder", K.horn_rudder()[1], (D.X_RUDDER_HINGE, 0.0, 0.0), (0, 0, 1), D.RUDDER_CHORD)):
        a, hh = K.ARM_R[name], K.HORN_HEIGHT[name]
        deg, lever = K.throw(a, horn, hinge_pt, hinge_ax, h=hh)
        throws[name] = dict(deg=round(deg, 1), lever=round(lever, 1), arm=a, horn=hh,
                            te_mm=round(chord * math.sin(math.radians(deg)), 1),
                            low_rate_deg=round(K.throw(a, horn, hinge_pt, hinge_ax, 25.0, h=hh)[0], 1))
    cables = [dict(name=c["name"], label=c["label"], kind=c["kind"], length=round(c["length"]), plugs=c["plugs"])
              for c in raw.get("cables", [])]
    out = dict(mass_model_g=round(m_model, 1), mass_extras_g=round(m_extra, 1), auw_g=round(M, 1),
               x_cg=round(xcg, 1), z_cg=round(zcg, 1), cg_percent_mac=round(100 * cg_mac, 1),
               cg_target_percent_mac=100 * D.CG_TARGET, x_cg_target=D.X_CG_TARGET,
               x_batt=D.X_BATT, x_batt_for_target=round(x_batt_target, 1),
               wing_area_dm2=round(D.S_WING, 2), aspect=round(D.ASPECT, 2), mac=D.MAC,
               wing_loading_g_dm2=round(loading, 1), stall_ms=round(v_stall, 1),
               stab_area_dm2=round(D.S_STAB, 2), fin_area_dm2=round(D.S_FIN, 2), l_h=round(D.L_H), l_v=round(D.L_V),
               V_h=round(D.V_H, 3), V_v=round(D.V_V, 4), thrust_g=THRUST_G, thrust_to_weight=round(tw, 2),
               tipback_deg=round(tipback, 1), three_point_deg=round(attitude, 1), prop_clearance_level_mm=round(prop_clear),
               throws=throws, cables=cables, extras=[(e[0], round(e[1], 1)) for e in EXTRAS],
               parts=sorted([(n, round(m, 1), round(x, 1)) for n, m, x in rows], key=lambda r: -r[1]))
    json.dump(out, open(os.path.join(HERE, "calc.json"), "w"), indent=1)
    for k, v in out.items():
        if k not in ("parts", "cables", "extras"):
            print(f"{k}: {v}")
    for c in cables:
        print(f"cable {c['label']}: {c['length']} mm ({c['kind']})")
    return out


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, ".workpiece-built", "rc_plane.wpc.json"))

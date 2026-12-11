"""bom.json: the made parts (file, material, process, stock, mass each), the bought parts (maker's class or
standard, designation, quantity) and the cables with their cut lengths. Run after rc_plane.py and calc.py."""
import json
import math
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import design as D
import bought as B
import parts_gear as G

LASER = "laser cut"
PRINT = "3D printed (FDM, PETG)"
MADE = [  # file, qty, process, stock
    ("rib", 2 * D.N_RIBS, LASER, "balsa 3 x 100 x 1000, medium (8 ribs a sheet)"),
    ("leading_edge", 2, "planed and sanded to a template", "balsa 12 x 18 x 600 strip, medium-hard"),
    ("web", 2, LASER, "balsa 3 x 100 x 1000 (strips 12,7 wide)"),
    ("trailing_edge", 2, "cut to length", "balsa aileron stock 12,7 x 50 x 1000"),
    ("aileron", 2, "cut to length, V nose planed", "balsa aileron stock 12,7 x 50 x 1000"),
    ("spar", 2, "cut to length (saw / cut-off disc)", "carbon tube 10 x 8 x 1000 pultruded"),
    ("joiner", 1, "cut to length, sanded to fit", "carbon tube 8 x 6 x 1000 pultruded"),
    ("bolt_plate", 1, LASER, "birch ply 3 x 300 x 600"),
    ("dowel", 1, "cut to length, ends chamfered", "beech dowel Ø6 x 1000"),
    ("side_r", 1, LASER, "lite-ply 3 x 300 x 900 (or 152 x 1220)"),
    ("side_l", 1, LASER, "lite-ply 3 x 300 x 900 (or 152 x 1220)"),
    ("f1", 1, LASER, "birch ply 3 x 300 x 600"),
    ("f2", 1, LASER, "lite-ply 3 x 300 x 900"),
    ("f3", 1, LASER, "lite-ply 3 x 300 x 900"),
    ("f4", 1, LASER, "lite-ply 3 x 300 x 900"),
    ("f5", 1, LASER, "birch ply 3 x 300 x 600"),
    ("bottom_front", 1, LASER, "birch ply 3 x 300 x 600"),
    ("bottom_rear", 1, LASER, "lite-ply 3 x 300 x 900"),
    ("nose_deck", 1, LASER, "lite-ply 3 x 300 x 900"),
    ("top_deck", 1, LASER, "lite-ply 3 x 300 x 900"),
    ("stab", 1, LASER, "balsa 5 x 100 x 1000 light, edge-glued to width"),
    ("elevator", 1, LASER, "balsa 5 x 100 x 1000 light"),
    ("fin", 1, LASER, "balsa 5 x 100 x 1000 light, edge-glued to width"),
    ("rudder", 1, LASER, "balsa 5 x 100 x 1000 light"),
    ("gear_wire", 1, "bent cold (wire bender)", f"music wire Ø3, cut {math.ceil(G.wire_length() + 6)}"),
    ("motor_mount", 1, PRINT, "PETG filament 1,75"),
    ("servo_tray", 1, PRINT, "PETG filament 1,75"),
    ("aileron_mount", 2, PRINT, "PETG filament 1,75"),
    ("horn", 3, PRINT, "PETG filament 1,75"),
    ("horn_tall", 1, PRINT, "PETG filament 1,75"),
    ("gear_strap", 2, PRINT, "PETG filament 1,75"),
    ("bolt_block", 1, PRINT, "PETG filament 1,75 + 2 x M5 heat-set inserts"),
    ("dowel_block", 1, PRINT, "PETG filament 1,75"),
    ("tail_skid", 1, PRINT, "PETG filament 1,75"),
]
BOUGHT = [  # file or None, qty, maker's class / standard, designation
    ("motor", 1, B.MOTOR["name"], "brushless outrunner 2212, 1000 KV, 3.17 shaft, M6 prop adapter, 4 x M3 on 16/19"),
    ("propeller", 1, B.PROP["name"], "10 x 4.7 slow-flyer, reamed to the adapter"),
    ("esc", 1, B.ESC["name"], "30 A brushless ESC, 2-4S, 5 V 2 A linear BEC, XT60 + 3.5 mm bullets"),
    ("lipo", 1, B.LIPO["name"], "3S1P 2200 mAh 25C, XT60"),
    ("receiver", 1, B.RX["name"], "6-channel 2.4 GHz receiver (CH1 right aileron, CH2 elevator, CH3 throttle, "
                                  "CH4 rudder, CH5 left aileron)"),
    ("servo", 4, B.SERVO["name"], "9 g analogue micro servo, 250 lead, with arms and screws"),
    ("servo_arm", 4, "with the servo", "single arm, outer hole 10 from the axis, opened to Ø1,8"),
    ("wheel", 2, B.WHEEL["name"], "65 x 22 foam wheel, Ø3,2 bore"),
    ("collar", 2, B.COLLAR["name"], "wheel collar 3 mm with M3 set screw"),
    ("ball_link", 4, B.BALL_LINK["name"], "M2 ball link, ball Ø4,8 (the pushrods' horn ends)"),
    ("ball_stud", 4, B.BALL_LINK["name"], "M2 ball stud with nut, through the horn's Ø2,1 hole"),
    (None, 2, "ISO 4017 (nylon 6.6)", "hex screw M5 x 30, wing bolts"),
    (None, 2, "heat-set insert", "M5 x 8, OD 6,4 (in the bolt block)"),
    (None, 4, "ISO 4762", "socket screw M3 x 12 (motor mount to firewall)"),
    (None, 4, "ISO 7089", "washer M3 (behind the firewall)"),
    (None, 8, "ISO 10511 (nyloc) / ISO 4032", "nut M3 (firewall 4, gear straps 4)"),
    (None, 4, "ISO 4762", "socket screw M3 x 6 (motor to mount)"),
    (None, 4, "ISO 4762", "socket screw M3 x 16 (gear straps)"),
    (None, 12, "CA hinge", "25 x 20 x 0,3 polyester CA hinge (ailerons 2 x 3, elevator 4, rudder 2)"),
    (None, 2, "servo extension lead", "JR, 300 long (aileron servos to the receiver)"),
    (None, 1, "hook-and-loop strap", "20 x 250 battery strap + 50 x 50 pad"),
    (None, 1, "iron-on film", "polyester covering film, 60 g/m2, 2 rolls 2 m x 0,64 m"),
]


def mass_of(name):
    try:
        raw = json.load(open(os.path.join(HERE, ".workpiece-built", f"{name}.wpc.json")))["raw"]
        return round(raw["mass"] * 1000, 1)
    except (OSError, KeyError, TypeError):
        return None


def main():
    calc = json.load(open(os.path.join(HERE, "calc.json")))
    made = []
    for name, qty, process, stock in MADE:
        raw = json.load(open(os.path.join(HERE, ".workpiece-built", f"{name}.wpc.json")))["raw"]
        made.append(dict(file=f"{name}.wpc", drawing=f"{name}.wpc.views/drawing.pdf", qty=qty,
                         material=(raw.get("masses") or [{}])[0].get("material"), process=process, stock=stock,
                         mass_g=round(raw["mass"] * 1000, 1)))
    bought = []
    for name, qty, maker, designation in BOUGHT:
        e = dict(qty=qty, maker_or_standard=maker, designation=designation)
        if name:
            e["file"] = f"{name}.wpc"
            e["mass_g"] = mass_of(name)
        bought.append(e)
    for n in ("aileron", "elevator", "rudder"):
        bought.append(dict(qty=2 if n == "aileron" else 1, maker_or_standard="music wire Ø1,6 (EN 10270-1 SH)",
                           designation=f"pushrod {n}, Z-bend at the servo, M2 thread rolled at the ball link's end",
                           file=f"pushrod_{n}.wpc", cut_length_mm=round(json.load(open(os.path.join(
                               HERE, ".workpiece-built", f"pushrod_{n}.wpc.json")))["raw"]["extent"][1][2] + 8)))
    cables = [dict(label=c["label"], kind=c["kind"], cut_length_mm=c["length"], plugs=c["plugs"]) for c in calc["cables"]]
    out = dict(product="rc_plane: 1180 span high-wing electric trainer, 4 channels",
               all_up_mass_g=calc["auw_g"], made=made, bought=bought, cables=cables,
               not_modelled=calc["extras"])
    json.dump(out, open(os.path.join(HERE, "bom.json"), "w"), indent=1, ensure_ascii=False)
    print(f"bom.json: {len(made)} made parts ({sum(m['qty'] for m in made)} pieces), {len(bought)} bought lines, "
          f"{len(cables)} cables")


if __name__ == "__main__":
    main()

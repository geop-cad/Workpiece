"""A single-boiler home espresso machine, made to be built in a small workshop.

    python3 espresso_machine.py               every part (built and verified), the assembly, bom.json
    python3 espresso_machine.py boiler        one part alone (built and verified)
    python3 espresso_machine.py parts         every part alone
    python3 espresso_machine.py asm           the assembly (its parts are built first), bom.json, wiring.md
    python3 espresso_machine.py final         the assembly, the ray-traced render.png and the film

The numbers are in design.py (`python3 design.py` prints the calculations); the parts in
turned.py, sheetmetal.py and bought.py; the assembly, its wires and tubes in assembly.py.
"""
import json
import sys
import time

from common import *  # noqa: F401,F403
import turned
import sheetmetal
import bought
import assembly

PARTS = {}
PARTS.update(turned.PARTS)
PARTS.update(sheetmetal.PARTS)
PARTS.update(bought.PARTS)

# How each made part is made, and from what.
MADE = {
    "boiler": ("turned (CNC lathe), 4 holes drilled on a mill; M76x1,5 single-point cut", "CW614N round bar Ø110 x 115"),
    "lid": ("turned; ports drilled and tapped on a mill", "CW614N round bar Ø90 x 35"),
    "group": ("turned; bayonet notches and port flat milled", "CW614N round bar Ø110 x 57"),
    "portafilter": ("turned; ears and handle flat milled; chrome plated", "CW614N round bar Ø95 x 52"),
    "handle": ("turned", "POM-C round bar Ø35 x 115"),
    "spout": ("turned; M10x1 die-cut; chrome plated", "CW614N round bar Ø16 x 32"),
    "foot": ("turned", "POM-C round bar Ø32 x 18 (4 off)"),
    "dip_tube": ("cut and deburred", "1.4404 tube 6 x 1 x 86"),
    "base": ("laser cut, press-brake bent, 8 rivet nuts set", "1.4301 sheet 1,5 (flat 300 x 283)"),
    "frame": ("laser cut, press-brake bent (4 bends), 4 rivet nuts set", "1.4301 sheet 2,0 (flat 289 x 384)"),
    "cover": ("laser cut, press-brake bent, brushed", "1.4301 sheet 1,0 (flat 985 x 300)"),
    "front": ("laser cut, press-brake bent, 4 rivet nuts set", "1.4301 sheet 1,0"),
    "back": ("laser cut, press-brake bent (3 bends), 4 rivet nuts set", "1.4301 sheet 1,0"),
    "tank": ("laser cut, bent, corners TIG welded, leak tested", "1.4301 sheet 1,0"),
    "tray": ("laser cut, bent, corners TIG welded", "1.4301 sheet 1,0"),
    "grate": ("laser cut, bent", "1.4301 sheet 1,5"),
    "tank_lid": ("laser cut, bent", "1.4301 sheet 1,0"),
    "pump_bracket": ("laser cut, bent", "1.4301 sheet 1,5"),
}


def build_one(name):
    materials()
    t = time.time()
    p = PARTS[name]()
    problems = p.verify(out(name))
    print(f"{name}: {time.time() - t:.1f} s, mass {p.report.mass_total}")
    return p, problems


def bom(A, rep):
    """bom.json: the made parts (file, material, process, stock, mass), the bought ones (maker,
    designation, quantity), the standard parts, the cables and tubes with their cut lengths;
    and wiring.md, the wiring and tube list."""
    placed = rep.placed
    count = lambda id: sum(1 for q in placed if q["name"] == id or q["name"].startswith(id + "s/"))
    files = {}
    for q in placed:
        if q.get("file"):
            files.setdefault(q["file"], []).append(q)
    # How many of each part file: each placing and the copies its part patterns make.
    qty_of = {}
    for id, (part, _, _) in A.where.items():
        qty_of[part.file] = qty_of.get(part.file, 0) + count(id)
    pf = {"portafilter.wpc": 1, "handle.wpc": 1, "spout.wpc": 1, "basket.wpc": 1}   # (in the subassembly)
    made, buy, std = [], {}, {}
    for name, (process, stock) in MADE.items():
        f = name + ".wpc"
        part = A.parts.get(name) or PARTS[name]()
        mass = next((q["mass"] for q in files.get(f, [])), None)
        if mass is None:
            mass = part.build(out(name)).mass_total
        made.append(dict(file=f, title=part.title, material=part.material, process=process, stock=stock,
                         mass_kg=round(mass or 0.0, 4), quantity=qty_of.get(f, 0) + pf.get(f, 0)))
    for f, (maker, des) in bought.BOUGHT.items():
        qty = qty_of.get(f + ".wpc", 0) + pf.get(f + ".wpc", 0)
        if qty and f != "rivnut":       # (the rivet nuts are set into the sheet parts: sundries)
            buy[f] = dict(maker=maker, designation=des, quantity=qty)
    for st in A.a.recipe()["steps"]:
        if isinstance(st, dict) and st.get("op") == "StandardPart":
            a = st["args"]
            key = f'{a["kind"]} {a["size"]}' + (f' x {a["length"]:g}' if "length" in a else "") + " A2-70"
            std[key] = std.get(key, 0) + count(st["id"])
    std["SocketScrew M8 x 80 A2-70 (portafilter handle)"] = 1
    std["ORing 66x2 EPDM 70 (boiler lid)"] = std.pop("ORing 66x2 A2-70", 1)
    sundries = {"rivet nut M4 flat head, set into base 8, frame 4, front 4, back 4": 20,
                "rubber grommet 16/24 for 1,5 panel (pump)": 2, "bonded seal G 1/8": 4, "bonded seal G 1/2": 1,
                "PTFE washer M10 (spout)": 1, "Wago 221-500 carrier": 2, "thermal pad 62 x 45 (SSR)": 1,
                "6,3 receptacles, ring lugs M4, ferrules, cable ties": "per wiring list"}
    ends = {row[0]: (row[1], row[2]) for row in assembly.WIRES + assembly.TUBES}
    cables = []
    for c in sorted(rep.cables, key=lambda c: (c["label"][0], int(c["label"][1:]))):
        f, t = ends[c["label"]]
        cables.append({"label": c["label"], "from": f"{f[0]}.{f[1]}", "to": f"{t[0]}.{t[1]}", "kind": c["kind"],
                       "length_mm": round(c["length"]), "cut_mm": int(math.ceil(c["length"] / 10.0) * 10 + 20),
                       "ends": c["plugs"]})
    data = {"product": "single-boiler espresso machine", "mass_kg": round(rep.mass_total, 2), "made": made,
            "bought": buy, "standard": std, "sundries": sundries, "cables_and_tubes": cables}
    with open(os.path.join(HERE, "bom.json"), "w") as f:
        json.dump(data, f, indent=1, ensure_ascii=False)
    lines = ["| label | from | to | kind | laid (mm) | cut (mm) | ends |", "|---|---|---|---|---|---|---|"]
    for c in cables:
        lines.append(f'| {c["label"]} | {c["from"]} | {c["to"]} | {c["kind"]} | {c["length_mm"]} | {c["cut_mm"]} | '
                     f'{" / ".join(c["ends"])} |')
    with open(os.path.join(HERE, "wiring.md"), "w") as f:
        f.write("\n".join(lines) + "\n")
    print("bom.json, wiring.md:", len(made), "made,", len(buy), "bought,", len(std), "standard,", len(cables), "cables")


def asm(final=False):
    materials()
    A = assembly.build_asm()
    problems = A.a.verify(out("espresso_machine"), render=True)
    bom(A, A.a.report)
    if final:
        # The picture and the film once, at the end; the portafilter locked for the picture.
        L = assembly.build_asm(skip=("drawing",), locked=True)
        L.a.build(out("espresso_machine_locked"), picture=os.path.join(HERE, "render.png"), seconds=60.0, size=(1600, 1200))
        A.a.film(out("espresso_machine"), os.path.join(HERE, "assembly.mp4"))
    return problems


if __name__ == "__main__":
    what = sys.argv[1:] or ["all"]
    for w in what:
        if w in PARTS:
            build_one(w)
        elif w in ("parts", "all"):
            for n in PARTS:
                build_one(n)
        if w in ("asm", "all"):
            asm()
        elif w == "final":
            asm(final=True)

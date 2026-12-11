"""bom.json from the built assembly: made parts (file, material, process, stock, mass, quantity) and
bought parts (standard, designation, quantity). No cables: the engine's "plumbing" is the two pipe
unions (made parts) and 3 mm bore silicone tube to them.

    python bom.py        (after python assembly.py)
"""
import collections
import json

import common
from workpiece import Part

# How each made part is made and from what (the drawings say the same in their notes).
MADE = {
    "bedplate": ("milled", "aluminium plate 10, sawn 190 x 75"),
    "cylinder_support": ("milled", "aluminium flat 40 x 25 x 38"),
    "guide": ("milled, bored in place", "cast iron bar 50 x 25 x 46"),
    "pedestal": ("milled, bored", "brass flat 25 x 10 x 52"),
    "main_bush": ("turned, reamed after pressing", "bronze bar Ø14"),
    "crankshaft": ("turned between centres", "silver steel Ø10 x 65"),
    "crank_web": ("turned, holes reamed on the mill", "steel bar Ø40 x 8"),
    "crank_pin": ("turned", "silver steel Ø10 x 16"),
    "flywheel": ("turned, balanced", "cast iron disc Ø95 x 22"),
    "eccentric_sheave": ("turned in two settings (3.5 offset)", "steel bar Ø28 x 15"),
    "eccentric_strap": ("milled, bored with its cap", "bronze flat 40 x 5"),
    "eccentric_cap": ("milled, bored with the strap", "bronze flat 40 x 5"),
    "eccentric_rod": ("turned, eye flats milled", "steel bar Ø8 x 82"),
    "cylinder": ("milled, bored and lapped", "cast iron bar 40 x 40 x 46"),
    "front_cover": ("turned", "cast iron bar Ø35 x 20"),
    "rear_cover": ("turned", "cast iron bar Ø35 x 12"),
    "cover_gasket": ("punched", "compressed fibre sheet 0.5"),
    "chest_gasket": ("cut on a template", "compressed fibre sheet 0.5"),
    "steam_chest": ("milled", "brass flat 25 x 12 x 45"),
    "chest_cover": ("milled", "brass plate 3"),
    "piston_rod_gland": ("turned", "brass hexagon 10 AF"),
    "valve_rod_gland": ("turned", "brass hexagon 8 AF"),
    "union": ("turned", "brass hexagon 7 AF"),
    "piston": ("turned, lapped to the bore", "cast iron bar Ø20"),
    "piston_rod": ("turned", "stainless ground bar Ø4 h8"),
    "crosshead": ("turned, slot milled", "steel bar Ø14"),
    "conrod": ("milled (rotary table)", "steel flat 20 x 5"),
    "big_end_bush": ("turned, reamed after pressing", "bronze bar Ø10"),
    "valve_rod": ("turned", "stainless ground bar Ø3 h8"),
    "valve_rod_fork": ("milled", "steel square 8"),
    "slide_valve": ("milled, face lapped", "bronze flat 10 x 10"),
}


STANDARD = {"SocketScrew": "ISO 4762 socket head cap screw", "HexNut": "ISO 4032 hexagon nut",
            "Washer": "ISO 7089 plain washer", "DowelPin": "ISO 8734 dowel pin (m6)"}
# Bought, not modelled (no such standard part in the library; their tapped holes are on the drawings):
# Bought, modelled as simple bodies (bought_parts.py): no set screw in the standard-part library.
MODELLED = {"set_screw_m4x6": dict(standard="ISO 4029", designation="hexagon socket set screw, cup point M4 x 6",
                                   where="flywheel hub, on the shaft"),
            "set_screw_m3x3": dict(standard="ISO 4029", designation="hexagon socket set screw, cup point M3 x 3",
                                   where="eccentric sheave hub, on the shaft")}
# Bought, not modelled (consumables):
EXTRA = [dict(standard="-", designation="PTFE-graphite packing yarn 1.5 mm, 0.3 m", quantity=1, where="both glands"),
         dict(standard="-", designation="silicone tube 3 mm bore x 5 mm, 1 m", quantity=1,
              where="air / steam to the inlet union, exhaust away")]


def write(rep, standard_parts, path):
    """bom.json from the assembly's report (`rep.masses`) and the standard parts placed (kind, size,
    length per placement)."""
    made = collections.OrderedDict()
    for m in rep.masses:
        f = m.get("file") or ""
        name = f[:-4] if f.endswith(".wpc") else None
        if name in MADE:
            e = made.setdefault(name, dict(file=f, material=m.get("material"), process=MADE[name][0],
                                           stock=MADE[name][1],
                                           mass_g=round((m.get("mass") or 0) * 1000, 1), quantity=0))
            e["quantity"] += 1
    modelled = collections.Counter()
    for m in rep.masses:
        f = m.get("file") or ""
        if f[:-4] in MODELLED:
            modelled[f[:-4]] += 1
    bought = collections.Counter(standard_parts)
    out = dict(product="Model horizontal mill engine, bore 16, stroke 24",
               made=list(made.values()),
               bought=[dict(standard=STANDARD[k].split(" ", 2)[0] + " " + STANDARD[k].split(" ", 2)[1],
                            designation=f"{STANDARD[k]} {s}" + (f" x {l:g}" if l else ""), quantity=n)
                       for (k, s, l), n in sorted(bought.items(), key=lambda kv: kv[0][0] + kv[0][1] + str(kv[0][2]))]
                      + [dict(MODELLED[k], file=k + ".wpc", modelled=True, quantity=n) for k, n in modelled.items()]
                      + EXTRA,
               cables=[],
               mass_total_g=round((rep.mass_total or 0) * 1000, 1))
    json.dump(out, open(path, "w"), indent=2, ensure_ascii=False)
    return out

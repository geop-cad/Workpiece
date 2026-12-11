"""rc_plane: a 1.18 m high-wing electric trainer, 4 channels, tail-dragger.

    python3 rc_plane.py                 # every part, the sub-assemblies and the aeroplane
    python3 rc_plane.py rib side        # only these parts (their .wpc and drawings)
    python3 rc_plane.py wing            # a sub-assembly (and the parts it places)
    python3 rc_plane.py final           # also the film and the ray-traced picture (slow: once, at the end)

The numbers are in design.py; the made parts in parts_*.py; bought parts in bought.py.
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "hosts", "python"))
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import parts_wing
import parts_fuse
import parts_tail
import bought
import parts_print
import parts_gear
import assemblies
import common

PARTS = {}
PARTS.update(parts_wing.PARTS)
PARTS.update(parts_fuse.PARTS)
PARTS.update(parts_tail.PARTS)
PARTS.update(bought.PARTS)
PARTS.update(parts_print.PARTS)
PARTS.update(parts_gear.PARTS)


def _rods():
    """The pushrods, each cut to the length its linkage needs (linkage.py)."""
    import linkage as K
    out = {}
    _, _, start = K.aileron_servo("r")
    out["aileron"] = K.linkage(start, K.horn_aileron("r")[1])[2]
    for name, v in K.report().items():
        out[name] = v["rod"]
    return {f"pushrod_{n}": (lambda n=n, L=L: bought.pushrod(n, round(L, 1))) for n, L in out.items()}


PARTS.update(_rods())


ASSEMBLIES = {"wing": assemblies.wing, "fuselage": assemblies.fuselage}


_made = {}


def made(name):
    """Each part's script run once a run (a second Part of the same file confuses the probe: see NOTES)."""
    if name not in _made:
        _made[name] = PARTS[name]()
    return _made[name]


def write_motion():
    """motion.json: every Drive (all at 0, neutral, in the saved files) with its range and what it moves."""
    import json
    seen = {}
    for m in assemblies.MOTION:
        seen[(m["file"], m["step"])] = m
    if seen:
        out = dict(note="Each Drive is a step of the file named; set its `at` (degrees) within range_deg. The "
                        "ailerons', elevator's and rudder's linkages follow (servo arm on a revolute joint, pushrod "
                        "with its ball link between ball joints); the propeller turns freely.",
                   drives=list(seen.values()))
        with open(os.path.join(HERE, "motion.json"), "w") as f:
            json.dump(out, f, indent=1)


def main(argv):
    common.materials()
    names = argv or (list(PARTS) + list(ASSEMBLIES))
    built = {}
    for name in names:
        if name in PARTS:
            built[name] = made(name)
            common.check(built[name], name, render=name not in bought.PARTS)
    for name in names:
        if name in ASSEMBLIES:
            parts = {k: made(k) for k in PARTS}
            asm = ASSEMBLIES[name](parts)
            common.check(asm, name)
    if "plane" in names or "final" in names or not argv:
        parts = {k: made(k) for k in PARTS}
        subs = {k: f(parts) for k, f in ASSEMBLIES.items()}
        asm = assemblies.aeroplane(parts, subs)
        common.check(asm, "rc_plane")
        if "final" in names:
            # The ray-traced picture and the film of the instructions: once, at the end (slow).
            asm.build(common.out("rc_plane"), render=True, picture=os.path.join(HERE, "render.png"),
                      size=(1600, 1000), samples=256, seconds=60.0)
            asm.film(common.out("rc_plane"), os.path.join(HERE, "assembly.mp4"))


if __name__ == "__main__":
    main(sys.argv[1:])
    write_motion()

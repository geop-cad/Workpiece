"""Model horizontal mill engine: single cylinder, double acting, slide valve worked by an eccentric.
Bore 16, stroke 24, flywheel Ø90; runs on compressed air (2-3 bar) or low-pressure steam.

    python steam_engine.py                 every part, then the assembly (no picture, no film)
    python steam_engine.py crank_web ...   only those parts (each built and checked with its sheet)
    python steam_engine.py asm             the assembly (its parts built first, where changed)
    python steam_engine.py final           the assembly with the render and the film
    python steam_engine.py list            the part names

The numbers are in dims.py (each derived, with its source), the valve events in valve.py.
"""
import sys

import common
import crank_parts
import frame_parts
import cyl_parts
import motion_parts
import bought_parts

PARTS = {}
for module in (crank_parts, frame_parts, cyl_parts, motion_parts, bought_parts):
    PARTS.update(module.PARTS)


KEEP = []     # (every Part built stays alive: shop's plane cache is keyed by id(part), see NOTES)


def build_part(name):
    p = PARTS[name]()
    KEEP.append(p)
    problems = common.run(p, name)
    return p, problems


if __name__ == "__main__":
    args = sys.argv[1:] or ["all"]
    if args == ["list"]:
        print(" ".join(PARTS))
        sys.exit(0)
    if args in (["all"],):
        args = list(PARTS) + ["asm"]
    bad = {}
    for name in args:
        if name in ("asm", "final"):
            import assembly
            assembly.main(final=(name == "final"))
            continue
        _, problems = build_part(name)
        if problems:
            bad[name] = problems
    if bad:
        print("PROBLEMS:", {k: len(v) for k, v in bad.items()})

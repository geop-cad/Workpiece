"""Builds an assembly with its drives set (RC_AT, as assemblies.py reads it) to a scratch file and runs
`workpiece overlaps` on it: the surfaces at the ends of their throws, the propeller turned.

    python3 motion_check.py wing "move_aileron_r=17.3,move_aileron_l=-17.3"
    python3 motion_check.py fuselage "move_elevator=21.3,move_rudder=-21.3,prop=45"
"""
import os
import subprocess
import sys

sys.path.insert(0, "/home/claude/wp2/hosts/python")
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)


def run(which, at):
    os.environ["RC_AT"] = at
    import common
    import rc_plane
    import assemblies
    common.materials()
    parts = {k: rc_plane.made(k) for k in rc_plane.PARTS}
    a = {"wing": assemblies.wing, "fuselage": assemblies.fuselage}[which](parts)
    tag = at.replace("=", "").replace(",", "_").replace(".", "p").replace("-", "m") or "neutral"
    path = os.path.join(HERE, "_scratch", f"{which}_{tag}.wpc")
    rep = a.build(path)
    bad = [s for s in rep.steps if not s["ok"]]
    out = subprocess.run(["/home/claude/wp2/target/release/workpiece", "overlaps", path], capture_output=True, text=True)
    print(f"== {which} {at or 'neutral'}: {len(bad)} failed steps")
    for s in bad:
        print("  FAILED", s["id"], s["error"][:200])
    for w in [w for s in rep.steps for w in s.get("warnings", [])]:
        print("  warning", w[:200])
    print(out.stdout.strip()[-3000:])
    return rep


if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "")

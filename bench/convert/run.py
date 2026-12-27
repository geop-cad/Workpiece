#!/usr/bin/env python3
"""Runs `survey` (cad/cad-convert/examples) over files of other CAD programs
and says how many are read, rebuilt with all their operations, and the same
as the shape stored in them.

    run.py LIST.json RESULTS.jsonl [--jobs 3] [--seconds 60]   (goes on where it stopped)
    run.py --summary RESULTS.jsonl

LIST.json: [{"path": …, "set": …, "project": …, "licence": …, "step": …?}, …]"""
import argparse, collections, json, os, resource, subprocess, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
SURVEY = os.path.join(HERE, "../../target/release/examples/survey")


def one(entry, seconds):
    args = [SURVEY, entry["path"]] + ([entry["step"]] if entry.get("step") else [])
    limit = lambda: resource.setrlimit(resource.RLIMIT_AS, (5 << 30, 5 << 30))
    start = time.time()
    try:
        p = subprocess.run(args, capture_output=True, text=True, timeout=seconds, preexec_fn=limit)
        out, end = p.stdout, None if p.returncode == 0 else (p.stderr.strip()[-300:] or f"exit {p.returncode}")
    except subprocess.TimeoutExpired as e:
        out, end = (e.stdout or b"").decode(), "time"
    lines = [l for l in out.splitlines() if l.startswith("{") and l.endswith("}")]
    said = json.loads(lines[-1]) if lines else {}
    return {**entry, **said, "ended": end, "took": round(time.time() - start, 2)}


def stages(r):
    """What of one file worked."""
    c = r.get("contents")
    s = {"opened": bool(c)}
    if not c:
        return s
    live = [f for f in c["features"] if not f[2] and f[1] != "Marker"]
    s["assembly"] = c["assembly"]
    s["history"] = bool(live)
    s["ops_read"] = bool(live) and all(f[1] == "Typed" for f in live)
    s["shape_stored"] = c["faces"] > 0
    s["shape_read"] = "volume" in r.get("stored", {})
    known = r.get("known")
    s["ops_known"] = bool(known) and all(why is None for _, why in known)
    b = r.get("rebuilt", {})
    s["rebuilt"] = "steps" in b and not b.get("stopped") and bool(live)
    same = r.get("same", {})
    s["measures"] = "differs" in same and same["differs"] is None
    s["same"] = s["measures"] and same["extra"][0] == 0 and same["missing"][0] == 0
    return s


def summary(rows):
    groups = collections.OrderedDict()
    for r in rows:
        ext = r["path"].lower().rsplit(".", 1)[-1]
        s = stages(r)
        kind = "assembly" if s.get("assembly") or ext == "sldasm" else "part"
        groups.setdefault((r["set"], ext, kind), []).append(s)
    keys = ["opened", "history", "ops_read", "ops_known", "rebuilt", "shape_stored", "shape_read", "measures", "same"]
    print("| set | format | | files | " + " | ".join(keys) + " |\n|" + "---|" * (len(keys) + 4))
    for g, ss in sorted(groups.items()):
        n = len(ss)
        cells = [f"{sum(bool(s.get(k)) for s in ss)} ({100 * sum(bool(s.get(k)) for s in ss) // n}%)" for k in keys]
        print("| " + " | ".join([*g, str(n), *cells]) + " |")


def main():
    a = argparse.ArgumentParser()
    a.add_argument("files", nargs="+")
    a.add_argument("--summary", action="store_true")
    a.add_argument("--jobs", type=int, default=3)
    a.add_argument("--seconds", type=int, default=60)
    a = a.parse_args()
    if not a.summary:
        entries, results = json.load(open(a.files[0])), a.files[1]
        done = {json.loads(l)["path"] for l in open(results)} if os.path.exists(results) else set()
        with open(results, "a") as f, ThreadPoolExecutor(a.jobs) as pool:
            for r in pool.map(lambda e: one(e, a.seconds), [e for e in entries if e["path"] not in done]):
                f.write(json.dumps(r) + "\n")
                f.flush()
    summary([json.loads(l) for l in open(a.files[-1])])


if __name__ == "__main__":
    main()

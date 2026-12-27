#!/usr/bin/env python3
"""Holds the shapes read from cadmpeg's test files against the volumes their
authors wrote down from the CAD program: `known.py RESULTS.jsonl CORPUS`."""
import json, os, re, sys, tomllib

rows = {r["path"]: r for r in map(json.loads, open(sys.argv[1]))}
corpus = sys.argv[2]
text = {f["filename"]: f.get("notes", "") for f in tomllib.load(open(f"{corpus}/manifest.toml", "rb"))["file"]}
right, wrong, silent = 0, [], 0
for name, notes in text.items():
    r = rows.get(f"{corpus}/{name}")
    if not r or "volume" not in r.get("stored", {}):
        continue
    said = [float(v.replace(",", "")) for v in re.findall(r"([\d][\d,]*(?:\.\d+)?)\s*(?:mm3|mm³)", notes)]
    each, v = r["stored"].get("each") or [], r["stored"]["volume"]
    near = lambda a, b: abs(a - b) <= 2e-4 * max(b, 1) + 0.006
    if re.search(r"\bone body of|; 1 body\b", notes) and len(each) != 1:
        wrong.append((name, f"{len(each)} bodies: {[round(x, 2) for x in each]}", said, notes))
    elif not said:
        silent += 1
    # (Every number is of all of it or of one body: notes may leave out
    # the bodies that are not what they are about.)
    elif all(any(near(x, s) for x in [v, *each]) for s in said) or near(v, sum(said)):
        right += 1
    else:
        wrong.append((name, round(v, 3), said, notes))
print(f"as written: {right}; not: {len(wrong)}; no volume written: {silent}")
for w in wrong:
    print(*w, sep=" | ")

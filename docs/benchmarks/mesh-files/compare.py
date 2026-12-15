import json, os, collections
import re
L=lambda l: json.loads(re.sub(r"(?<=[:\[,])(-?)inf", r"\1Infinity", l))
ours={L(l)["file"]:L(l) for l in open("ours.jsonl") if l.strip()}
ref={json.loads(l)["file"]:json.loads(l) for l in open("ref.jsonl") if l.strip()}
cat=collections.defaultdict(list)
def close(a,b,rel=2e-3):
    return abs(a-b) <= rel*max(abs(a),abs(b),1e-9)
for f,r in ref.items():
    o=ours.get(f,{"error":"missing"}); ext=f.rsplit(".",1)[-1].lower()
    if "error" in r and "error" in o: cat[(ext,"both refuse")].append((f,o["error"][:70],r["error"][:60]))
    elif "error" in r: cat[(ext,"only we read")].append((f,r["error"][:80]))
    elif "error" in o: cat[(ext,"WE FAIL")].append((f,o["error"][:110],r["triangles"]))
    else:
        same = o["triangles"]==r["triangles"] and close(o["area"],r["area"])
        if same: cat[(ext,"same")].append(f)
        else:
            # glTF: we read mm/z-up; reference metres
            if ext in ("glb","gltf") and o["triangles"]==r["triangles"] and close(o["area"], r["area"]*1e6): cat[(ext,"same")].append(f)
            else: cat[(ext,"DIFFERENT")].append((f,"tris %d vs %d, area %.4g vs %.4g"%(o["triangles"],r["triangles"],o["area"],r["area"])))
tot=collections.Counter()
for (ext,k),v in sorted(cat.items()): tot[k]+=len(v); print(f"{ext:5} {k:14} {len(v)}")
print(dict(tot))
import sys
for (ext,k),v in sorted(cat.items()):
    if k in ("WE FAIL","DIFFERENT"):
        print("==",ext,k)
        for x in v[:40]: print("   ", x[0].replace("./","")[-70:], "|", *x[1:])

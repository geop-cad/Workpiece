#!/bin/bash
# run.sh <case> <alpha> <beta> <tag> [iterations]: a steady run; the forces at the last two written times
# go to results/<tag>.json
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/env.sh"
cd "$HERE"
C=$1; A=$2; B=$3; TAG=$4; N=${5:-400}
rm -rf $C/0 $C/processor* $C/postProcessing $C/[1-9]*
python3 -c "
import case; case.fields('$C', $A, $B)"
sed -i "s/endTime [0-9]*;/endTime $N;/" $C/system/controlDict
(cd $C && decomposePar > log.decompose 2>&1 && mpirun --allow-run-as-root --oversubscribe -np 2 simpleFoam -parallel > log.simpleFoam.$TAG 2>&1 && reconstructPar > log.reconstruct 2>&1)
mkdir -p results
python3 - <<PY
import post, json, os
case = "$C"
times = sorted((t for t in os.listdir(case) if t.isdigit() and t != "0"), key=int)
out = {"alpha": $A, "beta": $B, "case": case, "times": {}}
for t in times[-2:]:
    out["times"][t] = post.forces(case, t)
json.dump(out, open("results/$TAG.json", "w"), indent=1)
import numpy as np
C, A, P = post.surface(case, times[-1])
np.savez_compressed("results/$TAG.surface.npz", C=C.astype("f4"), A=A.astype("f4"), P=P.astype("f4"))
for t in times[-2:]:
    print(t, [round(v, 4) for v in out["times"][t]["total"]["force"]], [round(v, 4) for v in out["times"][t]["total"]["moment"]])
PY
grep "ExecutionTime" $C/log.simpleFoam.$TAG | tail -1
rm -rf $C/processor*

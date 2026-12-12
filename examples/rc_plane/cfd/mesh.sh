#!/bin/bash
# mesh.sh <case>: the mesh of a case made by case.py, checked
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/env.sh"
set -e
cd $1
blockMesh > log.blockMesh 2>&1
surfaceFeatureExtract > log.features 2>&1
snappyHexMesh -overwrite > log.snappy 2>&1
checkMesh > log.check 2>&1 || true
grep -E "cells:|Max skewness|Mesh non-orthogonality|Failed|Mesh OK" log.check | head -8

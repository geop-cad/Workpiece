# The aeroplane in the wind

A steady flow simulation of the trainer with OpenFOAM (v1912, `simpleFoam`, k-omega SST with wall functions),
run once to see whether it is stable and controllable and what it costs to fly. The numbers are in
`report.json`; the post on workpiece.dev shows the plots.

What was simulated is the covered outer shape, rebuilt from `../design.py` by `geom.py` (the CAD model is the
open frame of ribs and formers): wing, fuselage box, tail surfaces with their controls deflected. Left out:
propeller, motor, landing gear, pushrods and horns. 12 m/s, half a model with a symmetry plane for pitch
(about 0.5 million cells, the wing's nose refined), a whole model for sideslip, rudder and aileron.

    python3 case.py v2 half 0 0 0 7 && ./mesh.sh v2     # a case: elevator, rudder, aileron angles; nose refinement
    ./run.sh v2 5 0 v2_a5 500                           # a run: angle of attack, sideslip, a name, iterations
    python3 report.py                                   # report.json and plots/ from results/

`post.py` sums pressure and wall shear over the wall faces itself: that build's own `forces` function object
does not start.

How far to trust it: the mesh is coarse and has no boundary-layer cells, so drag is rough and the stall comes
early (lift tops out at 0.87 here; the aerofoil's own data say about 1.2). The slopes in the attached range
(lift, pitching moment, the controls' effect) are the useful part.

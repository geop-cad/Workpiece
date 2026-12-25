# Wired rover (assembly, wire harness)

A two-wheeled robot whose wiring was said first and then carried out: a harness diagram of seven library components and eight wires, the components placed out of it (the distance sensor is placed as a standard part and then designated), and the wires routed from port to port along the chassis and through its holes, each at its own radius off the plate and no tighter than it may bend. The parts list ends with the wires and their lengths; `harness.svg` is the diagram and `harness.csv` the cut list.

![Harness diagram](harness.svg)

Run `python3 examples/wired_rover/wired_rover.py` to rebuild `chassis.wpc` and `wired_rover.wpc` (open it in Workpiece), or `python3 examples/build_all.py wired_rover` to refresh the drawings, the diagram, the cut list, `thumbnail.png` and `render.png` as well. `--bare` leaves the wires out, to place them by hand.

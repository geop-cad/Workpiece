# TODO: finish the bought-parts harmonic drive actuator

In `projects/robot-arm/hd_actuator`.

## Context

The project is a robot-arm joint built in this repo by a Python script, `actuator.py`. The script uses the `workpiece` Python layer (`hosts/python`) and the CLI. Build the CLI with `cargo build --release -p workpiece-cli`, using `CARGO_INCREMENTAL=0` because the disk is tight.

The bought parts come from their makers' STEP files, placed beside the script. They are not in the repo; the README says which files to place.

- Harmonic Drive SHD-25-50-2SH.
- TQ ILM-E70x10.
- Synapticon Circulo 7.

Read `README.md` there first. It covers the design, the fits, the order of assembly and what is open.

Commit and push at checkpoints you have verified. Never commit anything under `/projects/` except the three files tracked there: `actuator.py`, `README.md` and `materials.json`.

## The user's request (9 items)

1. Dragging steps in the timeline scrolls it at the edges.
2. The section view cuts the ghost previews.
3. Proper subassemblies:
   - the timeline in assembly order: a part, then its screws; a bearing, then its ring;
   - everything placeable.
4. The actuator spins at the 1:51 ratio.
5. An assembly-instructions export operation:
   - pages of the assembly after each step, 1, 4 or 9 per page;
   - wireframe or shaded;
   - a camera per step.
6. Fix the thin spot in the housing profile.
7. Dimension the sketches from functional datums, not the sketch origin, and choose proper fits and tolerances.
8. Manufacturing drawings for every made part.
9. Use TQ's STEP for the motor.

## Done and pushed

Commits: `fd01d6e`, `12fe7f3`, `6f3d64d`, `7245026`, `62bfcb5`, `74235eb`, `6e219ed`.

- **Items 1, 2 and 5**, in the app and the kernel. Item 5 is the `Instructions` operation in `ops/drawing`:
  - `lay::pages` lays out the pages and `lay::pdf_pages` writes them as one PDF;
  - the CLI writes `<id>.pdf`;
  - Python has `Part.instructions`.
- **A solver fix:** a driven joint now carries fastened parts and coupled joints along (`ops/instances/src/assembly.rs`).
- **ISO 286 u/U fits.**
- **A file-dialog fix.**

## Written in `actuator.py`, not yet checked by a complete build

- **Dimensioning:**
  - `turned()` dimensions every profile from a datum face, with `chain` and `tol`;
  - a tolerance key `("d", Ø, z)` names one face of that diameter;
  - `place_on_circle` dimensions holes by pitch circle and angle.
- **Subassemblies:** housing_asm, input_shaft_asm, bulkhead_asm, output_tube_asm and seal_carrier_asm.
- **Top level:**
  - it starts from the bulkhead assembly, so the rear module is built outside the housing;
  - it follows the order in the README;
  - the gear coupling `reduction` is 1/51.
- **The TQ STEP** for the motor.
- **Part drawings:** `sheet()` draws the small parts at 2:1.
- **Thin-wall checks.**
- **The instructions step.**

## What's left

1. **Run the build.** Run `python3 actuator.py` in that folder, in the background, and wait for it; it takes about 20–25 min. Check that:
   - it exits 0;
   - no step fails;
   - every part drawing reports 0 missing dimensions.
2. **Check the part drawings.** Look at every `<part>.wpc.views/drawing.png` and fix the lint problems that remain:
   - the input shaft's long leaders;
   - the seal carrier's dowel-hole callout leader (place a callout with `part.on_sheet("<hole>/callout", show_in="end", at=(x, y))`);
   - anything crowded or overlapping.
3. **Check the instructions.** In `actuator.wpc.views/instructions-*.png`:
   - each step's new part is blue;
   - each is captioned by name and count;
   - the rear module is shown before the housing.
4. **Check interference.** Run `target/release/examples/interference . actuator.wpc`; rebuild it first with `cargo build --release -p workpiece-part --examples`. Only the expected overlaps listed in the README should remain:
   - screw threads in tapped holes;
   - O-rings drawn at their free size;
   - R0.2 fillets against bearing and rotor models drawn with sharp corners;
   - the gear unit's own O-ring.
5. **Check the ratio.**
   1. Copy the built parts to a scratch folder.
   2. Remove the `Drawing` and `Instructions` steps from `actuator.wpc` and append `{"Drive": {"id": "turn", "args": {"joint": "input_shaft_asm", "at": 90.0}}}`.
   3. Run `workpiece report actuator.wpc --report r.json`.
   4. In `placed`, `output` must stand at 1.7647° about z, and the parts fastened to the shaft at 90°.

   Optionally check the Motion slider in the app, in a nested X server (`Xephyr :7` with `LIBGL_ALWAYS_SOFTWARE=1`). Never kill processes with `pkill -f`, which can match your own shell; use PIDs.
6. **Update the README** with the numbers from the final build:
   - the Weight and size table: per-part masses from the build log, total about 2.63 kg;
   - the Checked section: interference results and drawing lint status;
   - the Open section.
7. **Commit and push** `actuator.py` and `README.md` once they are verified.
   - Add CHANGELOG entries for any kernel or app change.
   - End commit messages with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

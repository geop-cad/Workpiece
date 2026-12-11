"""The engine put together: every part where it goes, held by its fasteners; the moving parts on
their joints (crankshaft revolute in its bush, connecting rod revolute on the crank pin and the
crosshead pin, crosshead slider in the guide, eccentric strap revolute on the sheave, eccentric rod
revolute on the fork pin, valve rod slider in its gland) so the crank drives the piston and the valve.

    python assembly.py            build and check (instructions' ways), no pictures
    python assembly.py final      ... with the render and the film
"""
import importlib
import math
import sys

from common import *  # noqa: F403
from workpiece import balloon
import dims as d
import crank_parts as cp
import frame_parts as fp
import cyl_parts as cy
import motion_parts as mp
import bought_parts as bp

THETA = 60.0          # the crank angle the assembly is shown at (dims.py: 0 = crank pin at +x)
ALONG_ROD = (90.0, 0.0, 0.0)      # the connecting rod: its local y up (world z), its z along world -y


STANDARD_PARTS = []


def seat_on(a, id, kind, size, length, inst, frame_name, offset=(0, 0, 0), approach=None, flip=False):
    """A standard part on a seat frame of a placed part (its z along the screw: into the hole),
    `offset` in that frame."""
    STANDARD_PARTS.append((kind, size, length))
    if kind in ("SocketScrew", "HexScrew"):
        flip = not flip         # (a screw stands on its seat with its head up the seat's z: our frames point into the hole)
    a.standard_part(kind, size, length, id=id, approach=approach,
                    mates=[mate(anchor(datum(frame_name), "Datum", instance=inst), seat(), "Fastened",
                                offset=tuple(float(c) for c in offset), flip_with=flip)])


def build_asm(theta=THETA, instructions=True):
    STANDARD_PARTS.clear()
    P = {name: f() for name, f in {**cp.PARTS, **fp.PARTS, **cy.PARTS, **mp.PARTS, **bp.PARTS}.items()}
    a = Part(title="MILL ENGINE 16 x 24")
    xm = d.X_CYL_MID
    bed = lambda x, y: (x - d.BED_X0, y - d.BED_Y0, 0.0)      # a hole's seat on the bedplate's cb_seat frame
    UP, DOWN = (0, 0, 1), (0, 0, -1)
    # (Approaches: the way each part comes in, in its own frame; "gap": dropped into the room between
    # the cylinder's front face and the guide, then slid along x — before the front cover is on.)

    # 1. Frame: bedplate, cylinder support and cylinder, guide, first pedestal with its bush.
    a.add_part(P["bedplate"], id="bedplate", at=(d.BED_X0, d.BED_Y0, -d.BED_T))
    a.add_part(P["cylinder_support"], id="cylinder_support", at=(xm, 0, 0), approach=UP)
    a.add_part(P["cylinder"], id="cylinder", at=(xm, 0, d.H), approach=UP)
    for k, (x, y) in enumerate(fp.SUPPORT_HOLES):
        seat_on(a, f"support_screw{k + 1}", "SocketScrew", "M4", 35, "bedplate", "cb_seat",
                bed(x, y)[:2] + (fp.M4_CB["head_depth"] - fp.M3_CB["head_depth"],))
    a.add_part(P["guide"], id="guide", at=(fp.GUIDE_X, 0, 0), approach=UP)
    for k, (x, y) in enumerate(fp.GUIDE_HOLES):
        seat_on(a, f"guide_screw{k + 1}", "SocketScrew", "M3", 10, "bedplate", "cb_seat", bed(x, y))

    def pedestal(k, y):
        a.add_part(P["pedestal"], id=f"pedestal{k}", at=(0, y + d.PED_W / 2, 0), approach=(0, 1, 0) if k == 2 else UP)
        a.add_part(P["main_bush"], id=f"bush{k}", at=(0, y, d.H), euler=ALONG_Y, approach=(0, 0, 1) if k == 2 else (0, 0, -1))
        for j, sx in enumerate((-6.0, 6.0)):
            seat_on(a, f"pedestal{k}_screw{j + 1}", "SocketScrew", "M3", 10, "bedplate", "cb_seat",
                    bed(sx, y + d.PED_W / 2))
    pedestal(1, d.Y_BUSH1)

    # 2. Crankshaft through bush 1 (from the crank side), the web pressed on; the sheave on from the
    # flywheel side, then pedestal 2 slid over the shaft's end and screwed down; the flywheel.
    a.add_part(P["crankshaft"], id="crankshaft", approach=(0, 0, -1),
               mates=[joint("bush1", "face", "axis", "Revolute", offset=(0, 0, d.Y_WEB0 - d.Y_BUSH1))])
    a.add_part(P["crank_web"], id="crank_web", approach=(0, 0, -1), mates=[joint("crankshaft", "shoulder", "shaft")])
    a.add_part(P["eccentric_sheave"], id="eccentric_sheave", approach=(0, 0, 1),
               mates=[joint("crankshaft", "sheave", "bore_frame")])
    pedestal(2, d.Y_BUSH2)
    a.add_part(P["flywheel"], id="flywheel", approach=(0, 0, 1), mates=[joint("crankshaft", "fly", "hub")])
    a.add_part(P["set_screw_m4x6"], id="flywheel_screw", approach=(0, 0, 1), mates=[joint("flywheel", "grub_seat", "seat")])

    # 3. The crosshead put in at the guide's head end (before the front cover); the connecting rod
    # lowered in from above, its small end through the guide's slot into the crosshead, its big-end
    # bush pressed in; the crank pin pressed through the big end into the web (its head keeps the rod on); the
    # crosshead pin pressed in through the guide's access hole; the piston rod's lock nut.
    a.add_part(P["crosshead"], id="crosshead", mates=[joint("guide", "bore", "axis", "Slider")])
    a.approach("crosshead", (-60, 0, -38), (0, 0, -38))          # down into the gap, then along into the guide
    # (straight down: world up is (sin, cos, 0) of the rod's own x, y at its slope)
    t = math.radians(theta)
    phi = math.atan2(d.R_CRANK * math.sin(t), d.R_CRANK * math.cos(t) - d.crosshead_x(theta))
    a.add_part(P["conrod"], id="conrod", approach=(math.sin(phi), math.cos(phi), 0),
               mates=[joint("crosshead", "pin", "small", "Revolute"), joint("crank_web", "rod_plane", "big", "Revolute")])
    a.add_part(P["big_end_bush"], id="big_end_bush", approach=(0, 0, -1), mates=[joint("conrod", "bush", "mid")])
    a.add_part(P["crank_pin"], id="crank_pin", approach=(0, 0, -1), mates=[joint("crank_web", "pin", "shoulder")])
    seat_on(a, "crosshead_pin", "DowelPin", "4", 10, "crosshead", "pin_seat", (0, 0, 1.0))   # 1 short of the round each side
    seat_on(a, "piston_rod_nut", "HexNut", "M3", None, "crosshead", "nut_seat", flip=True)
    a.approach("piston_rod_nut", (-60, 0, 30), (0, 0, 30))

    # 4. Front cover with its gasket, the piston rod's gland nut; the piston rod in from the back
    # (through the bore and the cover's neck) into the crosshead, the piston; the rear cover.
    a.add_part(P["cover_gasket"], id="front_gasket", at=(d.X_CYL_FRONT, 0, d.H), euler=ALONG_X, approach=(-1, 0, 0))
    a.add_part(P["front_cover"], id="front_cover", at=(d.X_CYL_FRONT + d.GASKET, 0, d.H), euler=ALONG_X)
    a.approach("front_cover", (-60, 0, 5), (0, 0, 5))           # from above, then its spigot into the bore
    r = d.COVER_PCD / 2 / math.sqrt(2)
    holes4 = ((r, r), (-r, r), (-r, -r), (r, -r))
    for k, (u, v) in enumerate(holes4):
        seat_on(a, f"front_cover_screw{k + 1}", "SocketScrew", "M3", 8, "front_cover", "screw_seat", (u, -v, 0))
        a.approach(f"front_cover_screw{k + 1}", (-60, 0, 14), (0, 0, 14))       # from above, then along x
    box_end = d.X_CYL_FRONT + d.GASKET + cy.BOX["flange"] + cy.BOX["boss"]
    a.add_part(P["piston_rod_gland"], id="piston_rod_gland", at=(box_end + 1.0, 0, d.H), euler=ALONG_MX,
               approach=(0, 0, -1))
    a.approach("piston_rod_gland", (60, 0, -8.5), (0, 0, -8.5))
    a.add_part(P["piston_rod"], id="piston_rod", approach=(0, 0, -1), mates=[joint("crosshead", "rod_end", "xh_end")])
    a.add_part(P["piston"], id="piston", approach=(0, 0, -60), mates=[joint("piston_rod", "piston", "front")])
    a.add_part(P["cover_gasket"], id="rear_gasket", at=(d.X_CYL_REAR, 0, d.H), euler=ALONG_MX, approach=(0, 0, 1))
    a.add_part(P["rear_cover"], id="rear_cover", at=(d.X_CYL_REAR - d.GASKET, 0, d.H), euler=ALONG_MX, approach=(0, 0, 1))
    for k, (u, v) in enumerate(holes4):
        seat_on(a, f"rear_cover_screw{k + 1}", "SocketScrew", "M3", 8, "rear_cover", "screw_seat", (u, -v, 0))

    # 5. Steam chest: gasket, chest, the valve and its nuts dropped in, the valve rod in through the
    # gland wall and through them; the cover on its gasket, four screws; the gland nut; the unions.
    a.add_part(P["chest_gasket"], id="chest_gasket1", at=(xm, d.CYL_Y1, d.H), euler=ALONG_Y, approach=(0, 0, 1))
    a.add_part(P["steam_chest"], id="steam_chest", at=(xm, d.Y_CHEST0, d.H), approach=(0, 1, 0))
    a.add_part(P["slide_valve"], id="slide_valve", approach=(0, 1, 0), mates=[joint("cylinder", "valve_slide", "slide", "Slider")])
    seat_on(a, "valve_nut1", "HexNut", "M2.5", None, "slide_valve", "nut_a", approach=(0, -1, 0), flip=True)
    seat_on(a, "valve_nut2", "HexNut", "M2.5", None, "slide_valve", "nut_b", approach=(0, 1, 0), flip=True)
    # (The rod is fastened to the valve, which slides on the port face: the valve's nuts hold it. A
    # Mechanism "Linear" between two slides cannot be said from a script: see NOTES.)
    a.add_part(P["valve_rod"], id="valve_rod", mates=[joint("slide_valve", "rod", "valve")])
    a.approach("valve_rod", (-60, 0, 45), (0, 0, 45))
    a.add_part(P["chest_gasket"], id="chest_gasket2", at=(xm, d.Y_CHEST1, d.H), euler=ALONG_Y, approach=(0, 0, 1))
    a.add_part(P["chest_cover"], id="chest_cover", at=(xm, d.Y_CHEST_COVER, d.H), approach=(0, 1, 0))
    for k, (x, z) in enumerate(cy.CHEST_SCREWS):
        seat_on(a, f"chest_screw{k + 1}", "SocketScrew", "M2.5", 20, "chest_cover", "screw_seat", (x, z, 0))
    a.add_part(P["valve_rod_gland"], id="valve_rod_gland", at=(xm + cy.CH_X1 + 1.0, d.Y_VALVE, d.H), euler=ALONG_MX)
    a.approach("valve_rod_gland", (60, 0, -30), (0, 0, -30))     # over the rod's end, then along it
    a.add_part(P["union"], id="steam_inlet", at=(xm, d.Y_VALVE, d.H + cy.CH_Z), approach=UP)
    a.add_part(P["union"], id="exhaust", at=(xm, cy.Y_EXH_CROSS, d.H + d.CYL_Z), approach=UP)

    # 6. Valve gear: lock nut and fork on the valve rod; the strap onto the sheave, its cap and two
    # screws; the eccentric rod in from above, 6.5 short (its eye in the fork's deep slot), then
    # screwed into the strap's boss up to its shoulder; the fork's pin through the eye.
    seat_on(a, "fork_nut", "HexNut", "M3", None, "valve_rod", "fork_end", (0, 0, -mp.VR_IN_FORK), flip=True)
    a.approach("fork_nut", (-60, 0, -20), (0, 0, -20))
    a.add_part(P["valve_rod_fork"], id="valve_rod_fork", mates=[joint("valve_rod", "fork_end", "rod_end")])
    a.approach("valve_rod_fork", (20, 0, 60), (20, 0, 0))
    a.add_part(P["eccentric_strap"], id="eccentric_strap", mates=[joint("eccentric_sheave", "disc_mid", "centre", "Revolute")])
    a.approach("eccentric_strap", (-25, -60, 0), (-25, 0, 0))
    a.add_part(P["eccentric_cap"], id="eccentric_cap", approach=(1, 0, 0), mates=[joint("eccentric_strap", "split", "split")])
    seat_on(a, "cap_screw1", "SocketScrew", "M2.5", 8, "eccentric_cap", "screw_seat")
    seat_on(a, "cap_screw2", "SocketScrew", "M2.5", 8, "eccentric_cap", "screw_seat", (-2 * mp.LUG_SCREW, 0, 0))
    a.add_part(P["eccentric_rod"], id="eccentric_rod",
               mates=[joint("eccentric_strap", "rod_end", "strap_end"), joint("valve_rod_fork", "pin", "eye_frame", "Revolute")])
    a.approach("eccentric_rod", (60, 0, 6.5), (0, 0, 6.5))
    seat_on(a, "fork_pin", "DowelPin", "3", 8, "valve_rod_fork", "pin_seat")
    a.add_part(P["set_screw_m3x3"], id="sheave_screw", approach=(0, 0, 1), mates=[joint("eccentric_sheave", "grub_seat", "seat")])

    a.op("Drive", "crank", joint="crankshaft", at=-theta)        # (the joint turns about +y: x towards -z)
    return a


NOTES = {
    "cylinder_support": "Two M4 x 35 from under the bedplate through the support into the cylinder; leave them finger tight.",
    "guide": "Set the guide in line with the cylinder: a Ø4 test bar through the gland neck must enter the crosshead's "
             "tapped hole freely at both ends of the guide; then tighten all screws.",
    "bush1": "Press the bush in (Ø12 r6 in H7), then ream Ø8 H7 and drill the Ø1.5 oil hole through the pedestal's.",
    "crank_web": "Press the web onto the Ø10 s6 end of the shaft, up to its shoulder, square on a surface plate.",
    "eccentric_sheave": "Slide the sheave on; its angle is set later (its set screw goes in last).",
    "pedestal2": "Slide the second pedestal (bush pressed and reamed) over the shaft's end; end float 0.1-0.2 by the flywheel.",
    "flywheel": "Flywheel on the shaft's end with retaining compound.",
    "flywheel_screw": "Set screw M4 x 6 (ISO 4029, cup point): spot the shaft through its hole, file a small flat, tighten.",
    "crosshead": "Drop the crosshead into the room between cylinder and guide and slide it into the guide.",
    "conrod": "Lower the rod in from above: the small end through the guide's slot into the crosshead's.",
    "crank_pin": "Press the crank pin (Ø5 s6) through the big end into the web.",
    "crosshead_pin": "Turn the crank to 60°: press the Ø4 dowel in through the guide's access hole.",
    "piston_rod": "Piston rod in from the back, through the bore and the cover's neck, into the crosshead; "
                  "set 3 clearance at both ends by turning the crosshead, then lock the nut.",
    "piston": "Screw the piston on to the rod's shoulder (retaining compound); lap-fit: it must fall through the bore under its own weight, oiled.",
    "rear_cover": "Gaskets: 0.5 fibre, oiled.",
    "piston_rod_gland": "Pack the box with 1.5 mm PTFE-graphite yarn (two turns), gland nut finger tight plus a quarter.",
    "valve_rod": "Valve rod through the gland neck, the nuts and the valve. Set the valve for equal lead (0.15) at both dead centres "
                 "by turning the rod in the fork, then lock.",
    "eccentric_rod": "Eye into the fork 6.5 short of its place, then screw the rod home into the strap to its shoulder.",
    "fork_pin": "Press the Ø3 dowel through the fork and the eye.",
    "sheave_screw": "Set the sheave: eccentric 113.6° ahead of the crank (running over), then tighten its set screw "
                    "M3 x 3 (ISO 4029, cup point) onto the shaft.",
}


def free_crank(path):
    """The file with its crank free to turn: the Drive that held it at 60 degrees while the engine was put
    together, checked and drawn is taken out of the saved part, whose parts stay where they stand. In the
    app the flywheel can then be dragged round and the rod, crosshead and valve follow."""
    import json
    with open(path) as f:
        part = json.load(f)
    part["program"] = [s for s in part["program"] if "Drive" not in s]
    with open(path, "w") as f:
        json.dump(part, f, indent=2, ensure_ascii=False)


def main(final=False):
    materials()
    a = build_asm()
    a.op("Section", id="A", along="Plane", plane=axis("Y"), offset=0.0)
    a.op("Section", id="B", along="Plane", plane=axis("Y"), offset=d.Y_VALVE)
    a.op("Section", id="C", along="Plane", plane=axis("X"), offset=0.0)
    a.drawing(views=[plan("top", (190, 480)), section_view("secA", "A", (190, 340), of="top"),
                     section_view("secB", "B", (190, 190), of="top", letter="B"),
                     section_view("secC", "C", (450, 340), of="top", letter="C"),
                     view("bottom", direction=(0, 0, -1), up=(0, 1, 0), at=(450, 490), scale=(1, 2)),
                     view("iso", "Isometric", (450, 170), scale=(1, 2))],
              scale=(1, 1), format="A1", id="drawing", parts_list=True,
              balloons=["auto", balloon("piston", "secA", (-57, 45), to=(-57, 14)),
                        balloon("crank_pin", "secA", (88, 45), to=(75, 26)),
                        balloon("big_end_bush", "secA", (95, 5), to=(78, 22)),
                        balloon("slide_valve", "secB", (-62, 48), to=(-62, 14)),
                        balloon("valve_nut1", "secB", (-85, 40), to=(-72, 11)),
                        balloon("valve_rod", "secB", (-40, 45), to=(-40, 11)),
                        balloon("eccentric_sheave", "secB", (95, 40), to=(70, 14)),
                        balloon("cap_screw1", "secB", (95, -20), to=(76, -7))],
              notes=shop.stock_notes("A1", "MILL ENGINE 16 x 24, SHOWN AT 60° CRANK ANGLE",
                                     "VALVE EVENTS: SEE README (CUT-OFF 83-88 %, LEAD 0,15)", made=None))
    a.instructions(title="MILL ENGINE 16 x 24 - ASSEMBLY", per_page=4, id="instructions", notes=NOTES,
                   section="A")
    out = at("steam_engine.wpc")
    if final:
        rep = a.build(out, render=True, picture=at("render.png"))
        a.film(out, at("assembly.mp4"))
    problems = a.verify(out)
    import bom
    rep = a.build(out)
    b = bom.write(rep, STANDARD_PARTS, at("bom.json"))
    print("bom:", len(b["made"]), "made parts,", sum(x["quantity"] for x in b["made"]), "pieces;",
          sum(x["quantity"] for x in b["bought"]), "bought; mass", b["mass_total_g"], "g")
    free_crank(out)
    return a, problems


if __name__ == "__main__":
    main(final="final" in sys.argv[1:])

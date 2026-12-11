"""The tail's balsa 5 mm sheet parts, drawn on YZ. The stab and elevator in plan (u = aircraft y, v = -x: the
leading edge up), their thickness along the part's x = the aircraft's z; the fin and rudder from the left
(u = aircraft x, v = z), their thickness (5, about the middle) along the part's x = the aircraft's -y."""
from workpiece import Part, view, projected
import design as D
import common as C
import shop_ext

BALSA5 = "BALSA 5 mm SHEET 5 x 100 x 1000, LIGHT GRADE (110-130 kg PER CUBIC METRE); EDGE-GLUED TO WIDTH"
FIN_TAB = (680.0, 730.0)      # the fin's tab through the stab, x
STAB_HINGE = ((D.TAIL_T / 2, 0.0, -D.X_ELEV_HINGE), ((0, 0, 1), (1, 0, 0), (0, 1, 0)))   # the elevator's hinge line in the stab's frame
FIN_HINGE = ((0.0, D.X_RUDDER_HINGE, D.Z_FIN), ((1, 0, 0), (0, 1, 0), (0, 0, 1)))    # the rudder's in the fin's


def sheet_part(file, title, pts, plan, grain, more, qty, scale, at=(200, 175), holes=(), slots=(), fmt="A3", place=None,
               hinge=None):
    """A flat balsa part: the outline `pts` (aircraft x, y for `plan`; x, z otherwise), dimensioned from its
    first point; `slots` [(points)] openings dimensioned from the same corner."""
    p = Part(material="Balsa (light)", file=file, title=title)
    s = p.sketch("YZ", id="outline", show_in="front")
    uv = (lambda x, y: (y, -x)) if plan else (lambda x, z: (x, z))
    names, lines, known = C.plate(s, [uv(*q) for q in pts], prefix="p")
    for k, sl in enumerate(slots):
        C.plate(s, [uv(*q) for q in sl], prefix=f"s{k}_", known=known)
    if plan:
        p.extrude(s, D.TAIL_T, combine="NewBody", id="sheet")
    else:
        p.extrude(s, D.TAIL_T, combine="NewBody", symmetric=True, id="sheet")
    p.on_sheet("sheet", on_drawing=False)
    if hinge:                                   # the hinge line as a frame (for the revolute mate)
        shop_ext.frame(p, "hinge", *hinge)
    for name, where in (place or {}).items():
        p.on_sheet(name, at=where)
    p.drawing(views=[view("front", "Front", at)], scale=scale, format=fmt, id="drawing",
              general_tolerance="±0,3 (LASER CUT)",
              notes=C.cut_notes(fmt, BALSA5, grain, list(more) + [f"QTY {qty} PER AEROPLANE"]))
    return p


def stab():
    """Stabiliser: on the rear deck, the fin's tab through its slot, the elevator hinged on its back edge."""
    a, b = FIN_TAB
    c = 0.25                                  # glue clearance a side
    slot = [(a - c, -D.TAIL_T / 2 - c), (b + c, -D.TAIL_T / 2 - c), (b + c, D.TAIL_T / 2 + c), (a - c, D.TAIL_T / 2 + c)]
    p = sheet_part("stab.wpc", "STABILISER", D.STAB_PLAN, True, "GRAIN SPANWISE (LEFT-RIGHT IN THE FRONT VIEW)",
                   ["LEADING EDGE AND TIPS SANDED ROUND, TRAILING EDGE SQUARE (HINGE LINE)",
                    "FIN SLOT 5,5 x 50,5: THE FIN'S TAB GLUED IN WITH EPOXY"], 1, (1, 2), slots=[slot],
                   place={"outline/d42": (-12, 22), "outline/d43": (-22, 0)}, hinge=STAB_HINGE)
    # Hinge line: its z along the span (aircraft y = the part's y), at the middle of the sheet.
    return p


def elevator():
    p = sheet_part("elevator.wpc", "ELEVATOR", D.ELEV_PLAN, True, "GRAIN SPANWISE (LEFT-RIGHT IN THE FRONT VIEW)",
                   ["LEADING EDGE V-BEVELLED 2,5 EACH FACE; TRAILING EDGE SANDED TO 2",
                    "HORN SCREWED THROUGH AT ASSEMBLY (SEE THE FUSELAGE)"], 1, (1, 2), hinge=STAB_HINGE)
    return p


def fin():
    a, b = FIN_TAB
    pts = list(D.FIN_SIDE)
    pts = [pts[0], (a, D.Z_FIN), (a, D.Z_STAB), (b, D.Z_STAB), (b, D.Z_FIN)] + pts[1:]
    p = sheet_part("fin.wpc", "FIN", pts, False, "GRAIN UP THE LEADING EDGE'S DIRECTION (STIFF SPANWISE)",
                   ["THE TAB GOES THROUGH THE STAB; GLUE TO THE STAB AND THE REAR DECK",
                    "LEADING EDGE SANDED ROUND; CUT-AWAY AT THE BACK CLEARS 20 DEG UP ELEVATOR"], 1, (1, 2), hinge=FIN_HINGE)
    return p


def rudder():
    p = sheet_part("rudder.wpc", "RUDDER", D.RUDDER_SIDE, False, "GRAIN UPRIGHT (UP-DOWN IN THE FRONT VIEW)",
                   ["LEADING EDGE: V-BEVEL FOR THE HINGE GAP; HINGED ON THE FIN AND THE TAIL POST",
                    "HORN LOW ON THE LEFT FACE (SEE THE TAIL ASSEMBLY)"], 1, (1, 2), hinge=FIN_HINGE)
    return p


PARTS = {"stab": stab, "elevator": elevator, "fin": fin, "rudder": rudder}

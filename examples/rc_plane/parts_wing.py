"""The wing's made parts. Sheet parts are drawn on YZ (u = y, v = z: the Front view shows them as cut)
and are their sheet's thickness along +x; the wing places them turned into the aircraft's axes."""
from workpiece import Part, view, projected, topo
import design as D
import common as C


def table_pts(stations, x0=None, x1=None):
    """(x, y) in mm of the Clark Y table points (chord D.CHORD) with x0 <= x <= x1 (% chord)."""
    out = []
    for xc, yc in stations:
        if (x0 is None or xc >= x0 - 1e-9) and (x1 is None or xc <= x1 + 1e-9):
            out.append((xc * D.CHORD / 100, yc * D.CHORD / 100))
    return out


def ordinates(x0, x1, x, y):
    """The table of the aerofoil's ordinates the outline goes through (mm): X from the aerofoil's nose,
    Z from the flat bottom line; with what the front edge stands back from the nose."""
    st = sorted({round(v, 4) for v, _ in D.CLARK_Y_UPPER + D.CLARK_Y_LOWER if x0 - 1e-9 <= v <= x1 + 1e-9} | {round(x1, 4)})
    rows = [["% CHORD"] + [C.fmt(v, 1) for v in st],
            ["X"] + [C.fmt(v * D.CHORD / 100, 1) for v in st],
            ["Z UPPER"] + [C.fmt(D.upper(v) * D.CHORD / 100) for v in st],
            ["Z LOWER"] + [C.fmt(D.lower(v) * D.CHORD / 100) for v in st]]
    title = C.note(None, (x + (18 + 14 * len(st)) / 2, y + 4), "CLARK Y ORDINATES, mm: X FROM THE NOSE (10,5 AHEAD OF THE FRONT EDGE), Z FROM THE FLAT BOTTOM",
                   height=2.5)
    return [title] + C.table(x, y, rows, [18] + [14] * len(st))


def rib():
    """Wing rib, balsa 3: the Clark Y section from the back of the leading edge (5 % chord) to the
    front of the rear spar web (74.8 %), the spar tube's hole at the quarter chord and a hole for the
    aileron servo's lead. Its origin is the aerofoil's nose, on the flat lower reference line."""
    p = Part(material="Balsa", file="rib.wpc", title="WING RIB")
    s = p.sketch("YZ", id="outline", show_in="front")
    x0, x1 = 100 * D.LE_DEPTH / D.CHORD, 100 * D.X_WEB / D.CHORD
    top = table_pts(D.CLARK_Y_UPPER, x0, x1) + [(D.X_WEB, D.upper(x1) * D.CHORD / 100)]
    bottom = [(D.X_WEB, 0.0)] + table_pts(D.CLARK_Y_LOWER, x0, 30)[::-1]
    names, lines = C.outline(s, top + bottom)
    front_top, back_top, back_bottom, front_bottom = names[0], names[len(top) - 1], names[len(top)], names[-1]
    # (The outline's own sizes, as references: it is fixed by the table.)
    flat = names[len(top) + 1]          # where the flat bottom starts (30 % chord)
    s.distance_u(front_top, back_top, D.X_WEB - D.LE_DEPTH, reference=True, id="length", decimals=1)
    s.distance_v(front_bottom, front_top, (D.upper(5) - D.lower(5)) * D.CHORD / 100, reference=True,
                 id="front_h", decimals=1)
    s.distance_v(flat, back_top, D.upper(x1) * D.CHORD / 100, reference=True, id="back_h", decimals=1)
    # The spar's hole and the lead's hole, from the front edge and the flat bottom.
    sp = s.point(D.SPAR_X, D.SPAR_Z, "spar_c")
    s.circle(sp, D.SPAR_HOLE / 2, "spar")
    s.diameter("spar", D.SPAR_HOLE, tol=(0.1, 0.0), id="spar_d")
    s.distance_u(front_top, sp, D.SPAR_X - D.LE_DEPTH, id="spar_x")
    s.distance_v(flat, sp, D.SPAR_Z, id="spar_z", at=(-112, -2))
    wc = s.point(D.WIRE_X, D.WIRE_Z, "wire_c")
    s.circle(wc, D.WIRE_HOLE / 2, "wire")
    s.diameter("wire", D.WIRE_HOLE, id="wire_d")
    s.distance_u(sp, wc, D.WIRE_X - D.SPAR_X, id="wire_x")
    s.distance_v(flat, wc, D.WIRE_Z, id="wire_z", at=(62, -8))
    p.extrude(s, D.RIB_T, combine="NewBody", id="rib")
    notes = ordinates(x0, x1, 30, 100)
    p.drawing(views=[view("front", "Front", (215, 200)), projected("top", "front", "Below", 70)],
              scale=(2, 1), format="A3", id="drawing", general_tolerance="±0,2 (LASER CUT)",
              notes=C.cut_notes("A3", "BALSA 3 mm SHEET 3 x 100 x 1000, MEDIUM GRADE (150-170 kg PER CUBIC METRE)",
                                "GRAIN ALONG THE CHORD (LEFT-RIGHT IN THE FRONT VIEW)",
                                ["OUTLINE: CLARK Y, CHORD 210, THROUGH THE TABULATED POINTS",
                                 "QTY 18 PER AEROPLANE"]) + notes)
    return p


PARTS = {"rib": rib}


def strip_sheet(p, section_at, length_at, length_scale, made, notes, qty, fmt="A3", sec_scale=(2, 1), process=None):
    """A long part's sheet: its section true size (Front) and its length (Right, to a smaller scale)."""
    p.drawing(views=[view("front", "Front", section_at, scale=sec_scale),
                     view("side", "Right", length_at, scale=length_scale)],
              scale=sec_scale, format=fmt, id="drawing", general_tolerance=made[1],
              notes=C.cut_notes(fmt, made[0], notes[0], list(notes[1:]) + [f"QTY {qty} PER AEROPLANE"], process=process))


def span_extrude(p, s, length, id):
    """The section `s` (on YZ: u = chord from the nose, v = height) run along the span, `length`."""
    p.extrude(s, length, combine="NewBody", id=id)
    p.on_sheet(f"{id}", show_in="side")


def leading_edge():
    """Leading edge: balsa, the aerofoil's nose (0 - 5 % chord) shaped from 12 x 18 stock (sanded to the
    template); the ribs butt against its flat back. Its frame is the wing's chord frame."""
    p = Part(material="Balsa", file="leading_edge.wpc", title="LEADING EDGE")
    s = p.sketch("YZ", id="section", show_in="front")
    x1 = 100 * D.LE_DEPTH / D.CHORD
    pts = table_pts(D.CLARK_Y_UPPER, 0, x1)[::-1] + table_pts(D.CLARK_Y_LOWER, 1.25, x1)
    names, _ = C.outline(s, pts)
    k_bot = len(table_pts(D.CLARK_Y_UPPER, 0, x1)) - 1
    s.distance_u(names[k_bot], names[0], D.LE_DEPTH, reference=True, id="depth", decimals=1)
    s.distance_v(names[-1], names[0], (D.upper(x1) - D.lower(x1)) * D.CHORD / 100, reference=True,
                 id="back_h", decimals=2)
    span_extrude(p, s, D.HALF_SPAN, "le")
    strip_sheet(p, (90, 215), (215, 130), (1, 2),
                ("BALSA 12 x 18 STRIP, MEDIUM-HARD GRADE", "±0,2 SECTION / ±1 LENGTH"),
                ["GRAIN ALONG THE LENGTH", "SECTION: CLARK Y NOSE 0 - 5 % CHORD 210, POINTS AS THE RIB'S TABLE:",
                 "X 0 / 2,63 / 5,25 / 10,5;  UPPER 7,35 / 11,45 / 13,65 / 16,59;  LOWER 7,35 / 4,05 / 3,09 / 1,95",
                 "SHAPE: PLANE AND SAND TO A CARD TEMPLATE OF THE SECTION"], 2)
    return p


def spar():
    """Main spar: pultruded carbon tube 10 x 8, one per half, at the quarter chord."""
    p = Part(material="Carbon fibre", file="spar.wpc", title="MAIN SPAR")
    s = p.sketch("YZ", id="section", show_in="front")
    c = s.point(D.SPAR_X, D.SPAR_Z, "c")
    s.fix(c)
    s.circle(c, D.SPAR_OD / 2, "od")
    s.circle(c, D.SPAR_ID / 2, "id")
    s.diameter("od", D.SPAR_OD, id="od_d")
    s.diameter("id", D.SPAR_ID, id="id_d", reference=False)
    span_extrude(p, s, D.HALF_SPAN, "tube")
    strip_sheet(p, (90, 215), (215, 130), (1, 2),
                ("CARBON TUBE 10 x 8 PULTRUDED, 1000 LONG", "±0,5 LENGTH"),
                ["CUT WITH A FINE-TOOTH SAW OR CUT-OFF DISC, ENDS SQUARE, LIGHTLY SANDED",
                 "SCUFF WITH 240 GRIT WHERE GLUED (RIBS, JOINER)"], 2)
    return p


def joiner():
    """Spar joiner: carbon tube 8 x 6, 200 long, half in each spar, epoxied."""
    p = Part(material="Carbon fibre", file="joiner.wpc", title="SPAR JOINER")
    s = p.sketch("YZ", id="section", show_in="front")
    c = s.point(D.SPAR_X, D.SPAR_Z, "c")
    s.fix(c)
    s.circle(c, D.JOINER_OD / 2, "od")
    s.circle(c, D.JOINER_ID / 2, "id")
    s.diameter("od", D.JOINER_OD, id="od_d", tol=(0.0, -0.1))
    s.diameter("id", D.JOINER_ID, id="id_d")
    p.extrude(s, D.JOINER_L, combine="NewBody", symmetric=True, id="tube")
    p.on_sheet("tube", show_in="side")
    strip_sheet(p, (110, 190), (290, 190), (1, 1),
                ("CARBON TUBE 8 x 6 PULTRUDED", "±0,5 LENGTH"),
                ["SAND THE OUTSIDE TO A SLIP FIT IN THE SPAR (8,0 BORE)", "MARK THE MIDDLE; EPOXY 100 INTO EACH SPAR"], 1)
    return p


def web():
    """Rear spar web: balsa 3 sheet strip on edge, the ribs' backs against its front, the ailerons and
    trailing edges hinged / glued to its back. It carries the hinge line (frame `hinge`)."""
    p = Part(material="Balsa", file="web.wpc", title="REAR SPAR WEB")
    s = p.sketch("YZ", id="section", show_in="front")
    r = s.rect("w", D.X_WEB, 0, D.WEB_T, D.WEB_H)
    s.fix(r.points[0])
    s.distance_u(r.points[0], r.points[1], D.WEB_T, id="t")
    s.distance_v(r.points[1], r.points[2], D.WEB_H, id="h")
    span_extrude(p, s, D.HALF_SPAN, "web")
    hinge_frame(p, D.X_HINGE + D.HINGE_GAP / 2, D.WEB_H / 2)
    strip_sheet(p, (90, 215), (215, 130), (1, 2),
                ("BALSA 3 mm SHEET, MEDIUM GRADE, STRIP 12,7 WIDE", "±0,2 (LASER)"),
                ["GRAIN ALONG THE LENGTH", "CA HINGE SLOTS: SEE THE WING ASSEMBLY (CUT AT ASSEMBLY)"], 2,
                process="LASER CUT FROM 100 WIDE SHEET (7 STRIPS)")
    return p


def hinge_frame(p, x, z):
    """The hinge line as a frame: at chord x, height z, its z along the span (the part's x)."""
    import shop_ext
    shop_ext.frame(p, "hinge", (0.0, x, z), ((0, 1, 0), (0, 0, 1), (1, 0, 0)))


def wedge(p, x0, nose):
    """A trailing-edge section from x0 (its front, WEB_H high) to the trailing edge (TE_T thick);
    `nose`: the aileron's V nose on the hinge line instead of a square front."""
    s = p.sketch("YZ", id="section", show_in="front")
    te = [(D.CHORD, 0.0), (D.CHORD, D.TE_T)]
    v = 3.0                                  # the V nose's depth: ±25 deg before the corners touch the web
    if nose:
        pts = [(x0, D.WEB_H / 2), (x0 + v, 0.0)] + te + [(x0 + v, D.WEB_H)]
    else:
        pts = [(x0, 0.0)] + te + [(x0, D.WEB_H)]
    n, l = C.outline(s, pts, fix=False)
    s.fix(n[0])
    if nose:
        s.horizontal(l[1]); s.vertical(l[2])
        s.distance_v(n[1], n[0], D.WEB_H / 2, id="nose_z")
        s.distance_v(n[1], n[4], D.WEB_H, id="h")
        s.vertical(n[1], n[4])
        s.distance_u(n[0], n[1], v, id="v")
        s.distance_u(n[0], n[2], D.CHORD - x0, id="chord")
        s.distance_v(n[2], n[3], D.TE_T, id="te")
    else:
        s.horizontal(l[0]); s.vertical(l[1]); s.vertical(l[3])
        s.distance_v(n[0], n[3], D.WEB_H, id="h")
        s.distance_u(n[0], n[1], D.CHORD - x0, id="chord")
        s.distance_v(n[1], n[2], D.TE_T, id="te")
    return s, n


def trailing_edge():
    """Inner trailing edge (fixed, root to the aileron): balsa aileron stock 12,7 x 50, glued to the web."""
    p = Part(material="Balsa", file="trailing_edge.wpc", title="TRAILING EDGE")
    s, n = wedge(p, D.X_HINGE, False)
    span_extrude(p, s, D.AILERON_Y0, "te")
    strip_sheet(p, (90, 215), (215, 130), (1, 2),
                ("BALSA AILERON STOCK 12,7 x 50 (OR PLANED FROM 13 x 50 STRIP)", "±0,3 SECTION / ±1 LENGTH"),
                ["GRAIN ALONG THE LENGTH"], 2, process="CUT TO LENGTH, ENDS SQUARE")
    return p


def aileron():
    """Aileron: balsa aileron stock with a V nose on the hinge line (CA hinges), 289 long."""
    p = Part(material="Balsa", file="aileron.wpc", title="AILERON")
    s, n = wedge(p, D.X_HINGE + D.HINGE_GAP, True)
    span_extrude(p, s, D.HALF_SPAN - D.AILERON_Y0 - D.AILERON_GAP, "aileron")
    hinge_frame(p, D.X_HINGE + D.HINGE_GAP / 2, D.WEB_H / 2)
    strip_sheet(p, (90, 215), (215, 130), (1, 2),
                ("BALSA AILERON STOCK 12,7 x 50", "±0,3 SECTION / ±1 LENGTH"),
                ["GRAIN ALONG THE LENGTH", "V NOSE: PLANE / SAND 3 DEEP TO THE HINGE LINE"], 2,
                process="CUT TO LENGTH, ENDS SQUARE")
    return p


PARTS.update({"leading_edge": leading_edge, "spar": spar, "joiner": joiner, "web": web,
              "trailing_edge": trailing_edge, "aileron": aileron})

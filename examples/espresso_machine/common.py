"""What every part script of the espresso machine shares: the library, the output folder, the
materials, and the helpers the library does not have (logged in NOTES.md)."""
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "hosts", "python"))

from workpiece import (Part, shop, topo, axis, datum, view, projected, section_view, detail_view,  # noqa: E402,F401
                       note, anchor, mate, seat, placed, balloon, material, profile)
from design import *  # noqa: E402,F401,F403  (this folder's design.py: the numbers)

OUT = HERE


def out(name):
    return os.path.join(OUT, name + ".wpc")


_materials_done = False


def materials():
    """The materials the library lacks, in this folder's materials.json (once)."""
    global _materials_done
    if _materials_done:
        return
    material(OUT, "Brass CW614N", 8470, like="Brass")
    material(OUT, "Stainless 1.4301", 7900, like="Stainless steel")
    material(OUT, "POM", 1410, colour=(30, 30, 32), roughness=0.4)
    material(OUT, "POM white", 1410, colour=(235, 235, 230), roughness=0.4)
    material(OUT, "EPDM", 1150, colour=(25, 25, 25), roughness=0.8)
    material(OUT, "Silicone", 1150, colour=(220, 60, 40), roughness=0.6)
    material(OUT, "Plastic (bought)", 1200, colour=(40, 40, 44), roughness=0.5)
    _materials_done = True


# ------------------------------------------------------------------ notes in place of callouts
# (A tapped hole's callout lands in no view: NOTES.md 23:09. Its words go on a leader instead.)

def notes_of(p):
    return p.__dict__.setdefault("_extra_notes", [])


def tapped(p, id, normal, offset, at_uv, size, thread, drill, view_id, text_at, to, count=1,
           pitch=None, name=None, extra="", place_in="end"):
    """Tapped holes (metric `size`, or a pipe thread: `pitch` with `name` "G 1/8") at the points
    at_uv of the plane normal = offset, with their callout as words on a leader (`to` a model
    point on the hole's rim, as the view shows it)."""
    how = dict(kind="Tapped", thread_depth=thread)
    if pitch is None:
        how["size"] = size
        dia = float(size[1:])
        drill_d = TAP_DRILL[size]
        label = f"{size}"
    else:
        how["pitch"] = pitch
        dia = size
        drill_d = {9.728: 8.8, 20.955: 18.6}[size]
        label = name
    shop.holes_on(p, id, normal, offset, at_uv, dia, drill, **how)
    if place_in:
        p.on_sheet(id + "_place", show_in=place_in)
    if pitch is None:
        # (A metric tapped hole's own callout, ISO 129-1: the library places it again.)
        p.on_sheet(id + "/callout", show_in=view_id, at=text_at)
        if extra:
            notes_of(p).append(note(None, (0, 0), extra, dimension=id + "/callout"))
        return id
    # A pipe thread (ISO 228-1) is named by its words: the callout would give it as M9.728×0.907.
    p.on_sheet(id + "/callout", on_drawing=False)
    words = (f"{count}× " if count > 1 else "") + f"{label} × {fmt(thread)} DEEP, DRILL Ø{fmt(drill_d)} × {fmt(drill)}" + (f" {extra}" if extra else "")
    notes_of(p).append(note(view_id, text_at, words, to=to))
    return id


TAP_DRILL = {"M3": 2.5, "M4": 3.3, "M5": 4.2, "M6": 5.0, "M8": 6.8, "M10": 8.5}


def fmt(v):
    """A number as a drawing writes it: comma, no trailing zeros."""
    s = f"{v:.2f}".rstrip("0").rstrip(".")
    return s.replace(".", ",")


# ------------------------------------------------------------------ cables and tubes
CABLES = []   # (label, kind, from, to, length mm, plugs): for the wiring list and bom.json


def route_length(points, slack):
    """A cable's cut length: the polyline through its ends' leads and its route, plus slack %."""
    L = sum(math.dist(a, b) for a, b in zip(points, points[1:]))
    return L * (1 + slack / 100.0)


def holes(p, id, normal, offset, at_uv, dia, depth, place_in="end", words=None, **how):
    """Plain holes (shop.holes_on), their places dimensioned in `place_in`; `words` (view, at,
    text, to) puts the callout as words on a leader instead (where the callout finds no view)."""
    shop.holes_on(p, id, normal, offset, at_uv, dia, depth, **how)
    if place_in:
        p.on_sheet(id + "_place", show_in=place_in)
    if words:
        v, at, text, to = words
        p.on_sheet(id + "/callout", on_drawing=False)
        notes_of(p).append(note(v, at, text, to=to))


def tapped_circle(p, id, z, pcd, size, count, phase, thread, drill, view_id, text_at, to):
    """`count` tapped holes on a pitch circle about Z from the face at z (shop.bolt_circle: Ø and
    angle dimensioned, one hole and a pattern), the callout as words on a leader."""
    shop.bolt_circle(p, id, z, pcd / 2, float(size[1:]), count, phase=phase, depth=drill, kind="Tapped",
                     size=size, thread_depth=thread)
    p.on_sheet(id + "/callout", show_in=view_id, at=text_at)


def stock_line(text):
    """A stock / process line for the sheet's notes block (see sheet_notes)."""
    return {"stock": text}


def sheet_notes(p, left=30.0, top=72.0, wrap=180.0):
    """The part's notes: its stock and process lines as one left-aligned block (shop.notes_block)
    at the sheet's lower left, the rest as they are."""
    notes = notes_of(p)
    lines = [n["stock"] for n in notes if "stock" in n]
    return [n for n in notes if "stock" not in n] + (shop.notes_block(lines, left, top, wrap=wrap) if lines else [])

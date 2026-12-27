#!/usr/bin/env python3
"""build_site.py <out dir>: writes the pages of the site into a folder assemble.sh has made.

Written here: index.html (the home page), features.html, benchmarks.html, download.html,
blog/index.html and blog/<post>.html (from blog/posts.json and blog/<post>.html beside this
script, if there are any), scripts/<example>.html (each example's script,
highlighted), examples/index.html (every example with its sheets), privacy.html, licenses.html (third-party notices), 404.html, robots.txt and sitemap.xml. Every page but the privacy
page loads analytics.js (anonymous statistics; off unless the deploy set a key). Read at build time, never copied by hand:

  examples/index.json          the gallery (a card per example)
  docs/benchmarks/results.json the benchmark section
  Cargo.toml                   the version (the names of the release files)
  hosts/python/pyproject.toml        the name on PyPI
  hosts/website/frontend/site.json            the repository, whether a release exists, the file names of a release
                               (.github/workflows/release.yml makes them: change them together)
  $SITE_URL                    where the site is served from (default: site.json's)

Static output only; nothing is loaded from outside the site. The standard library only.
"""
import functools
import hashlib
import html
import json
import os
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
OUT = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else sys.exit(__doc__)

CONF = json.loads((HERE / "site.json").read_text())
SITE_URL = os.environ.get("SITE_URL", CONF["site_url"]).rstrip("/") + "/"
GH = CONF["repository"]
BLOB = f"{GH}/blob/{CONF['branch']}"
TREE = f"{GH}/tree/{CONF['branch']}"
NAME = "Workpiece"
HEADLINE = "Open-source CAD, remixed for the age of agents"
TAGLINE = ("The best ideas from the CAD programs you know, in one open app. Your AI agent designs the part, "
           "and Workpiece checks the work.")


def read_version():
    text = (REPO / "Cargo.toml").read_text()
    section = re.search(r"\[workspace\.package\](.*?)(?:\n\[|\Z)", text, re.S).group(1)
    return re.search(r'^version\s*=\s*"([^"]+)"', section, re.M).group(1)


def read_pip_name():
    text = (REPO / "hosts" / "python" / "pyproject.toml").read_text()
    return re.search(r'^name\s*=\s*"([^"]+)"', text, re.M).group(1)


VERSION = read_version()
PIP = read_pip_name()
e = html.escape


@functools.cache
def stamp(rel):
    """The first of the hash of the file at `rel` of this folder; none where it is not one of ours."""
    path = HERE / rel
    return hashlib.sha256(path.read_bytes()).hexdigest()[:10] if path.is_file() else None


def stamped(text):
    """`text` with what it shows of assets/ asked for by contents too (`four.jpg?v=<hash>`): these are
    kept for a day (_headers), and one that was changed under its old name would be the old one so long."""
    def one(m):
        v = stamp(m[2])
        return f"{m[1]}{m[2]}?v={v}{m[3]}" if v else m[0]
    ours = "|".join(map(re.escape, ("../", SITE_URL)))
    return re.sub(rf'''((?:src|href|poster|content)="(?:{ours})*)(assets/[^"?#]+)(")''', one, text)


def write(rel, text):
    path = OUT / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(stamped(text) if rel.endswith(".html") else text, encoding="utf-8")


# ---------------------------------------------------------------- page frame

NAV = [("Features", "features.html"), ("Examples", "examples/"), ("Learn", "learn.html"),
       ("For teams", "teams.html"), ("Blog", "blog/"), ("Get it", "download.html")]


def pretty(path):
    """A page's address as Cloudflare Pages serves it: foo.html is served at foo (and redirected there)."""
    return path[:-5] if path.endswith(".html") else path


# The community's chat (the invite does not expire).
DISCORD = "https://discord.gg/btRDgrcwJ5"

# Where the project can be sponsored.
KOFI = "https://ko-fi.com/tobiasjacob"

# The demonstration video on YouTube.
VIDEO = "YkeahgvrS-c"

def page(title, description, body, root="", path="", extra_head="", script="", base=False, statistics=True,
         kind="website", image=None, image_alt=None):
    """One page. `root` is the way back to the site's top ('' or '../'); `path` its place under SITE_URL."""
    canonical = SITE_URL + pretty(path)
    here = lambda h: path == h or (h.endswith("/") and path.startswith(h))
    nav = "".join(f'<a href="{root}{h}"{" aria-current=page" if here(h) else ""}>{t}</a>' for t, h in NAV
                  if h != "blog/" or posts())   # (no blog in the menu while it has no post)
    nav += f'<a href="{root}docs/">Documentation</a><a href="{GH}">GitHub</a><a href="{DISCORD}">Discord</a><a class="sponsor" href="{KOFI}">Sponsor</a>'
    base_tag = f'<base href="{SITE_URL}">' if base else ""
    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
{base_tag}<title>{e(title)}</title>
<meta name="description" content="{e(description)}">
<meta name="color-scheme" content="light dark">
<link rel="canonical" href="{e(canonical)}">
<link rel="icon" type="image/png" href="{root}assets/favicon.png">
<link rel="apple-touch-icon" href="{root}assets/apple-touch-icon.png">
<meta property="og:type" content="{kind}">
<meta property="og:site_name" content="{NAME}">
<meta property="og:title" content="{e(title)}">
<meta property="og:description" content="{e(description)}">
<meta property="og:url" content="{e(canonical)}">
<meta property="og:image" content="{SITE_URL}{image or "assets/og.png"}">
{"" if image else '<meta property="og:image:width" content="1200">' + chr(10) + '<meta property="og:image:height" content="630">'}
<meta property="og:image:alt" content="{e(image_alt or "Workpiece: open-source CAD, remixed for the age of agents, beside an RC car, a drone, a tug and an aeroplane designed in it")}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{e(title)}">
<meta name="twitter:description" content="{e(description)}">
<meta name="twitter:image" content="{SITE_URL}{image or "assets/og.png"}">
<link rel="stylesheet" href="{root}style.css">
{f'<script src="{root}analytics.js" defer></script>' if statistics else ""}
{extra_head}</head>
<body>
<a class="skip" href="#main">Skip to the content</a>
<header class="top">
  <div class="wrap">
    <a class="brand" href="{root or './'}"><img src="{root}assets/favicon.png" alt="" width="28" height="28">{NAME}</a>
    <nav aria-label="Main">{nav}</nav>
  </div>
</header>
<main id="main">
{body}
</main>
{footer(root)}
{script}</body>
</html>
"""


def footer(root=""):
    return f"""<footer>
  <div class="wrap">
    <p><strong>{NAME}</strong> is licensed under <a href="{BLOB}/LICENSE-MIT">MIT</a> or
    <a href="{BLOB}/LICENSE-APACHE">Apache-2.0</a>, at your option.</p>
    <p class="links"><a href="{GH}">Repository</a> <a href="{root}docs/">Documentation</a>
    <a href="{BLOB}/CONTRIBUTING.md">Contributing</a> <a href="{GH}/issues">Issues</a> <a href="{DISCORD}">Discord</a>
    <a href="{KOFI}">Sponsor on Ko-fi</a>
    <a href="{root}benchmarks.html">Benchmarks</a> <a href="{BLOB}/CHANGELOG.md">Changelog</a> <a href="{root}privacy.html">Privacy</a>
    <a href="{root}licenses.html">Licences</a></p>
    <p class="small">Open CASCADE, KiCad, FreeCAD, STEP and other names belong to their owners; they are
    named only to identify them. Icons and example models are original to the project.</p>
  </div>
</footer>"""


# ---------------------------------------------------------------- highlighting

PY_KEYWORDS = set("""False None True and as assert async await break class continue def del elif else except
finally for from global if import in is lambda nonlocal not or pass raise return try while with yield""".split())
TOKEN = re.compile(r'''
    (?P<comment>\#[^\n]*)
  | (?P<string>[rbfRBF]{0,2}(?:"""[\s\S]*?"""|\'\'\'[\s\S]*?\'\'\'|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'))
  | (?P<number>\b\d+(?:\.\d*)?(?:[eE][-+]?\d+)?\b)
  | (?P<name>[A-Za-z_][A-Za-z_0-9]*)
''', re.X)


def highlight(code):
    """Python source to HTML spans; keywords, strings, numbers, comments and the names after def/class."""
    out, pos, after_def = [], 0, False
    for m in TOKEN.finditer(code):
        out.append(e(code[pos:m.start()]))
        kind, text = m.lastgroup, m.group()
        if kind == "name":
            if text in PY_KEYWORDS:
                out.append(f'<span class="k">{text}</span>')
                after_def = text in ("def", "class")
                pos = m.end()
                continue
            out.append(f'<span class="f">{text}</span>' if after_def else e(text))
            after_def = False
        else:
            out.append(f'<span class="{ {"comment": "c", "string": "s", "number": "n"}[kind] }">{e(text)}</span>')
        pos = m.end()
    out.append(e(code[pos:]))
    return "".join(out)


def agent_prompt(root=""):
    """The prompt to paste into an agent (blog/agent_prompt.txt), in a box that scrolls, with a button
    that copies it."""
    text = (BLOG_DIR / "agent_prompt.txt").read_text().strip() + " "
    return f"""<div class="prompt">
  <div class="prompt-bar"><span>Prompt for your agent</span>
  <button type="button" class="button copy-prompt" data-copy="agent-prompt">Copy the prompt</button></div>
  <pre class="code" id="agent-prompt" tabindex="0" aria-label="The prompt to paste into an agent"><code>{e(text)}</code></pre>
</div>
<script>
document.querySelectorAll('.copy-prompt').forEach(function (b) {{
  b.addEventListener('click', function () {{
    var text = document.getElementById(b.dataset.copy).textContent;
    var said = function (t) {{ var was = b.textContent; b.textContent = t; setTimeout(function () {{ b.textContent = was; }}, 1600); }};
    if (navigator.clipboard && navigator.clipboard.writeText) {{
      navigator.clipboard.writeText(text).then(function () {{ said('Copied'); }}, function () {{ said('Select it and copy'); }});
    }} else {{
      var r = document.createRange(); r.selectNodeContents(document.getElementById(b.dataset.copy));
      var s = window.getSelection(); s.removeAllRanges(); s.addRange(r);
      try {{ document.execCommand('copy'); said('Copied'); }} catch (e) {{ said('Select it and copy'); }}
    }}
  }});
}});
</script>"""


def code_block(code, label):
    return f'<pre class="code" tabindex="0" aria-label="{e(label)}"><code>{highlight(code)}</code></pre>'


# ---------------------------------------------------------------- examples

EXAMPLES = json.loads((REPO / "examples" / "index.json").read_text())["examples"]


def app(name, tab=""):
    return f"app/?open={name}" + (f"&amp;tab={tab}" if tab else "")


def sheets(ex):
    """The example's drawing sheets that have an SVG: the main one first, then drawing-<name>.svg sorted.
    Each: svg and pdf (paths under examples/), a label, and the sheet's size in px for width/height."""
    drawing = ex.get("drawing")
    if not drawing:
        return []
    folder = (REPO / "examples" / drawing).parent
    main = folder / (Path(drawing).stem + ".svg")
    files = ([main] if main.exists() else []) + sorted(folder.glob("drawing-*.svg"))
    out = []
    for f in files:
        rel = f.relative_to(REPO / "examples").as_posix()
        box = re.search(r'viewBox="0 0 ([0-9.]+) ([0-9.]+)"', f.read_text()[:400])
        w, h = (float(box.group(1)), float(box.group(2))) if box else (420.0, 297.0)
        pdf = f.with_suffix(".pdf")
        if f == main:
            label = "Assembly" if "assembly" in ex["title"].lower() or ex.get("project") else "Part"
        else:
            label = f.stem[len("drawing-"):].replace("_", " ").capitalize()
        out.append({"svg": rel, "pdf": pdf.relative_to(REPO / "examples").as_posix() if pdf.exists() else None,
                    "label": label, "key": f.stem, "w": round(w * 4), "h": round(h * 4)})
    return out


def sheet_figure(ex, root="", eager=False):
    """The example's first sheet, large, opening full size on a click; the others as thumbnails that swap in."""
    shs = sheets(ex)
    if not shs:
        return ""
    n, t = ex["name"], ex["title"]
    first = shs[0]
    load = 'loading="eager"' if eager else 'loading="lazy"'

    def attrs(sh):
        return (f'data-svg="{root}examples/{e(sh["svg"])}" data-pdf="{root}examples/{e(sh["pdf"] or "")}" '
                f'data-title="{e(t)}: {e(sh["label"].lower())} sheet" data-sheet-name="{e(sh["key"])}" '
                f'data-open="{root}{app(n, "drawing")}"')
    thumbs = ""
    if len(shs) > 1:
        buttons = "".join(
            f'<button type="button" class="sheet-thumb" aria-pressed="{"true" if i == 0 else "false"}" {attrs(sh)} '
            f'data-w="{sh["w"]}" data-h="{sh["h"]}">'
            f'<img src="{root}examples/{e(sh["svg"])}" alt="" width="{sh["w"]}" height="{sh["h"]}" loading="lazy" decoding="async">'
            f'<span>{e(sh["label"])}</span></button>' for i, sh in enumerate(shs))
        thumbs = f'<div class="sheet-thumbs" role="group" aria-label="{len(shs)} sheets of {e(t)}">{buttons}</div>'
    return f"""<figure class="sheet-fig">
    <button type="button" class="sheet-open" {attrs(first)} aria-label="Open the drawing sheet of {e(t)} full size">
      <img src="{root}examples/{e(first['svg'])}" alt="The ISO drawing sheet of {e(t)}: views with dimensions and a title block" width="{first['w']}" height="{first['h']}" {load} decoding="async">
    </button>
    {thumbs}
  </figure>"""


def render_figure(ex):
    """For an example without drawing sheets (one modelled by hand in the app): its picture, large, where
    the sheets would be."""
    if not ex.get("render"):
        return ""
    return f"""<figure class="sheet-fig">
    <a href="{e(ex['render'])}"><img src="{e(ex['render'])}" alt="{e(ex['title'])}, rendered" width="1200" height="900" loading="lazy" decoding="async"></a>
  </figure>"""


def card_links(ex, root=""):
    n = ex["name"]
    shs = sheets(ex)
    links = [f'<a href="{root}{app(n)}" class="needs-desktop">Open in the app</a>']
    if shs:
        links.append(f'<a href="{root}{app(n, "drawing")}" class="needs-desktop">Drawing in the app</a>')
    if shs and shs[0]["pdf"]:
        links.append(f'<a href="{root}examples/{e(shs[0]["pdf"])}" data-sheet-name="{e(shs[0]["key"])}">PDF</a>')
    if ex.get("script"):
        links.append(f'<a href="{root}scripts/{n}.html">Script</a>')
    return " ".join(links)


def gallery(root="", limit=None):
    cards = []
    for ex in EXAMPLES[:limit]:
        n = ex["name"]
        shs = sheets(ex)
        tags = "".join(f"<li>{e(t)}</li>" for t in ex.get("tags", []))
        cards.append(f"""<article class="card" data-example="{e(n)}">
  <a class="card-main" href="{root}{app(n)}" data-sheet="{root + 'examples/' + e(shs[0]['svg']) if shs else ''}">
    <img src="{root}examples/{e(ex['thumbnail'])}" alt="{e(ex['title'])}: a shaded view of the part" width="640" height="480" loading="lazy" decoding="async">
  </a>
  {sheet_figure(ex, root)}
  <h3><a href="{root}{app(n)}">{e(ex['title'])}</a></h3>
  <p>{e(ex['description'])}</p>
  <ul class="tags" aria-label="Tags">{tags}</ul>
  <p class="card-links">{card_links(ex, root)}</p>
</article>""")
    return "\n".join(cards)


def examples_page():
    """examples/index.html: every example in a row of its own, the render beside its sheets, large."""
    rows = []
    for ex in EXAMPLES:
        n = ex["name"]
        tags = "".join(f"<li>{e(t)}</li>" for t in ex.get("tags", []))
        rows.append(f"""<article class="ex-row" id="{e(n)}" data-example="{e(n)}">
  <div class="ex-side">
    <a class="ex-render" href="../{app(n)}"><img src="{e(ex['thumbnail'])}" alt="{e(ex['title'])}: a shaded view of the part" width="640" height="480" loading="lazy" decoding="async"></a>
    <h2><a href="../{app(n)}">{e(ex['title'])}</a></h2>
    <p>{e(ex['description'])}</p>
    <ul class="tags" aria-label="Tags">{tags}</ul>
    <p class="card-links">{card_links(ex, "../")}</p>
  </div>
  {sheet_figure(ex, "../") or render_figure(ex)}
</article>""")
    body = f"""<div class="wrap examples-page">
  <p class="crumb"><a href="../">&larr; Home</a></p>
  <h1>Examples and their drawings</h1>
  <p class="lead">{len(EXAMPLES)} original parts and assemblies. Each is one Python script that builds the part and its
  ISO drawing sheets; nothing on a sheet was drawn by hand.{"".join(f' The {e(x["title"].split(" (")[0].lower())} is the exception: it was modelled by hand in the app.' for x in EXAMPLES if not x.get("script"))}
  Click a sheet to see it full size, or open the part in the web app, already built.</p>
  {"".join(rows)}
</div>"""
    return page(f"Examples and their drawings – {NAME}", "Every Workpiece example with its ISO drawing sheets, made by the same script as the part.",
                body, root="../", path="examples/", script=LIGHTBOX)


def script_pages():
    pages = []
    for ex in EXAMPLES:
        src = ex.get("script")
        if not src or not (REPO / "examples" / src).exists():
            continue
        code = (REPO / "examples" / src).read_text()
        n = ex["name"]
        body = f"""<div class="wrap prose">
  <p class="crumb"><a href="../examples/">&larr; Examples</a></p>
  <h1>{e(ex['title'])}: the script</h1>
  <p>{e(ex['description'])}</p>
  <p class="actions" data-example="{e(n)}">
    <a class="button" href="../{app(n)}">Open the part in the app</a>
    <a class="button plain" href="../examples/{e(src)}" download>Download the .py</a>
    <a class="button plain" href="{BLOB}/examples/{e(src)}">On GitHub</a>
  </p>
  {code_block(code, ex['title'] + ' script')}
</div>"""
        write(f"scripts/{n}.html", page(f"{ex['title']}: script – {NAME}", ex["description"], body,
                                        root="../", path=f"scripts/{n}.html"))
        pages.append(f"scripts/{n}.html")
    return pages


# ---------------------------------------------------------------- the flange script

def flange_script():
    """hosts/python/agent/examples/flange.py as someone who has pip-installed the package would write it."""
    src = (REPO / "hosts" / "python" / "agent" / "examples" / "flange.py").read_text()
    lines = [ln for ln in src.splitlines() if "sys.path.insert" not in ln]
    text = "\n".join(lines) + "\n"
    text = text.replace("import math, os, sys", "import math")
    text = re.sub(r'out = sys\.argv\[1\] if len\(sys\.argv\) > 1 else "flange.wpc"', 'out = "flange.wpc"', text)
    text = text.replace("report.show()\n", "").replace('print("volume", report.volume)\n', 'print("volume", report.volume)  # mm^3\n')
    return text


# ---------------------------------------------------------------- benchmarks

RESULTS = json.loads((REPO / "docs" / "benchmarks" / "results.json").read_text())
BY_ID = {b["id"]: b for b in RESULTS["benchmarks"]}


def pct(p, t):
    return 100.0 * p / t if t else 0.0


def bar(label, p, t, note=""):
    full = p == t
    return (f'<li class="bar"><span class="bar-label">{e(label)}</span>'
            f'<span class="bar-track" aria-hidden="true"><span class="bar-fill{"" if full else " partial"}" style="width:{pct(p, t):.1f}%"></span></span>'
            f'<span class="bar-num">{p}/{t}{(" " + e(note)) if note else ""}</span></li>')


def brep_section():
    b = BY_ID["brep-conformance"]
    cats = b["categories"]
    rows = [r for r in b["rows"] if r["origin"] != "reproduced"]
    sc = next(r for r in b["rows"] if r["kernel"] == "workpiece")
    others = [r for r in rows if r is not sc]
    ref = others[0]["per_category"]

    def cell(row, c):
        p, t = row["per_category"][c]["pass"], row["per_category"][c]["total"]
        return str(p) if t == ref[c]["total"] else f"{p} of {t}"

    head = "".join(f'<th scope="col">{c}<br>{ref[c]["total"]}</th>' for c in cats)
    trs = []
    # Best first: by the share of cases passed (the "all" column), ties by the number passed, then by
    # the categories' shares in the table's order; on a full tie Workpiece comes first, then by name.
    def rank(r):
        share = [-(r["per_category"][c]["pass"] / r["per_category"][c]["total"]) for c in cats]
        return (-(r["pass"] / r["cases"]), -r["pass"], *share, r is not sc, r["kernel"].lower())
    for r in sorted(others + [sc], key=rank):
        mine = r is sc
        name = f'<a href="{e(r["link"])}">{e(r["kernel"] if r["kernel"] != "workpiece" else "Workpiece")}</a>'
        if mine:
            name = f'<strong>{name}</strong><br><span class="badge">self-scored, run here {e(r["date"])}, {r["cases"]} cases</span>'
        tds = "".join(f"<td>{cell(r, c)}</td>" for c in cats)
        total = str(r["pass"]) if r["cases"] == others[0]["cases"] else f'{r["pass"]} of {r["cases"]}'
        cls = ' class="mine"' if mine else ""
        trs.append(f'<tr{cls}><th scope="row">{name}</th><td>{e(r["version"])}</td>'
                   f'<td>{e(r["licence"])}</td>{tds}<td><strong>{total}</strong></td></tr>')
    table = f"""<p class="small">Cases passed at 1e-7 mm in brep-conformance, suite {e(sc['suite_version'])}, best first (by the share of cases passed, ties by the number passed). The other rows are the maintainers' reports of
{e(others[0]['date'])} (all {others[0]['cases']} cases, each run by them on one machine); Workpiece's row was run here, self-scored,
{"on the same " + str(sc['cases']) + " cases, the NIST files included" if sc['cases'] == others[0]['cases'] else "on " + str(sc['cases']) + " of those cases, so its cells with another denominator say so"}.</p>
<div class="table-wrap" tabindex="0" role="region" aria-label="brep-conformance results by kernel">
<table>
<thead><tr><th scope="col">Kernel</th><th scope="col">Version</th><th scope="col">Licence</th>{head}<th scope="col">all<br>{others[0]['cases']}</th></tr></thead>
<tbody>{"".join(trs)}</tbody></table></div>"""
    bars = "".join(bar(c, sc["per_category"][c]["pass"], sc["per_category"][c]["total"]) for c in cats)
    return sc, others, table, bars


def boolean_groups():
    b = BY_ID["boolean-bench"]
    row = b["rows"][0]
    pc = row["per_category"]
    hand = ["box", "cylinder", "sphere", "turned", "coincident", "tangent", "nearmiss", "chain", "random", "features"]
    brep = [k for k in pc if k.startswith("brep-")]
    groups = [("Hand-made cases with closed-form answers", hand),
              (f"brep-bench's cases ({len(brep)} categories)", brep),
              ("Parts of public STEP files: halved, drilled, combined", ["step"]),
              ("675 public STEP files imported as solids", ["step-import"]),
              ("step-conformance cells (below)", ["step-conformance"])]
    out = []
    for label, keys in groups:
        p = sum(pc[k]["pass"] for k in keys)
        t = sum(pc[k]["total"] for k in keys)
        note = ""
        if keys == ["step-import"] and t - p == row["refused"]:
            note = f"({t - p} refused)"
        if keys == ["step-conformance"] and t - p == row["wrong"]:
            note = f"({t - p} wrong)"
        out.append((label, p, t, note))
    assert sum(g[1] for g in out) == row["pass"] and sum(g[2] for g in out) == row["cases"], "boolean groups do not add up"
    return row, out


def step_table():
    b = BY_ID["step-conformance"]
    cats = b["categories"]
    ref = b["rows"][0]["per_category"]
    trs = []
    for r in b["rows"]:
        mine = r["kernel"] == "workpiece"
        label = "Workpiece" if mine else r["kernel"]
        name = f'<a href="{e(r["link"])}">{e(label)}</a>'
        scored = "Workpiece's port of the benchmark's rule (self); not the benchmark's own scorer" if mine else "benchmark maintainers"
        if mine:
            name = f"<strong>{name}</strong>"
        cells = "".join(f'<td>{r["per_category"][c]["pass"]}</td>' for c in cats)
        cls = ' class="mine"' if mine else ""
        trs.append(f'<tr{cls}><th scope="row">{name}</th><td>{e(r["version"])}</td>{cells}'
                   f'<td><strong>{r["pass"]}</strong></td><td>{e(scored)}</td></tr>')
    head = "".join(f'<th scope="col">{c}<br>{ref[c]["total"]}</th>' for c in cats)
    return f"""<p class="small">step-conformance: 27 STEP parts read and meshed at four tolerances, {b['rows'][0]['cases']} cells; cells passed.
Workpiece's row was run here on {e(b['rows'][0]['date'])}; the other readers were run by the benchmark's maintainers on {e(b['rows'][1]['date'])}.</p>
<div class="table-wrap" tabindex="0" role="region" aria-label="step-conformance results by reader">
<table>
<thead><tr><th scope="col">Reader</th><th scope="col">Version</th>{head}<th scope="col">all<br>{b['rows'][0]['cases']}</th><th scope="col">Scored by</th></tr></thead>
<tbody>{"".join(trs)}</tbody></table></div>""", b


def benchmarks():
    sc, others, table, bars = brep_section()
    brow, groups = boolean_groups()
    stable, sb = step_table()
    rep = next(r for r in BY_ID["brep-conformance"]["rows"] if r["origin"] == "reproduced")
    sstep = sb["rows"][0]
    level = [r for r in sb["rows"][1:] if r["pass"] == sstep["pass"]]
    above = [r for r in sb["rows"][1:] if r["pass"] > sstep["pass"]]
    tied = [r for r in others if r["pass"] == r["cases"]]
    near = [r for r in others if r["cases"] > r["pass"] >= r["cases"] - 5]
    lowest = min(others, key=lambda r: r["pass"] / r["cases"])
    n_ahead_total = len(above)
    bool_bars = "".join(bar(l, p, t, n) for l, p, t, n in groups)
    apos = "\u2019"
    names = ", ".join(r["kernel"] for r in tied)
    s1 = f"On brep-conformance, {names} also passes every case"
    if rep["pass"] == rep["cases"]:
        same = f"the same {rep['cases']}" if rep["cases"] == sc["cases"] else f"the {rep['cases']} cases without NIST{apos}s files"
        s1 += f" (the maintainers{apos} run of all {tied[0]['cases']}, and reproduced here on {same})"
    if near:
        s1 += ", and " + ", ".join(f"{r['kernel']} passes {r['pass']} of {r['cases']}" for r in near)
    s1 += f"; the other kernels in the maintainers{apos} runs pass fewer (from {lowest['pass']} of {lowest['cases']} up). "
    s1 += f"On step-conformance, Workpiece is level with {len(level)} published readers at {sstep['pass']} cells"
    if above:
        s1 += ", and " + ", ".join(f"{r['kernel']} passes {r['pass'] - sstep['pass']} more" for r in above)
    sentence = s1 + "."
    if rep["cases"] == sc["cases"]:
        speed = (f"On the same machine, in the same sandbox, springrep’s median per case was {rep['median_ms']} ms and Workpiece’s "
                 f"{sc['median_ms']} ms: neither kernel is faster in every category.")
    else:
        speed = (f"Speed: run back to back in the same sandbox on the {rep['cases']} cases without NIST’s files ({rep['date']}), "
                 f"springrep’s median per case was {rep['median_ms']} ms, lower than Workpiece’s; neither kernel is faster in "
                 "every category (the benchmarks page has the medians).")
    return f"""<section id="benchmarks" aria-labelledby="bench-h">
<div class="wrap">
  <h2 id="bench-h">Benchmarks</h2>
  <p class="lead">Measured with suites other people wrote or with public data. Every Workpiece number below is
  <strong>self-scored</strong>: run by Workpiece&rsquo;s authors, not by the suites&rsquo; maintainers.
  The table is drawn from <a href="{BLOB}/docs/benchmarks/results.json"><code>results.json</code></a> when the site is built.</p>
  <div class="facts">
    <div class="fact"><span class="big">{sc['pass']}<span class="of">/{sc['cases']}</span></span>
      <span>brep-conformance cases at 1e-7 mm: booleans, constructions, queries, modify, fillets, chamfers, STEP and parts</span></div>
    <div class="fact"><span class="big">{brow['pass']}<span class="of">/{brow['cases']}</span></span>
      <span>cases of the boolean bench: {brow['refused']} refused with a reason, {brow['wrong']} wrong, {brow['crashed']} crashed</span></div>
    <div class="fact"><span class="big">{sstep['pass']}<span class="of">/{sstep['cases']}</span></span>
      <span>step-conformance cells: the STEP importer, scored by Workpiece&rsquo;s port of the rule</span></div>
  </div>
  <div class="bars">
    <div><h3>brep-conformance, by category</h3><ul class="barlist">{bars}</ul></div>
    <div><h3>The boolean bench, by group</h3><ul class="barlist">{bool_bars}</ul></div>
  </div>
  <h3>brep-conformance beside other kernels</h3>
  {table}
  <h3>step-conformance beside other readers</h3>
  {stable}
  <h3>What the data says, and where it stops</h3>
  <ul class="plain">
    <li>{e(sentence)}</li>
    <li>{e(speed)}</li>
    <li>{"Every brep-conformance case was run, the 33 that read NIST&rsquo;s STEP files included" if sc['cases'] == others[0]['cases'] else "The brep-conformance cases that read NIST&rsquo;s STEP files were not run"}; Workpiece&rsquo;s adapter does not answer the functions <code>inertia</code>, <code>betti</code>, <code>section_area</code> and <code>mesh</code>, and no case was counted as unsupported for that.</li>
    <li>The boolean bench is Workpiece&rsquo;s own suite, built on public data and brep-bench&rsquo;s cases; the 12 refused STEP files are listed in the method page. Booleans that cannot be done exactly are refused with a reason rather than approximated.</li>
    <li>On step-conformance&rsquo;s shop parts the reference mesh is Workpiece&rsquo;s own, so those cells are a weaker check than the benchmark&rsquo;s. The three cells Workpiece fails are the freeform panel.</li>
    <li>The rows say what each kernel passed in the suite&rsquo;s run, not what it can do outside the suite, and none of the benchmarks measures the sketcher, assemblies, drawings or the app.</li>
  </ul>
  <p>Method, machine, versions, sources, dates and every command to reproduce the numbers:
  <a href="docs/benchmarks.html">the benchmarks page of the documentation</a>
  (<a href="{BLOB}/docs/benchmarks/README.md">source</a>). Last updated {e(RESULTS['generated'])}.</p>
</div>
</section>"""


# ---------------------------------------------------------------- downloads

def downloads():
    released = CONF.get("released", False)
    buttons = []
    for d in CONF["downloads"]:
        fname = d["file"].format(version=VERSION)
        if released:
            url = f"{GH}/releases/download/v{VERSION}/{fname}"
            buttons.append(f'<a class="button dl" data-download="{e(d["label"] + " " + d["detail"])}" href="{e(url)}"><strong>{e(d["label"])}</strong><small>{e(d["detail"])}</small></a>')
        else:
            buttons.append(f'<a class="button dl pending" data-download="{e(d["label"] + " " + d["detail"])}" href="{GH}/releases" aria-label="{e(d["label"])}, {e(d["detail"])}: no release yet"><strong>{e(d["label"])}</strong><small>{e(d["detail"])}</small><small class="soon">Coming with the first release</small></a>')
    note = (f"Version {e(VERSION)}. The Windows file is the whole of Workpiece in one program: nothing to unpack or install (the archives with the examples and licences are on the release page)." if released else
            "There is no release yet; these buttons will point at the files of the first one. Until then, build from source (below) or try it in the browser.")
    soon = "" if released else ' <span class="soon-tag">coming with the first release</span>'
    return f"""<section id="get-it" aria-labelledby="get-h">
<div class="wrap">
  <h2 id="get-h">Get it</h2>
  <div class="dl-grid">{"".join(buttons)}</div>
  <p class="small">{note} Release builds are made for all three systems; the authors have so far run the app on Linux only.
  An unsigned build may be stopped by Windows SmartScreen (More info, then Run anyway) or by macOS (right-click, Open).</p>
  <div class="two">
    <div>
      <h3>With pip{soon}</h3>
      <pre class="shell" tabindex="0"><code>pip install {e(PIP)}
python -m workpiece          # the desktop app</code></pre>
      <p class="small">The wheel carries the <code>workpiece</code> command line and the desktop app; the import name is <code>workpiece</code>.</p>
    </div>
    <div>
      <h3>From source</h3>
      <pre class="shell" tabindex="0"><code>git clone {e(GH)}.git
cd Workpiece
cargo run --release -p workpiece-app</code></pre>
      <p class="small">Needs Rust 1.95 or newer; <a href="docs/install.html">the install page</a> lists the system libraries on Linux.</p>
    </div>
  </div>
  <p><a class="button big-button" href="app/">Or try it in your browser</a></p>
  <h3 id="agent">Or let your agent design something</h3>
  <p>Copy this prompt, paste it into the coding agent you use (Claude Code, Codex, or another that can run
  commands), and type what you want built after it. The agent installs {NAME} with pip, reads
  <a href="agent.txt">how to go about it</a> and the examples, designs the thing, and leaves you a folder with the
  drawings, the bill of materials and the assembly video.</p>
  {agent_prompt()}
  <p class="small">{NAME} is free and stays free. If it is useful to you, you can
  <a href="{KOFI}">sponsor its development on Ko-fi</a>.</p>
</div>
</section>"""


# ---------------------------------------------------------------- the home page

# What each of the three projects is, in a line, for its card on the home page.
PROJECT_LINES = {
    "rc_plane": "A 1.18 m electric trainer from a laser cutter and a 3D printer, with moving control surfaces, wiring and its centre of gravity checked.",
    "steam_engine": "A working mill engine from bar and plate: 31 made parts with their drawings and fits, and a valve gear that turns.",
    "espresso_machine": "A single-boiler machine from turned brass, bent stainless sheet and bought parts, with its wiring and plumbing.",
}


def projects_cards():
    """The home page's examples: the three machines, each a card with its picture, and the way to the rest."""
    by_name = {x["name"]: x for x in EXAMPLES}
    cards = []
    for name, title, short in PROJECTS:
        if name not in by_name:
            continue
        post = f"blog/three-machines-in-an-evening.html#{short}" if posts() else f"examples/#{name}"
        cards.append(f"""<article class="card project">
  <a class="card-main" href="{post}">
    <img src="assets/blog/three-machines/{short}.webp" alt="{e(title)}, rendered" width="1200" height="900" loading="lazy" decoding="async">
  </a>
  <h3><a href="{post}">{e(title)}</a></h3>
  <p>{e(PROJECT_LINES[name])}</p>
  <p class="card-links"><a href="{post}">Assembly video and parts list</a>
  <a href="examples/{name}/drawing.pdf">Assembly drawing</a>
  <a class="needs-desktop" href="{app(name)}">Open in the app</a></p>
</article>""")
    return f"""<section id="examples" aria-labelledby="ex-h">
  <div class="wrap">
    <h2 id="ex-h">Examples</h2>
    <p class="lead">Three machines designed by AI agents with Workpiece, each down to its drawings, parts list and
    assembly instructions.</p>
    <div class="grid projects">
{chr(10).join(cards)}
    </div>
    <p><a class="button" href="examples/">All {len(EXAMPLES)} examples with their drawings</a></p>
  </div>
</section>"""


# What Workpiece looks at by itself, for a person or an agent: (the question, what it says).
CHECKS = [
    ("Does it build?", "Every step says whether it worked, and why if it did not."),
    ("Is it fully defined?", "Each sketch says what is still free to move."),
    ("Does it fit?", "Parts that stand in one another are found, and wires that run through them."),
    ("Can it be put together?", "A part with no way in at its step of the assembly is named."),
    ("Is the drawing right?", "Problems on a sheet are listed, so they can be mended."),
    ("What does it look like?", "The agent gets pictures to look at. What it does in the app, you can undo."),
]


def checks():
    """The home page's main point: the program holds an agent's work against what can be measured. The
    two pictures are examples/rc_drone as first drafted (commit 62ebc82) and as it is, from one
    camera; the words are `workpiece overlaps`'s for the two."""
    items = "".join(f"<li><strong>{e(q)}</strong>{e(a)}</li>" for q, a in CHECKS)
    return f"""<section id="checks" aria-labelledby="ch-h">
  <div class="wrap">
    <h2 id="ch-h">The agent designs. Workpiece checks.</h2>
    <p class="lead">AI agents make plausible mistakes. These two pictures are the same drone: the agents&rsquo; first draft, with
    wires through its canopy and screws out of the bottom of its arms, and the one they ended with.</p>
    <div class="pair">
      <figure><img src="assets/check-before.webp" alt="The first draft: wires come out through the side of the orange canopy" width="1200" height="675" loading="lazy" decoding="async">
        <figcaption><strong class="bad">First draft: 33 clashes</strong>
        <code>overlap cable ESC stands in canopy</code></figcaption></figure>
      <figure><img src="assets/check-after.webp" alt="The finished drone: the wires leave the canopy through its openings" width="1200" height="675" loading="lazy" decoding="async">
        <figcaption><strong class="good">Now: 0 clashes</strong>
        <code>overlaps rc_drone.wpc: 0 pair(s)</code></figcaption></figure>
    </div>
    <ul class="usp-list">{items}</ul>
    <p class="small">These checks are about geometry, fit and drawings. They do not say whether a part is strong enough or a
    design does its job: that stays with you.</p>
    <p class="actions"><a class="button" href="download.html#agent">Give it to your agent</a>
    <a class="button plain" href="blog/connect-claude-or-codex.html">Connect Claude or Codex to the app</a></p>
  </div>
</section>"""


def audiences():
    """The home page's two ways on: people who make things, and companies."""
    return """<section aria-labelledby="who-h">
  <div class="wrap">
    <h2 id="who-h">Who it is for</h2>
    <div class="two who">
      <a class="tile" href="learn.html"><strong>Makers</strong><span>Design it, then get the instructions to build it.
      Draw it yourself or describe it to an agent; watch films of whole vehicles being put together, click by click.
      Free, in your browser or on your computer.</span></a>
      <a class="tile" href="teams.html"><strong>Engineering teams</strong><span>Let agents work on CAD parts with every step
      checked. STEP in and out, parts of NX and other programs read, scripts and a command line for your own
      tools, and source code you can change.</span></a>
    </div>
  </div>
</section>"""


def learn_page():
    """learn.html: for people who want to make something. The films are the post's."""
    films = [("car", "The car", "70 steps", "rc_car"), ("drone", "The drone", "71 steps", "rc_drone"),
             ("ship", "The harbour tug", "55 steps", "rc_ship"), ("sport-plane", "The aeroplane", "47 steps", "rc_sport_plane")]
    pics = "assets/blog/four-rc-vehicles"
    cards = "".join(f"""<article class="card project">
  <a class="card-main" href="blog/four-rc-vehicles.html"><img src="{pics}/{f}.webp" alt="{e(t)}, rendered" width="1200" height="900" loading="lazy" decoding="async"></a>
  <h3>{e(t)}</h3>
  <p>Its assembly in {n}, from the wiring diagram to the last wire.</p>
  <p class="card-links"><a href="{pics}/{f}-tutorial.mp4">Short film</a> <a href="{pics}/{f}-long.mp4">Long film</a>
  <a class="needs-desktop" href="{app(x)}">Open in the app</a></p>
</article>""" for f, t, n, x in films)
    body = f"""<section aria-labelledby="learn-h">
  <div class="wrap">
    <h1 id="learn-h">Design it, then build it</h1>
    <p class="lead">{NAME} is free CAD for people who make things. Draw a part or describe it to an AI agent, check that
    it goes together, and get the assembly instructions, the parts list and the files for your printer from the same model.</p>
    <p class="actions"><a class="button" href="app/">Try it in your browser</a>
    <a class="button plain" href="download.html">Get it</a></p>
  </div>
</section>
<section class="drawings" aria-labelledby="start-h">
  <div class="wrap">
    <h2 id="start-h">Three ways to start</h2>
    <ul class="usp-list">
      <li><strong>Take something apart.</strong><a href="examples/">Open an example</a>, click a step in its history, change
      a number and watch what follows it change too.</li>
      <li><strong>Draw it yourself.</strong>Start a sketch, give it its dimensions, pull it up to a solid.
      <a href="docs/features.html">The documentation</a> has every tool.</li>
      <li><strong>Describe it to an agent.</strong><a href="download.html#agent">Copy the prompt</a> into Claude Code or Codex and
      say what you want. You get drawings, a parts list and the assembly film, and can change all of it in the app.</li>
    </ul>
  </div>
</section>
<section aria-labelledby="films-h">
  <div class="wrap">
    <h2 id="films-h">Watch a whole vehicle go together</h2>
    <p class="lead">Every click of four assemblies: parts put in, held to one another by mates, wired. {NAME} made the films
    itself from the finished files.</p>
    <div class="grid four">{cards}</div>
    <p><a class="button" href="blog/four-rc-vehicles.html">How the films are made</a></p>
    <p class="small">They show the assemblies, not yet how each part is drawn. Beginners&rsquo; tutorials, one small
    part at a time, are planned. Say in <a href="{DISCORD}">the Discord</a> what you would like to learn first.</p>
  </div>
</section>"""
    return page(f"Learn CAD by building something – {NAME}", "Free, open-source CAD for makers: design a part or describe it to an AI agent, and get the assembly instructions, parts list and printer files.",
                body, path="learn.html")


def teams_page():
    """teams.html: for companies. What there is today and what is only planned, kept apart."""
    body = f"""<section aria-labelledby="teams-h">
  <div class="wrap">
    <h1 id="teams-h">AI agents for CAD, with every step checked</h1>
    <p class="lead">Agents can already write CAD. The hard part is knowing whether what they made is right, and getting it
    into the way your team works. {NAME} is an open framework for both.</p>
    <p class="actions"><a class="button" href="#talk">Talk to us</a>
    <a class="button plain" href="download.html">Try it</a></p>
  </div>
</section>
<section class="drawings" aria-labelledby="today-h">
  <div class="wrap">
    <h2 id="today-h">What there is today</h2>
    <ul class="usp-list">
      <li><strong>A report for every build.</strong>Failed steps, sketches not fully defined, clashes, parts that cannot be
      put in and problems on drawings, as text a person reads or data your tools do.</li>
      <li><strong>A history to review.</strong>An agent leaves named steps with their dimensions, not a dead shape. An
      engineer can open the part, follow it, change it or undo it.</li>
      <li><strong>Works with your agent.</strong>The app is an MCP server, for Claude, Codex and others. There is a Python
      layer and a command line for scripts and build servers.</li>
      <li><strong>Reads what you have.</strong>STEP and IGES in and out. The desktop app opens parts of NX,
      SolidWorks, Creo, CATIA, Inventor, Solid Edge and others: with their history where all of it can be made again,
      otherwise as a fixed shape.</li>
      <li><strong>Drawings to ISO.</strong>Views, tolerances, datums and parts lists that follow the model, as PDF and DXF.</li>
      <li><strong>Yours to extend.</strong>MIT or Apache-2.0. The kernel, each kind of step and the app are separate crates
      with <a href="docs/architecture.html">a documented structure</a>, and it runs on your own machines.</li>
    </ul>
    <p class="small">It is an early prototype. The file format and the APIs can still change, assemblies of other CAD programs are
    not read yet, and nothing is written back to their own formats.</p>
  </div>
</section>
<section aria-labelledby="next-h">
  <div class="wrap">
    <h2 id="next-h">What is planned</h2>
    <ul class="usp-list">
      <li><strong>Better NX support.</strong>More of an NX part&rsquo;s history kept when it is opened.</li>
      <li><strong>Product lifecycle management (PLM).</strong>Revisions, reviews and approvals of what people and agents change.</li>
    </ul>
    <p class="small">Neither exists yet and there is no date. What teams tell us decides the order.</p>
  </div>
</section>
<section id="talk" class="drawings" aria-labelledby="talk-h">
  <div class="wrap">
    <h2 id="talk-h">Tell us how you work</h2>
    <p class="lead">Which CAD and PLM do you use, and which job would you give an agent first? We are looking for a few
    engineering teams to work that out with.</p>
    <p>Write to <a data-email href="#">(shown with JavaScript)</a>, or <a href="{DISCORD}">join the Discord</a>.</p>
  </div>
</section>"""
    return page(f"AI agents for CAD teams – {NAME}", "Let AI agents work on CAD parts with every step checked: an open-source CAD framework with an MCP server, Python, STEP, ISO drawings and a history to review.",
                body, path="teams.html", script=EMAIL_SCRIPT)


def apart():
    """Near the top of the home page: what sets it apart, the two that show best each with its picture."""
    ex = next((x for x in EXAMPLES if x["name"] == "bearing_housing"), None)
    drawing = ""
    if ex and sheets(ex):
        n = ex["name"]
        drawing = f"""<div class="usp" data-example="{e(n)}">
      <div class="usp-text">
        <h3>ISO drawings from the same script</h3>
        <p>The script that builds the part also lays out its sheet: projected and section views, dimensions with
        tolerances, datums, surface texture and the title block. Change a dimension and the drawing follows.</p>
        <p><a href="examples/">All examples with their drawings</a></p>
      </div>
      {sheet_figure(ex)}
    </div>"""
    return f"""<section id="apart" class="drawings" aria-labelledby="ap-h">
  <div class="wrap">
    <h2 id="ap-h">A remix of CAD&rsquo;s best ideas</h2>
    <p class="lead">A history of steps, constrained sketches, mates that move, parts as code, drawings to ISO: good ideas
    that usually live in different programs. Here they are in one, with a few that are new.</p>
    <div class="usp">
      <div class="usp-text">
        <h3>Assembly instructions and their video, made for you</h3>
        <p>Workpiece takes the order the parts go together in from the assembly&rsquo;s history, works out which way
        each one goes in, and makes the instructions from it: a page a step as a PDF, and a video. This one is the
        aeroplane&rsquo;s, as it came out.</p>
        <p><a href="blog/three-machines-in-an-evening.html">The three machines and their videos</a></p>
      </div>
      <video controls preload="none" playsinline muted poster="assets/blog/three-machines/plane-assembly.jpg" width="1280" height="720">
        <source src="assets/blog/three-machines/plane-assembly.mp4" type="video/mp4">
      </video>
    </div>
    {drawing}
    <ul class="usp-list">
      <li><strong>A history you can edit.</strong> A part is a list of steps on constrained sketches. Change an early
      one and the rest is rebuilt.</li>
      <li><strong>Click it or write it.</strong> The same part can be modelled in the app, written as a Python script, or
      left to an agent, and opened in any of them after.</li>
      <li><strong>A parts list you can order from.</strong> Made parts with their drawings, bought and standard parts
      (screws, nuts, bearings) counted, with their masses.</li>
      <li><strong>Mechanisms that move.</strong> Joints with limits and drives; drag a crank and the linkage follows.</li>
      <li><strong>Wiring in the model.</strong> Cables run from connector to connector, with their lengths.</li>
      <li><strong>Its own kernel, in the open.</strong> B-reps on NURBS written in Rust, measured against other
      people&rsquo;s test suites, MIT or Apache-2.0; it runs in the browser too.</li>
    </ul>
  </div>
</section>"""


def features():
    items = [
        ("f-modeling.webp", "The Modeling tab: a cast bracket with its steps listed at the left", "Modelling",
         ["Extrude, revolve, sweep and loft; thicken; shell, draft, rib.",
          "Fillet and chamfer on edges of any NURBS shape; holes to the sizes of the standards; threads.",
          "Booleans on tolerant B-reps: one that cannot be done exactly is refused with a reason.",
          "Change an early step and the ones after it are rebuilt."]),
        ("f-annotate.webp", "The Annotate tab: a cast bracket with its dimensions, its H7 bore, datum A and a flatness and a parallelism tolerance frame standing on the model in 3D",
         "Dimensions and tolerances on the model",
         ["Dimensions, fits and tolerances (ISO 129-1, ISO 286), datum features (ISO 5459) and geometric tolerances (ISO 1101) are placed on the model in the 3D view, as ISO 16792 shows them, in the Annotate tab or from a script (p.dimension, p.datum_feature, p.geometric_tolerance, tol= on any sketch dimension).",
          "The sizes steps are held to count too: a sketch's dimensions, an extrude's distance, a hole's diameter, each with its tolerance.",
          "The drawing takes them from there: one source for model and sheet. What the model says and a sheet does not show yet, the sheet offers to place."]),
        ("f-sketcher.webp", "A sketch being edited: two circles and six holes with their dimensions", "Constraint sketcher",
         ["Lines, arcs, circles, slots, ellipses, splines, text.",
          "Constraints and driving dimensions with tolerances, solved by the geometric solver; the sketch says how many degrees of freedom are left.",
          "Trim, offset, mirror, patterns; project edges of the model into the sketch."]),
        ("f-drawing.webp", "An ISO drawing sheet of a flanged housing: plan, section and pictorial views with dimensions", "Drawings to ISO",
         ["Projected, section, detail and pictorial views; dimensions with ISO 129-1 tolerances; datums; balloons and parts lists.",
          "Third-angle or first-angle projection; cosmetic threads drawn as ISO 6410 has them.",
          "A drawing is a step of the part, so it follows the part. Export as PDF and DXF."]),
        ("f-assembly.webp", "A brass butt hinge and a caster, both assemblies built in Workpiece", "Assemblies",
         ["Insert part files, STEP files and standard parts (screws, nuts, washers, ball bearings).",
          "Joints with limits and drives; gear, rack and screw mechanisms; drag parts within what the joints allow.",
          "Interference, bill of materials, exploded view."]),
        ("f-sheetmetal.webp", "A sheet-metal cover with vent slots, beside its flat pattern drawn to size", "Sheet metal",
         ["Flange, bend, unfold and flat pattern.",
          "The flat pattern goes on a sheet of its own, dimensioned like any other view."]),
    ]
    cards = []
    for img, alt, title, bullets in items:
        li = "".join(f"<li>{e(b)}</li>" for b in bullets)
        cards.append(f"""<article class="feature">
  <img src="assets/{img}" alt="{e(alt)}" width="900" height="520" loading="lazy" decoding="async">
  <h3>{e(title)}</h3><ul>{li}</ul>
</article>""")
    cards.append(f"""<article class="feature">
  <div class="mini-code">{code_block(MINI, "A short script")}</div>
  <h3>One script: part, check and drawing</h3>
  <ul><li>A Python script builds the part, its assembly and its ISO drawing sheets; the build reports every step, the
  degrees of freedom left in each sketch, lint and problems on the sheets. See <a href="#scripting">Scripting</a> below.</li>
  <li>All {len(EXAMPLES)} <a href="examples/">examples</a> are such scripts, rebuilt clean (every step ok, every sketch fully
  constrained, no drawing problem) by <a href="{BLOB}/examples/build_all.py"><code>examples/build_all.py --check</code></a>.</li>
  <li>Import STEP, IGES, STL and 3MF; export STEP, IGES, STL, 3MF and drawings as PDF and DXF.</li></ul>
</article>""")
    bc = BY_ID["brep-conformance"]
    mine = next(r for r in bc["rows"] if r["kernel"] == "workpiece")
    pc = mine["per_category"]
    cards.append(f"""<article class="feature">
  <div class="mini-stat"><span class="big">{mine['pass']}<span class="of">/{mine['cases']}</span></span>
  <span>cases of the third-party suite brep-conformance {e(mine['suite_version'])} passed at 1e-7 mm, self-scored</span>
  <span class="small">fillets {pc['fillets']['pass']}/{pc['fillets']['total']} · chamfers {pc['chamfers']['pass']}/{pc['chamfers']['total']} · booleans {pc['booleans']['pass']}/{pc['booleans']['total']} · STEP {pc['step']['pass']}/{pc['step']['total']}</span></div>
  <h3>A kernel measured by others&rsquo; tests</h3>
  <ul><li>Booleans, fillets and chamfers on general NURBS edges, shells and STEP import, checked case by case against
  the suite&rsquo;s own expected values; the run, its date and how to repeat it are on <a href="docs/benchmarks.html">the benchmarks page</a>.</li>
  <li>A boolean that cannot be done exactly is refused with a reason, never approximated. See <a href="benchmarks.html">Benchmarks</a>.</li></ul>
</article>""")
    return "\n".join(cards)


MINI = '''from workpiece import Part

p = Part()
s = p.sketch("XY")
r = s.rect("a", 0, 0, 60, 40)
s.coincident(r.points[0], s.origin)
s.distance_u(r.points[0], r.points[1], 60)
s.distance_v(r.points[1], r.points[2], 40)
p.extrude(s, 10)
p.build("plate.wpc")
'''


def home():
    ex_note = ""
    # (app/build.sh names it by its contents: workpiece_bg-<hash>.wasm.)
    wasm = next((OUT / "app").glob("workpiece_bg-*.wasm"), None)
    size = f" The first start downloads the program (about {wasm.stat().st_size / 1e6:.0f} MB before compression)." if wasm else ""
    body = f"""<section class="hero">
  <div class="wrap">
    <div class="hero-text">
      <h1>{e(HEADLINE)}.</h1>
      <p class="lead">{e(TAGLINE)}</p>
      <p class="actions">
        <a class="button" href="app/">Try it in your browser</a>
        <a class="button plain" href="download.html#agent">Give it to your agent</a>
      </p>
      <p class="small">Early prototype: the part file format and the APIs are not stable. Free, MIT or Apache-2.0. Nothing is uploaded: files you open stay in your browser.{e(size)}</p>
    </div>
    <figure class="hero-shot">
      <img src="assets/blog/four-rc-vehicles/four.jpg" alt="An orange RC car, a drone, a blue harbour tug and a white aeroplane, designed by AI agents in Workpiece" width="1600" height="1200" fetchpriority="high">
    </figure>
  </div>
</section>

{checks()}

<section id="video" aria-labelledby="video-h">
  <div class="wrap">
    <h2 id="video-h">See it work</h2>
    <p class="lead">A minute and a quarter of the program itself: a part's history, an edit, its drawing, an assembly, a part written in Python.</p>
    <div class="video" id="demo-video">
      <a href="https://youtu.be/{VIDEO}" aria-label="Play the demonstration video (loads it from YouTube)">
        <img src="assets/video-poster.webp" alt="The Workpiece app with a bearing unit pulled apart into its parts" width="1280" height="720" loading="lazy">
        <span class="play" aria-hidden="true"></span>
      </a>
    </div>
    <p class="small">The video is on YouTube; nothing is loaded from there until you press play (<a href="privacy.html#video">privacy</a>).</p>
  </div>
</section>

{audiences()}
{apart()}
{blog_teaser()}
{projects_cards()}

<section aria-labelledby="more-h">
  <div class="wrap">
    <h2 id="more-h">More</h2>
    <div class="grid tiles">
      <a class="tile" href="features.html"><strong>What it can do</strong><span>Modelling, the sketcher, dimensions and tolerances on the model, drawings, assemblies, sheet metal, scripting.</span></a>
      <a class="tile" href="benchmarks.html"><strong>Benchmarks</strong><span>The kernel measured with other people's suites: booleans, fillets, chamfers, STEP import.</span></a>
      <a class="tile" href="download.html"><strong>Get it</strong><span>pip, the source, or the app in your browser.</span></a>
      <a class="tile" href="docs/"><strong>Documentation</strong><span>The book: the app, the Python layer, the file format.</span></a>
    </div>
  </div>
</section>
"""
    return page(f"{NAME}: {HEADLINE[0].lower()}{HEADLINE[1:]}", TAGLINE, body, path="", script=LIGHTBOX)


def features_page():
    body = f"""<section id="features" aria-labelledby="feat-h">
  <div class="wrap">
    <h1 id="feat-h">What it can do</h1>
    <p class="lead">A part is a list of steps that the program applies in order. The tabs of the app group them; <a href="{BLOB}/Ribbon.md">Ribbon.md</a> lists per feature what is built and what is not yet.</p>
    <div class="grid features">
{features()}
    </div>
  </div>
</section>

<section id="scripting" aria-labelledby="script-h">
  <div class="wrap">
    <h2 id="script-h">Scripting</h2>
    <p class="lead">The part below is made by this script: a dimensioned disc with a bore, a bolt hole patterned six times, a rounded rim, and a drawing. Every sketch is constrained, so the dimensions are the geometry.</p>
    <div class="script-row">
      {code_block(flange_script(), "flange.py")}
      <div class="script-out">
        <figure><img src="assets/s-flange-part.webp" alt="The flange the script makes, in the app" width="680" height="360" loading="lazy" decoding="async"><figcaption>The part</figcaption></figure>
        <figure><img src="assets/s-flange-drawing.webp" alt="The drawing the script adds: the plan and the side view of the flange with its diameters, bolt circle radius and thickness" width="530" height="410" loading="lazy" decoding="async"><figcaption>Its drawing</figcaption></figure>
      </div>
    </div>
    <p>The script is <a href="{BLOB}/hosts/python/agent/examples/flange.py"><code>hosts/python/agent/examples/flange.py</code></a> without its checkout-only path line. The <a href="docs/scripting.html">scripting chapter</a> has the rest; the <a href="examples/">examples</a> are longer scripts.</p>
    <pre class="shell" tabindex="0"><code>{"" if CONF.get("released") else "# both coming with the first release" + chr(10)}pip install {e(PIP)}
python -m workpiece flange.wpc   # opens the part in the desktop app</code></pre>
  </div>
</section>"""
    return page(f"What it can do – {NAME}", "Workpiece's features: modelling, the constraint sketcher, dimensions and tolerances on the model, ISO drawings, assemblies, sheet metal and Python scripting.",
                body, path="features.html")


def benchmarks_page():
    return page(f"Benchmarks – {NAME}", "Workpiece's kernel measured with suites other people wrote: brep-conformance, a boolean bench and step-conformance, self-scored.",
                benchmarks().replace('<h2 id="bench-h">', '<h1 id="bench-h">').replace('Benchmarks</h2>', 'Benchmarks</h1>', 1),
                path="benchmarks.html")


def download_page():
    return page(f"Get it – {NAME}", "Download Workpiece, install it with pip, build it from source, or use it in your browser.",
                downloads().replace('<h2 id="get-h">Get it</h2>', '<h1 id="get-h">Get it</h1>'), path="download.html")


LIGHTBOX = """<dialog id="lightbox" aria-labelledby="lb-title">
  <div class="lb-bar">
    <h2 id="lb-title"></h2>
    <span class="lb-links"><a id="lb-open" href="#" class="needs-desktop">Open in the app</a> <a id="lb-pdf" href="#">PDF</a>
    <button type="button" id="lb-zoom" aria-pressed="false">Actual size</button>
    <button type="button" id="lb-close">Close</button></span>
  </div>
  <div class="lb-body"><img id="lb-img" alt="The drawing sheet"></div>
</dialog>
<script>
(function () {
  // The video: its player comes from YouTube's no-cookie address, and only on the click.
  var v = document.getElementById('demo-video');
  if (!v) return;
  var link = v.querySelector('a'), id = link.href.split('/').pop();
  link.addEventListener('click', function (ev) {
    ev.preventDefault();
    var f = document.createElement('iframe');
    f.src = 'https://www.youtube-nocookie.com/embed/' + id + '?autoplay=1&rel=0';
    f.title = 'Workpiece demonstration video';
    f.allow = 'autoplay; encrypted-media; picture-in-picture; fullscreen';
    f.allowFullscreen = true;
    f.referrerPolicy = 'strict-origin-when-cross-origin';
    v.replaceChildren(f);
    if (window.workpieceTrack) window.workpieceTrack('video_play');
  });
})();
</script>
<script>
(function () {
  // A sheet (.sheet-open) opens full size here; a thumbnail (.sheet-thumb) puts its sheet in the
  // large place of its figure.
  var box = document.getElementById('lightbox');
  var img = document.getElementById('lb-img'), zoom = document.getElementById('lb-zoom');
  var last = null;
  function show(b) {
    if (!box || !box.showModal) { window.location.href = b.dataset.svg; return; }
    last = b;
    var card = b.closest('[data-example]');
    if (card) box.setAttribute('data-example', card.getAttribute('data-example'));
    img.src = b.dataset.svg;
    img.alt = 'Drawing sheet of ' + b.dataset.title;
    img.classList.remove('actual'); zoom.setAttribute('aria-pressed', 'false');
    document.getElementById('lb-title').textContent = b.dataset.title;
    document.getElementById('lb-open').href = b.dataset.open;
    var pdf = document.getElementById('lb-pdf');
    pdf.hidden = !b.dataset.pdf; pdf.href = b.dataset.pdf || '#';
    box.showModal();
  }
  function swap(t) {
    var fig = t.closest('.sheet-fig'), big = fig.querySelector('.sheet-open'), pic = big.querySelector('img');
    ['svg', 'pdf', 'title', 'sheetName'].forEach(function (k) { big.dataset[k] = t.dataset[k]; });
    pic.src = t.dataset.svg; pic.width = +t.dataset.w; pic.height = +t.dataset.h;
    big.setAttribute('aria-label', 'Open ' + t.dataset.title + ' full size');
    fig.querySelectorAll('.sheet-thumb').forEach(function (o) { o.setAttribute('aria-pressed', String(o === t)); });
  }
  document.addEventListener('click', function (ev) {
    var t = ev.target.closest('.sheet-thumb');
    if (t) { swap(t); return; }
    var b = ev.target.closest('.sheet-open');
    if (b) { show(b); return; }
  });
  if (!box) return;
  zoom.addEventListener('click', function () {
    var on = img.classList.toggle('actual'); zoom.setAttribute('aria-pressed', String(on));
  });
  document.getElementById('lb-close').addEventListener('click', function () { box.close(); });
  box.addEventListener('click', function (ev) { if (ev.target === box) box.close(); });
  box.addEventListener('close', function () { img.removeAttribute('src'); if (last) last.focus(); });
})();
</script>
"""


# ---------------------------------------------------------------- privacy

# What analytics.js and the app send. Change this page together with hosts/website/frontend/analytics.js,
# the app's calls of window.workpieceTrack, and the assistant's functions in hosts/website/cloud/.
EMAIL_SCRIPT = """<script>
(function () {
  // Put together here rather than written out, so a plain scrape of the page does not find the address.
  var user = 'tobi.jacob', domain = 'gmx.net';
  document.querySelectorAll('[data-email]').forEach(function (a) {
    a.href = 'mailto:' + user + '@' + domain; a.textContent = user + '@' + domain;
  });
})();
</script>
"""

PRIVACY_SCRIPT = EMAIL_SCRIPT + """<script>
(function () {
  // The opt-out switch: the same flag hosts/website/frontend/analytics.js reads. One origin serves the site, the
  // book and the app, so it covers all three.
  var KEY = 'workpiece-statistics-off';
  var box = document.getElementById('stats'), note = document.getElementById('stats-note');
  if (navigator.doNotTrack === '1' || window.doNotTrack === '1' || navigator.globalPrivacyControl === true) {
    box.checked = false; box.disabled = true;
    note.textContent = ' Off: your browser asks sites not to track it.';
  } else {
    var off = false;
    try { off = localStorage.getItem(KEY) === '1'; } catch (e) {}
    box.checked = !off;
    box.addEventListener('change', function () {
      try {
        if (box.checked) localStorage.removeItem(KEY); else localStorage.setItem(KEY, '1');
        note.textContent = box.checked ? ' On from the next page you open.' : ' Off. Saved in this browser.';
      } catch (e) {
        note.textContent = ' Your browser blocks storage, so this choice cannot be remembered.';
      }
    });
  }
})();
</script>
"""


def privacy():
    host = SITE_URL.split("//", 1)[-1].rstrip("/")
    body = f"""<div class="wrap prose">
  <h1>Privacy</h1>
  <p class="small">Covers {e(host)}: the home page, the documentation at <a href="docs/">docs/</a>, the examples and
  the application in the browser at <a href="app/">app/</a>. Last changed 26 November 2026.</p>

  <h2>Who is responsible</h2>
  <p>Tobias Jacob<br>Hübingerweg 26<br>56323 Waldesch<br>Germany<br>
  Email: <a data-email href="#">(shown with JavaScript)</a></p>
  <p class="small">This is also the site's imprint (Impressum, § 5 DDG).</p>

  <h2>In short</h2>
  <ul>
    <li>The CAD application runs in your browser. Parts you build and files you open or save stay on your
    computer; nothing is uploaded, unless you use the assistant (below).</li>
    <li>The site and the application count anonymous usage statistics without cookies and without storing
    anything on your device. You can switch them off <a href="#switch">below</a>; they are off by themselves
    if your browser sends Do Not Track or Global Privacy Control.</li>
    <li>No advertising, no tracking across sites, no session recordings, no selling of data. Every script,
    font and picture is served from this site; no page loads anything from someone else's server, except the
    human check of the assistant (Cloudflare Turnstile, below), and only once you write to the assistant, and
    the video on the home page (YouTube, below), and only once you press play.</li>
  </ul>

  <h2>Hosting</h2>
  <p>The site is served by Cloudflare Pages (Cloudflare, Inc., 101 Townsend St, San Francisco, CA 94107, USA). To
  deliver a page, Cloudflare processes your IP address and the technical data of the request (time, address of the
  page, browser identification) and may keep them in short-lived logs for security and to keep the service running.
  Legal basis: Art. 6(1)(f) GDPR, our legitimate interest in serving the site securely. Cloudflare is certified under
  the EU-US Data Privacy Framework and processes this data on our behalf under a data processing agreement.</p>

  <h2 id="video">The video on the home page</h2>
  <p>The home page shows a still picture of the demonstration video, served from this site. Only when you press
  play does your browser load the player from <code>www.youtube-nocookie.com</code> (YouTube, a service of Google
  Ireland Limited, Gordon House, Barrow Street, Dublin 4, Ireland). YouTube then receives your IP address, the
  technical data of the request and that the player was opened from this site, and may set its own storage once
  the video plays; if you are signed in to Google, it can connect the view with your account. Legal basis: Art.
  6(1)(a) GDPR, your consent by pressing play. <a href="https://policies.google.com/privacy">Google's privacy
  policy</a>.</p>

  <h2 id="statistics">Anonymous usage statistics</h2>
  <p>To learn which pages are read, which examples are opened and which features of the application are used or
  fail, the pages send the following events to PostHog (PostHog Inc.), in PostHog's EU cloud (Frankfurt,
  Germany):</p>
  <ul>
    <li>that a page was opened: its address, the page you came from, browser and version, operating system, device
    type, screen and window size, browser language and time zone;</li>
    <li>on the home page, which sections were on screen long enough to be read;</li>
    <li>which example was opened, and how (in the application, its drawing in the application, or its script);</li>
    <li>which example's drawing sheet was looked at, and how (opened full size, picked among its sheets, or as PDF);</li>
    <li>which kind of link was followed: the application, the documentation, GitHub, PyPI, a download (with the
    platform's name), this page, a heading of the same page, or another;</li>
    <li>in the application: that it started; which built-in example was opened; that a file was opened, saved or
    exported, with its kind or format only (for example “STEP”), never its name or contents; that the assistant was
    opened and that it took a turn, never what was written in it.</li>
  </ul>
  <p>Nothing you type, no file name, no part and no sketch is ever sent. The statistics run in PostHog's cookieless
  mode: no cookie is set and nothing is stored on or read from your device. To count visitors, PostHog computes a
  hash of your IP address and browser identification together with a secret that changes every day; the IP address
  itself is not stored, and the hash cannot be linked across days. PostHog derives an approximate location (country,
  region) from the IP address before discarding it. We do not create user profiles and cannot identify you.
  Statistics are kept for at most one year.</p>
  <p>Legal basis: Art. 6(1)(f) GDPR, our legitimate interest in finding failures and in learning how the site and the
  application are used. You can object at any time with effect for the future with this switch. It covers the whole
  site, the documentation and the application, and is kept in your browser's local storage (a single flag, used for
  nothing else):</p>
  <p id="switch"><label><input type="checkbox" id="stats"> Count my visits to {e(host)}</label>
  <span id="stats-note" class="small"></span></p>
  <p class="small">Statistics are also off if your browser sends Do Not Track or Global Privacy Control, and in any
  build of the site made without a PostHog key (for example one you build yourself).</p>

  <h2 id="assistant">The assistant in the application</h2>
  <p>The application has an assistant that writes and builds parts for you. Opening it loads its scripts and
  Python from this site and asks this site whether the assistant is available; nothing else is sent until you write
  to it. Then:</p>
  <ul>
    <li>Before the first message is sent, your browser loads Cloudflare Turnstile's script from
    <code>challenges.cloudflare.com</code> (Cloudflare, Inc.), which checks that you are a person; it processes your
    IP address and technical data of your browser for that check.</li>
    <li>A session cookie <code>workpiece_agent</code> is set, sent only to this site's assistant service
    (<code>/api/agent</code>) and valid for at most a day. It is strictly necessary for the assistant and holds no
    identifier of you, only a signed session.</li>
    <li>What you write, the scripts the assistant writes and what running them printed, and what the assistant reads
    of the part open in the editor (its file name, its number of steps, the script it was made of, the report of
    building it, its drawing sheets and pictures of it) are sent through our service on Cloudflare to Anthropic
    (Anthropic PBC, USA), whose model writes the answers. Name your file accordingly if its name is personal. Anthropic processes them under its commercial terms for its
    API, which do not allow training models on them. Do not write personal information into the assistant if you do
    not want it sent.</li>
    <li>To share the assistant's daily budget fairly, our service counts turns, and what they cost, per session and
    per IP address (for an IPv6 address, its first half, the /64 network): each session and each address gets a
    small daily allowance of the budget, and the assistant says when it is used up. Those counters are deleted with
    the first request after 00:00 UTC each day. Its log keeps, per turn, token counts and costs only, never a message
    or an address.</li>
  </ul>
  <p>Legal basis: Art. 6(1)(b) GDPR for answering what you asked the assistant, and Art. 6(1)(f) GDPR for protecting
  the service from abuse.</p>

  <h2>Email</h2>
  <p>If you email us, we use your address and message only to answer you, and delete them when the conversation is
  finished unless we are required to keep them. Legal basis: Art. 6(1)(f) GDPR, or Art. 6(1)(b) GDPR where your
  message concerns a contract.</p>

  <h2>Links to other sites</h2>
  <p>Links to GitHub and PyPI open those sites; nothing is sent to them before you click. Their own privacy policies
  apply there.</p>

  <h2>Your rights</h2>
  <p>You have the right of access (Art. 15 GDPR), rectification (Art. 16), erasure (Art. 17), restriction of processing
  (Art. 18), data portability (Art. 20) and to object to processing based on legitimate interests (Art. 21). Because the
  usage statistics are anonymous, we usually cannot find data belonging to you in them. Email us to exercise any of
  these rights. You may also lodge a complaint with a data protection supervisory authority, in particular in the EU
  member state where you live or work. The authority responsible for us is the Landesbeauftragte für den Datenschutz
  und die Informationsfreiheit Rheinland-Pfalz (<a href="https://www.datenschutz.rlp.de">datenschutz.rlp.de</a>).</p>
</div>"""
    return page(f"Privacy – {NAME}", f"What {host} and the application in the browser send, to whom, and how to switch the statistics off.",
                body, path="privacy.html", script=PRIVACY_SCRIPT, statistics=False)


# ---------------------------------------------------------------- licences

def pinned(path, pattern):
    """A version pinned in a build file (vendor.sh, the site workflow), so this page names what is shipped."""
    found = re.search(pattern, (REPO / path).read_text(encoding="utf-8"))
    return found.group(1) if found else "?"


def licenses():
    pyodide = pinned("hosts/website/frontend/app/vendor.sh", r"(?m)^VERSION=(\S+)")
    posthog = pinned(".github/workflows/site.yml", r'POSTHOG_JS_VERSION: "([^"]+)"')
    body = f"""<div class="wrap prose">
  <h1>Licences</h1>
  <p>{NAME} is licensed under <a href="{BLOB}/LICENSE-MIT">MIT</a> or <a href="{BLOB}/LICENSE-APACHE">Apache-2.0</a>, at
  your option. The application in the browser, and the site, ship the following works of others under their own
  licences.</p>

  <h2>Fonts in the application</h2>
  <p>The application draws its text with the fonts of the crate <code>epaint_default_fonts</code> (part of egui),
  Ubuntu Light and Hack compiled into the application's WebAssembly module (<code>app/workpiece_bg-*.wasm</code>), the two
  emoji fonts served beside it (<code>app/fonts/</code>):</p>
  <ul>
    <li><strong>Ubuntu Light</strong>, © 2011 Canonical Ltd., under the Ubuntu Font Licence, Version 1.0.</li>
    <li><strong>Noto Emoji</strong>, © 2013 Google Inc., under the SIL Open Font License, Version 1.1 (OFL-1.1).</li>
    <li><strong>Hack</strong>, © 2018 Source Foundry Authors, under the MIT License; it builds on Bitstream Vera Sans
    Mono, © 2003 Bitstream Inc., under the Bitstream Vera License (reserved font names “Bitstream” and “Vera”), and on
    the DejaVu project's work, which is in the public domain.</li>
    <li><strong>emoji-icon-font</strong>, © 2014 John Slegers, under the MIT License.</li>
  </ul>
  <p>The full texts of these licences, and the list of every Rust crate the application is built from with its
  licence, are in <a href="THIRD-PARTY.txt">THIRD-PARTY.txt</a>.</p>

  <h2>Python in the assistant</h2>
  <p>The assistant runs its scripts in <strong>Pyodide</strong> {e(pyodide)}, served from
  <code>app/assistant/pyodide/</code> unchanged, © the Pyodide contributors, under the
  <a href="https://www.mozilla.org/MPL/2.0/">Mozilla Public License 2.0</a>. Its source is at
  <a href="https://github.com/pyodide/pyodide">github.com/pyodide/pyodide</a> (the release {e(pyodide)}). Pyodide
  contains CPython and its standard library, © Python Software Foundation, under the
  <a href="https://docs.python.org/3/license.html">PSF License Agreement</a>, and further libraries under their own
  licences, listed in <a href="https://github.com/pyodide/pyodide/blob/main/LICENSE">Pyodide's licence notices</a>.</p>

  <h2>Statistics</h2>
  <p>Where the site counts anonymous statistics (see <a href="privacy.html#statistics">Privacy</a>), it serves
  PostHog's browser bundle <code>posthog-js</code> {e(posthog)} from <code>vendor/posthog/</code>, © PostHog Inc. (Hiberly,
  Inc.) and © Mixpanel, Inc., under the licences its package names, Apache-2.0 and MIT
  (<a href="https://github.com/PostHog/posthog-js/blob/main/LICENSE">its licence</a>).</p>
</div>"""
    return page(f"Licences – {NAME}", f"The licences of the fonts, Python and the statistics bundle that {NAME} ships.",
                body, path="licenses.html")


def not_found():
    body = f"""<div class="wrap prose">
  <h1>There is nothing at this address</h1>
  <p>The page may have moved. Start from <a href="{SITE_URL}">the home page</a>, or open <a href="{SITE_URL}docs/">the documentation</a>.</p>
</div>"""
    return page(f"Not found – {NAME}", "This page does not exist.", body, root=SITE_URL, path="404.html", base=True)



# ---------------------------------------------------------------- the blog

BLOG_DIR = HERE / "blog"


def posts():
    """The blog's posts, newest first: blog/posts.json beside this script (slug, title, date,
    description, image, image_alt, author), each one's body in blog/<slug>.html."""
    meta = BLOG_DIR / "posts.json"
    if not meta.exists():
        return []
    return sorted(json.loads(meta.read_text())["posts"], key=lambda p: p["date"], reverse=True)


def featured():
    """The post the home page shows: the one marked "featured"
    in posts.json, or the newest."""
    ps = posts()
    return next((p for p in ps if p.get("featured")), ps[0] if ps else None)


def when(date):
    import datetime
    d = datetime.date.fromisoformat(date)
    return f"{d.day} {d:%B %Y}"


def blog_teaser():
    """The featured post (see `featured`), near the top of the home page."""
    ps = posts()
    if not ps:
        return ""
    p = featured()
    return f"""<section class="blog-teaser" aria-labelledby="post-h">
  <div class="wrap teaser-row">
    <a class="teaser-pic" href="blog/{p['slug']}.html"><img src="{e(p['image'])}" alt="{e(p['image_alt'])}" width="{p.get('image_w', 1200)}" height="{p.get('image_h', 800)}" loading="lazy" decoding="async"></a>
    <div>
      <p class="eyebrow">From the blog · <time datetime="{p['date']}">{when(p['date'])}</time></p>
      <h2 id="post-h"><a href="blog/{p['slug']}.html">{e(p['title'])}</a></h2>
      <p class="lead">{e(p['description'])}</p>
      <p><a class="button" href="blog/{p['slug']}.html">Read the post</a></p>
    </div>
  </div>
</section>"""


# The projects (whole products among the examples): each a tab with its film and its bill of materials.
PROJECTS = [("rc_plane", "Aeroplane", "plane"), ("steam_engine", "Steam engine", "steam"),
            ("espresso_machine", "Espresso machine", "espresso")]


# Where the bought parts can be bought (blog/buy_links.json: for each project's part a shop's page for
# that product, looked up in December 2026; `exact` false where the page is of something near it — another
# length, a pack, a kit — which `note` says).
def shop(name, part):
    """Where a bought part of the project `name` is to be had: (the shop's name, its page, whether it is
    just that part, what differs), or None."""
    path = BLOG_DIR / "buy_links.json"
    links = json.loads(path.read_text()) if path.exists() else []
    found = next((x for x in links if x["project"] == name and x["part"] == part and x.get("url")), None)
    return (found["shop"], found["url"], found.get("exact", True), found.get("note", "")) if found else None


def bill(name):
    """A project's bill of materials, from its bom.json (each project wrote its own shape of one), as
    sections of rows: (picture or None, what, how many, of what / from whom, drawing or None)."""
    folder = REPO / "examples" / name
    b = json.loads((folder / "bom.json").read_text())
    titled = lambda file: file[:-4].replace("_", " ").capitalize()
    pic = lambda file: f"examples/{name}/thumbs/{file[:-4]}.webp" if file and (folder / "thumbs" / f"{file[:-4]}.webp").exists() else None
    pdf = lambda file: f"examples/{name}/drawing-{file[:-4]}.pdf" if (folder / f"drawing-{file[:-4]}.pdf").exists() else None
    made = [(pic(m["file"]), (m.get("title") or titled(m["file"])).capitalize(), m.get("quantity", m.get("qty", 1)),
             f"{m['material']}, {m['process'].split(';')[0].split(',')[0]}", pdf(m["file"])) for m in b["made"]]
    bought, standard = [], []
    raw = b.get("bought", [])
    if isinstance(raw, dict):
        raw = [dict(v, file=k + ".wpc") for k, v in raw.items()]
    for x in raw:
        maker = x.get("maker") or x.get("maker_or_standard") or x.get("standard") or ""
        row = (pic(x.get("file")), x["designation"], x.get("quantity", x.get("qty", 1)), maker,
               shop(name, x["designation"]))
        (standard if x.get("standard") or maker.startswith(("ISO", "DIN")) else bought).append(row)
    for what, count in b.get("standard", {}).items():
        standard.append((None, what, count, "", shop(name, what)))
    for what, count in b.get("sundries", {}).items():
        bought.append((None, what, count, "", shop(name, what)))
    cables = [(None, c["label"], f"{c.get('cut_length_mm', c.get('cut_mm'))} mm", c["kind"], None)
              for c in b.get("cables", []) + b.get("cables_and_tubes", [])]
    return [("Made parts", made), ("Bought parts", bought), ("Standard parts", standard), ("Cables and tubes", cables)]


# A picture of each project open in the app: what it shows, its width and height.
SHOTS = {
    "plane": ("The plane in Workpiece, with its span and length dimensioned and the servo leads laid.", 1674, 994),
    "steam": ("The steam engine cut open along the cylinder: piston, rod, gland and crosshead.", 1676, 995),
    "espresso": ("The espresso machine with its cover lifted: boiler, pump, valve, wiring and hoses.", 1673, 997),
}


def projects_tabs(root):
    """The projects as tabs: each its film and its bill of materials, in a box that scrolls."""
    tabs, panels = [], []
    for k, (name, title, short) in enumerate(PROJECTS):
        sections = bill(name)
        count = lambda rows: sum(r[2] for r in rows if isinstance(r[2], int))
        rows = []
        for heading, items in sections:
            if not items:
                continue
            rows.append(f'<tr class="bom-head"><th colspan="5">{e(heading)} ({len(items)})</th></tr>')
            for picture, what, many, of, drawing in items:
                img = (f'<img src="{root}{picture}" alt="" width="96" height="72" loading="lazy" decoding="async">'
                       if picture else "")
                # (A made part's drawing, as a small picture of its sheet; a bought part's shop.)
                if isinstance(drawing, str):
                    sheet = drawing.replace("/drawing-", "/thumbs/").replace(".pdf", "-drawing.webp")
                    small = (f'<img src="{root}{sheet}" alt="" width="100" height="71" loading="lazy" decoding="async">'
                             if (REPO / sheet).exists() else "")
                    link = f'<a class="bom-sheet" href="{root}{drawing}">{small}<span>Drawing (PDF)</span></a>'
                elif drawing:
                    near = "" if drawing[2] else f' <span class="small" title="{e(drawing[3])}">(similar)</span>'
                    link = f'<a href="{e(drawing[1])}" rel="noopener">Buy at {e(drawing[0])}</a>{near}'
                else:
                    link = ""
                rows.append(f"<tr><td class=bom-pic>{img}</td><td>{e(what)}</td>"
                            f"<td class=num>{e(str(many))}</td><td class=small>{e(of)}</td><td class=bom-link>{link}</td></tr>")
        made, bought, standard = (count(s[1]) for s in sections[:3])
        tabs.append(f'<button role="tab" id="tab-{short}" data-name="{short}" aria-controls="panel-{short}" '
                    f'aria-selected="{"true" if k == 0 else "false"}"{"" if k == 0 else " tabindex=-1"}>{e(title)}</button>')
        panels.append(f"""<div role="tabpanel" id="panel-{short}" aria-labelledby="tab-{short}"{"" if k == 0 else " hidden"}>
  <video controls preload="{"metadata" if k == 0 else "none"}" playsinline poster="{root}assets/blog/three-machines/{short}-assembly.jpg" width="1280" height="720">
    <source src="{root}assets/blog/three-machines/{short}-assembly.mp4" type="video/mp4">
  </video>
  <p class="small">The assembly instructions as Workpiece films them, at double speed.
  {", ".join(f"{n} {what}" for n, what in ((made, "made parts"), (bought, "bought"), (standard, "standard")) if n)}.</p>
  <p class="actions">
    <a class="button big-button needs-desktop" href="{root}app/?open=../examples/{name}/{name}.wpc">Open it in the browser</a>
    <a class="button plain" href="{root}examples/{name}/drawing.pdf">Assembly drawing</a>
    <a class="button plain" href="{GH}/tree/main/examples/{name}">Scripts and files</a>
  </p>
  <figure class="shot"><a href="{root}assets/blog/three-machines/{short}-app.webp"><img src="{root}assets/blog/three-machines/{short}-app.webp" alt="{e(SHOTS[short][0])}" width="{SHOTS[short][1]}" height="{SHOTS[short][2]}" loading="lazy" decoding="async"></a>
  <figcaption>{e(SHOTS[short][0])}</figcaption></figure>
  <div class="bom"><table>
  <thead><tr><th></th><th>Part</th><th>Qty</th><th>Material / maker</th><th>Drawing / where to buy</th></tr></thead>
  <tbody>{"".join(rows)}</tbody></table></div>
</div>""")
    return f"""<div class="tabs wide">
  <div role="tablist" aria-label="The three projects">{"".join(tabs)}</div>
  {"".join(panels)}
</div>"""


def blog():
    """blog/index.html and a page per post; their paths, for the sitemap."""
    ps = posts()
    if not ps:
        return []
    out = []
    items = []
    for p in ps:
        body_html = (BLOG_DIR / f"{p['slug']}.html").read_text()
        # (A post's own words for the projects' tabs and the buttons at its end.)
        body_html = body_html.replace("<!--projects-->", projects_tabs("../"))
        body_html = body_html.replace("<!--prompt-->", agent_prompt("../"))
        body_html = body_html.replace("<!--actions-->", f"""<p class="actions">
  <a class="button" href="../download.html">Download {NAME}</a>
  <a class="button plain" href="{DISCORD}">Join the Discord</a>
  <a class="button plain" href="{GH}">Star it on GitHub</a>
  <a class="button plain" href="{KOFI}">Sponsor on Ko-fi</a>
</p>""")
        body = f"""<article class="wrap post" itemscope itemtype="https://schema.org/BlogPosting">
  <p class="crumb"><a href="./">&larr; Blog</a></p>
  <header class="post-head">
    <h1 itemprop="headline">{e(p['title'])}</h1>
    <p class="small">by <span itemprop="author">{e(p['author'])}</span> · <time itemprop="datePublished" datetime="{p['date']}">{when(p['date'])}</time></p>
  </header>
  <div class="prose post-body" itemprop="articleBody">
{body_html}
  </div>
</article>"""
        write(f"blog/{p['slug']}.html", page(f"{p['title']} – {NAME}", p["description"], body, root="../",
                                             path=f"blog/{p['slug']}.html", kind="article",
                                             image=p["image"], image_alt=p["image_alt"], script=POST_SCRIPT))
        out.append(f"blog/{p['slug']}.html")
        items.append(f"""<article class="post-item">
  <a href="{p['slug']}.html"><img src="../{e(p['image'])}" alt="{e(p['image_alt'])}" width="{p.get('image_w', 1200)}" height="{p.get('image_h', 800)}" loading="lazy" decoding="async"></a>
  <div><p class="small"><time datetime="{p['date']}">{when(p['date'])}</time> · {e(p['author'])}</p>
  <h2><a href="{p['slug']}.html">{e(p['title'])}</a></h2>
  <p>{e(p['description'])}</p></div>
</article>""")
    body = f"""<div class="wrap">
  <h1>Blog</h1>
  <p class="lead">What is being built in {NAME}, and why.</p>
  {"".join(items)}
</div>"""
    write("blog/index.html", page(f"Blog – {NAME}", f"News and long reads from the {NAME} project.", body,
                                  root="../", path="blog/"))
    return ["blog/"] + out


# (A post's videos: the YouTube ones load nothing from YouTube until they are played.)
POST_SCRIPT = """<script>
document.querySelectorAll('.tabs').forEach(function (box) {
  var tabs = Array.prototype.slice.call(box.querySelectorAll('[role=tab]'));
  // The tab that is open is kept in the page's address, and how far its list is scrolled with the
  // session: coming back from a drawing finds both as they were left.
  function scrolled(name, to) {
    try {
      if (to === undefined) return +sessionStorage.getItem('bom-' + name) || 0;
      sessionStorage.setItem('bom-' + name, to);
    } catch (e) { return 0; }
  }
  function restore() {
    var tab = tabs.filter(function (t) { return '#' + t.dataset.name === location.hash; })[0];
    if (tab) show(tab, true);
    tabs.forEach(function (t) {
      var list = document.getElementById(t.getAttribute('aria-controls')).querySelector('.bom');
      if (list) list.scrollTop = scrolled(t.dataset.name);
    });
  }
  function show(tab, quietly) {
    if (!quietly) history.replaceState(null, '', '#' + tab.dataset.name);
    tabs.forEach(function (t) {
      var on = t === tab;
      t.setAttribute('aria-selected', on ? 'true' : 'false');
      t.tabIndex = on ? 0 : -1;
      var panel = document.getElementById(t.getAttribute('aria-controls'));
      panel.hidden = !on;
      if (!on) { var v = panel.querySelector('video'); if (v) v.pause(); }
    });
  }
  tabs.forEach(function (t, k) {
    t.addEventListener('click', function () { show(t); });
    var list = document.getElementById(t.getAttribute('aria-controls')).querySelector('.bom');
    if (list) list.addEventListener('scroll', function () { scrolled(t.dataset.name, list.scrollTop); });
    t.addEventListener('keydown', function (ev) {
      var to = ev.key === 'ArrowRight' ? k + 1 : ev.key === 'ArrowLeft' ? k - 1 : -1;
      if (to < 0) return;
      var next = tabs[(to + tabs.length) % tabs.length];
      show(next); next.focus();
    });
  });
  restore();
  window.addEventListener('pageshow', restore);
});
document.querySelectorAll('.yt').forEach(function (v) {
  var link = v.querySelector('a');
  link.addEventListener('click', function (ev) {
    ev.preventDefault();
    var f = document.createElement('iframe');
    f.src = 'https://www.youtube-nocookie.com/embed/' + v.dataset.id + '?autoplay=1&rel=0';
    f.title = link.getAttribute('aria-label');
    f.allow = 'autoplay; encrypted-media; picture-in-picture; fullscreen';
    f.allowFullscreen = true;
    v.replaceChildren(f);
  });
});
</script>
"""


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    scripts = script_pages()
    write("index.html", home())
    write("features.html", features_page())
    write("learn.html", learn_page())
    write("teams.html", teams_page())
    write("benchmarks.html", benchmarks_page())
    write("download.html", download_page())
    posts = blog()
    write("404.html", not_found())
    write("robots.txt", f"User-agent: *\nAllow: /\n\nSitemap: {SITE_URL}sitemap.xml\n")
    write("privacy.html", privacy())
    # What the prompt for agents sends an agent to read (blog/agent_guide.txt), as plain text.
    write("agent.txt", (BLOG_DIR / "agent_guide.txt").read_text())
    write("licenses.html", licenses())
    write("examples/index.html", examples_page())
    urls = (["", "features.html", "learn.html", "teams.html", "benchmarks.html", "download.html", "examples/", "app/", "docs/",
             "docs/benchmarks.html", "privacy.html", "licenses.html"]
            + posts + scripts)
    write("sitemap.xml", '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
          + "".join(f"  <url><loc>{e(SITE_URL + pretty(u))}</loc></url>\n" for u in urls) + "</urlset>\n")
    print(f"build_site: {10 + len(posts) + len(scripts)} pages, version {VERSION}, pip name {PIP}, SITE_URL {SITE_URL}")


if __name__ == "__main__":
    main()

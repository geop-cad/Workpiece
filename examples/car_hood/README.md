# Car hood (surfaces)

A small car hood modelled by hand in the app, not by a script: four curves each made from two views of it, three
lofts along them, the holes between filled by Boundary (one of them a long narrow three-sided gap), a free-form G2
fillet of 1.5 mm width along four edges with a patch where they meet, the surfaces made a solid and mirrored about
the middle.

It shows the surfacing tools: the curves become the surfaces' edges, the surfaces are sewn into one as they are made,
Boundary fills holes of any number of sides by a variational patch (as flat as its sides let it be where they are
free; tangent or curvature-continuous to the faces beside where they are held), and the zebra analysis shows how they
run into each other.

Open `CarHood.wpc` in Workpiece. Its sketches are drawn freehand (not fully constrained), so it is not rebuilt by
`build_all.py` as the scripted examples are; `render.png` is `cargo run -p workpiece-ui --example picture --
CarHood.wpc render.png 128`, `thumbnail.png` the shaded pictorial of `workpiece report CarHood.wpc --render`.

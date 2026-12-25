//! Fillet and chamfer: rounding and cutting off the edges of bodies.

use anyhow::Context;
use workpiece_core::EdgesOf;
use workpiece_core::{Builder, Measure, Operation};

use workpiece_shape::blend::{self, By, Section, Shape};

fn names(edges: &[workpiece_core::Reference<EdgesOf>]) -> Vec<String> {
    edges.iter().map(|s| s.name().to_owned()).collect()
}

/// The corner at the middle of the first edge `picked` stands for: an
/// edge picked, or the first edge of a face or of a body picked; `None`
/// if none is an edge between two faces of a solid.
fn first_corner(
    topo: &workpiece_core::world::topo::Topo,
    picked: &[String],
) -> Option<workpiece_shape::on::Corner> {
    let name = picked.first()?;
    if let Some(corner) = workpiece_shape::on::corner(topo, name) {
        return Some(corner);
    }
    let (body, _) = workpiece_shape::bodies::bodies_with(topo, &picked[..1])
        .into_iter()
        .next()?;
    let solid = workpiece_boolean::read(topo, body).ok()?;
    let named = |n: &Option<String>, also: &[String]| {
        n.as_deref() == Some(name.as_str()) || also.contains(name)
    };
    let edge = match solid.faces.iter().find(|f| named(&f.name, &f.also)) {
        Some(face) => face.loops.iter().flatten().find_map(|u| match u.walk {
            workpiece_boolean::model::Walk::Edge { edge, .. } => Some(edge),
            _ => None,
        })?,
        // (A body: its first edge.)
        None => 0,
    };
    workpiece_shape::on::corners_of(&solid, edge)
        .into_iter()
        .next()
}

/// The serde default of a round's second distance: one.
fn one() -> Measure {
    Measure::new(1.0)
}

/// The serde default of the `tangent` arguments: on.
fn yes() -> bool {
    true
}

/// The edges a blend of `edges` takes along, with `tangent`, in the
/// world of `context`: shown with those picked while it is edited.
fn implied(
    context: &workpiece_core::EditContext<'_>,
    edges: &[workpiece_core::Reference<EdgesOf>],
    tangent: bool,
) -> Vec<String> {
    if !tangent || edges.is_empty() {
        return Vec::new();
    }
    blend::chained(&context.world.topo, &names(edges))
}

/// A size as typed after a drag: to a thousandth, and more than nothing.
fn dragged(x: f64) -> Measure {
    Measure::new(((x * 1000.0).round() / 1000.0).max(0.001))
}

/// An arrow at the middle of the first edge, across face `face` of the
/// two there, its tip where the blend starts on that face when the size
/// is `size`: the blend starts `per` times its size from the edge.
fn arrow<A: Clone + 'static>(
    corner: &workpiece_shape::on::Corner,
    face: usize,
    per: f64,
    size: f64,
    args: &A,
    put: fn(&mut A, Measure),
) -> Option<workpiece_core::handles::Handle<A>> {
    (per.is_finite() && per > 1e-6).then_some(())?;
    let set = workpiece_shape::ui::set(args, move |a: &mut A, x: f64| put(a, dragged(x / per)));
    let arrow =
        workpiece_core::handles::LinearHandle::new(corner.at, corner.into[face], size * per, set)?;
    Some(arrow.into())
}

/// An edge rounded to a size of its own.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct EdgeSize {
    /// The edge (one of those rounded).
    pub edge: workpiece_core::Reference<workpiece_core::world::topo::EdgeId>,
    /// Its size.
    pub size: f64,
}

/// A corner the round has a size of its own at: from there it runs
/// smoothly along each edge to the size at the edge's other end.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct VertexSize {
    /// The vertex (an end of an edge rounded).
    pub vertex: workpiece_core::Reference<workpiece_core::world::topo::VertexId>,
    /// The size there.
    pub size: f64,
}

/// What a fillet rounds, and how.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct FilletArgs {
    /// The edges rounded; a face or a body stands for all its edges.
    #[arg(edits, required = "pick the edges to round")]
    pub edges: Vec<workpiece_core::Reference<workpiece_core::EdgesOf>>,
    /// Whether the edges that run on smoothly from those picked (their
    /// tangent chain, through every corner where the edge goes on
    /// without a bend) are rounded with them: worked out from the model
    /// as it is built, so the chain follows the model when it changes.
    #[serde(default = "yes")]
    #[arg(
        label = "Tangent edges",
        options = "Excluded|Included",
        icons = "tangent-picked|tangent-chain",
        icon = "tangent-chain"
    )]
    pub tangent: bool,
    /// What the size is the size of.
    #[arg(choice, label = "Measured by")]
    pub by: By,
    /// The size: a radius, a width or a distance.
    #[arg(label_by = "self.by.label()")]
    pub size: Measure,
    /// Whether, measured by distance, it reaches another distance
    /// across the second face: a round of two distances, the circular
    /// round stretched across the faces (between faces square to each
    /// other, a quarter of an ellipse).
    #[serde(default)]
    #[arg(
        label = "Distances",
        options = "Equal|Two",
        icons = "chamfer-equal|chamfer-two",
        when = "self.by == By::Distance"
    )]
    pub two: bool,
    /// The distance across the second face, with `two`.
    #[serde(default = "one")]
    #[arg(when = "self.by == By::Distance && self.two")]
    pub second: Measure,
    /// How the round runs from one face to the other.
    #[arg(choice)]
    pub section: Section,
    /// A conic's fullness, between 0 and 1.
    #[arg(when = "self.section == Section::Conic")]
    pub rho: Measure,
    /// Whether corners are left as the rounds cut each other off,
    /// rather than closed by a ball.
    #[arg(
        label = "Corners",
        options = "Rounded|Mitered",
        icons = "corner-round|corner-miter"
    )]
    pub mitered: bool,
    /// Edges with sizes of their own (the others are the size above).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[arg(nested, with = "edge_sizes_field")]
    pub edge_sizes: Vec<EdgeSize>,
    /// Corners with sizes of their own: the size runs smoothly along
    /// each edge from one end's to the other's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[arg(nested, with = "vertex_sizes_field")]
    pub vertex_sizes: Vec<VertexSize>,
}

/// The rows of the edges with sizes of their own: the box they are
/// picked in, and each one's size.
fn edge_sizes_field(
    args: &FilletArgs,
    _: &workpiece_core::EditContext<'_>,
) -> Vec<workpiece_core::Widget<FilletArgs>> {
    use workpiece_core::widgets::{NumericInput, ReferenceList};
    let picked: Vec<workpiece_core::Source> = args
        .edge_sizes
        .iter()
        .map(|e| e.edge.source.clone())
        .collect();
    let was = args.clone();
    let size = args.size.value;
    let set = move |picked: Vec<workpiece_core::Source>| {
        let mut new = was.clone();
        new.edge_sizes = picked
            .into_iter()
            .map(|source| {
                was.edge_sizes
                    .iter()
                    .find(|e| e.edge.source == source)
                    .cloned()
                    .unwrap_or(EdgeSize {
                        edge: source.into(),
                        size,
                    })
            })
            .collect();
        new
    };
    let mut out: Vec<workpiece_core::Widget<FilletArgs>> = vec![
        ReferenceList::new(
            "Edges of their own size",
            vec![workpiece_core::ReferenceKind::Edge],
            picked,
            set,
        )
        .into(),
    ];
    for (k, edge) in args.edge_sizes.iter().enumerate() {
        let now = args.clone();
        let name = short(edge.edge.name());
        out.push(
            NumericInput::new(name, edge.size, move |x| {
                let mut new = now.clone();
                new.edge_sizes[k].size = x;
                new
            })
            .into(),
        );
    }
    out
}

/// The rows of the corners with sizes of their own.
fn vertex_sizes_field(
    args: &FilletArgs,
    _: &workpiece_core::EditContext<'_>,
) -> Vec<workpiece_core::Widget<FilletArgs>> {
    use workpiece_core::widgets::{NumericInput, ReferenceList};
    let picked: Vec<workpiece_core::Source> = args
        .vertex_sizes
        .iter()
        .map(|v| v.vertex.source.clone())
        .collect();
    let was = args.clone();
    let size = args.size.value;
    let set = move |picked: Vec<workpiece_core::Source>| {
        let mut new = was.clone();
        new.vertex_sizes = picked
            .into_iter()
            .map(|source| {
                was.vertex_sizes
                    .iter()
                    .find(|v| v.vertex.source == source)
                    .cloned()
                    .unwrap_or(VertexSize {
                        vertex: source.into(),
                        size,
                    })
            })
            .collect();
        new
    };
    let mut out: Vec<workpiece_core::Widget<FilletArgs>> = vec![
        ReferenceList::new(
            "Corners of their own size",
            vec![workpiece_core::ReferenceKind::Vertex],
            picked,
            set,
        )
        .into(),
    ];
    for (k, vertex) in args.vertex_sizes.iter().enumerate() {
        let now = args.clone();
        let name = short(vertex.vertex.name());
        out.push(
            NumericInput::new(name, vertex.size, move |x| {
                let mut new = now.clone();
                new.vertex_sizes[k].size = x;
                new
            })
            .into(),
        );
    }
    out
}

/// The last two parts of a name, to label a row with.
fn short(name: &str) -> String {
    let parts: Vec<&str> = name.rsplit('/').take(2).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

impl Default for FilletArgs {
    fn default() -> Self {
        Self {
            edges: Vec::new(),
            tangent: true,
            by: By::Radius,
            size: Measure::new(1.0),
            two: false,
            second: one(),
            section: Section::Circular,
            rho: Measure::new(0.5),
            mitered: false,
            edge_sizes: Vec::new(),
            vertex_sizes: Vec::new(),
        }
    }
}

/// Rounds edges of bodies.
pub type Fillet = workpiece_core::Step<FilletArgs>;

impl Operation for FilletArgs {
    const KIND: &'static str = "Fillet";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        // (Nothing is changed here: the bodies it makes are written by
        // the builder.)
        let mut out = workpiece_shape::bodies::Out::default();
        let args = self;
        let size = (*builder).measure(&args.size, "the fillet's size")?;
        let rho = match args.section {
            Section::Conic => (*builder).measure(&args.rho, "the conic's rho")?,
            _ => 0.5,
        };
        let second = if args.by == By::Distance && args.two {
            Some((*builder).measure(&args.second, "the distance across the second face")?)
        } else {
            None
        };
        let shape = Shape::Fillet {
            by: args.by,
            size,
            until: None,
            section: args.section,
            rho,
            second,
        };
        let topo = &builder.tracked().topo;
        // Sizes of their own: of edges by name, at vertices where they are.
        let mut sizes = blend::Sizes::default();
        for e in &args.edge_sizes {
            sizes.edges.push((e.edge.name().to_owned(), e.size));
        }
        for v in &args.vertex_sizes {
            let id = topo
                .resolve::<workpiece_core::world::topo::VertexId>(v.vertex.name())
                .with_context(|| format!("there is no vertex {:?}", v.vertex.name()))?;
            let point = topo
                .vertex(id)
                .with_context(|| format!("there is no vertex {:?}", v.vertex.name()))?
                .point;
            sizes.vertices.push((point, v.size));
        }
        let blended = blend::blend_sized(
            topo,
            &mut out,
            id,
            &names(&args.edges),
            &shape,
            !args.mitered,
            args.tangent,
            &sizes,
        )?;
        // Its size is a size of the model, whichever edges it rounds
        // (picked, or of a face or a body picked): said at the first
        // that is one edge between two faces — and also at the other
        // places of its edges where a view sees it true. A radius as a
        // radius, whatever its section; a width as the straight line
        // from rail to rail; a distance across the first face.
        use workpiece_core::world::{Annotation, Measured, Note};
        let corners = said_at(&blended);
        let measured = |c: &workpiece_shape::on::Corner| match args.by {
            By::Radius => Some(Measured::Radius {
                centre: c.ball(size),
                axis: c.along,
                radius: size,
            }),
            By::Width => {
                let across = (c.into[0] - c.into[1]).length();
                (across > 1e-9).then(|| {
                    let by = size / across;
                    Measured::Length {
                        from: c.at + c.into[0] * by,
                        to: c.at + c.into[1] * by,
                        along: None,
                    }
                })
            }
            By::Distance => Some(Measured::Length {
                from: c.at,
                to: c.at + c.into[0] * size,
                along: None,
            }),
        };
        let mut places = corners.iter().filter_map(measured);
        if let Some(first) = places.next() {
            let mut held = Annotation::held(first, size, &args.size, 0.0);
            if let Note::Dimension { elsewhere, .. } = &mut held.note {
                *elsewhere = places.collect();
            }
            let what = match args.by {
                By::Radius => "radius",
                By::Width => "width",
                By::Distance => "distance",
            };
            out.made.annotations.push((format!("{}/{what}", id), held));
        }
        Ok(out.made)
    }

    fn visualize_edit(
        &self,
        context: &workpiece_core::EditContext<'_>,
        (): &(),
    ) -> workpiece_core::EditVisualization<workpiece_core::Edit<FilletArgs, ()>> {
        let args = self;
        let fields = workpiece_core::Arguments::fields(args, context);
        let mut handles = std::collections::BTreeMap::new();
        // An arrow across the first face at the first edge, its tip
        // where the fillet starts there: dragged, the size follows.
        let size = args
            .size
            .resolve(context.parameters)
            .unwrap_or(args.size.value);
        if let Some(c) = first_corner(&context.world.topo, &names(&args.edges)) {
            // (How far from the edge it starts on each face, for a
            // radius of one.)
            let ball = c.ball(1.0) - c.at;
            let setback = [ball.dot(c.into[0]), ball.dot(c.into[1])];
            let per = match args.by {
                By::Radius => setback[0],
                By::Distance => 1.0,
                By::Width => {
                    let chord = (c.into[0] * setback[0] - c.into[1] * setback[1]).length();
                    setback[0] / chord
                }
            };
            let put: fn(&mut FilletArgs, Measure) = |a, m| a.size = m;
            if let Some(h) = arrow(&c, 0, per, size, args, put) {
                handles.insert("size".to_owned(), h);
            }
        }
        workpiece_core::EditVisualization::new(workpiece_core::widgets::VBox::new(fields), handles)
            .implying(implied(context, &args.edges, args.tangent))
            .map(workpiece_core::Edit::args)
    }

    fn summary(&self) -> String {
        let op = self;
        let a = &op;
        let section = match a.section {
            workpiece_shape::Section::Circular => String::new(),
            other => format!(", {}", other.label().to_lowercase()),
        };
        format!(
            "{} {} on {}{section}",
            a.by.label().to_lowercase(),
            a.size,
            crate::fillet::picks(a.edges.len())
        )
    }
}

/// What a chamfer cuts off, and how far.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct ChamferArgs {
    /// The edges cut off; a face or a body stands for all its edges.
    #[arg(edits, required = "pick the edges to chamfer")]
    pub edges: Vec<workpiece_core::Reference<workpiece_core::EdgesOf>>,
    /// Whether the edges that run on smoothly from those picked (their
    /// tangent chain, through every corner where the edge goes on
    /// without a bend) are cut off with them: worked out from the model
    /// as it is built, so the chain follows the model when it changes.
    #[serde(default = "yes")]
    #[arg(
        label = "Tangent edges",
        options = "Excluded|Included",
        icons = "tangent-picked|tangent-chain",
        icon = "tangent-chain"
    )]
    pub tangent: bool,
    /// Whether it starts at another distance across the second face.
    #[arg(
        label = "Distances",
        options = "Equal|Two",
        icons = "chamfer-equal|chamfer-two"
    )]
    pub two: bool,
    /// How far from the edge the cut starts, across each face.
    pub distance: Measure,
    /// Whether, with `two`, the cut is set by the angle it makes with
    /// the first face rather than by a distance across the second.
    #[serde(default)]
    #[arg(
        label = "Second",
        options = "Distance|Angle",
        icons = "chamfer-two|chamfer-angle",
        when = "self.two"
    )]
    pub by_angle: bool,
    /// The distance across the second face, with `two`.
    #[arg(when = "self.two && !self.by_angle")]
    pub second: Measure,
    /// The angle, in degrees, the cut makes with the first face, with
    /// `by_angle`: from the face back towards the edge, turned into the
    /// body (out of it, into the groove, along an inside edge).
    #[serde(default = "half_right")]
    #[arg(label = "Angle °", when = "self.two && self.by_angle")]
    pub angle: Measure,
    /// Whether the two distances change faces (with `by_angle`, which
    /// face the distance is across and the angle is with).
    #[arg(flip, row, when = "self.two")]
    pub flip: bool,
    /// Whether corners are left as the chamfers cut each other off,
    /// rather than closed by a flat.
    #[arg(
        label = "Corners",
        options = "Flat|Mitered",
        icons = "corner-flat|corner-miter"
    )]
    pub mitered: bool,
}

impl Default for ChamferArgs {
    fn default() -> Self {
        Self {
            edges: Vec::new(),
            tangent: true,
            distance: Measure::new(1.0),
            two: false,
            by_angle: false,
            second: Measure::new(1.0),
            angle: half_right(),
            flip: false,
            mitered: false,
        }
    }
}

/// An angle of 45°: a chamfer by an angle as one of equal distances
/// across a square corner.
fn half_right() -> Measure {
    Measure::new(45.0)
}

/// Of how many of its edges a blend's own size is said: at the first
/// that is one edge between two faces, and where a view sees the size
/// true at it or the others.
const EDGES_SAID_AT: usize = 12;

/// Where a blend's own size is said: the corners of the edges it
/// blended (the first [`EDGES_SAID_AT`] of them) where a view sees a
/// size at them true.
fn said_at(blended: &[(workpiece_boolean::Solid, Vec<usize>)]) -> Vec<workpiece_shape::on::Corner> {
    blended
        .iter()
        .flat_map(|(solid, edges)| edges.iter().map(move |&e| (solid, e)))
        .take(EDGES_SAID_AT)
        .flat_map(|(solid, e)| workpiece_shape::on::corners_of(solid, e))
        .collect()
}

/// Cuts edges of bodies off flat.
pub type Chamfer = workpiece_core::Step<ChamferArgs>;

impl Operation for ChamferArgs {
    const KIND: &'static str = "Chamfer";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        // (Nothing is changed here: the bodies it makes are written by
        // the builder.)
        let mut out = workpiece_shape::bodies::Out::default();
        let args = self;
        let first = (*builder).measure(&args.distance, "the chamfer's distance")?;
        let angled = args.two && args.by_angle;
        let second = if args.two && !angled {
            (*builder).measure(&args.second, "the chamfer's second distance")?
        } else {
            first
        };
        let (first, second) = if args.flip {
            (second, first)
        } else {
            (first, second)
        };
        let shape = if angled {
            let angle = (*builder).measure(&args.angle, "the chamfer's angle")?;
            Shape::Chamfer {
                first,
                second,
                angle: Some((angle.to_radians(), usize::from(args.flip))),
                until: None,
            }
        } else {
            Shape::chamfer(first, second)
        };
        let topo = &builder.tracked().topo;
        let blended = blend::blend(
            topo,
            &mut out,
            id,
            &names(&args.edges),
            &shape,
            !args.mitered,
            args.tangent,
        )?;
        // How far it starts from the edge is a size of the model: said
        // at the first edge that is one edge between two faces, across
        // each face that has a distance of its own — and also at the
        // other places of its edges where a view sees it true.
        let corners = said_at(&blended);
        if !corners.is_empty() {
            use workpiece_core::world::{Annotation, Measured, Note};
            let length = |c: &workpiece_shape::on::Corner, k: usize, by: f64| Measured::Length {
                from: c.at,
                to: c.at + c.into[k] * by,
                along: None,
            };
            let mut say = |what: &str, k: usize, by: f64, measure: &Measure| {
                let mut held = Annotation::held(length(&corners[0], k, by), by, measure, 0.0);
                if let Note::Dimension { elsewhere, .. } = &mut held.note {
                    *elsewhere = corners[1..].iter().map(|c| length(c, k, by)).collect();
                }
                out.made.annotations.push((format!("{}/{what}", id), held));
            };
            say("distance", 0, first, &args.distance);
            if args.two && !angled {
                say("second", 1, second, &args.second);
            }
        }
        Ok(out.made)
    }

    fn visualize_edit(
        &self,
        context: &workpiece_core::EditContext<'_>,
        (): &(),
    ) -> workpiece_core::EditVisualization<workpiece_core::Edit<ChamferArgs, ()>> {
        let args = self;
        let fields = workpiece_core::Arguments::fields(args, context);
        let mut handles = std::collections::BTreeMap::new();
        // An arrow across each face at the first edge that has a
        // distance of its own, its tip where the chamfer starts there.
        if let Some(c) = first_corner(&context.world.topo, &names(&args.edges)) {
            let value = |m: &Measure| m.resolve(context.parameters).unwrap_or(m.value);
            let first = if args.two && args.flip { 1 } else { 0 };
            let put: fn(&mut ChamferArgs, Measure) = |a, m| a.distance = m;
            if let Some(h) = arrow(&c, first, 1.0, value(&args.distance), args, put) {
                handles.insert("distance".to_owned(), h);
            }
            if args.two && !args.by_angle {
                let put: fn(&mut ChamferArgs, Measure) = |a, m| a.second = m;
                if let Some(h) = arrow(&c, 1 - first, 1.0, value(&args.second), args, put) {
                    handles.insert("second".to_owned(), h);
                }
            }
        }
        workpiece_core::EditVisualization::new(workpiece_core::widgets::VBox::new(fields), handles)
            .implying(implied(context, &args.edges, args.tangent))
            .map(workpiece_core::Edit::args)
    }

    fn summary(&self) -> String {
        let op = self;
        let a = &op;
        let how = if a.two && a.by_angle {
            format!("{} × {}°", a.distance, a.angle)
        } else if a.two {
            format!("{} × {}", a.distance, a.second)
        } else {
            format!("{}", a.distance)
        };
        format!("{how} on {}", crate::fillet::picks(a.edges.len()))
    }
}

/// How many edges, faces or bodies a blend is of, in words.
pub(crate) fn picks(n: usize) -> String {
    match n {
        0 => "(nothing picked)".to_owned(),
        1 => "1 pick".to_owned(),
        n => format!("{n} picks"),
    }
}

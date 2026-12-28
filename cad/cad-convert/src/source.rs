//! A file of another CAD program, read by cadmpeg and turned into this
//! crate's own [`History`]. All that knows how cadmpeg says things is in
//! this file.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, bail};
use cadmpeg_core::decode::{DecodePolicy, ResourceLimits};
use cadmpeg_ir::design::construction::{Construction, FrameValue, InputReference, kinds};
use cadmpeg_ir::design::container::{Container, Rollback};
use cadmpeg_ir::design::dimension::Dimension;
use cadmpeg_ir::design::evaluation::Evaluation;
use cadmpeg_ir::design::feature::{Feature as SourceFeature, FeatureOperation};
use cadmpeg_ir::design::ids::ContainerId;
use cadmpeg_ir::design::names::{GenerationRole, Generator, NameKind, TopoName};
use cadmpeg_ir::design::ops::body::{
    Combine, Kept, Pattern, PatternInstances, PatternSeeds, Retention, Split, SplitMode, SplitTool,
    TransformBodies, TransformMode,
};
use cadmpeg_ir::design::ops::datum::DatumElement;
use cadmpeg_ir::design::ops::dressup::{
    ChamferSize, Cone, DepthTo, FilletProfile, FilletSet, FilletSize, Hole, HoleBottom, HoleHead,
    HolePositions, HoleShape, ShellFeature, ThreadLength,
};
use cadmpeg_ir::design::ops::shared::{
    InstanceOrientation, Limit, LinearRun, PatternLayout, PatternRun, RunSides, Spacing, Span,
    ToolDisposition,
};
use cadmpeg_ir::design::ops::sketch::{
    AngleOperands, DefiningRole, DistanceAxis, EntityDefinition, Operand, Planar, PlanarCurve,
    RadialMeasure, SketchConstraint, SketchEntity, SketchPlane, SketchRelation,
};
use cadmpeg_ir::design::ops::swept::{Extrude, ExtrudeDirection, ExtrudeOrigin, PrimitiveShape};
use cadmpeg_ir::design::options::{
    BodyForm, Boolean, BooleanOp, LoopNesting, ProfileRef, SolidOutput, SymmetricMeasure,
    Thickness, WallSide,
};
use cadmpeg_ir::design::parameter::ParameterDefinition;
use cadmpeg_ir::design::refs::{EntityRef, Evaluated, Member, Position};
use cadmpeg_ir::design::regions::Arrangements;
use cadmpeg_ir::design::selection::{
    Fragment, MemberOrder, PickTarget, Picked, Picks, PrincipalEntity, Selection, SelectionRule,
};
use cadmpeg_ir::document::CadIr;
use cadmpeg_ir::document::Topology;
use cadmpeg_ir::geometry::{CurveGeometry, SolvedCurveGeometry};
use cadmpeg_ir::topology::Sense;
use cadmpeg_ir::{DecodeOptions, SourceFidelity};

use crate::history::{
    Area, Areas, Bevel, BodyPick, Constraint, Deep, Drill, EdgeAt, EdgePick, End, Entity, FaceName,
    FacePart, FacePick, Feature, Head, History, Locus, Op, Places, Reach, Row, Says, Shape, Sketch,
    Stretch, Swept, Thread, V2, V3, What,
};
use crate::reader;

/// A file as it was read.
pub struct Source {
    ir: CadIr,
    fidelity: SourceFidelity,
    losses: Vec<(String, String)>,
}

/// How well one feature of a file was read, before anything is made of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// What it does is known.
    Typed,
    /// Only what kind it is.
    KindOnly,
    /// Not even that.
    Unknown,
    /// It makes nothing: an image, a note of what was placed when.
    Marker,
}

/// What a file holds, counted: for the survey (`examples/survey.rs`).
#[derive(Debug, Clone, Default)]
pub struct Contents {
    /// Whether it places parts.
    pub assembly: bool,
    /// The parts and assemblies it knows, and how often they are placed.
    pub products: usize,
    /// How many times something is placed.
    pub occurrences: usize,
    /// Of the products, those kept in another file: what file.
    pub external: Vec<String>,
    /// Its bodies, by kind.
    pub bodies: BTreeMap<String, usize>,
    /// Its faces.
    pub faces: usize,
    /// Its edges.
    pub edges: usize,
    /// The meshes it keeps for display.
    pub meshes: usize,
    /// Each feature: its kind, how it was read, whether it is left out.
    pub features: Vec<(String, Read, bool)>,
    /// What its reader says was lost: how bad, and what.
    pub losses: Vec<(String, String)>,
}

/// Reads the file at `path`: what kind it is shows by what is in it.
pub fn read(path: &Path) -> anyhow::Result<Source> {
    let mut file =
        std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let policy = DecodePolicy {
        limits: ResourceLimits::desktop(),
    };
    let reader = reader::of(&mut file, &policy)?
        .with_context(|| format!("{}: not a kind of file that can be read", path.display()))?;
    file.seek(SeekFrom::Start(0))?;
    let options = DecodeOptions {
        policy,
        ..DecodeOptions::default()
    };
    let read = (reader.decode)(&mut file, &options);
    let (ir, report, fidelity) = read.map_err(|e| anyhow::anyhow!("{e}"))?.into_parts();
    let losses = report.losses.iter();
    let losses = losses.map(|l| (format!("{:?}", l.severity), format!("{:?}", l.code)));
    Ok(Source {
        losses: losses.collect(),
        ir,
        fidelity,
    })
}

impl Source {
    /// What it holds, counted.
    pub fn contents(&self) -> Contents {
        use cadmpeg_ir::products::Storage;
        let ir = &self.ir;
        let mut bodies = BTreeMap::new();
        for b in &ir.geometry.bodies {
            *bodies.entry(format!("{:?}", b.kind)).or_default() += 1;
        }
        let (order, after_mark) = order(ir).unwrap_or_default();
        let features = order.into_iter().map(|f| {
            let of = &f.definition.operation;
            let read = match of {
                FeatureOperation::Native {
                    marker: Some(_), ..
                } => Read::Marker,
                FeatureOperation::Native { .. } => Read::Unknown,
                FeatureOperation::Unresolved { .. } => Read::KindOnly,
                _ => Read::Typed,
            };
            let suppressed = f.suppressed.as_ref();
            let suppressed =
                suppressed.is_some_and(|s| ir.dimension_value(s).ok() == Some(Some(true)));
            let out = suppressed || after_mark.contains(&f.id.to_string());
            (kind(of), read, out)
        });
        let products = &ir.model.product_definitions;
        let external = products.iter().filter_map(|p| match &p.storage {
            Storage::External(of) => Some(of.path.as_ref().map(|p| p.to_string())),
            _ => None,
        });
        Contents {
            assembly: self.is_assembly(),
            products: products.len(),
            occurrences: ir.model.occurrences.len(),
            external: external.map(Option::unwrap_or_default).collect(),
            bodies,
            faces: ir.geometry.faces.len(),
            edges: ir.geometry.edges.len(),
            meshes: ir.model.tessellations.len(),
            features: features.collect(),
            losses: self.losses.clone(),
        }
    }

    /// Whether it places parts, rather than being one.
    pub fn is_assembly(&self) -> bool {
        use cadmpeg_ir::products::ProductDefinitionKind as Kind;
        // (A FreeCAD part is of bodies, each an object that is placed
        // once: that is one part. The same placed twice, or anything
        // placed that is a part or an assembly itself, is not.)
        let model = &self.ir.model;
        let mut placed = BTreeSet::new();
        model.occurrences.iter().any(|o| {
            let of = model
                .product_definitions
                .iter()
                .find(|d| d.id == o.prototype);
            !of.is_some_and(|d| d.kind == Some(Kind::Object))
                || !placed.insert(o.prototype.to_string())
        })
    }

    /// Its final shape, as a STEP file.
    pub fn step(&self) -> anyhow::Result<String> {
        use cadmpeg_ir::codec::write::{EncodeInput, Encoder as _, target::TargetRequest};
        anyhow::ensure!(
            !self.ir.geometry.faces.is_empty(),
            "the file has no faces that can be read"
        );
        let input = EncodeInput::new(&self.ir, Some(&self.fidelity))
            .with_target(TargetRequest::Explicit("ap214"));
        let plan = cadmpeg_codec_step::StepCodec::default()
            .plan(input)
            .map_err(|e| anyhow::anyhow!("its shape cannot be written as STEP: {e}"))?;
        let mut out = Vec::new();
        plan.write_to(&mut out)
            .map_err(|e| anyhow::anyhow!("writing STEP: {e}"))?;
        Ok(String::from_utf8(out)?)
    }

    /// Its history, if it has one.
    pub fn history(&self) -> Option<History> {
        let ir = &self.ir;
        let (order, after_mark) = order(ir)?;
        let mut reader = Reader {
            ir,
            sketches: BTreeMap::new(),
            areas: Arrangements::default(),
            before: Vec::new(),
            solid: false,
        };
        for s in &ir.design.sketches {
            if let Some(sketch) = reader.sketch(s) {
                reader.sketches.insert(s.id.to_string(), sketch);
            }
        }
        let mut features = Vec::new();
        for f in order {
            let suppressed = f.suppressed.as_ref();
            let suppressed =
                suppressed.is_some_and(|s| ir.dimension_value(s).ok() == Some(Some(true)));
            let kind = kind(&f.definition.operation);
            let what = reader.what(f, &kind).map_err(|e| format!("{e:#}"));
            let left_out = suppressed || after_mark.contains(&f.id.to_string());
            if !left_out {
                reader.before.push(Member::Feature(f.id.clone()));
                reader.solid |= !matches!(what, Ok(What::Sketch(_) | What::Datum | What::Says(_)));
            }
            if let Ok(What::Hole { sketch, .. }) = &what
                && let Some(sketch) = reader.sketches.get_mut(sketch)
            {
                sketch.drilled = true;
            }
            features.push(Feature {
                id: f.id.to_string(),
                name: f.name.clone().unwrap_or_else(|| kind.clone()),
                kind,
                suppressed: left_out,
                what,
            });
        }
        Some(History {
            features,
            sketches: reader.sketches,
        })
    }
}

/// The features in the order they are made, and those the history is
/// rolled back before.
fn order(ir: &CadIr) -> Option<(Vec<&SourceFeature>, BTreeSet<String>)> {
    let design = &ir.design;
    let features: BTreeMap<String, &SourceFeature> = design
        .features
        .iter()
        .map(|f| (f.id.to_string(), f))
        .collect();
    let containers: BTreeMap<String, &Container> = design
        .containers
        .iter()
        .map(|c| (c.id().to_string(), c))
        .collect();
    let mut walk = Walk {
        features,
        containers,
        seen: BTreeSet::new(),
        order: Vec::new(),
        after_mark: BTreeSet::new(),
    };
    for scope in &design.scopes {
        for root in &scope.roots {
            walk.container(root, false);
        }
    }
    (!walk.order.is_empty()).then_some((walk.order, walk.after_mark))
}

struct Walk<'a> {
    features: BTreeMap<String, &'a SourceFeature>,
    containers: BTreeMap<String, &'a Container>,
    seen: BTreeSet<String>,
    order: Vec<&'a SourceFeature>,
    after_mark: BTreeSet<String>,
}

impl Walk<'_> {
    fn container(&mut self, id: &ContainerId, mut rolled: bool) {
        if !self.seen.insert(id.to_string()) {
            return;
        }
        match self.containers.get(&id.to_string()).copied() {
            Some(Container::Ordered {
                members, rollback, ..
            }) => {
                for m in members {
                    rolled |= matches!(rollback, Some(Rollback::Before(at)) if at == m);
                    self.member(m, rolled);
                }
            }
            Some(Container::Unordered { members, .. } | Container::Unstated { members, .. }) => {
                for m in members {
                    self.member(m, rolled);
                }
            }
            None => {}
        }
    }

    fn member(&mut self, m: &Member, rolled: bool) {
        match m {
            Member::Container(c) => self.container(c, rolled),
            Member::Feature(f) => {
                let id = f.to_string();
                if !self.seen.insert(id.clone()) {
                    return;
                }
                let Some(feature) = self.features.get(&id).copied() else {
                    return;
                };
                // (Where nothing says the order, what a feature is made
                // of comes before it.)
                for needed in needs(&feature.definition.operation) {
                    if self.features.contains_key(&needed.to_string()) {
                        self.member(&Member::Feature(needed), rolled);
                    }
                }
                if rolled {
                    self.after_mark.insert(id);
                }
                self.order.push(feature);
            }
        }
    }
}

/// The features `of` names as what it is made of.
fn needs(of: &FeatureOperation) -> Vec<cadmpeg_ir::design::ids::FeatureId> {
    fn named(v: &serde_json::Value, out: &mut Vec<cadmpeg_ir::design::ids::FeatureId>) {
        match v {
            serde_json::Value::Object(o) => {
                let picks = matches!(
                    o.get("kind").and_then(|k| k.as_str()),
                    Some("feature" | "feature_result")
                );
                if let (true, Some(id)) = (picks, o.get("value")) {
                    out.extend(serde_json::from_value(id.clone()).ok());
                }
                o.values().for_each(|v| named(v, out));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|v| named(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Ok(v) = serde_json::to_value(of) {
        named(&v, &mut out);
    }
    out
}

/// What cadmpeg calls the kind of `of`.
fn kind(of: &FeatureOperation) -> String {
    let native = match of {
        FeatureOperation::Native { kind, .. } => serde_json::to_value(kind).ok(),
        FeatureOperation::Unresolved { family, .. } => serde_json::to_value(family).ok(),
        _ => serde_json::to_value(of)
            .ok()
            .and_then(|v| v.get("kind").cloned()),
    };
    let named = native.as_ref().and_then(|v| v.as_str());
    named.unwrap_or("feature").to_owned()
}

struct Reader<'a> {
    ir: &'a CadIr,
    sketches: BTreeMap<String, Sketch>,
    areas: Arrangements,
    /// The features before the one that is read.
    before: Vec<Member>,
    /// Whether one of them made a body.
    solid: bool,
}

/// A name of the source's as words.
fn said(name: &str) -> String {
    name.replace('_', " ")
}

impl Reader<'_> {
    /// The value of a dimension, whether written in place or a
    /// parameter's.
    fn value<T>(&self, d: &Dimension<T>, of: &str) -> anyhow::Result<f64>
    where
        T: Clone + serde::de::DeserializeOwned + Into<f64>,
    {
        let value = self.ir.dimension_value(d);
        let value = value.map_err(|e| anyhow::anyhow!("its {of}: {e}"))?;
        Ok(value
            .with_context(|| format!("the file does not say its {of}"))?
            .into())
    }

    fn yes(&self, d: Option<&Dimension<bool>>, of: &str) -> anyhow::Result<bool> {
        let Some(d) = d else { return Ok(false) };
        let value = self.ir.dimension_value(d);
        let value = value.map_err(|e| anyhow::anyhow!("its {of}: {e}"))?;
        value.with_context(|| format!("the file does not say its {of}"))
    }

    fn what(&self, f: &SourceFeature, kind: &str) -> anyhow::Result<What> {
        anyhow::ensure!(f.placement.is_none(), "a feature moved after it is made");
        Ok(match &f.definition.operation {
            FeatureOperation::Sketch(id) => What::Sketch(id.to_string()),
            FeatureOperation::Datum(d) => match d.element {
                DatumElement::Points(_)
                | DatumElement::Axis(_)
                | DatumElement::Plane(_)
                | DatumElement::Frame(_) => What::Datum,
            },
            FeatureOperation::Extrude(e) => self.extrude(e)?,
            FeatureOperation::Revolve(r) => {
                solid(&r.output)?;
                anyhow::ensure!(r.fit.is_none(), "a revolution of an offset profile");
                let axis = r.axis.as_ref().and_then(|a| a.resolved.clone());
                let axis = axis.context("the file does not say its axis")?;
                let (from, to) = match r.span.as_ref().context("the file does not say its angle")? {
                    Span::Between { start, end } => (-self.angle(start)?, self.angle(end)?),
                    Span::Symmetric {
                        amount: Some(amount),
                        measure: Some(measure),
                        ..
                    } => {
                        let half = self.value(amount, "angle")? / per(*measure);
                        (-half, half)
                    }
                    Span::Symmetric { .. } => bail!("the file does not say its angle"),
                };
                let symmetric = (from + to).abs() < 1e-9;
                anyhow::ensure!(
                    symmetric || from.abs() < 1e-9 || to.abs() < 1e-9,
                    "a revolution both ways, not as far"
                );
                What::Revolve {
                    profile: self.profile(&r.profile, r.loops.as_ref())?,
                    origin: xyz(axis.origin.get()),
                    direction: unit(axis.direction),
                    angle: if symmetric { to - from } else { from + to },
                    symmetric,
                    op: self.op(&r.output)?,
                }
            }
            FeatureOperation::Primitive(p) => {
                solid(&p.output)?;
                let PrimitiveShape::Box { size } = &p.shape else {
                    bail!("{} features", shape_name(&p.shape));
                };
                let frame = match &p.placement {
                    Some(c) => Some(resolved(c).context("the file does not say where it is")?),
                    None => None,
                };
                let mut sizes = [0.0; 3];
                for (to, size) in sizes.iter_mut().zip(size) {
                    let size = size.as_ref().context("the file does not say its size")?;
                    *to = self.value(size, "size")?;
                }
                What::Block {
                    origin: frame.as_ref().map_or([0.0; 3], |f| xyz(f.origin.get())),
                    x: frame.as_ref().map_or([1.0, 0.0, 0.0], |f| unit(f.x_axis)),
                    y: frame.as_ref().map_or([0.0, 1.0, 0.0], |f| unit(f.y_axis)),
                    size: sizes,
                    op: self.op(&p.output)?,
                }
            }
            FeatureOperation::Fillet(round) => {
                let [set] = round.sets.as_slice() else {
                    bail!("a fillet of several sizes")
                };
                let FilletSet::Edges { edges, section, .. } = set else {
                    bail!("a fillet between faces")
                };
                anyhow::ensure!(
                    matches!(section.profile, None | Some(FilletProfile::Circular)),
                    "a fillet that is not round"
                );
                let Some(FilletSize::Radius(radius)) = &section.size else {
                    bail!("a fillet without one radius")
                };
                What::Fillet {
                    edges: self.edges(edges)?,
                    radius: self.value(radius, "radius")?,
                }
            }
            FeatureOperation::Chamfer(cut) => {
                let [set] = cut.sets.as_slice() else {
                    bail!("a chamfer of several sizes")
                };
                let other = self.yes(set.flip.as_ref(), "side")? || set.reference.is_some();
                let cut = match set.size.as_ref() {
                    Some(ChamferSize::Distance(d)) => Bevel::Equal(self.value(d, "distance")?),
                    Some(ChamferSize::Distances {
                        first: Some(first),
                        second: Some(second),
                    }) => {
                        let first = self.value(first, "distance")?;
                        let second = self.value(second, "second distance")?;
                        if (first - second).abs() < 1e-9 {
                            Bevel::Equal(first)
                        } else {
                            Bevel::Two(first, second)
                        }
                    }
                    Some(ChamferSize::DistanceAngle {
                        distance: Some(distance),
                        angle: Some(angle),
                    }) => Bevel::Angled(
                        self.value(distance, "distance")?,
                        self.value(angle, "angle")?,
                    ),
                    Some(ChamferSize::Distances { .. } | ChamferSize::DistanceAngle { .. })
                    | None => bail!("the file does not say the chamfer's size"),
                    _ => bail!("a chamfer by its width"),
                };
                let mut edges = self.edges(&set.edges)?;
                if other {
                    edges.iter_mut().for_each(|e| e.first.clear());
                }
                What::Chamfer { edges, cut }
            }
            FeatureOperation::Pattern(p) => self.pattern(p)?,
            FeatureOperation::Hole(h) => self.hole(h)?,
            FeatureOperation::TransformBodies(t) => self.moved(t)?,
            FeatureOperation::Combine(c) => self.combine(c)?,
            FeatureOperation::Split(s) => self.split(s)?,
            FeatureOperation::Shell(s) => self.shell(s)?,
            FeatureOperation::DeleteBodies(d) => {
                anyhow::ensure!(
                    d.retain == Some(Retention::DeleteSelected),
                    "bodies that are kept rather than deleted"
                );
                What::Delete(self.bodies(&d.bodies)?)
            }
            // (A thread that is only said of a face, not cut into it.)
            FeatureOperation::Thread(t) if matches!(&t.spec.modeled, Some(d) if !self.yes(Some(d), "thread")?) => {
                What::Says("a cosmetic thread".to_owned())
            }
            FeatureOperation::Unresolved { .. } => {
                bail!("the file's {} could not be read", said(kind))
            }
            _ => bail!("{} features", said(kind)),
        })
    }

    fn extrude(&self, e: &Extrude) -> anyhow::Result<What> {
        solid(&e.output)?;
        let tapered = e.draft.as_ref().is_some_and(|d| {
            let straight = |a: &Option<Dimension<_>>| match a {
                Some(a) => matches!(self.value(a, "taper"), Ok(v) if v == 0.0),
                None => true,
            };
            !straight(&d.end) || !straight(&d.start)
        });
        anyhow::ensure!(!tapered, "a tapered extrusion");
        anyhow::ensure!(e.fit.is_none(), "an extrusion of an offset profile");
        anyhow::ensure!(
            !self.yes(e.outside.as_ref(), "side")?,
            "a cut of what is outside its profile"
        );
        let (profile, normal) = self.swept(e)?;
        let along = match &e.direction {
            None => 1.0,
            Some(ExtrudeDirection::ProfileNormal { reversed }) => {
                if self.yes(reversed.as_ref(), "direction")? {
                    -1.0
                } else {
                    1.0
                }
            }
            Some(ExtrudeDirection::Along { direction, .. }) => {
                let way = unit(
                    direction
                        .resolved
                        .context("the file does not say its direction")?,
                );
                let (_, normal) = normal.context("a face whose plane is not said")?;
                let cos = dot(way, normal);
                anyhow::ensure!((cos.abs() - 1.0).abs() < 1e-9, "a slanted extrusion");
                cos.signum()
            }
        };
        let start = match &e.origin {
            None | Some(ExtrudeOrigin::ProfilePlane) => 0.0,
            Some(ExtrudeOrigin::Offset(d)) => self.value(d, "offset")?,
            Some(ExtrudeOrigin::Plane(plane)) => {
                let plane = self.plane(plane);
                let plane =
                    plane.context("the file does not say where the plane it starts at is")?;
                along * off(normal, plane)?
            }
            Some(ExtrudeOrigin::Faces { faces, offset }) => {
                let picks = picked(faces).context("the face it starts at could not be read")?;
                let [pick] = picks.as_slice() else {
                    bail!("an extrusion that starts at several faces")
                };
                let face =
                    flat(pick).context("the file does not say where the face it starts at is")?;
                let offset = match offset {
                    None => 0.0,
                    Some(d) => self.value(d, "offset")?,
                };
                along * off(normal, face)? + offset
            }
            Some(_) => bail!("an extrusion that starts at a picked point"),
        };
        let span = e.span.as_ref();
        let span = span.context("the file does not say how far it goes")?;
        if let Span::Between { start: s, end } = span {
            let here = |l: &Limit<_>| matches!(self.length(l), Ok(v) if v == 0.0);
            let end = match (self.end(s)?, self.end(end)?) {
                (None, None) => None,
                (Some(End::Through), Some(End::Through)) => Some(Reach::ThroughBoth),
                (None, Some(end)) if here(s) => Some(Reach::To {
                    start,
                    end,
                    against: along < 0.0,
                }),
                (Some(back), None) if here(end) => Some(Reach::To {
                    start: -start,
                    end: back,
                    against: along > 0.0,
                }),
                _ => bail!("an extrusion both ways, not to the same kind of end"),
            };
            if let Some(reach) = end {
                anyhow::ensure!(
                    start == 0.0 || !matches!(reach, Reach::ThroughBoth),
                    "an extrusion both ways that starts off its sketch"
                );
                return Ok(What::Extrude {
                    profile,
                    reach,
                    op: self.op(&e.output)?,
                });
            }
        }
        let (from, to) = match span {
            Span::Between { start, end } => (-self.length(start)?, self.length(end)?),
            Span::Symmetric {
                amount: Some(amount),
                measure: Some(measure),
                ..
            } => {
                let half = self.value(amount, "length")? / per(*measure);
                (-half, half)
            }
            Span::Symmetric {
                amount: Some(_), ..
            } => bail!("the file does not say whether its length is of one side or of both"),
            Span::Symmetric { .. } => bail!("an extrusion both ways without a length"),
        };
        Ok(What::Extrude {
            profile,
            reach: Reach::Between(along * (start + from), along * (start + to)),
            op: self.op(&e.output)?,
        })
    }

    /// Where an extrusion ends, if a distance does not say it.
    fn end(&self, l: &Limit<cadmpeg_ir::scalar::Length>) -> anyhow::Result<Option<End>> {
        Ok(Some(match l {
            Limit::AtOrigin | Limit::Amount(_) => return Ok(None),
            Limit::ThroughAll => End::Through,
            Limit::Next => End::Next,
            Limit::ToPlane(plane) => {
                let plane = plane.resolved.as_ref();
                let plane = plane.context("the file does not say where the plane it ends at is")?;
                End::Plane {
                    origin: xyz(plane.origin.get()),
                    normal: unit(plane.normal),
                }
            }
            Limit::ToGeometry {
                target,
                offset: None,
                ..
            } => {
                let picks = picked(target).context("the face it ends at could not be read")?;
                let [pick] = picks.as_slice() else {
                    bail!("an extrusion that ends at several faces")
                };
                End::Face(self.face(pick)?)
            }
            Limit::ToGeometry { .. } => bail!("an extrusion that ends off a face"),
            other => bail!("an extrusion that ends {}", ends(other)),
        }))
    }

    /// A picked face.
    fn face(&self, pick: &Picked) -> anyhow::Result<FacePick> {
        let mut out = FacePick::default();
        if let PickTarget::Entity(name) = &pick.target {
            out.name = face_name(name);
        }
        out.flat = flat(pick);
        for e in pick.resolved.iter().flatten() {
            let EntityRef::Face(id) = e else {
                bail!("something picked where a face is meant")
            };
            let id = id.to_string();
            if let Some(edges) = self.states().iter().find_map(|t| round(t, &id)) {
                out.edges = edges;
            }
        }
        anyhow::ensure!(
            out.name.is_some() || !out.edges.is_empty() || out.flat.is_some(),
            "the file does not say where a picked face is"
        );
        Ok(out)
    }

    fn hole(&self, h: &Hole) -> anyhow::Result<What> {
        anyhow::ensure!(h.series.is_empty(), "a hole through several parts");
        anyhow::ensure!(h.direction.is_none(), "a hole with a direction of its own");
        let HoleShape::Bore(bore) = &h.shape else {
            bail!("a hole that is no plain bore")
        };
        if let Some(taper) = &bore.taper {
            anyhow::ensure!(self.value(taper, "taper")? == 0.0, "a tapered hole");
        }
        let HolePositions::Points { points, .. } = &h.positions else {
            bail!("a hole placed by distances")
        };
        let picks = picked(points).context("the file does not say where the holes are")?;
        let [pick] = picks.as_slice() else {
            bail!("a hole at picked points")
        };
        let PickTarget::Sketch(sketch) = &pick.target else {
            bail!("a hole at picked points")
        };
        let face = h.start.as_ref().and_then(|start| {
            let picks = picked(start)?;
            let [pick] = picks.as_slice() else {
                return None;
            };
            self.face(pick).ok()
        });
        let diameter = bore.diameter.as_ref();
        let diameter = diameter.context("the file does not say the hole's diameter")?;
        let diameter = self.value(diameter, "diameter")?;
        let extent = h.extent.as_ref();
        let extent = extent.context("the file does not say how deep the hole is")?;
        let mut end = match self.end(extent)? {
            Some(end) => Deep::To(end),
            None => Deep::By(self.length(extent)?),
        };
        let point = match &bore.bottom {
            None | Some(HoleBottom::Flat) => None,
            Some(HoleBottom::DrillPoint { angle, depth_to }) => {
                let angle = angle.as_ref();
                let angle = angle.context("the file does not say the angle of its point")?;
                let angle = self.value(angle, "angle")?;
                if let (Some(DepthTo::Tip), Deep::By(deep)) = (depth_to, &mut end) {
                    *deep -= diameter / 2.0 / libm::tan(angle / 2.0);
                }
                Some(angle)
            }
            Some(_) => bail!("a hole with such a bottom"),
        };
        let size = "the file does not say the size of its mouth";
        let head = match bore.head.as_ref().context(size)? {
            HoleHead::Plain => Head::Plain,
            HoleHead::Counterbore {
                diameter: Some(diameter),
                depth: Some(depth),
            } => Head::Counterbore(
                self.value(diameter, "head's diameter")?,
                self.value(depth, "head's depth")?,
            ),
            HoleHead::Countersink(Cone {
                diameter: Some(diameter),
                angle: Some(angle),
                ..
            }) => Head::Countersink(
                self.value(diameter, "head's diameter")?,
                self.value(angle, "head's angle")?,
            ),
            HoleHead::Counterbore { .. } | HoleHead::Countersink(_) => bail!(size),
            _ => bail!("a hole with such a mouth"),
        };
        let thread = match &h.thread {
            None => None,
            Some(t) => {
                let name = t.standard.as_ref().and_then(|s| s.size.as_ref());
                let name = name.and_then(|n| self.ir.dimension_value(n).ok()?);
                let depth = match &t.length {
                    Some(ThreadLength::Blind(d)) => Some(self.value(d, "thread's depth")?),
                    _ => None,
                };
                Some(Thread {
                    name: name.map_or_else(String::new, |n| n.as_str().to_owned()),
                    depth,
                })
            }
        };
        Ok(What::Hole {
            sketch: sketch.to_string(),
            face,
            drill: Drill {
                diameter,
                end,
                point,
                head,
                thread,
            },
        })
    }

    fn pattern(&self, p: &Pattern) -> anyhow::Result<What> {
        enum Seeds {
            Features(Vec<String>),
            Bodies(Vec<BodyPick>, bool),
        }
        anyhow::ensure!(
            matches!(&p.instances, PatternInstances::Implicit(own) if own.is_empty()),
            "a pattern with places left out or changed"
        );
        let seeds = match &p.seeds {
            PatternSeeds::Features { features, .. } => {
                let picks = picked(features).context("the file does not say what is repeated")?;
                let picks = picks.iter().map(|p| match &p.target {
                    PickTarget::FeatureResult(f) | PickTarget::Feature(f) => Ok(f.to_string()),
                    _ => bail!("a pattern of something that is no feature"),
                });
                Seeds::Features(picks.collect::<anyhow::Result<_>>()?)
            }
            PatternSeeds::Bodies { bodies, join } => {
                let join = *join == Some(true);
                Seeds::Bodies(self.bodies(bodies)?, join)
            }
            PatternSeeds::Faces(_) => bail!("a pattern of faces"),
        };
        let axis = "the file does not say where its axis is";
        let places = match &p.layout {
            PatternLayout::Mirror(m) => {
                let plane = self.plane(&m.plane);
                let (origin, normal) =
                    plane.context("the file does not say where the mirror plane is")?;
                Places::Mirror { origin, normal }
            }
            PatternLayout::Circular(c) => {
                anyhow::ensure!(c.radial.is_none(), "a circular pattern of several rings");
                anyhow::ensure!(
                    matches!(c.orientation, None | Some(InstanceOrientation::Follow)),
                    "a circular pattern whose copies do not turn"
                );
                let about = c.axis.resolved.as_ref().context(axis)?;
                let (count, apart) = match &c.angular.spacing {
                    Spacing::Fit { count: Some(count) } => {
                        self.once(&c.angular)?;
                        (self.count(count)?, None)
                    }
                    _ => {
                        let (count, apart) = self.run(&c.angular)?;
                        (count, Some(apart))
                    }
                };
                Places::Circle {
                    origin: xyz(about.origin.get()),
                    direction: unit(about.direction),
                    count,
                    apart,
                }
            }
            PatternLayout::Linear(l) => {
                let row = |r: &LinearRun| {
                    let (count, apart) = self.run(&r.run)?;
                    let direction = r.direction.resolved;
                    let direction = direction.context("the file does not say which way it goes")?;
                    anyhow::Ok(Row {
                        direction: unit(direction),
                        count,
                        apart,
                    })
                };
                Places::Rows {
                    first: row(&l.first)?,
                    second: l.second.as_ref().map(row).transpose()?,
                    only_first: self.yes(l.seed_only.as_ref(), "copies")?,
                }
            }
            _ => bail!("a pattern along something else than a line or a circle"),
        };
        Ok(match seeds {
            Seeds::Features(features) => What::Repeat { features, places },
            Seeds::Bodies(bodies, join) => What::RepeatBodies {
                bodies,
                places,
                join,
            },
        })
    }

    /// Whether a run of copies goes one way from what is repeated, all of
    /// them the same.
    fn once<Q>(&self, run: &PatternRun<Q>) -> anyhow::Result<()> {
        anyhow::ensure!(
            matches!(run.sides, None | Some(RunSides::One)),
            "a pattern both ways"
        );
        anyhow::ensure!(run.increments.is_empty(), "a pattern whose copies differ");
        let first = match &run.seed {
            None => 0.0,
            Some(seed) => self.count(seed)? as f64,
        };
        anyhow::ensure!(first == 0.0, "a pattern both ways");
        Ok(())
    }

    /// How many copies a run has, and how far apart they are.
    fn run<Q>(&self, run: &PatternRun<Q>) -> anyhow::Result<(usize, f64)>
    where
        Q: Clone + serde::de::DeserializeOwned + Into<f64>,
    {
        self.once(run)?;
        match &run.spacing {
            Spacing::Pitch {
                count: Some(count),
                pitch: Some(pitch),
            } => Ok((self.count(count)?, self.value(pitch, "spacing")?)),
            Spacing::Span {
                count: Some(count),
                span: Some(span),
            } => {
                let count = self.count(count)?;
                let gaps = count.saturating_sub(1).max(1);
                Ok((count, self.value(span, "length")? / gaps as f64))
            }
            _ => bail!("the file does not say how its copies are spread"),
        }
    }

    fn count(&self, d: &Dimension<u32>) -> anyhow::Result<usize> {
        let value = self.ir.dimension_value(d);
        let value = value.map_err(|e| anyhow::anyhow!("its count: {e}"))?;
        Ok(value.context("the file does not say how many there are")? as usize)
    }

    fn length(&self, l: &Limit<cadmpeg_ir::scalar::Length>) -> anyhow::Result<f64> {
        match l {
            Limit::AtOrigin => Ok(0.0),
            Limit::Amount(d) => self.value(d, "length"),
            other => bail!("an extrusion that ends {}", ends(other)),
        }
    }

    fn angle(&self, l: &Limit<cadmpeg_ir::scalar::Angle>) -> anyhow::Result<f64> {
        match l {
            Limit::AtOrigin => Ok(0.0),
            Limit::Amount(d) => self.value(d, "angle"),
            Limit::ThroughAll => Ok(std::f64::consts::TAU),
            other => bail!("a revolution that ends {}", ends(other)),
        }
    }

    fn op(&self, out: &SolidOutput) -> anyhow::Result<Op> {
        Ok(match &out.boolean {
            Some(Boolean::NewBody) => Op::New,
            // (What is joined to nothing is a body of its own.)
            Some(Boolean::Apply {
                op: BooleanOp::Join,
                ..
            }) if !self.solid => Op::New,
            None if !self.solid => Op::New,
            None => bail!("the file does not say what it does to the bodies there are"),
            Some(Boolean::Apply { op, .. }) => match op {
                BooleanOp::Join => Op::Join,
                BooleanOp::Cut => Op::Cut,
                BooleanOp::Intersect => Op::Intersect,
                _ => bail!("the way it is combined with the bodies there are"),
            },
        })
    }

    /// What an extrusion sweeps, and the plane that is in, if it is
    /// said.
    fn swept(&self, e: &Extrude) -> anyhow::Result<(Swept, Option<(V3, V3)>)> {
        // (The areas of a sketch, and what else there may be, is said of
        // each pick alone.)
        let picks = picked(&e.profile).unwrap_or_default();
        let face = |p: &&Picked| {
            flat(p).is_some()
                || matches!(p.resolved.as_deref(), Some([EntityRef::Face(_), ..]))
                || matches!(&p.target, PickTarget::Entity(name) if face_name(name).is_some())
        };
        if picks.iter().any(face) {
            let [pick] = picks.as_slice() else {
                bail!("an extrusion of several faces")
            };
            let face = self.face(pick)?;
            let flat = face.flat;
            return Ok((Swept::Face(face), flat));
        }
        let areas = self.profile(&e.profile, e.loops.as_ref())?;
        let sketch = self.sketches.get(&areas.sketch);
        let plane = sketch.map(|s| (s.origin, s.normal));
        Ok((Swept::Areas(areas), plane))
    }

    /// Where a plane is that a feature is given: a point of it, and its
    /// normal.
    fn plane(&self, of: &Construction<kinds::Plane>) -> Option<(V3, V3)> {
        if let Some(plane) = &of.resolved {
            return Some((xyz(plane.origin.get()), unit(plane.normal)));
        }
        // One that is there, taken as it is.
        let [input] = of.inputs.as_slice() else {
            return None;
        };
        let coincident = serde_json::to_value(input).ok()?;
        if coincident.pointer("/role/relation/kind")?.as_str()? != "coincident" {
            return None;
        }
        let Some(InputReference::Picks(selection)) = &input.reference else {
            return None;
        };
        let picks = picked(selection)?;
        let [pick] = picks.as_slice() else {
            return None;
        };
        match &pick.target {
            PickTarget::Principal {
                entity,
                container: None,
            } => {
                let normal = match entity {
                    PrincipalEntity::XyPlane => [0.0, 0.0, 1.0],
                    PrincipalEntity::XzPlane => [0.0, 1.0, 0.0],
                    PrincipalEntity::YzPlane => [1.0, 0.0, 0.0],
                    _ => return None,
                };
                Some(([0.0; 3], normal))
            }
            PickTarget::Datum {
                feature,
                part: None,
            } => {
                let mut all = self.ir.design.features.iter();
                let f = all.find(|f| f.id == *feature)?;
                let FeatureOperation::Datum(d) = &f.definition.operation else {
                    return None;
                };
                match &d.element {
                    DatumElement::Plane(plane) => self.plane(plane),
                    _ => None,
                }
            }
            _ => flat(pick),
        }
    }

    fn moved(&self, t: &TransformBodies) -> anyhow::Result<What> {
        let copy = match &t.mode {
            Some(TransformMode::Move) => false,
            Some(TransformMode::Copy {
                count,
                divisions: None,
            }) => {
                let count = count.as_ref().map_or(Ok(1), |c| self.count(c))?;
                anyhow::ensure!(count == 1, "bodies copied more than once");
                true
            }
            _ => bail!("the file does not say whether bodies are moved or copied"),
        };
        let to = t.transformation.resolved;
        let to = to.context("the file does not say where bodies are moved to")?;
        anyhow::ensure!(to.is_proper_rigid(), "bodies grown or mirrored");
        let (turn, by) = turned(to.affine_rows());
        Ok(What::Move {
            bodies: self.bodies(&t.bodies)?,
            turn,
            by,
            copy,
        })
    }

    fn combine(&self, c: &Combine) -> anyhow::Result<What> {
        anyhow::ensure!(
            c.tools_after != Some(ToolDisposition::Kept),
            "bodies combined whose tools stay"
        );
        let target = c.target.as_ref();
        let target = target.context("the file does not say which body is changed")?;
        let mut target = self.bodies(target)?;
        anyhow::ensure!(target.len() == 1, "several bodies combined with others");
        let op = c.op.as_ref();
        Ok(What::Combine {
            target: target.remove(0),
            tools: self.bodies(&c.tools)?,
            op: match op.context("the file does not say how the bodies are combined")? {
                BooleanOp::Join => Op::Join,
                BooleanOp::Cut => Op::Cut,
                BooleanOp::Intersect => Op::Intersect,
                _ => bail!("the way the bodies are combined"),
            },
        })
    }

    fn split(&self, s: &Split) -> anyhow::Result<What> {
        let SplitMode::ByTools {
            targets: Some(targets),
            tools,
            kept,
            ..
        } = &s.mode
        else {
            bail!("a split of what is not said")
        };
        let form = kept.as_ref().and_then(|k| serde_json::to_value(k).ok());
        let form = form.as_ref().and_then(|v| v.pointer("/value/form"));
        anyhow::ensure!(
            matches!(kept, Some(Kept::All { .. })) && form.is_some_and(|f| f == "bodies"),
            "a split that does not keep all the bodies it makes"
        );
        let plane = match tools {
            SplitTool::Plane(plane) => self.plane(plane),
            SplitTool::Geometry { tools, .. } => match picked(tools).as_deref() {
                Some([pick]) => flat(pick),
                _ => None,
            },
            SplitTool::Silhouette(_) => bail!("a split along an outline"),
        };
        let (origin, normal) = plane.context("a split by something else than a plane")?;
        Ok(What::Split {
            bodies: self.bodies(targets)?,
            origin,
            normal,
        })
    }

    fn shell(&self, s: &ShellFeature) -> anyhow::Result<What> {
        anyhow::ensure!(s.faces.is_empty(), "a shell of several thicknesses");
        let Some(Thickness::OneSide {
            value: Some(value),
            side: Some(WallSide::Inside),
        }) = &s.thickness
        else {
            bail!("a shell whose wall is not all inside")
        };
        let removed = picked(&s.removed).context("the file does not say where it is open")?;
        anyhow::ensure!(!removed.is_empty(), "a shell that is open nowhere");
        let open = removed.iter().map(|p| self.face(p));
        Ok(What::Shell {
            open: open.collect::<anyhow::Result<_>>()?,
            thickness: self.value(value, "thickness")?,
        })
    }

    /// The picked bodies.
    fn bodies<O: MemberOrder>(&self, of: &Selection<O>) -> anyhow::Result<Vec<BodyPick>> {
        let picks = picked(of).context("the file does not say which bodies")?;
        anyhow::ensure!(!picks.is_empty(), "it names no bodies");
        let states = self.states();
        let picks = picks.iter().map(|p| {
            // (One that has become several by the end is said by all of
            // them: what each was then is not known.)
            let edges = match p.resolved.as_deref() {
                Some([EntityRef::Body(id)]) => {
                    let id = id.to_string();
                    states.iter().find_map(|t| edges_of_body(t, &id))
                }
                _ => None,
            };
            BodyPick {
                edges: edges.unwrap_or_default(),
            }
        });
        Ok(picks.collect())
    }

    /// The areas of its sketch a feature takes.
    fn profile(&self, of: &ProfileRef, loops: Option<&LoopNesting>) -> anyhow::Result<Areas> {
        anyhow::ensure!(
            matches!(loops, None | Some(LoopNesting::Alternate)),
            "a profile whose loops do not take turns as areas and holes"
        );
        let picks = picked(of).context("the file's profile could not be read")?;
        let mut sketches = BTreeSet::new();
        for &p in &picks {
            sketches.insert(match &p.target {
                PickTarget::Sketch(s)
                | PickTarget::SketchRegion { sketch: s, .. }
                | PickTarget::SketchLoopRegion { sketch: s, .. } => s.clone(),
                PickTarget::SketchEntity(e) => {
                    let mut all = self.ir.design.sketch_entities.iter();
                    let e = all.find(|x| x.id == *e);
                    e.context("a profile of a curve that is not there")?
                        .sketch
                        .clone()
                }
                PickTarget::FeatureResult(f) | PickTarget::Feature(f) => {
                    let mut all = self.ir.design.sketches.iter();
                    let s = all.find(|s| s.owner == *f);
                    s.context("a profile that is no sketch")?.id.clone()
                }
                _ => bail!("a profile that is no sketch"),
            });
        }
        let mut sketches = sketches.into_iter();
        let (Some(sketch), None) = (sketches.next(), sketches.next()) else {
            bail!("a profile of several sketches")
        };
        let whole = |picks: Vec<Area>| Areas {
            sketch: sketch.to_string(),
            picks,
        };
        // (All of a sketch, areas inside others being holes, is what
        // Workpiece takes when no area is said.)
        if picks.iter().any(|p| {
            matches!(
                p.target,
                PickTarget::Sketch(_) | PickTarget::FeatureResult(_) | PickTarget::Feature(_)
            )
        }) {
            return Ok(whole(Vec::new()));
        }
        // Areas said by their boundary are taken as they are said.
        let said: Option<Vec<Area>> = picks
            .iter()
            .map(|p| match &p.target {
                PickTarget::SketchRegion { region, .. } => {
                    let ring = region.outer.iter();
                    let ring =
                        ring.map(|u| (u.entity.to_string(), u.fragment.as_ref(), u.reversed));
                    let holes = region.holes.iter().map(|hole| {
                        let whole = hole.iter().all(|u| u.fragment.is_none());
                        whole.then(|| hole.iter().map(|u| u.entity.to_string()).collect())
                    });
                    Some(area(ring, holes.collect::<Option<_>>().unwrap_or_default()))
                }
                _ => None,
            })
            .collect();
        if let Some(said) = said {
            return Ok(whole(said));
        }
        let found = (|| {
            let entities = self.ir.design.sketch_entities.as_slice();
            let arranged = self.areas.get(entities, &sketch)?;
            let mut own = self.ir.design.sketches.iter();
            let own = own
                .find(|s| s.id == sketch)
                .ok_or("its sketch is not there")?;
            let taken = arranged.taken_in(of, own)?;
            let faces = arranged.faces()?.faces();
            let taken: BTreeSet<usize> = taken.into_iter().flatten().collect();
            let areas = taken.into_iter().map(|k| {
                area(
                    faces[k]
                        .outer
                        .iter()
                        .map(|u| (u.entity.to_string(), u.fragment.as_ref(), Some(u.reversed))),
                    faces[k]
                        .holes
                        .iter()
                        .map(|hole| hole.iter().map(|u| u.entity.to_string()).collect())
                        .collect(),
                )
            });
            Ok::<Vec<Area>, &'static str>(areas.collect())
        })();
        match found {
            Ok(areas) if !areas.is_empty() => Ok(whole(areas)),
            Ok(_) => bail!("a profile without an area"),
            // Curves that go round one area, whatever they are.
            Err(why) => {
                let curves: Option<Vec<String>> = picks
                    .iter()
                    .map(|p| match &p.target {
                        PickTarget::SketchEntity(e) => Some(e.to_string()),
                        _ => None,
                    })
                    .collect();
                let curves = curves.with_context(|| format!("its areas: {why}"))?;
                Ok(whole(vec![Area::Around(curves, Vec::new())]))
            }
        }
    }

    /// Where the picked edges are, just before the feature that picks
    /// them.
    fn edges<O: MemberOrder>(&self, of: &Selection<O>) -> anyhow::Result<Vec<EdgePick>> {
        let picks = picked(of).context("the file's picked edges could not be read")?;
        anyhow::ensure!(!picks.is_empty(), "it names no edges");
        let mut states = None;
        let mut out = Vec::new();
        for p in picks {
            if matches!(
                p.resolution,
                Some(cadmpeg_ir::design::selection::PickResolution::Alias)
            ) {
                continue;
            }
            let (beside, ends) = match &p.target {
                PickTarget::Entity(TopoName::Bounded { faces, ends, .. }) => (
                    faces.iter().filter_map(face_name).collect::<Vec<_>>(),
                    ends.iter().filter_map(face_name).collect::<Vec<_>>(),
                ),
                _ => (Vec::new(), Vec::new()),
            };
            let named = |at: Option<EdgeAt>| {
                anyhow::ensure!(
                    at.is_some() || beside.len() == 2,
                    "the file does not say where a picked edge is"
                );
                Ok(EdgePick {
                    at,
                    beside: beside.clone(),
                    ends: ends.clone(),
                    first: Vec::new(),
                })
            };
            for e in p.resolved.iter().flatten() {
                let EntityRef::Edge(id) = e else {
                    bail!("a picked face or corner where an edge is meant")
                };
                let states = states.get_or_insert_with(|| self.states());
                let id = id.to_string();
                let mut pick = named(states.iter().find_map(|t| edge(t, &id)))?;
                pick.first = states
                    .iter()
                    .find_map(|t| first(t, &id))
                    .unwrap_or_default();
                out.push(pick);
            }
            if p.resolved.is_none() {
                let w = p.witness.as_ref();
                let at = w.and_then(|w| {
                    let [start, end] = w.endpoints?;
                    Some(EdgeAt {
                        start: xyz(start.get()),
                        end: xyz(end.get()),
                        between: xyz(w.point?.get()),
                    })
                });
                out.push(named(at)?);
            }
        }
        Ok(out)
    }

    /// The part as the features so far left it, as far as the file has
    /// kept it: the last first.
    fn states(&self) -> Vec<Topology> {
        let mut resolver = self.ir.evaluation_resolver();
        let limits = ResourceLimits::desktop();
        let kept = |m: &Member| -> Option<&Evaluation> {
            let mut all = self.ir.design.evaluations.iter();
            all.find(|e| matches!(&e.of, Evaluated::State(Position::After(at)) if at == m))
        };
        let last = self.before.iter().rev().filter_map(kept).take(1);
        last.filter_map(|e| Some(resolver.resolve(&e.id, &limits).ok()?.into_records()))
            .collect()
    }

    fn sketch(&self, s: &cadmpeg_ir::design::ops::sketch::Sketch) -> Option<Sketch> {
        let SketchPlane::Placed(plane) = &s.plane else {
            return None;
        };
        let frame = resolved(plane)?;
        let design = &self.ir.design;
        let mut entities = Vec::new();
        let mut constraints = Vec::new();
        for e in design.sketch_entities.iter().filter(|e| e.sketch == s.id) {
            entities.push(entity(e));
            for r in &e.roles {
                if matches!(r.role, DefiningRole::Center) {
                    let one = vec![
                        Locus::Whole(e.id.to_string()),
                        Locus::Centre(r.of.to_string()),
                    ];
                    constraints.push(Constraint {
                        says: Ok(Says::Coincident(one)),
                        driving: true,
                        value: None,
                    });
                }
            }
        }
        // The points a curve starts and ends at say so themselves.
        for e in design.sketch_entities.iter().filter(|e| e.sketch == s.id) {
            for r in &e.roles {
                if matches!(r.role, DefiningRole::Start | DefiningRole::End)
                    && let Some(curve) = entities.iter_mut().find(|c| c.id == r.of.to_string())
                {
                    curve.ends.push(e.id.to_string());
                }
            }
        }
        let own = design
            .sketch_constraints
            .iter()
            .filter(|c| c.sketch == s.id);
        for c in own {
            let on = c.active.as_ref();
            if on.is_none_or(|on| self.ir.dimension_value(on).ok() != Some(Some(false))) {
                self.constraint(c, &mut constraints);
            }
        }
        Some(Sketch {
            origin: xyz(frame.origin.get()),
            x: unit(frame.x_axis),
            normal: unit(frame.z_axis),
            entities,
            drilled: false,
            constraints,
        })
    }

    /// Whether a dimension holds its value, and the value.
    fn measured<T>(&self, d: &Dimension<T>) -> (bool, Option<f64>)
    where
        T: Clone + serde::de::DeserializeOwned + Into<f64>,
    {
        let driving = match d {
            Dimension::Literal(_) => true,
            Dimension::Parameter(p) | Dimension::Negated(p) => {
                let mut all = self.ir.design.parameters.iter();
                all.find(|x| x.id == *p)
                    .is_none_or(|p| !matches!(p.definition, ParameterDefinition::Driven))
            }
        };
        (driving, self.value(d, "value").ok())
    }

    fn constraint(&self, c: &SketchConstraint<Planar>, out: &mut Vec<Constraint>) {
        type R = SketchRelation<Planar>;
        let name = |o: &Operand<Planar>| match o {
            Operand::Entity(e) => Ok(e.to_string()),
            Operand::Frame(_) => Err("of the sketch's own axes".to_owned()),
            Operand::Model(_) => Err("of something outside the sketch".to_owned()),
        };
        let place = |o: &Operand<Planar>| match o {
            Operand::Frame(PrincipalEntity::Origin) => Ok(Locus::Origin),
            o => name(o).map(Locus::Whole),
        };
        let pair = |make: fn(String, String) -> Says, a, b| Ok(make(name(a)?, name(b)?));
        let mut says = |says: Result<Says, String>| {
            out.push(Constraint {
                says,
                driving: true,
                value: None,
            });
        };
        let (what, (driving, value)) = match &c.relation {
            R::Coincident { a, b } => {
                let both = (|| Ok(Says::Coincident(vec![place(a)?, place(b)?])))();
                return says(both);
            }
            R::Concentric { a, b } => return says(pair(Says::Concentric, a, b)),
            R::Collinear { a, b } => return says(pair(Says::Collinear, a, b)),
            R::Parallel { a, b } => return says(pair(Says::Parallel, a, b)),
            R::Perpendicular { a, b } => return says(pair(Says::Perpendicular, a, b)),
            R::Tangent { a, b, .. } => return says(pair(Says::Tangent, a, b)),
            R::Horizontal { a, b: None } => return says(name(a).map(Says::Horizontal)),
            R::Vertical { a, b: None } => return says(name(a).map(Says::Vertical)),
            R::Midpoint { point, of } => {
                let point = Locus::Whole(point.to_string());
                return says(name(of).map(|of| Says::Midpoint(point, of)));
            }
            R::Equal { members } => {
                for two in members.windows(2) {
                    says(pair(Says::Equal, &two[0], &two[1]));
                }
                return;
            }
            R::Fixed { of } => return says(place(of).map(Says::Fixed)),
            R::Distance {
                a,
                b,
                along,
                doubled,
                value,
            } => {
                let make = match along {
                    _ if *doubled == Some(true) => Err("a distance doubled".to_owned()),
                    None | Some(DistanceAxis::Aligned) => Ok(Says::Distance as fn(_, _) -> _),
                    Some(DistanceAxis::Horizontal) => Ok(Says::Across as fn(_, _) -> _),
                    Some(DistanceAxis::Vertical) => Ok(Says::Up as fn(_, _) -> _),
                    Some(DistanceAxis::Along(_)) => Err("a distance along a line".to_owned()),
                };
                let what = make.and_then(|make| Ok(make(place(a)?, place(b)?)));
                (what, self.measured(value))
            }
            R::Length { of, value } => {
                let what = match of.as_slice() {
                    [line] => {
                        let line = line.to_string();
                        Ok(Says::Distance(Locus::Start(line.clone()), Locus::End(line)))
                    }
                    _ => Err("a length of several curves".to_owned()),
                };
                (what, self.measured(value))
            }
            R::Radial { of, measure, value } => {
                let what = match measure {
                    RadialMeasure::Radius => Ok(Says::Radius(of.to_string())),
                    RadialMeasure::Diameter => Ok(Says::Diameter(of.to_string())),
                    _ => Err("a radius of an ellipse".to_owned()),
                };
                (what, self.measured(value))
            }
            R::Angle { between, value, .. } => {
                let what = match between {
                    AngleOperands::Between([a, b]) => pair(Says::Angle, a, b),
                    _ => Err("an angle that is not between two lines".to_owned()),
                };
                let (driving, value) = self.measured(value);
                (what, (driving, value.map(f64::to_degrees)))
            }
            other => {
                let v = serde_json::to_value(other).unwrap_or_default();
                let kind = v.get("kind").and_then(|k| k.as_str());
                return says(Err(said(kind.unwrap_or("constraint"))));
            }
        };
        out.push(Constraint {
            says: what,
            driving,
            value,
        });
    }
}

fn solid(out: &SolidOutput) -> anyhow::Result<()> {
    match out.body {
        None | Some(BodyForm::Solid) => Ok(()),
        Some(BodyForm::Thin(_)) => bail!("a thin wall along a profile"),
        Some(BodyForm::Sheet) => bail!("surfaces"),
    }
}

/// What a length said of a symmetric span is divided by for one side.
fn per(measure: SymmetricMeasure) -> f64 {
    match measure {
        SymmetricMeasure::PerSide => 1.0,
        SymmetricMeasure::Total => 2.0,
    }
}

fn ends<Q>(limit: &Limit<Q>) -> &'static str {
    match limit {
        Limit::AtOrigin | Limit::Amount(_) => "at a distance",
        Limit::ThroughAll => "through all",
        Limit::Next => "at the next face",
        Limit::Last => "at the last face",
        Limit::ToGeometry { .. } | Limit::ToPlane(_) | Limit::ToPoint(_) => "at something picked",
        Limit::Native(_) | Limit::Unread => "in a way that could not be read",
    }
}

fn shape_name(shape: &PrimitiveShape) -> String {
    let v = serde_json::to_value(shape).unwrap_or_default();
    said(
        v.get("kind")
            .and_then(|k| k.as_str())
            .unwrap_or("primitive"),
    )
}

fn resolved(c: &Construction<kinds::Frame>) -> Option<FrameValue> {
    c.resolved.clone()
}

/// What a selection picks, if that was read: of a rule, what the file
/// says it came to, or else what it names one by one.
fn picked<O: MemberOrder>(of: &Selection<O>) -> Option<Vec<&Picked>> {
    match &of.picks {
        Picks::Unread => None,
        Picks::Named(all) => Some(all.as_slice().iter().collect()),
        Picks::Rule {
            resolved: Some(all),
            ..
        } => Some(all.as_slice().iter().collect()),
        // (Where it runs on along what is smooth with those, the round of
        // one edge does too; if it does not, the finished shape is not
        // the file's, and the part is opened as a fixed shape.)
        Picks::Rule {
            terms, excluded, ..
        } => {
            let named = excluded.is_empty()
                && terms
                    .iter()
                    .all(|t| matches!(t.rule, SelectionRule::Explicit));
            let seeds = terms.iter().flat_map(|t| t.seeds.as_slice());
            named.then(|| seeds.collect())
        }
    }
}

/// A face, by what made it, as far as the source's name for it says.
fn face_name(name: &TopoName) -> Option<FaceName> {
    let (feature, part) = match name {
        TopoName::Generated {
            kind: NameKind::Face,
            feature,
            role,
            generator,
            ..
        } => {
            let part = match (role, generator) {
                (Some(GenerationRole::Start), _) => FacePart::Start,
                (Some(GenerationRole::End), _) => FacePart::End,
                (Some(GenerationRole::Side), Some(Generator::SketchEntity(e))) => {
                    FacePart::Side(Some(e.to_string()))
                }
                (Some(GenerationRole::Side), _) => FacePart::Side(None),
                _ => FacePart::Any,
            };
            (feature, part)
        }
        TopoName::Blend { feature, .. } => (feature, FacePart::Any),
        _ => return None,
    };
    Some(FaceName {
        feature: feature.to_string(),
        part,
    })
}

/// The edges round the face that runs along edge `id` the way the edge
/// itself does: the one a size of one side is of, where nothing else is
/// said.
fn first(state: &Topology, id: &str) -> Option<Vec<EdgeAt>> {
    let mut uses = state.coedges.iter();
    let along = uses.find(|c| c.edge.to_string() == id && c.sense == Sense::Forward)?;
    let of = state.loops.iter().find(|l| l.id == along.owner_loop)?;
    round(state, &of.face.to_string())
}

/// Where the edges of body `id` are.
fn edges_of_body(state: &Topology, id: &str) -> Option<Vec<EdgeAt>> {
    let regions: BTreeSet<_> = {
        let own = state.regions.iter().filter(|r| r.body.to_string() == id);
        own.map(|r| &r.id).collect()
    };
    let shells: BTreeSet<_> = {
        let own = state.shells.iter().filter(|s| regions.contains(&s.region));
        own.map(|s| &s.id).collect()
    };
    let faces = state.faces.iter().filter(|f| shells.contains(&f.shell));
    let edges: Vec<EdgeAt> = faces
        .filter_map(|f| round(state, &f.id.to_string()))
        .flatten()
        .collect();
    Some(edges).filter(|e| !e.is_empty())
}

/// The plane a picked face was seen in: a point of it, and its normal.
fn flat(pick: &Picked) -> Option<(V3, V3)> {
    let seen = pick.witness.as_ref()?.surface.as_ref()?;
    let v = serde_json::to_value(seen).ok()?;
    if v.get("kind")?.as_str()? != "plane" {
        return None;
    }
    let three = |of: &str| -> Option<V3> {
        let of = v.get(of)?;
        let at = |k: &str| of.get(k)?.as_f64();
        Some([at("x")?, at("y")?, at("z")?])
    };
    Some((three("origin")?, three("normal")?))
}

/// A motion as a turn about an axis (a point of it, its direction, how
/// far), and a shift after that, along the axis.
fn turned(rows: [[f64; 4]; 3]) -> (Option<(V3, V3, f64)>, V3) {
    let by = [rows[0][3], rows[1][3], rows[2][3]];
    let r = |i: usize, j: usize| rows[i][j];
    // Twice the sine of the angle, along the axis.
    let sine = [r(2, 1) - r(1, 2), r(0, 2) - r(2, 0), r(1, 0) - r(0, 1)];
    let (long, cos) = (
        dot(sine, sine).sqrt(),
        (r(0, 0) + r(1, 1) + r(2, 2) - 1.0) / 2.0,
    );
    let angle = libm::atan2(long / 2.0, cos);
    if angle < 1e-9 {
        return (None, by);
    }
    let axis = if long > 1e-6 {
        sine.map(|v| v / long)
    } else {
        // Half a turn: the matrix is twice the axis by itself, less one.
        let k = (0..3).fold(0, |k, i| if r(i, i) > r(k, k) { i } else { k });
        let column = [0, 1, 2].map(|i| r(i, k) + if i == k { 1.0 } else { 0.0 });
        let long = dot(column, column).sqrt();
        column.map(|v| v / long)
    };
    let along = dot(by, axis);
    let across = [0, 1, 2].map(|k| by[k] - along * axis[k]);
    // What is square to the axis is where it stands.
    let cross = [
        axis[1] * across[2] - axis[2] * across[1],
        axis[2] * across[0] - axis[0] * across[2],
        axis[0] * across[1] - axis[1] * across[0],
    ];
    let cot = 1.0 / libm::tan(angle / 2.0);
    let origin = [0, 1, 2].map(|k| (across[k] + cot * cross[k]) / 2.0);
    (Some((origin, axis, angle)), axis.map(|a| a * along))
}

fn dot(a: V3, b: V3) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// How far the plane `to` is from the plane `from` along the normal of
/// that.
fn off(from: Option<(V3, V3)>, to: (V3, V3)) -> anyhow::Result<f64> {
    let (origin, normal) = from.context("a face whose plane is not said")?;
    anyhow::ensure!(
        (dot(normal, to.1).abs() - 1.0).abs() < 1e-9,
        "an extrusion that starts at a face that is not along its sketch"
    );
    Ok(dot(normal, to.0) - dot(normal, origin))
}

/// Where the edges round face `id` are.
fn round(state: &Topology, id: &str) -> Option<Vec<EdgeAt>> {
    let loops: BTreeSet<String> = state
        .loops
        .iter()
        .filter(|l| l.face.to_string() == id)
        .map(|l| l.id.to_string())
        .collect();
    let uses = state.coedges.iter();
    let uses = uses.filter(|c| loops.contains(&c.owner_loop.to_string()));
    let ids: BTreeSet<String> = uses.map(|c| c.edge.to_string()).collect();
    let edges: Option<Vec<EdgeAt>> = ids.iter().map(|e| edge(state, e)).collect();
    edges.filter(|e| !e.is_empty())
}

/// The area inside a ring of curves, or of pieces of them.
fn area<'a>(
    ring: impl Iterator<Item = (String, Option<&'a Fragment>, Option<bool>)> + Clone,
    holes: Vec<Vec<String>>,
) -> Area {
    if ring.clone().all(|(_, piece, _)| piece.is_none()) {
        return Area::Around(ring.map(|(curve, ..)| curve).collect(), holes);
    }
    let pieces = ring.map(|(curve, piece, reversed)| Stretch {
        curve,
        piece: piece.map_or((0, 1), |p| (p.index as usize, p.count as usize)),
        left: reversed != Some(true),
    });
    Area::Beside(pieces.collect())
}

fn xyz(p: cadmpeg_ir::math::Point3) -> V3 {
    [p.x, p.y, p.z]
}

fn unit(v: cadmpeg_ir::units::UnitVector3) -> V3 {
    let v = cadmpeg_ir::math::Vector3::from(v);
    [v.x, v.y, v.z]
}

fn uv(p: cadmpeg_ir::units::FinitePoint2) -> V2 {
    let p = p.get();
    [p.u, p.v]
}

fn entity(e: &SketchEntity<Planar>) -> Entity {
    let curve = match &e.definition {
        EntityDefinition::Free(curve) => Some(curve),
        EntityDefinition::Defined { solved, .. } => solved.as_ref(),
    };
    let shape = match curve {
        // (A text is known for what it is.)
        None => match &e.definition {
            EntityDefinition::Defined { form, .. } => match serde_json::to_value(form) {
                Ok(v) if v.to_string().contains("text") => Shape::Other("text".to_owned()),
                _ => Shape::Unread,
            },
            EntityDefinition::Free(_) => Shape::Unread,
        },
        Some(PlanarCurve::Point(p)) => Shape::Point(uv(*p)),
        Some(PlanarCurve::Line { start, end }) => Shape::Line(uv(*start), uv(*end)),
        Some(PlanarCurve::Circle { center, radius }) => Shape::Circle(uv(*center), radius.get()),
        Some(PlanarCurve::Arc {
            center,
            radius,
            start,
            end,
        }) => Shape::Arc(uv(*center), radius.get(), start.get(), end.get()),
        Some(PlanarCurve::Nurbs(c)) => match serde_json::to_value(c) {
            Ok(v) if v.get("periodic").and_then(|p| p.as_bool()) != Some(true) => Shape::Spline {
                degree: c.degree() as usize,
                poles: c
                    .pole_rows()
                    .raw_points()
                    .iter()
                    .map(|p| [p.u, p.v])
                    .collect(),
                knots: c.knots().as_slice().to_vec(),
                weights: c.pole_rows().weights().unwrap_or_default(),
            },
            _ => Shape::Other("closed spline".to_owned()),
        },
        Some(PlanarCurve::InfiniteLine { .. }) => Shape::Other("line without ends".to_owned()),
        Some(PlanarCurve::Ellipse { .. }) => Shape::Other("ellipse".to_owned()),
        Some(PlanarCurve::Parabola { .. }) => Shape::Other("parabola".to_owned()),
        Some(PlanarCurve::Hyperbola { .. }) => Shape::Other("hyperbola".to_owned()),
        Some(PlanarCurve::Spatial(_)) => Shape::Other("curve in space".to_owned()),
    };
    Entity {
        id: e.id.to_string(),
        construction: e.construction == Some(true),
        alone: matches!(shape, Shape::Point(_)) && e.roles.is_empty(),
        shape,
        ends: Vec::new(),
    }
}

/// Where the edge `id` of `state` is.
fn edge(state: &Topology, id: &str) -> Option<EdgeAt> {
    let e = state.edges.iter().find(|e| e.id.to_string() == id)?;
    let curve = e.carrier.curve()?;
    let curve = state.curves.iter().find(|c| c.id == *curve)?;
    let geometry = match &curve.geometry {
        CurveGeometry::Solved(g) => g,
        CurveGeometry::Procedural { cache, .. } => cache.as_ref()?,
    };
    let corner = |v: &cadmpeg_ir::ids::VertexId| {
        let v = state.vertices.iter().find(|x| x.id == *v)?;
        let p = state.points.iter().find(|x| x.id == v.point)?;
        Some(xyz(p.position().get()))
    };
    let ends = e.ends.as_ref();
    let ends = ends.and_then(|ends| Some((corner(&ends.start)?, corner(&ends.end)?)));
    let range = e.carrier.param_range().map(|r| r.get());
    let (from, to) = match (range, geometry, ends) {
        (Some([a, b]), ..) => (a, b),
        (None, SolvedCurveGeometry::Line(_), Some((a, b))) => {
            let between = [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0);
            return Some(EdgeAt {
                start: a,
                end: b,
                between,
            });
        }
        (None, SolvedCurveGeometry::Circle(_) | SolvedCurveGeometry::Ellipse(_), None) => {
            (0.0, std::f64::consts::TAU)
        }
        _ => return None,
    };
    let at = |t: f64| {
        let standard = cadmpeg_ir::eval::admission::EvaluationAdmission::Standard;
        let p = cadmpeg_ir::eval::decode::curve_point(standard, &curve.geometry, t);
        Some(xyz(p.ok()?.get()))
    };
    let (start, end) = match ends {
        Some(ends) => ends,
        None => (at(from)?, at(to)?),
    };
    Some(EdgeAt {
        start,
        end,
        between: at((from + to) / 2.0)?,
    })
}

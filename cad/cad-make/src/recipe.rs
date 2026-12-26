//! From a recipe to a part: its steps said compactly — sketches by
//! named points and curves, every other step by its kind and the
//! arguments that are not as by default — made into the part's program.

use std::collections::BTreeMap;
use workpiece_ops_sketch::SketchArgs;

use crate::{engine, report::workspace_of};
use anyhow::{Context, bail, ensure};
use serde_json::{Value, json};
use workpiece_core::math::{Axis, Point2, Point3};
use workpiece_core::{Reference, World};
use workpiece_ops_sketch::{Kind, Shape, Sketch, SketchAxis};
use workpiece_part::features::stands_for;
use workpiece_part::{AnyOperation, Part, registry};

/// Every kind of step a tool makes, as the tool makes it: what its
/// arguments are when nothing else is said.
pub(crate) fn defaults() -> BTreeMap<String, Value> {
    let world = World::new();
    let mut all = BTreeMap::new();
    for tool in registry().tools() {
        let context = workpiece_core::registry::ToolContext {
            fresh_id: &|name| name.to_owned(),
            world: &world,
            unit: workpiece_core::Unit::default(),
            selection: &[],
            shared: &std::collections::BTreeMap::new(),
        };
        let made: AnyOperation = (tool.make)(&context);
        if let Ok(Value::Object(map)) = serde_json::to_value(&made) {
            for (kind, value) in map {
                all.entry(kind).or_insert(value);
            }
        }
    }
    all
}

/// `over` laid over `under`: objects field by field, anything else
/// whole.
fn overlaid(under: &mut Value, over: &Value) {
    match (under, over) {
        (Value::Object(under), Value::Object(over)) => {
            for (key, value) in over {
                overlaid(under.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (under, over) => *under = over.clone(),
    }
}

/// Fails if a step's `given` arguments name one its kind does not have:
/// an argument that is silently dropped makes a part other than the one
/// meant. The arguments a kind has are those it is by default and those
/// it says when made (a few are left out of its saying while they are
/// empty, so an empty value is let by). Only the arguments themselves
/// are checked, not what lies inside them (an enum's variants, a map).
fn refuse_unknown(
    n: usize,
    kind: &str,
    id: &str,
    given: &serde_json::Map<String, Value>,
    default: &Value,
    made: &AnyOperation,
) -> anyhow::Result<()> {
    let mut valid: std::collections::BTreeSet<String> = default
        .as_object()
        .map(|d| d.keys().cloned().collect())
        .unwrap_or_default();
    if let Ok(Value::Object(said)) = serde_json::to_value(made)
        && let Some(Value::Object(args)) = said.values().next().map(|v| &v["args"])
    {
        valid.extend(args.keys().cloned());
    }
    let empty = |v: &Value| match v {
        Value::Null | Value::Bool(false) => true,
        Value::Array(a) => a.is_empty(),
        Value::String(t) => t.is_empty(),
        _ => false,
    };
    for (key, value) in given {
        ensure!(
            valid.contains(key) || empty(value),
            "step {n} ({kind} {id}): {kind} has no argument {key:?}; its arguments are: {}",
            valid.iter().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    Ok(())
}

/// The names a recipe gave the points and curves of each sketch, by
/// their ids in it.
pub(crate) type Names = BTreeMap<String, Named>;

/// The names of a sketch's points and of its curves, by their ids.
pub(crate) type Named = (
    BTreeMap<u32, String>,
    BTreeMap<u32, String>,
    BTreeMap<u32, String>,
    BTreeMap<String, Value>,
);

/// Where builds are kept on disk for the part at `path`: in the user's
/// cache that every project shares, as the app keeps them (see
/// [`workpiece_part::shared_cache`]: `WORKPIECE_CACHE` says another
/// folder, or `off` for none); where the system names no such folder,
/// in `.workpiece/cache` beside the part.
pub(crate) fn disk_cache(path: &str) -> Option<std::path::PathBuf> {
    if std::env::var("WORKPIECE_CACHE").is_ok_and(|v| v == "off") {
        return None;
    }
    workpiece_part::shared_cache().or_else(|| {
        let folder = std::path::Path::new(path)
            .parent()
            .unwrap_or(std::path::Path::new("."));
        Some(folder.join(".workpiece").join("cache"))
    })
}

/// The part a recipe says, with its sketches solved; `path` is where
/// it is to be written: the folder it is in is what every build on the
/// way is made in (the parts it places, its materials).
pub(crate) fn made(recipe: &Value, path: &str) -> anyhow::Result<(Part, Names)> {
    made_after(None, recipe, path)
}

/// The kinds of steps there are, each with its arguments as by default
/// (what `workpiece kinds` prints).
pub fn kinds() -> BTreeMap<String, Value> {
    defaults()
}

/// `part` with steps added at its end, said as a recipe says them
/// (`steps`: a list of `{"sketch": {...}}` and `{"op": kind, "id": name,
/// "args": {...}}`). `path`: the part's file, for what its steps refer
/// to beside it. What an agent adds to the part that is open.
pub fn extended(part: &Part, steps: &Value, path: &str) -> anyhow::Result<Part> {
    Ok(made_after(Some(part), &json!({ "steps": steps }), path)?.0)
}

/// [`made`], as more steps of `base` (a part that is there already,
/// which stays what it is in all else).
fn made_after(base: Option<&Part>, recipe: &Value, path: &str) -> anyhow::Result<(Part, Names)> {
    let defaults = defaults();
    // (All the steps, the program's and the outputs, in the order said:
    // which are outputs, and so kept apart from the program, the part
    // sorts out by their kinds.)
    let mut program: Vec<workpiece_part::AnyOperation> = base
        .map(|part| part.steps().cloned().collect())
        .unwrap_or_default();
    let mut names = Names::new();
    let mut poses: Vec<(String, workpiece_core::Pose)> = Vec::new();
    let steps = recipe["steps"].as_array().context("a recipe has steps")?;
    // (One engine for what sketches project from: what is built for one
    // is not built again for the next.)
    let engine = engine();
    let cancel = workpiece_part::Cancel::new();
    // The model as the steps said so far leave it.
    let so_far = |program: &[workpiece_part::AnyOperation],
                  poses: &[(String, workpiece_core::Pose)]|
     -> anyhow::Result<std::sync::Arc<World>> {
        let mut part = Part::new(program.to_vec());
        for (id, pose) in poses {
            part.cache
                .replace(id, workpiece_ops_instances::assembly::kept(pose));
        }
        // (The parts it places have their steps for its features once it is
        // written: here for those said so far.)
        let mut workspace = workspace_of(path, part)?;
        for placed in workspace.parts.values_mut() {
            placed.program.retain(|op| {
                stands_for(op).is_none_or(|f| {
                    f.assembly != path || program.iter().any(|op| op.id() == f.feature)
                })
            });
        }
        for op in program {
            workspace.put_in_missing(path, op.id());
        }
        let built = engine.build(
            &std::sync::Arc::new(workspace),
            path,
            None,
            &|_| true,
            &cancel,
        )?;
        Ok(built.world)
    };
    for (n, step) in steps.iter().enumerate() {
        let made = if let Some(sketch) = step.get("sketch") {
            // What it projects of the model is of the model as the steps
            // before it leave it.
            let world = match sketch.get("project").and_then(Value::as_object) {
                Some(wanted) if !wanted.is_empty() => {
                    let world = so_far(&program, &poses)
                        .with_context(|| format!("step {n}: building what it projects from"))?;
                    Some(world)
                }
                _ => None,
            };
            let (sketch, named) = sketched(sketch, world.as_deref())
                .with_context(|| format!("step {n}, a sketch"))?;
            names.insert(sketch.id.clone(), named);
            AnyOperation::from(sketch)
        } else {
            let kind = step["op"]
                .as_str()
                .with_context(|| format!("step {n}: \"op\" or \"sketch\""))?;
            let id = step["id"]
                .as_str()
                .with_context(|| format!("step {n}: its \"id\""))?;
            let mut value = defaults
                .get(kind)
                .cloned()
                .unwrap_or_else(|| json!({ "args": {} }));
            value["id"] = json!(id);
            let by_default = value["args"].clone();
            if let Some(args) = step.get("args") {
                overlaid(&mut value["args"], args);
            }
            by_sketch_names(&mut value["args"], &names);
            let load = registry()
                .kinds()
                .find(|k| k.name == kind)
                .with_context(|| {
                    format!("step {n}: there is no kind of step {kind:?} (see `workpiece kinds`)")
                })?
                .load;
            if let Some(pose) = step.get("pose").filter(|p| !p.is_null()) {
                // Where a part it places is put (for one held "Fixed" or
                // "Free"): kept where the app keeps it, in the cache.
                poses.push((
                    id.to_owned(),
                    pose_of(pose).with_context(|| format!("step {n} ({id}): its pose"))?,
                ));
            }
            let mut made = load(value.clone())
                .with_context(|| format!("step {n} ({kind} {id}): its arguments"))?;
            // A wire that is to find its way by itself, round what is
            // there by then.
            if step["route"].as_bool() == Some(true) {
                let wire = made
                    .downcast_mut::<workpiece_ops_cable::HarnessWire>()
                    .with_context(|| format!("step {n} ({kind} {id}): only a wire is routed"))?;
                let found = so_far(&program, &poses)
                    .and_then(|world| wire.args.routed(&world, &Default::default(), id))
                    .with_context(|| format!("step {n}: routing the wire {id}"))?;
                wire.args = found;
            }
            if let Some(given) = step.get("args").and_then(Value::as_object) {
                refuse_unknown(n, kind, id, given, &by_default, &made)?;
            }
            made
        };
        program.push(made);
    }
    // Two steps of one name: what refers to the name would mean either.
    let mut taken = std::collections::BTreeSet::new();
    for op in &program {
        ensure!(
            taken.insert(op.id().to_owned()),
            "two steps are called {:?}: every step (sketches too) needs a name of its own",
            op.id()
        );
    }
    let mut part = match base {
        Some(base) => {
            let split = Part::new(program).migrated();
            let mut part = base.clone();
            part.program = split.program;
            part.outputs = split.outputs;
            part
        }
        None => Part::new(program).migrated(),
    };
    if let Some(unit) = recipe.get("unit").filter(|u| !u.is_null()) {
        part.unit = serde_json::from_value(unit.clone()).context("the unit")?;
    }
    if base.is_none() || recipe["material"].is_string() {
        part.material = recipe["material"].as_str().map(str::to_owned);
    }
    // (What the part says of itself: its title, ...)
    for (key, value) in recipe["properties"].as_object().into_iter().flatten() {
        if let Some(value) = value.as_str() {
            part.properties.insert(key.clone(), value.to_owned());
        }
    }
    for (id, pose) in poses {
        part.cache
            .replace(&id, workpiece_ops_instances::assembly::kept(&pose));
    }
    Ok((part, names))
}

/// `value` with each datum a recipe names by a sketch's name for one of
/// its curves (`{"Datum": "sketch1/axis"}`, a rotation axis drawn in it)
/// named as the sketch names the datum it makes of it (`sketch1/e7`).
fn by_sketch_names(value: &mut Value, names: &Names) {
    match value {
        Value::Object(map) => {
            if let (1, Some(Value::String(name))) = (map.len(), map.get_mut("Datum"))
                && let Some((sketch, curve)) = name.split_once('/')
                && let Some(id) = names
                    .get(sketch)
                    .and_then(|named| named.1.iter().find(|(_, n)| *n == curve))
                    .map(|(id, _)| *id)
            {
                *name = format!("{sketch}/e{id}");
            }
            for inner in map.values_mut() {
                by_sketch_names(inner, names);
            }
        }
        Value::Array(all) => {
            for inner in all {
                by_sketch_names(inner, names);
            }
        }
        _ => {}
    }
}

/// A pose a recipe says: `{"at": [x, y, z], "euler": [x, y, z]}` — where
/// the placed part's origin goes, and how it is turned (degrees about
/// x, y and z, as the app's pose fields have them).
fn pose_of(said: &Value) -> anyhow::Result<workpiece_core::Pose> {
    let three = |key: &str| -> anyhow::Result<[f64; 3]> {
        match said.get(key) {
            None | Some(Value::Null) => Ok([0.0; 3]),
            Some(v) => {
                let v: Vec<f64> = serde_json::from_value(v.clone())
                    .with_context(|| format!("{key:?} is three numbers"))?;
                <[f64; 3]>::try_from(v).map_err(|_| anyhow::anyhow!("{key:?} is three numbers"))
            }
        }
    };
    Ok(workpiece_core::Pose::IDENTITY
        .with_euler_degrees(three("euler")?)
        .with_translation(Point3::from_array(three("at")?)))
}

/// The plane a recipe names: `"XY"`, `"YZ"`, `"ZX"` of the origin, or a
/// reference as every step's are — a datum (`{"Datum": name}`), a flat
/// face (`{"Topology": name}`), a frame's plane.
pub(crate) fn plane(said: &Value) -> anyhow::Result<Reference<workpiece_core::world::DatumPlane>> {
    let told = "the plane is \"XY\", \"YZ\", \"ZX\", datum(name) or topo(face)";
    Ok(match said {
        Value::String(s) => match s.to_uppercase().as_str() {
            "XY" => Reference::frame_axis("origin", Axis::Z),
            "YZ" => Reference::frame_axis("origin", Axis::X),
            "ZX" | "XZ" => Reference::frame_axis("origin", Axis::Y),
            _ => bail!("{told}"),
        },
        Value::Object(_) => serde_json::from_value(said.clone()).context(told)?,
        _ => bail!("{told}"),
    })
}

/// The sketch a recipe says, solved; and the names of its points and
/// curves.
fn sketched(said: &Value, world: Option<&World>) -> anyhow::Result<(Sketch, Named)> {
    let id = said["id"].as_str().context("its \"id\"")?;
    let mut sketch = SketchArgs::new(id);
    sketch.args.plane = Some(plane(&said["plane"])?);
    // What it projects of the model: fixed construction geometry.
    let mut projected: Vec<(String, u32)> = Vec::new();
    for (name, source) in said
        .get("project")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let world = world.context("nothing is built yet to project from")?;
        let source: workpiece_core::Source = serde_json::from_value(source.clone())
            .with_context(|| format!("what {name:?} is the projection of"))?;
        let made = sketch
            .args
            .project(world, &source)
            .with_context(|| format!("projecting {name:?}"))?;
        let first = *made
            .first()
            .with_context(|| format!("{name:?} projects to nothing"))?;
        projected.push((name.clone(), first));
    }
    let args = &mut sketch.args;
    // What every sketch has: its origin and the plane's two axes.
    let mut points: BTreeMap<String, u32> = BTreeMap::new();
    let mut curves: BTreeMap<String, u32> = BTreeMap::new();
    for (id, entity) in args.entities.iter().filter(|(_, e)| e.projected.is_none()) {
        match (&entity.shape, entity.axis) {
            (Shape::Point(p), _) => {
                points.insert("origin".to_owned(), *p);
            }
            (_, Some(SketchAxis::U)) => {
                curves.insert("u".to_owned(), *id);
            }
            (_, Some(SketchAxis::V)) => {
                curves.insert("v".to_owned(), *id);
            }
            _ => {}
        }
    }
    // The projections by name: a point as a point; a curve as a curve,
    // with its points as `name_a`, `name_b` (a line's ends), `name_center`,
    // `name_start`, `name_end` (an arc's, a circle's).
    for (name, id) in projected {
        let ends: Vec<(&str, u32)> = match &args.entities[&id].shape {
            Shape::Point(p) => {
                points.insert(name.clone(), *p);
                Vec::new()
            }
            Shape::Line(a, b) => vec![("a", *a), ("b", *b)],
            Shape::Circle { center, .. } => vec![("center", *center)],
            Shape::Arc { center, start, end } => {
                vec![("center", *center), ("start", *start), ("end", *end)]
            }
            Shape::Spline { .. } | Shape::Axis { .. } | Shape::Text(_) => Vec::new(),
        };
        if !matches!(args.entities[&id].shape, Shape::Point(_)) {
            curves.insert(name.clone(), id);
        }
        for (end, point) in ends {
            points.insert(format!("{name}_{end}"), point);
        }
    }
    let object = |key: &str| {
        said.get(key)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    let number = |v: &Value| v.as_f64().context("a number");
    for (name, at) in object("points") {
        let at = Point2::new(number(&at[0])?, number(&at[1])?);
        ensure!(
            !points.contains_key(&name),
            "two points are called {name:?}"
        );
        points.insert(name, args.add_point(at));
    }
    let point = |points: &BTreeMap<String, u32>, v: &Value| -> anyhow::Result<u32> {
        let name = v.as_str().with_context(|| {
            format!(
                "a point's name is wanted (such as \"origin\" or one a point was given), not {v}"
            )
        })?;
        points
            .get(name)
            .copied()
            .with_context(|| format!("there is no point {name:?}"))
    };
    for (name, ends) in object("lines") {
        let end =
            |n: usize| point(&points, &ends[n]).with_context(|| format!("line {name:?}: its ends"));
        let line = args.add_line(end(0)?, end(1)?);
        curves.insert(name, line);
    }
    for (name, circle) in object("circles") {
        let made = args.add(Shape::Circle {
            center: point(&points, &circle["center"])
                .with_context(|| format!("circle {name:?}: its center"))?,
            radius: number(&circle["radius"])?,
        });
        curves.insert(name, made);
    }
    for (name, arc) in object("arcs") {
        // Counter-clockwise from its start to its end; "cw" says it the
        // other way around.
        let at = |key: &str| {
            point(&points, &arc[key]).with_context(|| format!("arc {name:?}: its {key}"))
        };
        let (mut start, mut end) = (at("start")?, at("end")?);
        if arc["cw"].as_bool() == Some(true) {
            std::mem::swap(&mut start, &mut end);
        }
        let made = args.add(Shape::Arc {
            center: at("center")?,
            start,
            end,
        });
        curves.insert(name, made);
    }
    // Ellipses: about a centre, `major` along the direction `along` (u
    // unless said) and `minor` across it; a closed rational spline, as the
    // app's ellipse tool draws one, at the centre's place as given.
    for (name, e) in object("ellipses") {
        let center = point(&points, &e["center"])
            .with_context(|| format!("ellipse {name:?}: its center"))?;
        let c = args.at(center);
        let along = match e["along"].as_array() {
            Some(d) => Point2::new(number(&d[0])?, number(&d[1])?),
            None => Point2::new(1.0, 0.0),
        };
        let along = along
            .try_normalize()
            .with_context(|| format!("ellipse {name:?}: `along` has no direction"))?;
        let (major, minor) = (number(&e["major"])?, number(&e["minor"])?);
        let (hull, weights, knots) =
            workpiece_ops_sketch::ellipse(c, c + along * major, c + along.perp() * minor)
                .with_context(|| format!("ellipse {name:?} has no size"))?;
        // Placed by its numbers: its control points are fixed (the solver
        // has no constraint that keeps an ellipse an ellipse).
        let mut control: Vec<u32> = hull[..8].iter().map(|at| args.add_point(*at)).collect();
        for id in &control {
            args.points.get_mut(id).expect("just added").fixed = true;
        }
        control.push(control[0]);
        let made = args.add(Shape::Spline {
            control,
            degree: 2,
            knots,
            weights,
        });
        curves.insert(name, made);
    }
    // The axes the sketch is turned about: each through a point, towards
    // another (which it passes through as well) or along a direction.
    for (name, axis) in object("rotation_axes") {
        let through = point(&points, &axis["through"])?;
        let towards = &axis["towards"];
        let (direction, also) = match towards.as_array() {
            Some(d) => (Point2::new(number(&d[0])?, number(&d[1])?), None),
            None => {
                let to = point(&points, towards).with_context(|| {
                    format!("rotation axis {name:?}: towards a point or (u, v)")
                })?;
                (args.at(to) - args.at(through), Some(to))
            }
        };
        ensure!(
            direction.length() > 1e-12,
            "rotation axis {name:?} has no direction"
        );
        let made = args.add_rotation_axis(through, direction);
        if let Some(point) = also {
            args.constrain(Kind::PointOn {
                point,
                entity: made,
            });
        }
        curves.insert(name, made);
    }
    // Points that stand for themselves: where holes go.
    for name in said["dots"].as_array().into_iter().flatten() {
        let id = point(&points, name)?;
        args.add(Shape::Point(id));
    }
    let curve = |curves: &BTreeMap<String, u32>, v: &Value| -> anyhow::Result<u32> {
        let name = v.as_str().context("a curve's name")?;
        curves
            .get(name)
            .copied()
            .with_context(|| format!("there is no line, circle or arc {name:?}"))
    };
    for name in said["construction"].as_array().into_iter().flatten() {
        let id = curve(&curves, name)?;
        args.entities.get_mut(&id).expect("just added").construction = true;
    }
    for name in said["fixed"].as_array().into_iter().flatten() {
        let id = point(&points, name)?;
        args.points.get_mut(&id).expect("just added").fixed = true;
    }
    let mut constraints: BTreeMap<u32, String> = BTreeMap::new();
    let mut on_sheet: BTreeMap<String, Value> = BTreeMap::new();
    let mut placed: std::collections::BTreeSet<u32> = Default::default();
    let sketch_id = id.to_owned();
    for (n, c) in said["constraints"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let what = c[0]
            .as_str()
            .with_context(|| format!("constraint {n}: its kind first"))?;
        let p =
            |k: usize| point(&points, &c[k]).with_context(|| format!("constraint {n} ({what})"));
        let e =
            |k: usize| curve(&curves, &c[k]).with_context(|| format!("constraint {n} ({what})"));
        let last = c.as_array().and_then(|a| a.last()).and_then(Value::as_f64);
        let value = || last.with_context(|| format!("constraint {n} ({what}): its value last"));
        let axis = |name: &str| {
            if name.ends_with('v') || name.starts_with('v') {
                SketchAxis::V
            } else {
                SketchAxis::U
            }
        };
        let middle = |a: u32, b: u32| (args.at(a) + args.at(b)) / 2.0;
        let (kind, dimension) = match what {
            "coincident" => (Kind::Coincident(p(1)?, p(2)?), None),
            "point_on" => (
                Kind::PointOn {
                    point: p(1)?,
                    entity: e(2)?,
                },
                None,
            ),
            "horizontal" | "vertical" => {
                // Of a line (its ends), of two points, or of a rotation
                // axis (along the plane's axis).
                let axis = if what == "horizontal" {
                    SketchAxis::U
                } else {
                    SketchAxis::V
                };
                let kind = match e(1) {
                    Ok(line) => match args.entities[&line].shape {
                        Shape::Line(a, b) => Kind::Along { a, b, axis },
                        Shape::Axis { .. } => {
                            let level = args.plane_axis(axis).context("the plane's axis")?;
                            Kind::Parallel(line, level)
                        }
                        _ => bail!("constraint {n}: {what} is of a line or of two points"),
                    },
                    Err(_) => Kind::Along {
                        a: p(1)?,
                        b: p(2)?,
                        axis,
                    },
                };
                (kind, None)
            }
            "parallel" => (Kind::Parallel(e(1)?, e(2)?), None),
            "perpendicular" => (Kind::Perpendicular(e(1)?, e(2)?), None),
            "collinear" => (Kind::Collinear(e(1)?, e(2)?), None),
            "tangent" => (
                Kind::Tangent {
                    a: e(1)?,
                    b: e(2)?,
                    internal: c[3].as_bool() == Some(true),
                },
                None,
            ),
            "equal" => (Kind::Equal(e(1)?, e(2)?), None),
            "midpoint" => (
                Kind::Midpoint {
                    point: p(1)?,
                    line: e(2)?,
                },
                None,
            ),
            "symmetric" => (
                Kind::Symmetric {
                    a: p(1)?,
                    b: p(2)?,
                    line: e(3)?,
                },
                None,
            ),
            "distance" | "distance_far" => {
                // Between two points; or, measured to the side of what
                // is round: from a point or a line to a circle or arc
                // (its near side, or with "distance_far" its far one),
                // or between two circles where they are nearest.
                let far = what == "distance_far";
                let round = |id: u32| {
                    matches!(
                        args.entities[&id].shape,
                        Shape::Circle { .. } | Shape::Arc { .. }
                    )
                };
                let label = |id: u32| {
                    args.circle(id)
                        .map_or(Point2::ZERO, |(_, c, r)| c + Point2::new(r, r))
                };
                match (p(1), p(2), e(1), e(2)) {
                    (Ok(a), Ok(b), ..) => (Kind::Distance(a, b), Some((value()?, middle(a, b)))),
                    (Ok(point), _, _, Ok(to)) | (_, Ok(point), Ok(to), _) if round(to) => (
                        Kind::PointRound {
                            point,
                            round: to,
                            far,
                        },
                        Some((value()?, label(to))),
                    ),
                    (_, _, Ok(a), Ok(b)) if round(a) && round(b) => {
                        (Kind::Gap(a, b), Some((value()?, label(a))))
                    }
                    (_, _, Ok(a), Ok(b)) if round(a) != round(b) => {
                        let (line, to) = if round(a) { (b, a) } else { (a, b) };
                        (
                            Kind::LineRound {
                                line,
                                round: to,
                                far,
                            },
                            Some((value()?, label(to))),
                        )
                    }
                    _ => bail!(
                        "constraint {n} ({what}): between two points, a point or a line and a circle or arc, or two circles (for a point and a line: point_line)"
                    ),
                }
            }
            "diameter_about" => (
                Kind::PointLine {
                    point: p(1)?,
                    line: e(2)?,
                },
                Some((value()?, args.at(p(1)?))),
            ),
            "distance_u" | "distance_v" => {
                let (a, b) = (p(1)?, p(2)?);
                (
                    Kind::DistanceAlong {
                        a,
                        b,
                        axis: axis(&what[9..]),
                    },
                    Some((value()?, middle(a, b))),
                )
            }
            "point_line" => (
                Kind::PointLine {
                    point: p(1)?,
                    line: e(2)?,
                },
                Some((value()?, args.at(p(1)?))),
            ),
            "radius" | "diameter" => {
                let of = e(1)?;
                let at = args
                    .circle(of)
                    .map_or(Point2::ZERO, |(_, c, r)| c + Point2::new(r, r) * 0.8);
                (Kind::Size(of), Some((value()?, at)))
            }
            "angle" => {
                // Its text between the two lines, off where they cross.
                let (a, b) = (e(1)?, e(2)?);
                let label = match (args.line(a), args.line(b)) {
                    (Some((a0, a1)), Some((b0, b1))) => {
                        let (u, v) = (a1 - a0, b1 - b0);
                        let cross = u.perp_dot(v);
                        let at = if cross.abs() > 1e-12 {
                            a0 + u * ((b0 - a0).perp_dot(v) / cross)
                        } else {
                            a0
                        };
                        let reach = u.length().min(v.length()) * 0.5;
                        at + (u.normalize_or_zero() + v.normalize_or_zero()).normalize_or_zero()
                            * reach
                    }
                    _ => Point2::ZERO,
                };
                (Kind::Angle(a, b), Some((value()?, label)))
            }
            other => bail!(
                "constraint {n}: there is no {other:?} (coincident, point_on, horizontal, vertical, parallel, \
                 perpendicular, collinear, tangent, equal, midpoint, symmetric, distance, distance_far, distance_u, \
                 distance_v, point_line, radius, diameter, diameter_about, angle)"
            ),
        };
        // (Of a circle, or about a line as the axis: a diameter.)
        let diameter = matches!(what, "diameter" | "diameter_about");
        // (Lengths are sizes: which side a point is on is where it is
        // drawn, or a constraint's such as `symmetric`.)
        if let Some((value, _)) = dimension {
            ensure!(
                what == "angle" || value >= 0.0,
                "constraint {n} ({what} {value}): a length is a size, not negative. Which side a point lies on \
                 comes from where it is drawn (its starting place), or say it with a constraint: symmetric(a, b, \"v\") \
                 puts two points either side of the v axis, midpoint, coincident"
            );
        }
        let id = match dimension {
            Some((value, label)) => args.dimension_of(kind, value, label, diameter),
            None => args.constrain(kind),
        };
        constraints.insert(id, c.to_string());
        // What the recipe says of where this dimension goes on drawings,
        // by the name its note has there.
        if let Some(how) = said["dimension_options"].get(n.to_string()) {
            placed.insert(id);
            // (Named by the recipe, it is called so: `sketch/width`.)
            let name = how["id"].as_str().map(str::to_owned);
            if let Some(d) = args
                .constraints
                .get_mut(&id)
                .and_then(|c| c.dimension.as_mut())
            {
                d.name.clone_from(&name);
            }
            let said_as = match &name {
                Some(name) => format!("{sketch_id}/{name}"),
                None => format!("{sketch_id}/d{id}"),
            };
            on_sheet.insert(said_as, how.clone());
            // For reference: it holds nothing, and says what is (driven).
            if how["reference"].as_bool() == Some(true) {
                args.set_driven(id, true);
            }
            // Its tolerance (`tol=` in the recipe).
            if let Some(said) = how.get("tolerance") {
                let tolerance: workpiece_notation::Tolerance = serde_json::from_value(said.clone())
                    .with_context(|| format!("constraint {n}: {said} is no tolerance"))?;
                anyhow::ensure!(
                    how["reference"].as_bool() != Some(true),
                    "constraint {n}: a reference dimension has no tolerance"
                );
                if let Some(d) = args
                    .constraints
                    .get_mut(&id)
                    .and_then(|c| c.dimension.as_mut())
                {
                    d.tolerance = tolerance;
                }
            }
        }
    }
    args.solve();
    // A recipe says nothing of where a dimension's text goes: each is
    // laid clear of the curves and of the others. Asked to, the sizes are
    // said anew as a person does (but those that have a place on a sheet).
    if said["auto_dimension"].as_bool() == Some(true) {
        workpiece_ops_sketch::arrange::redimension(args, &placed);
    } else {
        workpiece_ops_sketch::arrange::arrange(args);
    }
    let back =
        |named: BTreeMap<String, u32>| named.into_iter().map(|(name, id)| (id, name)).collect();
    Ok((sketch, (back(points), back(curves), constraints, on_sheet)))
}

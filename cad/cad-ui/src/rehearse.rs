//! What the user could do next, tried without doing it: what a click at a
//! place of the view would change, where on the view a thing is, what the
//! edited step is now. For what works the interface as a user does (the
//! tutorials made from part files) and has to know what a click comes to
//! before it makes it.

use glam::{DVec3, Vec2};
use workpiece_core::handles::{CanvasEvent, CanvasEventKind};
use workpiece_core::math::Point2;
use workpiece_core::{AnyEditState, Widget};
use workpiece_part::AnyOperation;
use workpiece_rasterize::{Pick, Scene, handles};

use crate::model::viewport::PointerAt;
use crate::picking::{self, Candidate};
use crate::{Message, Model, edit};

/// What a click would come to.
pub struct Offer {
    /// What is under the pointer, that the click takes; none on a canvas.
    pub candidate: Option<Candidate>,
    /// What the click says, if it says anything.
    pub message: Option<Message>,
}

impl Model {
    /// The step being edited, as it is.
    pub fn edited_step(&self) -> Option<AnyOperation> {
        Some(self.session()?.op.clone())
    }

    /// The state of the edit: the tool in use, what is selected.
    pub fn edit_state(&self) -> Option<&AnyEditState> {
        self.edit.as_ref()?.state.as_ref()
    }

    /// Whether the edited step has a canvas: it is drawn in a plane.
    pub fn on_canvas(&self) -> bool {
        self.session().is_some_and(|s| s.canvas().is_some())
    }

    /// Whether the edited step takes the pointer as rays: it is edited in
    /// the scene.
    pub fn in_space(&self) -> bool {
        self.session().is_some_and(|s| s.space().is_some())
    }

    /// Where the point `at` of the edited step's canvas is in the scene.
    pub fn canvas_place(&self, at: Point2) -> Option<DVec3> {
        let session = self.session()?;
        let (_, canvas) = session.canvas()?;
        Some(self.viewport.shown.pose.transform_point(canvas.place(at)))
    }

    /// The bodies of the placed part at `instance`, those of the parts in it
    /// too.
    pub fn bodies_at(&self, instance: &[String]) -> Vec<workpiece_core::Source> {
        fn of(world: &workpiece_core::World, out: &mut Vec<workpiece_core::Source>) {
            use workpiece_core::Source;
            let names = world.topo.bodies().ids();
            out.extend(
                names.filter_map(|b| Some(Source::Topology(world.topo.name_of(b)?.to_owned()))),
            );
            for (name, placed) in &world.instances {
                let mut within = Vec::new();
                of(&placed.world, &mut within);
                out.extend(within.into_iter().map(|source| Source::Placed {
                    instance: name.clone(),
                    source: Box::new(source),
                }));
            }
        }
        let mut out = Vec::new();
        if let Some(world) = within(&self.viewport.shown.before, instance) {
            of(world, &mut out);
        }
        out.into_iter()
            .map(|source| workpiece_core::Source::placed(instance, source))
            .collect()
    }

    /// Where on the view (in points from its upper left corner) the point
    /// `at` of the scene shows; none behind the eye or beside the view.
    pub fn on_view(&self, at: DVec3) -> Option<[f32; 2]> {
        let [w, h] = self.viewport.size;
        let clip = self.viewport.camera.view_proj(w / h.max(1.0)) * at.as_vec3().extend(1.0);
        if clip.w <= 0.0 {
            return None;
        }
        let place = [
            (clip.x / clip.w + 1.0) / 2.0 * w,
            (1.0 - clip.y / clip.w) / 2.0 * h,
        ];
        ((0.0..w).contains(&place[0]) && (0.0..h).contains(&place[1])).then_some(place)
    }

    /// Where the joint `name` is drawn to be picked, in the scene.
    pub fn joint_place(&self, name: &str) -> Option<DVec3> {
        let shown = &self.viewport.shown;
        let joint = shown.world.joints.iter().find(|j| j.name == name)?;
        let at = match &joint.a.instance {
            Some(name) => workpiece_ops_instances::flexible::standing(&shown.world, name)?.0,
            None => workpiece_core::Pose::IDENTITY,
        };
        Some((shown.pose * at * joint.a.frame).translation())
    }

    /// Places on what `pick` names as it is drawn (at most `most`, spread
    /// over it), in the scene.
    pub fn places_on(&self, pick: &Pick, most: usize) -> Vec<DVec3> {
        let shown = &self.viewport.shown;
        let (instance, own) = match pick {
            Pick::Entity { instance, source } => (
                instance,
                Pick::Entity {
                    instance: Vec::new(),
                    source: source.clone(),
                },
            ),
            _ => return Vec::new(),
        };
        let mut out = Vec::new();
        if let Pick::Entity {
            source: workpiece_core::Source::Profile(name),
            ..
        } = &own
            && instance.is_empty()
        {
            out.extend(self.places_of_sketch(name));
        }
        let scenes = [&shown.scene, &shown.ghosts];
        for item in scenes.iter().flat_map(|drawing| &drawing.items) {
            if item.instance == *instance
                && let Some(id) = item.scene.index_of(&own)
            {
                places(&item.scene, id, &mut |p| {
                    out.push(item.pose.transform_point(p));
                });
            }
        }
        // A whole body: on its faces.
        if out.is_empty()
            && let Pick::Entity {
                source: workpiece_core::Source::Topology(name),
                ..
            } = &own
        {
            let mut faces: Vec<(f64, DVec3)> = Vec::new();
            for item in scenes.iter().flat_map(|drawing| &drawing.items) {
                if item.instance != *instance {
                    continue;
                }
                let Some(topo) = within(&shown.world, instance).map(|w| &w.topo) else {
                    continue;
                };
                let Some(body) = topo.body_called(name) else {
                    continue;
                };
                for face in topo.body_faces(body).unwrap_or_default() {
                    let Some(name) = topo.name_of(face) else {
                        continue;
                    };
                    let pick = Pick::Entity {
                        instance: Vec::new(),
                        source: workpiece_core::Source::Topology(name.to_owned()),
                    };
                    if let Some(id) = item.scene.index_of(&pick) {
                        broad(&item.scene, id, &mut |area, p| {
                            faces.push((area, item.pose.transform_point(p)));
                        });
                    }
                }
            }
            // (As many on each as it is large: not all of them in the
            // corners, where the most triangles are.)
            let all: f64 = faces.iter().map(|(area, _)| area).sum();
            let (mut passed, mut next) = (0.0, 0.5);
            for (area, p) in faces {
                passed += area;
                if passed * most as f64 >= next * all {
                    out.push(p);
                    next = (passed * most as f64 / all).floor() + 1.5;
                }
            }
        }
        if out.len() > most {
            let step = out.len() as f64 / most as f64;
            out = (0..most).map(|k| out[(k as f64 * step) as usize]).collect();
        }
        out
    }

    /// A body of the part placed as `name` (or of one placed in that), as
    /// a pick of it in the view says it.
    pub fn a_place_on(&self, name: &str) -> Option<workpiece_core::Source> {
        fn body(world: &workpiece_core::World) -> Option<workpiece_core::Source> {
            use workpiece_core::Source;
            let topo = &world.topo;
            topo.bodies()
                .ids()
                .find_map(|b| Some(Source::Topology(topo.name_of(b)?.to_owned())))
                .or_else(|| {
                    world.instances.iter().find_map(|(name, placed)| {
                        Some(Source::Placed {
                            instance: name.clone(),
                            source: Box::new(body(&placed.world)?),
                        })
                    })
                })
        }
        let placed = self.viewport.shown.before.instances.get(name)?;
        Some(workpiece_core::Source::Placed {
            instance: name.to_owned(),
            source: Box::new(body(&placed.world)?),
        })
    }

    /// Places on the cable called `name`, as it lies now, along it.
    pub fn places_on_cable(&self, name: &str) -> Vec<DVec3> {
        let shown = &self.viewport.shown;
        let laid = (shown.before.cables.get(name)).and_then(|c| c.laid(&shown.before));
        let line = laid.map(|l| l.line).unwrap_or_default();
        // (Not at its ends, which are in plugs; its middle first.)
        let n = line.len();
        let mut at: Vec<usize> = (n / 10..n - n / 10).collect();
        at.sort_by_key(|k| k.abs_diff(n / 2));
        (at.iter().step_by((at.len() / 60).max(1)))
            .map(|k| shown.pose.transform_point(line[*k]))
            .collect()
    }

    /// The placed parts and cables the edited step has taken off (see
    /// [`EditVisualization::off`](workpiece_core::EditVisualization::off)).
    pub fn taken_off(&self) -> Vec<String> {
        self.session()
            .map(|s| s.visualization.off.clone())
            .unwrap_or_default()
    }

    /// Places on the sketch called `name`, or on the curve or the point of
    /// a sketch called so.
    fn places_of_sketch(&self, name: &str) -> Vec<DVec3> {
        let shown = &self.viewport.shown;
        let (sketch, part) = match name.split_once('/') {
            Some((sketch, part)) => (sketch, Some(part)),
            None => (name, None),
        };
        let Some(profile) = shown.world.profiles.get(sketch) else {
            return Vec::new();
        };
        let pose = shown.pose * profile.plane.pose();
        let mut out = Vec::new();
        for edge in &profile.edges {
            if part.is_none_or(|p| p == edge.entity || p == edge.name) {
                let line = edge.curve.drawn(edge.t0, edge.t1);
                for pair in line.windows(2) {
                    for t in [0.5, 0.25, 0.75] {
                        out.push(pair[0].lerp(pair[1], t));
                    }
                }
            }
        }
        for vertex in &profile.vertices {
            if part.is_none_or(|p| p == vertex.name) {
                out.push(vertex.point);
            }
        }
        out.into_iter()
            .map(|p| pose.transform_point(p.extend(0.0)))
            .collect()
    }

    /// What a click at `position` of the view would come to: of each thing
    /// that is under the pointer there, the nearest first (the right button
    /// goes from one to the next). The pointer of this model is there after:
    /// ask a copy of the one that shows.
    pub fn would_click(&mut self, position: [f32; 2], add: bool, free: bool) -> Vec<Offer> {
        self.would_click_on(position, add, free, &|_| true)
    }

    /// The same, but what a click would do only of the candidates that
    /// `asked` takes.
    pub fn would_click_on(
        &mut self,
        position: [f32; 2],
        add: bool,
        free: bool,
        asked: &dyn Fn(&Candidate) -> bool,
    ) -> Vec<Offer> {
        let size = self.viewport.size;
        let at = PointerAt { position, size };
        self.viewport.pointer = Some(at);
        self.viewport.past_grips = None;
        let Some(session) = self.session() else {
            self.hover_now(at);
            return self
                .viewport
                .candidates
                .iter()
                .map(|c| Offer {
                    candidate: Some(c.clone()),
                    message: None,
                })
                .collect();
        };
        if self.picking().is_none()
            && let Some((_, canvas)) = session.canvas()
        {
            let pose = self.viewport.shown.pose;
            let camera = &self.viewport.camera;
            let [x, y] = position;
            let point = camera
                .ray(Vec2::new(x, y), Vec2::from(size))
                .and_then(|ray| picking::place(&ray, pose.inverse()))
                .and_then(|ray| canvas.hit(&ray));
            let Some(point) = point else {
                return Vec::new();
            };
            let place = pose.transform_point(canvas.place(point)).as_vec3();
            let view = handles::canvas_view(
                canvas,
                pose,
                camera.right().as_dvec3(),
                camera.up().as_dvec3(),
                f64::from(camera.pixel_size(place, size[1])),
                camera.target.as_dvec3(),
            );
            let message = canvas.event(CanvasEvent {
                kind: CanvasEventKind::Click,
                at: point,
                add,
                free,
                view,
            });
            return vec![Offer {
                candidate: None,
                message,
            }];
        }
        self.hover_now(at);
        self.offers_of(asked)
    }

    /// What a click where the pointer is would come to, of each thing
    /// under it as they are found now (see
    /// [`would_click`](Self::would_click)).
    pub fn offers(&mut self) -> Vec<Offer> {
        self.offers_of(&|_| true)
    }

    /// The same, but what a click would do only of the candidates that
    /// `asked` takes (it can be long to work out).
    pub fn offers_of(&mut self, asked: &dyn Fn(&Candidate) -> bool) -> Vec<Offer> {
        let Some(session) = self.session() else {
            return Vec::new();
        };
        let found = self.viewport.candidates.clone();
        let field = self.picking().cloned();
        found
            .into_iter()
            .enumerate()
            .map(|(k, candidate)| {
                self.viewport.candidate = k;
                let message = field
                    .as_ref()
                    .filter(|_| asked(&candidate))
                    .and_then(|field| {
                        let widget = edit::widget_at(&session.visualization.dialog, field)?;
                        self.picked_says(widget, &candidate)
                    });
                Offer {
                    candidate: Some(candidate),
                    message,
                }
            })
            .collect()
    }

    /// What picking `candidate` for the field `widget` says.
    fn picked_says(&self, widget: &Widget<Message>, candidate: &Candidate) -> Option<Message> {
        match (widget, candidate) {
            (Widget::JointInput(input), Candidate::Joint { name, .. }) => {
                Some(input.set(name.clone()))
            }
            (Widget::PortInput(input), Candidate::Port { offer, .. }) => input.set(*offer).ok(),
            (Widget::ConnectorInput(input), Candidate::Reference { .. }) => {
                Some(input.set(self.picked()?))
            }
            (Widget::ReferenceInput(input), Candidate::Cable { name, .. }) => {
                Some(input.on_cable.as_ref()?(name.clone()))
            }
            (Widget::ReferenceInput(input), Candidate::Reference { instance, source }) => {
                let at = self.picked().as_ref().and_then(|p| self.seen_at(p));
                let source = workpiece_core::Source::placed(instance, source.clone());
                // (One it does not take starts a sketch: that is another
                // way, not this field's.)
                input
                    .accepts(&self.viewport.shown.before, &source)
                    .then(|| input.set_at(source, at))
            }
            (Widget::ReferenceList(list), Candidate::Reference { instance, source }) => {
                let at = self.picked().as_ref().and_then(|p| self.seen_at(p));
                let source = workpiece_core::Source::placed(instance, source.clone());
                list.accepts(&self.viewport.shown.before, &source)
                    .then(|| list.pick_adding(source, at, false, self.picking_row()))
            }
            _ => None,
        }
    }
}

/// The middles of the triangles of the face `id` of `scene`, and how large
/// each is.
fn broad(scene: &Scene, id: u32, take: &mut dyn FnMut(f64, DVec3)) {
    let triangles = scene.triangles.triangles.iter();
    for t in triangles.chain(&scene.front.triangles) {
        if t.pick == Some(id) {
            let [a, b, c] = t.positions.map(|p| p.as_dvec3());
            take((b - a).cross(c - a).length(), (a + b + c) / 3.0);
        }
    }
}

/// Places on the primitive `id` of `scene`.
fn places(scene: &Scene, id: u32, take: &mut dyn FnMut(DVec3)) {
    let mine = |pick: Option<u32>| pick == Some(id);
    // (Points of the inside of each: not its ends, where others are.)
    let triangles = scene.triangles.triangles.iter();
    for t in triangles.chain(&scene.front.triangles) {
        if mine(t.pick) {
            let [a, b, c] = t.positions.map(|p| p.as_dvec3());
            take((a + b + c) / 3.0);
            take(a * 0.6 + b * 0.2 + c * 0.2);
            take(a * 0.2 + b * 0.6 + c * 0.2);
            take(a * 0.2 + b * 0.2 + c * 0.6);
        }
    }
    for l in scene.lines.lines.iter().chain(&scene.front.lines) {
        if mine(l.pick) {
            let (a, b) = (l.a.as_dvec3(), l.b.as_dvec3());
            for t in [0.5, 0.3, 0.7, 0.12, 0.88] {
                take(a.lerp(b, t));
            }
        }
    }
    for v in scene.vertices.vertices.iter().chain(&scene.front.vertices) {
        if mine(v.pick) {
            take(v.position.as_dvec3());
        }
    }
}

/// The world of the instance at `path`, names from `world` down.
fn within<'a>(
    world: &'a workpiece_core::World,
    path: &[String],
) -> Option<&'a workpiece_core::World> {
    path.iter().try_fold(world, |world, name| {
        world.instances.get(name).map(|placed| &*placed.world)
    })
}

//! Assembly instructions: the step that is the assembly's instructions —
//! a picture of the assembly after each of its steps that puts parts in,
//! one, four or nine to a page, each saying what goes in. Like a drawing
//! it changes nothing of the model; edited, its pages show in place of
//! the model, and are written as one PDF.

use std::collections::BTreeMap;
use std::rc::Rc;

use workpiece_core::handles::{Board, Export};
use workpiece_core::operation::Facts;
use workpiece_core::widgets::{Button, HBox, Label, Mood, VBox, Widget};
use workpiece_core::world::World;
use workpiece_core::{
    Builder, Choices, Edit, EditContext, EditVisualization, Made, Operation, Placement,
};

use crate::lay::{self, PictureStyle, StepPicture};
use crate::sheet::{Format, Side};

/// How many steps a page shows.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum PerPage {
    /// One, as large as the page.
    One,
    /// Four, two by two.
    #[default]
    Four,
    /// Nine, three by three.
    Nine,
}

impl PerPage {
    fn count(self) -> usize {
        match self {
            PerPage::One => 1,
            PerPage::Four => 4,
            PerPage::Nine => 9,
        }
    }
}

impl Choices for PerPage {
    const ALL: &'static [Self] = &[PerPage::One, PerPage::Four, PerPage::Nine];

    fn label(self) -> &'static str {
        match self {
            PerPage::One => "1 a page",
            PerPage::Four => "4 a page",
            PerPage::Nine => "9 a page",
        }
    }
}

/// How the pictures are drawn.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Drawn {
    /// Shaded, with the edges in view.
    #[default]
    Shaded,
    /// The edges in view.
    Lines,
    /// Every edge, the hidden ones dashed.
    Wireframe,
}

impl Choices for Drawn {
    const ALL: &'static [Self] = &[Drawn::Shaded, Drawn::Lines, Drawn::Wireframe];

    fn label(self) -> &'static str {
        match self {
            Drawn::Shaded => "Shaded",
            Drawn::Lines => "Lines",
            Drawn::Wireframe => "Wireframe",
        }
    }
}

impl Choices for Side {
    const ALL: &'static [Self] = &[
        Side::IsometricFrontLeft,
        Side::Isometric,
        Side::IsometricBackRight,
        Side::IsometricBackLeft,
        Side::IsometricBelowFrontRight,
        Side::IsometricBelowFrontLeft,
        Side::IsometricBelowBackRight,
        Side::IsometricBelowBackLeft,
        Side::Dimetric,
        Side::Front,
        Side::Back,
        Side::Left,
        Side::Right,
        Side::Top,
        Side::Bottom,
    ];

    fn label(self) -> &'static str {
        Side::label(self)
    }
}

impl Choices for Format {
    const ALL: &'static [Self] = &Format::ALL;

    fn label(self) -> &'static str {
        Format::label(self)
    }
}

/// A step's own camera: from where the picture of the assembly after
/// the step `step` looks at it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepCamera {
    /// The step, by its id.
    pub step: String,
    /// From where.
    pub side: Side,
}

/// The instructions' pages: how many steps each shows, how they are
/// drawn, from where, on what paper.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct InstructionsArgs {
    /// What they are the instructions of, over every page; the part's
    /// own name where empty.
    #[serde(default)]
    #[arg(label = "Title")]
    pub title: String,
    /// How many steps a page shows.
    #[arg(choice, label = "Steps")]
    pub per_page: PerPage,
    /// How the pictures are drawn.
    #[arg(choice, label = "Drawn")]
    pub drawn: Drawn,
    /// From where the pictures look at the assembly, unless a step says
    /// otherwise.
    #[arg(choice, label = "Looking from")]
    pub camera: Side,
    /// Steps with a camera of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[arg(hidden)]
    pub cameras: Vec<StepCamera>,
    /// The paper, lying.
    #[arg(choice, label = "Paper")]
    pub format: Format,
}

impl Default for InstructionsArgs {
    fn default() -> Self {
        Self {
            title: String::new(),
            per_page: PerPage::Four,
            drawn: Drawn::Shaded,
            camera: Side::IsometricFrontLeft,
            cameras: Vec::new(),
            format: Format::A4,
        }
    }
}

/// The assembly's instructions (see the [module](self)).
pub type Instructions = workpiece_core::Step<InstructionsArgs>;

/// One step of the instructions: the steps of the part it stands for
/// (a part and the pattern of it, the screws of one kind), and what it
/// puts in.
#[derive(Debug, Clone, PartialEq)]
pub struct InstructionStep {
    /// The part's steps it is, by id: the first names it.
    pub steps: Vec<String>,
    /// The placed parts it puts in, by name.
    pub placed: Vec<String>,
}

/// Whether `instance` is put in by the step `id`: its own instance, or
/// one of its copies (`id/2`).
fn by(id: &str, instance: &str) -> bool {
    instance == id
        || instance
            .strip_prefix(id)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether the step `id` puts in more of what the step `first` did: its
/// pattern (`hd_screw` then `hd_screws`) or one more of it (`bulk_screw`
/// then `bulk_screw_1`).
fn copies(first: &str, id: &str) -> bool {
    match id.strip_prefix(first) {
        Some("s") => true,
        Some(rest) => rest
            .strip_prefix('_')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())),
        None => false,
    }
}

/// The steps of the instructions of `world`, in the order of the part's
/// steps (`facts.steps`): each step that puts parts in, with the steps
/// that put in more of the same (`hd_screw` then its pattern `hd_screws`,
/// `bulk_screw` then `bulk_screw_1`): a part, then its screws, each a step.
pub fn instruction_steps(world: &World, facts: &Facts) -> Vec<InstructionStep> {
    let mut out: Vec<InstructionStep> = Vec::new();
    for (_, id) in &facts.steps {
        let placed: Vec<String> = world
            .instances
            .keys()
            .filter(|name| by(id, name))
            .cloned()
            .collect();
        if placed.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if copies(&last.steps[0], id) => {
                last.steps.push(id.clone());
                last.placed.extend(placed);
            }
            _ => out.push(InstructionStep {
                steps: vec![id.clone()],
                placed,
            }),
        }
    }
    out
}

/// How many solid bodies `world` has, its own and those of what it
/// places: the count a picture of it numbers its bodies by.
fn solids(world: &World) -> usize {
    let own = world
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == workpiece_core::world::topo::BodyKind::Solid)
        .count();
    own + world
        .instances
        .values()
        .map(|i| solids(&i.world))
        .sum::<usize>()
}

/// Of the bodies a picture of `world` meets, those of the placed parts
/// `new` (as ranges of their numbers): its own bodies first, then each
/// placed part's in the order of their names.
fn bodies_of(world: &World, new: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut at = world
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == workpiece_core::world::topo::BodyKind::Solid)
        .count();
    let mut out = Vec::new();
    for (name, instance) in &world.instances {
        let n = solids(&instance.world);
        if new.contains(name) {
            out.push(at..at + n);
        }
        at += n;
    }
    out
}

/// What step `k` (from 1) of the instructions says it puts in: each kind
/// of part once, by what the parts list calls it (a standard part by its
/// designation), with how many.
fn caption(k: usize, step: &InstructionStep, facts: &Facts, world: &World) -> String {
    let mut kinds: Vec<(String, usize)> = Vec::new();
    let first = &step.placed[0];
    let call = |name: &String| {
        facts
            .placed
            .get(name)
            .cloned()
            .or_else(|| {
                world
                    .instances
                    .get(name)
                    .and_then(|i| i.world.designation.clone())
            })
            .unwrap_or_else(|| name.clone())
    };
    for name in &step.placed {
        // (A copy, `pattern/2`, is called as what the step put in first: what it copies.)
        let called = match facts.placed.get(name) {
            Some(called) => called.clone(),
            None if name.contains('/') => call(first),
            None => call(name),
        };
        match kinds.iter_mut().find(|(c, _)| *c == called) {
            Some((_, n)) => *n += 1,
            None => kinds.push((called, 1)),
        }
    }
    let said: Vec<String> = kinds
        .into_iter()
        .map(|(called, n)| match n {
            1 => called,
            n => format!("{n} × {called}"),
        })
        .collect();
    format!("{k}   {}", said.join(", "))
}

impl InstructionsArgs {
    /// The pages, laid out: of `world` (the assembly as the steps
    /// before this one leave it), its steps as `facts` says.
    pub fn pages(&self, world: &World, facts: &Facts) -> Vec<lay::Page> {
        let steps = instruction_steps(world, facts);
        // The assembly after each step: what the steps up to it put in.
        let mut worlds: Vec<World> = Vec::new();
        let mut shown: Vec<&str> = Vec::new();
        for step in &steps {
            shown.extend(step.placed.iter().map(String::as_str));
            let mut after = world.clone();
            after
                .instances
                .retain(|name, _| shown.contains(&name.as_str()));
            after.joints.clear();
            after.couplings.clear();
            worlds.push(after);
        }
        let pictures: Vec<StepPicture<'_>> = steps
            .iter()
            .zip(&worlds)
            .enumerate()
            .map(|(k, (step, after))| {
                let side = self
                    .cameras
                    .iter()
                    .find(|c| step.steps.contains(&c.step))
                    .map_or(self.camera, |c| c.side);
                StepPicture {
                    caption: caption(k + 1, step, facts, world),
                    world: after,
                    basis: side.basis(),
                    key: Some(format!("{}:{}", k, step.steps[0])),
                    new: bodies_of(after, &step.placed),
                }
            })
            .collect();
        let title = if self.title.is_empty() {
            facts.name.clone()
        } else {
            self.title.clone()
        };
        let style = match self.drawn {
            Drawn::Shaded => PictureStyle::Shaded,
            Drawn::Lines => PictureStyle::Lines,
            Drawn::Wireframe => PictureStyle::Wireframe,
        };
        let (long, short) = self.format.sides();
        lay::pages(
            &title,
            &pictures,
            self.per_page.count(),
            style,
            [long, short],
        )
    }
}

impl Operation for InstructionsArgs {
    const KIND: &'static str = "Instructions";
    /// Which page shows while it is edited (from 0).
    type EditState = usize;

    fn make<'a>(&'a self, _id: &'a str, _: &dyn Builder) -> anyhow::Result<Made<'a>> {
        Ok(Made::default())
    }

    fn summary(&self) -> String {
        format!(
            "{}, {}, {}",
            self.per_page.label(),
            self.drawn.label(),
            self.format.label()
        )
    }

    /// Its pages show in place of the model, one at a time, the fields
    /// over them and a PDF of all of them to write.
    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        page: &usize,
    ) -> EditVisualization<Edit<Self, usize>> {
        let facts = context.parts.facts();
        let pages = Rc::new(self.pages(context.world, &facts));
        let at = (*page).min(pages.len().saturating_sub(1));
        let fields: Vec<Widget<Edit<Self, usize>>> =
            workpiece_core::Arguments::fields(self, context)
                .into_iter()
                .map(|w| w.map(Edit::args))
                .collect();
        let count = pages.len();
        let turn = HBox::new(vec![
            Button::new("◀", move || Edit::state(at.saturating_sub(1))).into(),
            Widget::Label(Label::new(
                "Page",
                format!("{} / {count}", at + 1),
                Mood::Plain,
            )),
            Button::new("▶", move || {
                Edit::state((at + 1).min(count.saturating_sub(1)))
            })
            .into(),
        ]);
        let mut shown = EditVisualization::new(
            VBox::new(fields.into_iter().chain([turn.into()]).collect()),
            BTreeMap::new(),
        );
        shown.placement = Placement::Workbench;
        let laid = &pages[at];
        let mut board = Board::new(laid.size, Rc::new(crate::bench::ink_of(laid)), |_| None);
        let all = pages.clone();
        board.exports = vec![Export {
            label: "PDF",
            extension: "pdf",
            write: Rc::new(move || {
                let sheets: Vec<&lay::Page> = all.iter().collect();
                Ok(lay::pdf_pages(&sheets))
            }),
        }];
        shown.board = Some(board);
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use workpiece_core::world::Instance;

    #[test]
    fn a_part_and_its_screws_are_steps_of_their_own_and_a_pattern_goes_with_its_first() {
        let mut world = World::new();
        let part = Arc::new(World::new());
        for name in [
            "housing",
            "cover",
            "cover_screw",
            "cover_screws/2",
            "cover_screws/3",
            "bolt",
            "bolt_1",
        ] {
            world.instances.insert(
                name.into(),
                Instance {
                    pose: workpiece_core::Pose::IDENTITY,
                    world: part.clone(),
                    fixed: true,
                },
            );
        }
        let facts = Facts {
            steps: [
                "housing",
                "section",
                "cover",
                "cover_screw",
                "cover_screws",
                "bolt",
                "bolt_1",
            ]
            .map(|id| ("AddPart", id.to_owned()))
            .to_vec(),
            ..Facts::default()
        };
        let steps = instruction_steps(&world, &facts);
        let firsts: Vec<&str> = steps.iter().map(|s| s.steps[0].as_str()).collect();
        assert_eq!(firsts, ["housing", "cover", "cover_screw", "bolt"]);
        assert_eq!(
            steps[2].placed.len(),
            3,
            "the screw and its pattern's copies"
        );
        assert_eq!(caption(3, &steps[2], &facts, &world), "3   3 × cover_screw");
        // The pages: four steps on one page of four.
        let pages = InstructionsArgs::default().pages(&world, &facts);
        assert_eq!(pages.len(), 1);
    }
}

//! Pictures of the options of a list that have a model: the parts of the
//! standard part catalogue. Taken of those in sight only, the ones asked
//! for last first, beside the interface where there are threads, else one
//! a frame; the ones not looked at for longest are let go.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

use eframe::egui;
use workpiece_core::widgets::Modelled;
use workpiece_ui::preview;

/// How many pictures are kept.
const KEPT: usize = 200;
/// How long one picture takes, at most, after its first ray a pixel.
const TIME: std::time::Duration = std::time::Duration::from_millis(60);
/// How many rays a pixel gets, at most.
const SAMPLES: usize = 48;

/// The pixels of a picture of `model`; nothing where it cannot be made.
fn take(model: &Modelled) -> Option<Vec<u8>> {
    // (One that breaks as it is made has no picture, like one that fails.)
    let cancel = workpiece_part::Cancel::new();
    let made = cancel.run(|| {
        let world = (model.make)().ok()?;
        let library = crate::files::library().unwrap_or_default();
        let started = web_time::Instant::now();
        preview::shot(
            &world,
            &library,
            &preview::Taking::new([preview::WIDTH, preview::HEIGHT], SAMPLES),
            &|| started.elapsed() < TIME,
        )
    });
    made.ok().flatten()
}

/// What is known of a model's picture.
enum Known {
    /// It is being taken.
    Coming,
    /// It has none.
    Nothing,
    /// The picture.
    Picture(egui::TextureHandle),
}

/// A model's key with the pixels of its picture, if it has one.
type Taken = (String, Option<Vec<u8>>);

/// The pictures of models, by their keys.
pub struct Pictures {
    known: HashMap<String, (u64, Known)>,
    jobs: Option<mpsc::Sender<Modelled>>,
    results: (mpsc::Sender<Taken>, mpsc::Receiver<Taken>),
    /// Whether one is being taken: the next is chosen when it is done, of
    /// those in sight then.
    busy: bool,
}

impl Default for Pictures {
    fn default() -> Self {
        let results = mpsc::channel();
        let jobs = workpiece_core::HAS_THREADS.then(|| {
            let (jobs, todo) = mpsc::channel::<Modelled>();
            let done = results.0.clone();
            std::thread::spawn(move || {
                for model in todo {
                    let pixels = take(&model);
                    if done.send((model.key, pixels)).is_err() {
                        break;
                    }
                }
            });
            jobs
        });
        Self {
            known: HashMap::new(),
            jobs,
            results,
            busy: false,
        }
    }
}

impl Pictures {
    /// Those of the application `ctx` is of.
    pub fn of(ctx: &egui::Context) -> Arc<Mutex<Pictures>> {
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Arc<Mutex<Pictures>>>(egui::Id::new("model pictures"))
                .clone()
        })
    }

    /// The pictures of `models`, those in sight now, as far as they are
    /// there (`None` while one is not, or where there is none): one more is
    /// taken.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        models: &[Modelled],
    ) -> Vec<Option<egui::TextureHandle>> {
        while let Ok((key, pixels)) = self.results.1.try_recv() {
            self.busy = false;
            let known = pixels.map_or(Known::Nothing, |rgba| {
                let size = [preview::WIDTH, preview::HEIGHT];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                let options = egui::TextureOptions::LINEAR
                    .with_mipmap_mode(Some(egui::TextureFilter::Linear));
                Known::Picture(ctx.load_texture(format!("model {key}"), image, options))
            });
            self.known.insert(key, (0, known));
        }
        let now = ctx.cumulative_frame_nr();
        let shown = models
            .iter()
            .map(|model| {
                let (seen, known) = self.known.get_mut(&model.key)?;
                *seen = now;
                match known {
                    Known::Picture(texture) => Some(texture.clone()),
                    Known::Coming | Known::Nothing => None,
                }
            })
            .collect();
        if !self.busy
            && let Some(next) = models.iter().find(|m| !self.known.contains_key(&m.key))
        {
            self.busy = true;
            self.known.insert(next.key.clone(), (now, Known::Coming));
            match &self.jobs {
                Some(jobs) => {
                    let _ = jobs.send(next.clone());
                }
                None => {
                    let pixels = take(next);
                    let _ = self.results.0.send((next.key.clone(), pixels));
                }
            }
        }
        if self.busy {
            // (It shows, and the next is taken, as soon as it is there.)
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        if self.known.len() > KEPT {
            let old = self
                .known
                .iter()
                .filter(|(_, (seen, known))| *seen < now && !matches!(known, Known::Coming))
                .min_by_key(|(_, (seen, _))| *seen)
                .map(|(key, _)| key.clone());
            if let Some(old) = old {
                self.known.remove(&old);
            }
        }
        shown
    }

    /// Whether the model of `key` was looked at and has no picture.
    pub fn none(&self, key: &str) -> bool {
        matches!(self.known.get(key), Some((_, Known::Nothing)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_the_catalogue_has_a_picture() {
        use workpiece_core::Widget;
        let world = Arc::new(workpiece_core::World::new());
        let cache = workpiece_core::Cache::default();
        let context = workpiece_core::EditContext::standalone(&world, &cache);
        let edit = workpiece_core::Operation::visualize_edit(
            &workpiece_ops_standard::StandardPartArgs::default(),
            &context,
            &Default::default(),
        );
        let mut models = Vec::new();
        edit.dialog.visit(&mut |w| {
            if let Widget::Choice(c) = w
                && let Some(of) = &c.models
            {
                // The first size of each kind.
                let mut last = String::new();
                for (i, label) in c.options.iter().enumerate() {
                    let kind: String = label.chars().take(12).collect();
                    if kind != last {
                        models.push(of(i));
                        last = kind;
                    }
                }
            }
        });
        assert!(models.len() > 10, "{}", models.len());
        let failed: Vec<String> = std::thread::scope(|s| {
            let taken: Vec<_> = models
                .chunks(models.len().div_ceil(8))
                .map(|some| {
                    let some = some.to_vec();
                    s.spawn(move || {
                        some.iter()
                            .filter(|m| {
                                // (Something is in it: not all of one colour.)
                                take(m).is_none_or(|p| {
                                    p.as_chunks::<4>().0.iter().all(|c| c[..] == p[..4])
                                })
                            })
                            .map(|m| m.key.clone())
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            taken
                .into_iter()
                .flat_map(|t| t.join().expect("no panic"))
                .collect()
        });
        assert!(failed.is_empty(), "no picture of {failed:?}");
    }
}

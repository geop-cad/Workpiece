//! Renders a part file without a window: `cargo run --release -p
//! workpiece-ui --example picture -- part.wpc out.png [samples]` (the
//! parts it places read beside the files that place them).
//! The picture is the part's last Render step, or, if it has none, one
//! as a Render step starts out, from the front right; the materials
//! are those of `materials.json` in the working directory.

use workpiece_core::world::Visibility;
use workpiece_ops_appearance::{Render, Shot};
use workpiece_part::{Library, Part, Workspace};
use workpiece_ui::model::Camera;
use workpiece_ui::view::{camera, camera_of, lighting, scene};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = || anyhow::anyhow!("picture <part.wpc> <out.png> [samples]");
    let path = args.next().ok_or_else(usage)?;
    let out = args.next().ok_or_else(usage)?;
    let part = Part::from_text(&std::fs::read_to_string(&path)?)?;
    let mut shot = part
        .program
        .iter()
        .rev()
        .find_map(|op| op.downcast_ref::<Render>())
        .map_or_else(Shot::default, |render| render.args.clone());
    if let Some(samples) = args.next() {
        shot.samples = samples.parse()?;
    }
    // (And the parts it places, each read beside the file that places it.)
    let parts =
        workpiece_part::file_set::read_placed(&path, Some(part.read_at(&path)), &|_| false)?;
    let mut workspace = Workspace::new(parts);
    if let Ok(text) = std::fs::read_to_string(workpiece_part::LIBRARY_FILE) {
        workspace.library = Library::from_text(&text)?;
    }
    let mut world = workspace.build(&path)?;
    // (Posed as PICTURE_POSE says: "joint=deg,joint=deg", the joints by the steps that made them.)
    if let Ok(said) = std::env::var("PICTURE_POSE") {
        let mut at = std::collections::BTreeMap::new();
        for item in said.split(',').filter(|s| !s.is_empty()) {
            let (name, deg) = item.split_once('=').ok_or_else(usage)?;
            at.insert(name.trim().to_owned(), deg.trim().parse::<f64>()?);
        }
        world = std::sync::Arc::new(workpiece_ops_instances::assembly::posed(&world, &at).0);
    }
    // (Without the placed parts whose names start with what PICTURE_HIDE says, comma by comma:
    // to see inside an assembly — its covers off, say.)
    if let Ok(said) = std::env::var("PICTURE_HIDE") {
        let hide: Vec<&str> = said
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let mut shown = (*world).clone();
        // (Emptied, not taken out: a cable fastened to one still lies where it did.)
        for (name, instance) in &mut shown.instances {
            if hide.iter().any(|h| name.starts_with(h)) {
                instance.world = std::sync::Arc::new(workpiece_core::World::new());
            }
        }
        world = std::sync::Arc::new(shown);
    }
    let visibility = Visibility {
        shades: workspace.library.shades(),
        ..Visibility::placed(&world, &Default::default())
    };
    let traced = scene(&world, &visibility, &workspace.library);
    if std::env::var("PICTURE_BOUNDS").is_ok() {
        eprintln!("bounds {:?}", traced.bounds());
    }
    // From where it was taken, or looking at all of it.
    let from = match &shot.view {
        Some(view) => camera_of(view),
        None => {
            let (lo, hi) = traced.bounds().unwrap_or_default();
            let fov_y = 30f32.to_radians();
            Camera {
                target: (lo + hi) / 2.0,
                distance: (hi - lo).length() * 0.62 / libm::tanf(fov_y / 2.0),
                fov_y,
                orthographic: false,
                ..Camera::default()
            }
        }
    };
    // (Or from where the environment says: PICTURE_FROM the direction to the eye, x,y,z;
    // PICTURE_AT what it looks at, x,y,z; PICTURE_DISTANCE how far.)
    let numbers = |name: &str| -> Option<Vec<f32>> {
        let text = std::env::var(name).ok()?;
        text.split(',').map(|n| n.trim().parse().ok()).collect()
    };
    let mut from = from;
    if let Some(v) = numbers("PICTURE_FROM").filter(|v| v.len() == 3) {
        let back = glam::Vec3::new(v[0], v[1], v[2]).normalize();
        let up = glam::Vec3::Z;
        let x = up.cross(back).normalize();
        let y = back.cross(x);
        from.rotation = glam::Quat::from_mat3(&glam::Mat3::from_cols(x, y, back));
    }
    if let Some(v) = numbers("PICTURE_AT").filter(|v| v.len() == 3) {
        from.target = glam::Vec3::new(v[0], v[1], v[2]);
    }
    if let Some(v) = numbers("PICTURE_DISTANCE").filter(|v| v.len() == 1) {
        from.distance = v[0];
    }
    let (camera, lighting) = (camera(&from, &traced), lighting(&shot));
    let mut film = workpiece_render::Film::new(shot.width, shot.height);
    let started = std::time::Instant::now();
    for _ in 0..shot.samples {
        workpiece_render::pass(&traced, &camera, &lighting, &mut film);
    }
    println!("{} samples in {:?}", shot.samples, started.elapsed());
    let file = std::io::BufWriter::new(std::fs::File::create(&out)?);
    let mut encoder = png::Encoder::new(file, shot.width as u32, shot.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&film.rgba())?;
    Ok(())
}

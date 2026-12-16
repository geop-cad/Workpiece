//! Pictures of what was built: shaded and traced, of a part from its
//! sides, and its assembly instructions as a film.

use crate::{engine, report::workspace_of};
use anyhow::{Context, bail};
use workpiece_core::World;
use workpiece_core::files;
use workpiece_part::Part;

/// The assembly instructions `args` of `world` as a film, written to
/// `out` (an .mp4, by ffmpeg, which has to be on the PATH): each step's
/// parts coming in, their captions under the picture.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn film(
    args: &workpiece_ops_drawing::InstructionsArgs,
    world: &workpiece_core::World,
    facts: &workpiece_core::operation::Facts,
    out: &str,
    say: &dyn Fn(&str),
) -> anyhow::Result<()> {
    use std::io::Write;
    let how = workpiece_ops_drawing::video::Film::default();
    let steps = args.film_steps(world, facts, true);
    let frames = std::env::temp_dir().join(format!("workpiece-film-{}.rgb", std::process::id()));
    let mut file = std::io::BufWriter::new(std::fs::File::create(&frames)?);
    let started = web_time::Instant::now();
    let mut count = 0usize;
    let (said, ways) = workpiece_ops_drawing::video::film(&steps, &how, &mut |rgb| {
        let _ = file.write_all(rgb);
        count += 1;
    });
    file.flush()?;
    drop(file);
    // The captions, as subtitles burnt into the picture (an ASS file, so
    // that they stand where they are put, in the frame's own pixels).
    let subs = std::env::temp_dir().join(format!("workpiece-film-{}.ass", std::process::id()));
    let time = |frame: usize| {
        let cs = frame as u64 * 100 / u64::from(how.fps);
        format!(
            "{}:{:02}:{:02}.{:02}",
            cs / 360_000,
            cs / 6000 % 60,
            cs / 100 % 60,
            cs % 100
        )
    };
    let mut text = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\nWrapStyle: 2\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, OutlineColour, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV\n\
         Style: Step,DejaVu Sans,{},&H00262420,&H00FFFFFF,1,0,0,7,{},{},{}\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Text\n",
        how.width,
        how.height,
        how.band * 4 / 10,
        how.band / 2,
        how.band / 2,
        how.band * 3 / 10
    );
    for s in &said {
        let line = s.text.replace(['\n', '{', '}'], " ");
        text += &format!("Dialogue: 0,{},{},Step,{line}\n", time(s.from), time(s.to));
    }
    std::fs::write(&subs, text)?;
    let filter = format!(
        "ass='{}'",
        subs.display()
            .to_string()
            .replace('\\', "/")
            .replace(':', "\\:")
    );
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
        ])
        .arg(format!("{}x{}", how.width, how.height))
        .args(["-r", &how.fps.to_string(), "-i"])
        .arg(&frames)
        .args([
            "-vf",
            &filter,
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "22",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .status()
        .context("running ffmpeg (is it on the PATH?)")?;
    let _ = std::fs::remove_file(&frames);
    let _ = std::fs::remove_file(&subs);
    anyhow::ensure!(status.success(), "ffmpeg could not write {out}");
    let clashing: Vec<String> = ways
        .iter()
        .flat_map(|(caption, ways)| {
            ways.iter()
                .filter(|w| !w.clashes.is_empty())
                .map(move |w| format!("{caption}: {}", w.part))
        })
        .collect();
    if !clashing.is_empty() {
        say!(
            say,
            "film {out}: {} parts go through something on their way in (workpiece check says what): {}",
            clashing.len(),
            clashing.join("; ")
        );
    }
    say!(
        say,
        "film {out}: {} steps, {count} frames ({:.1} s) in {:.1} s",
        steps.len(),
        count as f64 / f64::from(how.fps),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// Traces a picture of `world` (made of what `library` has) into the
/// PNG file `file`: `size` pixels, all of the model in view from the
/// front right and above, on a floor that catches its shadow; as many
/// as `samples` rays a pixel, as long as `seconds` allow (one at
/// least). How many each pixel got.
pub(crate) fn traced(
    world: &World,
    library: &workpiece_part::Library,
    file: &str,
    size: [usize; 2],
    (samples, seconds): (usize, f64),
    from: Option<(glam::Vec3, glam::Vec3)>,
    framed: Option<(glam::Vec3, glam::Vec3)>,
) -> anyhow::Result<usize> {
    let taking = workpiece_ui::preview::Taking {
        ground: true,
        from,
        framed,
        ..workpiece_ui::preview::Taking::new(size, samples)
    };
    let started = web_time::Instant::now();
    let passes = std::cell::Cell::new(1);
    let more = || {
        let more = started.elapsed().as_secs_f64() < seconds;
        passes.set(passes.get() + usize::from(more));
        more
    };
    let rgba = workpiece_ui::preview::shot(world, library, &taking, &more)
        .context("there is no body to take a picture of")?;
    files::write(
        file,
        encoded(&rgb_of(&rgba), size, Some(png::Compression::High))?,
    )?;
    Ok(passes.get().min(samples.max(1)))
}

/// Where a picture of a part is taken from: the direction towards the
/// eye and which way is up; `None` from the front right and above.
pub fn side(name: &str) -> anyhow::Result<Option<(glam::Vec3, glam::Vec3)>> {
    use glam::Vec3;
    Ok(match name {
        "iso" => None,
        "front" => Some((Vec3::NEG_Y, Vec3::Z)),
        "back" => Some((Vec3::Y, Vec3::Z)),
        "left" => Some((Vec3::NEG_X, Vec3::Z)),
        "right" => Some((Vec3::X, Vec3::Z)),
        "top" => Some((Vec3::Z, Vec3::Y)),
        "bottom" => Some((Vec3::NEG_Z, Vec3::NEG_Y)),
        _ => bail!("no side {name:?}: iso, front, back, left, right, top or bottom"),
    })
}

/// A shaded picture of `world` from `from` (see [`side`]), `size`
/// pixels with `samples` rays a pixel, as PNG; none if it has no body.
pub fn picture(
    world: &World,
    library: &workpiece_part::Library,
    from: Option<(glam::Vec3, glam::Vec3)>,
    size: [usize; 2],
    samples: usize,
) -> anyhow::Result<Option<Vec<u8>>> {
    let taking = workpiece_ui::preview::Taking {
        from,
        ..workpiece_ui::preview::Taking::new(size, samples)
    };
    match workpiece_ui::preview::shot(world, library, &taking, &|| true) {
        Some(rgba) => Ok(Some(encoded(&rgb_of(&rgba), size, None)?)),
        None => Ok(None),
    }
}

/// A shaded picture of the part file at `path` (and what it places,
/// beside it) as it builds, from the side `side` (see [`side`]), as PNG.
pub fn picture_of_part(
    path: &str,
    side_named: &str,
    size: [usize; 2],
    samples: usize,
) -> anyhow::Result<Vec<u8>> {
    let from = side(side_named)?;
    let part = Part::from_text(&files::read_to_string(path)?)
        .with_context(|| format!("reading {path}"))?;
    let workspace = std::sync::Arc::new(workspace_of(path, part)?);
    let built = engine().build(
        &workspace,
        path,
        None,
        &|_| true,
        &workpiece_part::Cancel::new(),
    )?;
    picture(&built.world, &workspace.library, from, size, samples)?
        .context("the part has no body to take a picture of yet")
}

/// RGBA pixels as RGB.
fn rgb_of(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect()
}

/// RGB pixels of `size` as a PNG file.
fn encoded(
    rgb: &[u8],
    size: [usize; 2],
    compression: Option<png::Compression>,
) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size[0] as u32, size[1] as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    if let Some(compression) = compression {
        encoder.set_compression(compression);
    }
    encoder.write_header()?.write_image_data(rgb)?;
    Ok(bytes)
}

/// Pictures of `world` from four sides, written into `dir`: their
/// paths.
pub(crate) fn pictures(
    world: &World,
    library: &workpiece_part::Library,
    dir: &str,
) -> anyhow::Result<Vec<String>> {
    let size = [640, 480];
    let views = ["iso", "front", "top", "right"];
    let shoot = |name: &str| -> anyhow::Result<Option<Vec<u8>>> {
        picture(world, library, side(name)?, size, 48)
    };
    // (The four at once, each on a thread of its own, where there are
    // threads.)
    let shots: Vec<anyhow::Result<Option<Vec<u8>>>> = match workpiece_core::HAS_THREADS {
        false => views.iter().map(|name| shoot(name)).collect(),
        true => std::thread::scope(|scope| {
            let handles: Vec<_> = views
                .iter()
                .map(|name| scope.spawn(move || shoot(name)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Ok(None)))
                .collect()
        }),
    };
    let mut written = Vec::new();
    for (name, shot) in views.into_iter().zip(shots) {
        let Some(png) = shot? else {
            continue;
        };
        let path = format!("{dir}/{name}.png");
        files::write(&path, png)?;
        written.push(path);
    }
    Ok(written)
}

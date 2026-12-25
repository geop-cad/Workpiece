//! The readers of the kinds of files, and which one a file is for.
//!
//! cadmpeg has a catalogue of its own, which ties to each reader its
//! writer, its checks and its reports: all of that would be in the
//! application, never used. Here is only what reads.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use cadmpeg_core::decode::{DecodeArena, DecodeContext, DecodePolicy, View, WholeInput};
use cadmpeg_core::{CodecError, ReadSeek};
use cadmpeg_ir::DecodeOptions;
use cadmpeg_ir::codec::{Codec, Confidence, DecodeFailure, DecodeResult};

/// What a kind of file is read with.
pub struct Reader {
    /// How sure it is that a file which begins so is of its kind.
    detect: fn(&DecodeContext<'_>, View<'_>) -> Result<Confidence, CodecError>,
    /// The same, of all of the file.
    detect_whole: fn(&DecodeContext<'_>, WholeInput<'_>) -> Result<Confidence, CodecError>,
    /// Reads a file.
    pub decode: fn(&mut dyn ReadSeek, &DecodeOptions) -> Result<DecodeResult, DecodeFailure>,
}

macro_rules! reader {
    ($codec:expr) => {
        Reader {
            detect: |ctx, prefix| $codec.detect(ctx, prefix),
            detect_whole: |ctx, input| $codec.detect_whole(ctx, input),
            decode: |file, options| $codec.decode(file, options),
        }
    };
}

/// Every kind of file that can be read.
const READERS: &[Reader] = &[
    #[cfg(feature = "sldprt")]
    reader!(cadmpeg_codec_sldprt::SldprtCodec),
    #[cfg(feature = "f3d")]
    reader!(cadmpeg_codec_f3d::F3dCodec),
    #[cfg(feature = "inventor")]
    reader!(cadmpeg_codec_inventor::InventorCodec),
    #[cfg(feature = "nx")]
    reader!(cadmpeg_codec_nx::NxCodec),
    #[cfg(feature = "creo")]
    reader!(cadmpeg_codec_creo::CreoCodec),
    #[cfg(feature = "catia")]
    reader!(cadmpeg_codec_catia::CatiaCodec),
    #[cfg(feature = "solidedge")]
    reader!(cadmpeg_codec_solidedge::SolidEdgeCodec),
    #[cfg(feature = "fcstd")]
    reader!(cadmpeg_codec_freecad::FcstdCodec),
    #[cfg(feature = "onshape")]
    reader!(cadmpeg_codec_onshape::OnshapeCodec::new(|ctx, view| {
        cadmpeg_ir::codec::CodecBackend::decode_impl(
            &cadmpeg_codec_step::StepCodec::default(),
            ctx,
            view,
        )
    })),
];

/// How much of the beginning of a file its kind is told by.
const PREFIX: u64 = 128 * 1024;

/// What `file` is to be read with, by what is in it; `None` if it is of
/// no kind that can be read.
pub fn of(file: &mut File, policy: &DecodePolicy) -> anyhow::Result<Option<&'static Reader>> {
    let mut prefix = Vec::new();
    file.by_ref().take(PREFIX).read_to_end(&mut prefix)?;
    file.seek(SeekFrom::Start(0))?;
    let arena = DecodeArena::new();
    let (ctx, _) = DecodeContext::from_root_bytes(&[], &arena, policy)?;
    let begins = View::over_retained(&prefix);
    let (mut found, sure) = surest(|r| (r.detect)(&ctx, begins))?;
    // (Of an archive the beginning may say little: what is in it says
    // more, and that is listed at its end.)
    if sure <= Confidence::Low {
        let listed = match cadmpeg_container::ArchiveSnapshot::detection_image(&ctx, file) {
            Err(e @ CodecError::ResourceLimit(_)) => return Err(e.into()),
            listed => listed.ok().flatten(),
        };
        if let Some(listed) = listed {
            let (by_list, _) = surest(|r| (r.detect)(&ctx, View::over_retained(&listed)))?;
            if !by_list.is_empty() {
                found = by_list;
            }
        }
    }
    if found.is_empty()
        && let Some(whole) = WholeInput::of_source(begins, file)?
    {
        (found, _) = surest(|r| (r.detect_whole)(&ctx, whole))?;
    }
    anyhow::ensure!(found.len() < 2, "it could be of more than one kind of file");
    Ok(found.first().copied())
}

/// The readers that `judge` is surest of, and how sure: more than one if
/// it is as sure of each.
fn surest(
    judge: impl Fn(&Reader) -> Result<Confidence, CodecError>,
) -> Result<(Vec<&'static Reader>, Confidence), CodecError> {
    let (mut found, mut most) = (Vec::new(), Confidence::No);
    for reader in READERS {
        let sure = match judge(reader) {
            // (What cannot be made sense of is not of its kind.)
            Err(e @ (CodecError::Io(_) | CodecError::ResourceLimit(_))) => return Err(e),
            sure => sure.unwrap_or(Confidence::No),
        };
        if sure > most {
            (found, most) = (Vec::new(), sure);
        }
        if sure == most && sure > Confidence::No {
            found.push(reader);
        }
    }
    Ok((found, most))
}

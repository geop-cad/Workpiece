//! The readers of the kinds of files, and which one a file is for.
//!
//! cadmpeg has a catalogue of its own, which ties to each reader its
//! writer, its checks and its reports: all of that would be in the
//! application, never used. Here is only what reads.

use std::fs::File;
use std::io::{Seek, SeekFrom};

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
const PREFIX: usize = 128 * 1024;

/// What `file` is to be read with, by what is in it; `None` if it is of
/// no kind that can be read.
pub fn of(file: &mut File, policy: &DecodePolicy) -> anyhow::Result<Option<&'static Reader>> {
    let arena = DecodeArena::new();
    let (ctx, _) = DecodeContext::from_root_bytes(&[], &arena, policy)?;
    // (Of a compound file, which SolidWorks wrote up to 2014 and Inventor
    // still does, this goes on to the list of what is in it, wherever in
    // the file that is.)
    let prefix = cadmpeg_container::compound::read_detection_prefix(&ctx, file, PREFIX)?;
    file.seek(SeekFrom::Start(0))?;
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

#[cfg(all(test, feature = "sldprt"))]
mod tests {
    use super::*;
    use cadmpeg_core::decode::ResourceLimits;
    use std::io::Write;

    /// A compound file, as SolidWorks wrote up to 2014, that lists what
    /// is in it (one empty stream) in its last sector of 300.
    fn listed_at_the_end(stream: &str) -> Vec<u8> {
        const SECTOR: usize = 512;
        const SECTORS: usize = 300;
        const END: u32 = 0xffff_fffe;
        const FREE: u32 = 0xffff_ffff;
        const TABLE: u32 = 0xffff_fffd;
        fn put(at: &mut [u8], v: u32) {
            at[..4].copy_from_slice(&v.to_le_bytes());
        }
        let mut file = vec![0_u8; SECTOR * (1 + SECTORS)];
        file[..8].copy_from_slice(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
        for (at, v) in [(24, 0x3e_u16), (26, 3), (28, 0xfffe), (30, 9), (32, 6)] {
            file[at..at + 2].copy_from_slice(&v.to_le_bytes());
        }
        let last = SECTORS as u32 - 1;
        for (at, v) in [(44, 3), (48, last), (56, 4096), (60, END), (68, END)] {
            put(&mut file[at..], v);
        }
        // Three sectors say what follows each sector.
        for k in 0..109 {
            put(&mut file[76 + 4 * k..], if k < 3 { k as u32 } else { FREE });
        }
        for k in 0..3 * SECTOR / 4 {
            let next = match k {
                0..3 => TABLE,
                k if k == SECTORS - 1 => END,
                _ => FREE,
            };
            put(&mut file[SECTOR + 4 * k..], next);
        }
        let list = SECTOR * SECTORS;
        for (k, (name, kind, child)) in [("Root Entry", 5, 1), (stream, 2, FREE)]
            .into_iter()
            .enumerate()
        {
            let entry = &mut file[list + 128 * k..][..128];
            let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            entry[..wide.len()].copy_from_slice(&wide);
            entry[64] = wide.len() as u8 + 2;
            (entry[66], entry[67]) = (kind, 1);
            for (at, v) in [(68, FREE), (72, FREE), (76, child), (116, END)] {
                put(&mut entry[at..], v);
            }
        }
        file
    }

    fn known(bytes: &[u8]) -> bool {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(bytes).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        let policy = DecodePolicy {
            limits: ResourceLimits::desktop(),
        };
        of(&mut file, &policy).unwrap().is_some()
    }

    #[test]
    fn an_old_solidworks_file_is_known_wherever_it_lists_what_is_in_it() {
        assert!(known(&listed_at_the_end("ISolidWorksInformation")));
        assert!(!known(&listed_at_the_end("Something else")));
    }
}

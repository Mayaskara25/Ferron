//! Containers and video bitstreams parsed for file previews.

pub mod annexb;
pub mod audio;
pub mod avi;
pub mod av1;
pub mod dxva_av1;
pub mod bits;
pub mod flac;
pub mod dpb;
pub mod h264;
pub mod h264_dpb;
pub mod hevc;
pub mod container;
pub mod mkv;
pub mod mp4;
pub mod mpeg2;
pub mod ps;
pub mod ts;
pub mod mxf;
pub mod nal;
pub mod dnx;
pub mod dnxtables;
pub mod prores;
pub mod resample;
pub mod slice;

pub mod dxva;
pub mod dxva_h264;
pub mod dxva_vp9;
pub mod vp9;
pub mod dxva_mpeg2;

/// Errors from reading a file.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The file breaks the format (a box runs past its parent, a table is cut short, …).
    #[error("invalid file: {0}")]
    Invalid(&'static str),
    /// Valid, but something this reader doesn't handle yet.
    #[error("not supported yet: {0}")]
    Unsupported(&'static str),
    /// The graphics driver refused something.
    #[error("GPU: {0}")]
    Gpu(String),
}

pub type Result<T> = std::result::Result<T, Error>;

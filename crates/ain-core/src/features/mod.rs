//! What the island shows: each feature owns its state and background threads, and hands the app
//! a handle to read and control it. Features that read the OS keep one backend per platform
//! beside them (`windows.rs`, `linux.rs`) behind a small trait; where none exists, the feature
//! reports "unsupported" instead of failing.

pub mod clipboard;
#[cfg(feature = "speech")]
pub mod cockpit;
#[cfg(feature = "speech")]
pub mod dictation;
pub mod media;
pub mod palette;
#[cfg(feature = "speech")]
pub mod persona;
pub mod privacy;
#[cfg(feature = "speech")]
pub mod spelling;
pub mod stats;
#[cfg(feature = "speech")]
pub mod transcript;
#[cfg(feature = "speech")]
pub mod tts;
pub mod volume;
pub mod zones;

/// A speech feature's chosen model and how far its download is, as its `ModelChanged` event carries them.
#[cfg(feature = "speech")]
pub use crate::common::{download::Status, models::ModelInfo};

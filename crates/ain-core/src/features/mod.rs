//! What the island shows: each feature owns its state and background threads, and hands the app
//! a handle to read and control it. Features that read the OS keep one backend per platform
//! beside them (`windows.rs`, `linux.rs`) behind a small trait; where none exists, the feature
//! reports "unsupported" instead of failing.

pub mod clipboard;
#[cfg(feature = "speech")]
pub mod dictation;
pub mod media;
#[cfg(feature = "speech")]
pub mod persona;
pub mod privacy;
pub mod stats;
#[cfg(feature = "speech")]
pub mod tts;
pub mod volume;

#[cfg(feature = "speech")]
mod audio;
#[cfg(feature = "speech")]
mod download;
mod live;
#[cfg(feature = "speech")]
mod microphone;
#[cfg(feature = "speech")]
mod models;
#[cfg(feature = "speech")]
mod speakers;
mod worker;

/// A speech feature's chosen model and how far its download is, as its `ModelChanged` event carries them.
#[cfg(feature = "speech")]
pub use self::{download::Status, models::ModelInfo};

#[cfg(feature = "speech")]
use std::sync::{Mutex, MutexGuard};

/// A poisoned lock still holds usable audio or state: carry on with it.
#[cfg(feature = "speech")]
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

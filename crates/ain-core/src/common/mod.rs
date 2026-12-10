//! Building blocks several features share: audio devices, model downloads, background workers,
//! live state, the selection and text delivery. They know no feature; features build on them.
//! Below them sits `platform` (OS helpers); above them, `features`.

#[cfg(feature = "speech")]
pub mod audio;
pub mod delivery;
#[cfg(feature = "speech")]
pub mod download;
pub mod live;
#[cfg(feature = "speech")]
pub mod microphone;
#[cfg(feature = "speech")]
pub mod models;
pub mod selection;
#[cfg(feature = "speech")]
pub mod speakers;
#[cfg(feature = "speech")]
pub mod speech;
pub mod worker;

use std::sync::{Mutex, MutexGuard};

/// A poisoned lock still holds usable audio or state: carry on with it.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

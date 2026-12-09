//! Which apps are using the microphone or the camera right now. Windows keeps a record of it
//! (`windows.rs`); on Linux, recording streams and open camera devices tell (`linux.rs`); macOS
//! tells which processes record, and whether a camera is on (`macos.rs`).

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::{sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};

use super::live::Live;
use crate::{Core, Event};

const POLL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub mic: Vec<String>,
    pub camera: Vec<String>,
}

/// Who uses the mic and camera now (none where the OS can't tell), sent whenever it changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageChanged(pub Option<Usage>);
impl crate::Event for UsageChanged {}

/// Whether this platform can tell at all.
const SUPPORTED: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));

/// This platform's answer, sorted and without duplicates.
fn read() -> Usage {
    #[cfg(windows)]
    return windows::read();
    #[cfg(target_os = "linux")]
    return linux::read();
    #[cfg(target_os = "macos")]
    return macos::read();
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    Usage::default()
}

/// Which apps use the microphone and the camera. `UsageChanged` says when that changes.
pub struct Privacy(Arc<Live<Option<Usage>>>);

impl Privacy {
    /// `None` where the OS doesn't report usage.
    pub fn state(&self) -> Option<Usage> {
        self.0.get()
    }
}

fn spawn(app: Core, live: Arc<Live<Option<Usage>>>) -> std::io::Result<()> {
    super::worker::spawn::<_, ()>(
        "privacy",
        POLL,
        || (),
        move |_, _| {
            let usage = Some(read());
            if live.set(usage.clone()) {
                let _ = UsageChanged(usage).emit(&app);
            }
        },
    )?;
    Ok(())
}

pub fn init(core: &Core) -> std::io::Result<Privacy> {
    let live = Arc::new(Live::default());
    if SUPPORTED {
        spawn(core.clone(), Arc::clone(&live))?;
    }
    Ok(Privacy(live))
}

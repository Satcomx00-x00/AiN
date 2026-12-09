//! The handle every feature holds: where the app keeps its files, the state each feature shares
//! between its threads and its callers, and the events they broadcast. No window: the app crate
//! (and tests) build one and call the features' functions with it.

use std::{
    any::{Any, TypeId},
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use crate::renamed::NEW_ID;

/// The app's folders. They are named after its identifier, as they were under Tauri: a user's
/// settings and downloaded models stay where they are.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    /// Files shipped beside the app (the PersonaPlex wheel).
    pub resources: PathBuf,
}

impl Paths {
    /// The real folders, or `None` on a system that has no home for them.
    pub fn system() -> Option<Self> {
        Some(Self { config: dirs::config_dir()?.join(NEW_ID), data: dirs::data_dir()?.join(NEW_ID), resources: resources() })
    }

    /// Everything under one folder: tests, and portable runs.
    pub fn under(root: &Path) -> Self {
        Self { config: root.join("config"), data: root.join("data"), resources: root.join("resources") }
    }

    pub fn pictures(&self) -> Option<PathBuf> {
        dirs::picture_dir().or_else(dirs::home_dir)
    }
}

/// Where the packaged app keeps its resources: beside the executable on Windows, in the bundle's
/// `Resources` on macOS, under `/usr/lib/ain` on Linux (beside the executable when run in place).
fn resources() -> PathBuf {
    let exe_dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default();
    if cfg!(target_os = "macos") {
        return exe_dir.parent().map_or_else(|| exe_dir.clone(), |contents| contents.join("Resources"));
    }
    let installed = Path::new("/usr/lib/ain");
    if cfg!(target_os = "linux") && installed.is_dir() { installed.to_path_buf() } else { exe_dir }
}

/// Something a feature broadcasts: listeners get every one, on the thread that emitted it.
pub trait Event: Clone + Send + Sync + 'static {
    fn emit(self, core: &Core) {
        core.emit(self);
    }

    /// Calls `listener` with every event of this type from now on, for the life of the app.
    fn listen_any(core: &Core, listener: impl Fn(&Self) + Send + Sync + 'static) {
        core.listen(listener);
    }
}

type Listener = Arc<dyn Fn(&dyn Any) + Send + Sync>;

struct Inner {
    paths: Paths,
    states: RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    listeners: RwLock<HashMap<TypeId, Vec<Listener>>>,
}

/// Cheap to clone: every clone is the same app.
#[derive(Clone)]
pub struct Core(Arc<Inner>);

impl Core {
    pub fn new(paths: Paths) -> Self {
        Self(Arc::new(Inner { paths, states: RwLock::default(), listeners: RwLock::default() }))
    }

    pub fn paths(&self) -> &Paths {
        &self.0.paths
    }

    /// Keeps `state` for the life of the app, and hands it back shared; a feature does this
    /// once, when it starts.
    pub fn manage<T: Send + Sync + 'static>(&self, state: impl Into<Arc<T>>) -> Arc<T> {
        let state: Arc<T> = state.into();
        self.0
            .states
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(TypeId::of::<T>(), Arc::clone(&state) as Arc<dyn Any + Send + Sync>);
        state
    }

    /// A feature's state, or `None` when the feature never started (it failed to, or was left out).
    pub fn try_state<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let state = self.0.states.read().unwrap_or_else(|e| e.into_inner()).get(&TypeId::of::<T>()).cloned()?;
        state.downcast().ok()
    }

    /// A feature's state, or the error its callers show when the feature isn't running.
    pub fn state<T: Send + Sync + 'static>(&self) -> crate::Res<Arc<T>> {
        self.try_state().ok_or(crate::Error::Unsupported)
    }

    pub fn emit<E: Event>(&self, event: E) {
        // Listeners run outside the lock: one may emit, or listen, in turn.
        let listeners = self.0.listeners.read().unwrap_or_else(|e| e.into_inner()).get(&TypeId::of::<E>()).cloned();
        for listener in listeners.into_iter().flatten() {
            listener(&event);
        }
    }

    pub fn listen<E: Event>(&self, listener: impl Fn(&E) + Send + Sync + 'static) {
        let erased: Listener = Arc::new(move |event| {
            if let Some(event) = event.downcast_ref() {
                listener(event);
            }
        });
        self.0.listeners.write().unwrap_or_else(|e| e.into_inner()).entry(TypeId::of::<E>()).or_default().push(erased);
    }

    /// Every event of this type from now on, as a channel: what a window awaits to redraw.
    pub fn watch<E: Event>(&self) -> async_channel::Receiver<E> {
        let (tx, rx) = async_channel::unbounded();
        self.listen(move |event: &E| _ = tx.try_send(event.clone()));
        rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    struct Ping(u8);
    impl Event for Ping {}

    fn core() -> Core {
        Core::new(Paths::under(Path::new("unused")))
    }

    #[test]
    fn keeps_each_state_by_its_type() {
        let core = core();
        assert!(core.try_state::<u8>().is_none() && core.state::<u8>().is_err());
        core.manage::<u8>(7);
        core.manage::<&str>("seven");
        assert_eq!((*core.try_state::<u8>().unwrap(), *core.try_state::<&str>().unwrap()), (7, "seven"));
    }

    #[test]
    fn every_listener_and_watcher_gets_each_event() {
        let core = core();
        let (seen_tx, seen) = std::sync::mpsc::channel();
        Ping::listen_any(&core, move |ping| seen_tx.send(ping.clone()).unwrap());
        let watched = core.watch::<Ping>();
        Ping(1).emit(&core);
        Ping(2).emit(&core);
        assert_eq!((seen.recv().unwrap(), seen.recv().unwrap()), (Ping(1), Ping(2)));
        assert_eq!((watched.try_recv().unwrap(), watched.try_recv().unwrap()), (Ping(1), Ping(2)));
    }

    #[test]
    fn a_listener_may_emit_in_turn() {
        let core = core();
        let again = core.clone();
        core.listen(move |Ping(n)| {
            if *n < 3 {
                again.emit(Ping(n + 1))
            }
        });
        let watched = core.watch::<Ping>();
        core.emit(Ping(1));
        assert_eq!(std::iter::from_fn(|| watched.try_recv().ok()).count(), 3);
    }
}

//! Linux. On X11, windows are moved through the window manager, as the EWMH (freedesktop.org
//! window manager hints) asks: `_NET_ACTIVE_WINDOW` names the window the user is in, frame
//! extents give its visible frame (server-side decorations, or a GTK window's shadows), and
//! `_NET_MOVERESIZE_WINDOW` moves it. Wayland lets no app move another's windows: on GNOME, AiN's
//! GNOME Shell extension does it (`gnome.rs`); elsewhere zones report that they can't.

use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, KeyButMask, Window},
    },
    rust_connection::RustConnection,
};

use super::{
    Desktop, Handle, Monitor, Pointer, Rect, Support,
    gnome::{self, Gnome, Helper},
};

/// The atoms used, interned once.
struct Atoms {
    active: u32,
    pid: u32,
    frame: u32,
    gtk_frame: u32,
    state: u32,
    maximized_vert: u32,
    maximized_horz: u32,
    fullscreen: u32,
    moveresize: u32,
    kind: u32,
    desktop: u32,
    dock: u32,
}

pub struct X11 {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

/// `_NET_WM_STATE`'s "remove" action.
const REMOVE: u32 = 0;
/// As a pager or taskbar asks, which window managers honour over an app's own requests.
const FROM_PAGER: u32 = 2;
/// `_NET_MOVERESIZE_WINDOW`'s flags: static gravity (the client window's own corner), with x, y,
/// width and height all given, from a pager.
const MOVERESIZE: u32 = 10 | (0b1111 << 8) | (FROM_PAGER << 12);

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty())
}

pub fn open() -> Option<Box<dyn Desktop>> {
    match (wayland(), gnome::session()) {
        (false, _) => x11().map(|x| Box::new(x) as Box<dyn Desktop>),
        (true, true) => {
            gnome::refresh();
            Gnome::open().map(|g| Box::new(g) as Box<dyn Desktop>)
        }
        (true, false) => None,
    }
}

fn x11() -> Option<X11> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let intern = |name: &str| Some(conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom);
    let atoms = Atoms {
        active: intern("_NET_ACTIVE_WINDOW")?,
        pid: intern("_NET_WM_PID")?,
        frame: intern("_NET_FRAME_EXTENTS")?,
        gtk_frame: intern("_GTK_FRAME_EXTENTS")?,
        state: intern("_NET_WM_STATE")?,
        maximized_vert: intern("_NET_WM_STATE_MAXIMIZED_VERT")?,
        maximized_horz: intern("_NET_WM_STATE_MAXIMIZED_HORZ")?,
        fullscreen: intern("_NET_WM_STATE_FULLSCREEN")?,
        moveresize: intern("_NET_MOVERESIZE_WINDOW")?,
        kind: intern("_NET_WM_WINDOW_TYPE")?,
        desktop: intern("_NET_WM_WINDOW_TYPE_DESKTOP")?,
        dock: intern("_NET_WM_WINDOW_TYPE_DOCK")?,
    };
    Some(X11 { conn, root, atoms })
}

pub fn support() -> Support {
    let ready = Support { moves: true, drags: true, note: None, install: false };
    let note = |note: &str, install| Support { moves: false, drags: false, note: Some(note.into()), install };
    match (wayland(), gnome::session()) {
        (false, _) if x11rb::connect(None).is_ok() => ready,
        (false, _) => note("Couldn't reach the X server.", false),
        (true, true) => match Gnome::open().map_or(Helper::Missing, |g| g.helper()) {
            Helper::Running => ready,
            Helper::Waiting => note("Log out and back in once: GNOME starts AiN's helper at login.", false),
            Helper::Missing => {
                note("GNOME lets no app move other apps' windows: install AiN's small GNOME Shell extension to use zones.", true)
            }
        },
        (true, false) => {
            note("This Wayland desktop lets no app move other apps' windows: zones work on GNOME, and in an X11 session.", false)
        }
    }
}

/// Installs the helper GNOME Shell needs to let zones move windows.
pub fn install_helper() -> std::io::Result<()> {
    match wayland() && gnome::session() {
        true => gnome::install(),
        false => Err(std::io::Error::from(std::io::ErrorKind::Unsupported)),
    }
}

/// The part of `monitor` windows may use: the desktop's own work area for that monitor where it
/// gives one (GNOME and other GTK desktops do), else what the desktop-wide work area leaves of it.
fn work_area(monitor: Rect, per_monitor: &[Rect], whole: Option<Rect>) -> Rect {
    let within = |area: &Rect| {
        let (x, y) = (area.x.max(monitor.x), area.y.max(monitor.y));
        let (w, h) = (area.right().min(monitor.right()) - x, area.bottom().min(monitor.bottom()) - y);
        (w > 0 && h > 0).then_some(Rect::new(x, y, w, h))
    };
    let own = per_monitor.iter().filter_map(within).max_by_key(|area| i64::from(area.w) * i64::from(area.h));
    own.or_else(|| whole.as_ref().and_then(within)).unwrap_or(monitor)
}

/// How many physical pixels make a logical one: `Xft.dpi` over 96, from the X resources.
fn scale(resources: &str) -> f64 {
    let dpi = resources.lines().find_map(|line| line.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok());
    dpi.filter(|dpi| dpi.is_finite() && *dpi > 0.0).map_or(1.0, |dpi| dpi / 96.0)
}

/// Every monitor's work area and scale, as the X server has them: AiN's own windows are X11 ones
/// wherever zones work, on GNOME's Wayland too (through XWayland).
pub fn monitors() -> Vec<Monitor> {
    let Ok((conn, screen)) = x11rb::connect(None) else { return Vec::new() };
    let Some(root) = conn.setup().roots.get(screen) else { return Vec::new() };
    let (root, all) = (root.root, Rect::new(0, 0, root.width_in_pixels.into(), root.height_in_pixels.into()));
    let rects = |name: &str| -> Vec<Rect> {
        let atom = conn.intern_atom(false, name.as_bytes()).ok().and_then(|c| c.reply().ok()).map(|r| r.atom);
        let reply = atom.and_then(|atom| conn.get_property(false, root, atom, AtomEnum::CARDINAL, 0, 1024).ok()?.reply().ok());
        let values: Vec<i32> = reply.and_then(|r| r.value32().map(|v| v.map(|v| v as i32).collect())).unwrap_or_default();
        values.as_chunks::<4>().0.iter().map(|&[x, y, w, h]| Rect::new(x, y, w, h)).collect()
    };
    let desktop = {
        let atom = conn.intern_atom(false, b"_NET_CURRENT_DESKTOP").ok().and_then(|c| c.reply().ok()).map(|r| r.atom);
        let reply = atom.and_then(|atom| conn.get_property(false, root, atom, AtomEnum::CARDINAL, 0, 1).ok()?.reply().ok());
        reply.and_then(|r| r.value32()?.next()).unwrap_or(0)
    };
    let per_monitor = rects(&format!("_GTK_WORKAREAS_D{desktop}"));
    let whole = rects("_NET_WORKAREA").get(desktop as usize).copied();
    let resources =
        conn.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16).ok().and_then(|c| c.reply().ok());
    let scale = scale(&resources.map(|r| String::from_utf8_lossy(&r.value).into_owned()).unwrap_or_default());
    let outputs = conn.randr_get_monitors(root, true).ok().and_then(|c| c.reply().ok());
    let outputs: Vec<Rect> = outputs
        .map(|r| r.monitors.iter().map(|m| Rect::new(m.x.into(), m.y.into(), m.width.into(), m.height.into())).collect())
        .filter(|outputs: &Vec<Rect>| !outputs.is_empty())
        .unwrap_or_else(|| vec![all]);
    outputs.into_iter().map(|monitor| Monitor { work: work_area(monitor, &per_monitor, whole), scale }).collect()
}

/// Left, right, top and bottom.
type Extents = [i32; 4];

/// A window's visible frame from its client area and its extents: the window manager's
/// decorations around it, a GTK window's shadows inside it.
fn visible(client: Rect, frame: Extents, gtk: Extents) -> Rect {
    let [l, r, t, b] = [frame[0] - gtk[0], frame[1] - gtk[1], frame[2] - gtk[2], frame[3] - gtk[3]];
    Rect::new(client.x - l, client.y - t, client.w + l + r, client.h + t + b)
}

/// The client area that gives a visible frame of `to`.
fn client_for(to: Rect, frame: Extents, gtk: Extents) -> Rect {
    let [l, r, t, b] = [frame[0] - gtk[0], frame[1] - gtk[1], frame[2] - gtk[2], frame[3] - gtk[3]];
    Rect::new(to.x + l, to.y + t, (to.w - l - r).max(1), (to.h - t - b).max(1))
}

impl X11 {
    fn cardinals(&self, window: Window, property: u32, kind: impl Into<u32>) -> Vec<u32> {
        let reply = self.conn.get_property(false, window, property, kind.into(), 0, 32).ok().and_then(|c| c.reply().ok());
        reply.and_then(|r| r.value32().map(Iterator::collect)).unwrap_or_default()
    }

    fn extents(&self, window: Window, property: u32) -> Extents {
        match self.cardinals(window, property, AtomEnum::CARDINAL)[..] {
            [l, r, t, b, ..] => [l, r, t, b].map(|v| v as i32),
            _ => [0; 4],
        }
    }

    fn states(&self, window: Window) -> Vec<u32> {
        self.cardinals(window, self.atoms.state, AtomEnum::ATOM)
    }

    fn message(&self, window: Window, kind: u32, data: [u32; 5]) -> Result<(), String> {
        let event = ClientMessageEvent::new(32, window, kind, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn.send_event(false, self.root, mask, event).map_err(|e| e.to_string())?;
        self.conn.flush().map_err(|e| e.to_string())
    }

    fn client(&self, window: Window) -> Option<Rect> {
        let geometry = self.conn.get_geometry(window).ok()?.reply().ok()?;
        let at = self.conn.translate_coordinates(window, self.root, 0, 0).ok()?.reply().ok()?;
        Some(Rect::new(at.dst_x.into(), at.dst_y.into(), geometry.width.into(), geometry.height.into()))
    }
}

impl Desktop for X11 {
    fn pointer(&mut self) -> Option<Pointer> {
        let reply = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        let held = |key: KeyButMask| u16::from(reply.mask) & u16::from(key) != 0;
        Some(Pointer {
            x: reply.root_x.into(),
            y: reply.root_y.into(),
            pressed: held(KeyButMask::BUTTON1),
            shift: held(KeyButMask::SHIFT),
            ctrl: held(KeyButMask::CONTROL),
        })
    }

    fn focused(&mut self) -> Option<Handle> {
        let window = *self.cardinals(self.root, self.atoms.active, AtomEnum::WINDOW).first().filter(|&&w| w != 0)?;
        let ours = self.cardinals(window, self.atoms.pid, AtomEnum::CARDINAL).first() == Some(&std::process::id());
        let kinds = self.cardinals(window, self.atoms.kind, AtomEnum::ATOM);
        let fixed = kinds.iter().any(|k| *k == self.atoms.desktop || *k == self.atoms.dock);
        let full = self.states(window).contains(&self.atoms.fullscreen);
        (!ours && !fixed && !full).then_some(window as Handle)
    }

    fn frame(&mut self, window: Handle) -> Option<Rect> {
        let window = window as Window;
        Some(visible(self.client(window)?, self.extents(window, self.atoms.frame), self.extents(window, self.atoms.gtk_frame)))
    }

    fn place(&mut self, window: Handle, to: Rect) -> Result<(), String> {
        let window = window as Window;
        let states = self.states(window);
        if states.contains(&self.atoms.maximized_vert) || states.contains(&self.atoms.maximized_horz) {
            let data = [REMOVE, self.atoms.maximized_vert, self.atoms.maximized_horz, FROM_PAGER, 0];
            self.message(window, self.atoms.state, data)?;
        }
        let client = client_for(to, self.extents(window, self.atoms.frame), self.extents(window, self.atoms.gtk_frame));
        let data = [MOVERESIZE, client.x as u32, client.y as u32, client.w as u32, client.h as u32];
        self.message(window, self.atoms.moveresize, data)
    }

    fn activate(&mut self, window: Handle) {
        // The current time isn't known here: 0, which window managers accept from a pager.
        let _ = self.message(window as Window, self.atoms.active, [FROM_PAGER, 0, 0, 0, 0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_visible_frame_around_decorations_and_inside_shadows() {
        let client = Rect::new(100, 130, 800, 600);
        // A title bar of 30 and borders of 2, drawn by the window manager.
        assert_eq!(visible(client, [2, 2, 30, 2], [0; 4]), Rect::new(98, 100, 804, 632));
        // A GTK window drawing its own title bar, with 20 of shadow all around.
        assert_eq!(visible(client, [0; 4], [20; 4]), Rect::new(120, 150, 760, 560));
    }

    #[test]
    fn takes_each_monitors_work_area_from_the_desktop() {
        let (left, right) = (Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 2560, 1440));
        // GNOME: one work area per monitor, the top bar on the first only.
        let per_monitor = [Rect::new(0, 32, 1920, 1048), Rect::new(1920, 0, 2560, 1440)];
        assert_eq!(work_area(left, &per_monitor, None), per_monitor[0]);
        assert_eq!(work_area(right, &per_monitor, None), per_monitor[1]);
        // Elsewhere: one work area for the whole desktop, a panel at the bottom.
        let whole = Some(Rect::new(0, 0, 4480, 1400));
        assert_eq!(work_area(left, &[], whole), left);
        assert_eq!(work_area(right, &[], whole), Rect::new(1920, 0, 2560, 1400));
        assert_eq!(work_area(left, &[], None), left, "a desktop that says nothing");
    }

    #[test]
    fn reads_the_scale_from_the_x_resources() {
        assert_eq!(scale("Xcursor.size:\t24\nXft.dpi:\t192\nXft.antialias:\t1\n"), 2.0);
        assert_eq!(scale("Xft.dpi: 120"), 1.25);
        assert_eq!(scale(""), 1.0);
        assert_eq!(scale("Xft.dpi:\tmany"), 1.0);
    }

    #[test]
    fn places_the_client_so_the_frame_lands_on_the_zone() {
        let zone = Rect::new(0, 0, 960, 1080);
        for (frame, gtk) in [([2, 2, 30, 2], [0; 4]), ([0; 4], [20; 4]), ([0; 4], [0; 4])] {
            assert_eq!(visible(client_for(zone, frame, gtk), frame, gtk), zone);
        }
    }
}

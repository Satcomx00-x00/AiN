//! Gives the Windows executable its icon: what Explorer, the taskbar and the installer show.

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resources = winresource::WindowsResource::new();
        resources.set_icon("icons/icon.ico");
        if let Err(e) = resources.compile() {
            // A build without the resource compiler still runs; it only lacks its icon.
            println!("cargo:warning=no icon in the executable: {e}");
        }
    }
}

// Embeds assets/icon.ico in the .exe so Explorer, the Start menu, the taskbar and
// Alt+Tab show the app's icon. Resource id 1 is also what the tray loads at runtime.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    if let Err(err) = res.compile() {
        // Without a resource compiler (e.g. checking a Windows build from Linux) the
        // app still runs and falls back to the icon bundled in the binary.
        println!("cargo:warning=icon resource not embedded: {err}");
    }
}

//! Puts PortHub's icon and version details into the Windows exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/porthub.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/porthub.ico")
        .set("ProductName", "PortHub")
        .set("FileDescription", "PortHub: launcher for community GTA VI PC ports")
        .set("LegalCopyright", "MIT licence. Not affiliated with Rockstar Games or Take-Two.");
    if let Err(e) = res.compile() {
        // A missing resource compiler must not stop the build: the exe just has no icon then.
        println!("cargo:warning=no icon in the exe: {e}");
    }
}

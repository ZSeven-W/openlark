//! Gives the Windows program its icon and version details.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "OpenLark")
            .set("FileDescription", "OpenLark")
            .compile()
            .expect("embed the Windows icon");
    }
}

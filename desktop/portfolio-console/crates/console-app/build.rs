//! Gives the Windows program its icon, name and version.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("../../assets/icon.ico")
            .set("ProductName", "Portfolio Console")
            .set("FileDescription", "Portfolio Console");
        if let Err(exc) = resource.compile() {
            // The app works without it, e.g. with a toolchain that has no rc.exe.
            println!("cargo:warning=the program has no icon: {exc}");
        }
    }
}

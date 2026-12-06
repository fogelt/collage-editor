fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");

    #[cfg(windows)]
    {
        // Fail softly: the app still builds (and gets a window icon at runtime)
        // if the Windows resource compiler is unavailable.
        let mut resource = winres::WindowsResource::new();
        resource.set_icon("assets/icons/icon.ico");
        resource.set("ProductName", "Collage Editor");
        resource.set("FileDescription", "Collage editor for arranging photos");

        match resource.compile() {
            // The GNU linker drops archive members nothing refers to, and the
            // resource library is only ever referenced by the loader, so link
            // the compiled resource object directly on GNU toolchains.
            Ok(()) if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") => {
                if let Ok(out_dir) = std::env::var("OUT_DIR") {
                    let object = std::path::Path::new(&out_dir).join("resource.o");
                    if object.exists() {
                        println!("cargo:rustc-link-arg-bins={}", object.display());
                    }
                }
            }
            Ok(()) => {}
            Err(error) => {
                println!("cargo:warning=Could not embed the Windows icon: {error}");
            }
        }
    }
}

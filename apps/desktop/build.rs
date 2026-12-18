fn main() {
    // Portable updaters (including older releases) only replace the GUI file.
    // Carry the matching, already signed CLI through that same atomic update.
    println!("cargo:rustc-check-cfg=cfg(fern_bundled_cli)");
    println!("cargo:rerun-if-env-changed=FERN_BUNDLED_CLI");
    if let Some(path) = std::env::var_os("FERN_BUNDLED_CLI") {
        let path = std::fs::canonicalize(path).expect("missing bundled fern-cli");
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-env=FERN_BUNDLED_CLI_FILE={}", path.display());
        println!("cargo:rustc-cfg=fern_bundled_cli");
    }

    println!("cargo:rerun-if-changed=../../assets/icon/icon.ico");

    // The app's icon and name in the Windows executable.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("../../assets/icon/icon.ico")
            .set("ProductName", "Fern")
            .set("FileDescription", "Fern — tasks, calendar, habits and focus");
        resource.compile().expect("failed to embed the Windows resources");
    }
}

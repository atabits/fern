fn main() {
    // All signed programs carry the product name and Cargo package version.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set("ProductName", "Fern CLI")
            .set("FileDescription", "Command-line interface for Fern");
        resource
            .compile()
            .expect("failed to embed the Windows resources");
    }
}

//! Embeds the Agreemly application icon into the Windows executable.
//! No-op on non-Windows targets.

fn main() {
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/agreemly.ico");
        resource
            .compile()
            .expect("failed to embed the application icon");
    }
}

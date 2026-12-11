fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icon.ico")
            .set("ProductName", "DB Run")
            .set("FileDescription", "DB Run - portable local databases")
            .set("InternalName", "dbrun")
            .set("OriginalFilename", "dbrun.exe");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=ikon exe tidak tertanam: {error}");
        }
    }
}

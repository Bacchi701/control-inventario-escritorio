fn main() {
    slint_build::compile("ui/principal.slint").expect("la interfaz debe compilar");
    // Ícono y datos del programa que muestra Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|s| s == "windows") {
        println!("cargo:rerun-if-changed=recursos/taller.ico");
        println!("cargo:rerun-if-changed=recursos/taller.manifest");
        winresource::WindowsResource::new()
            .set_icon("recursos/taller.ico")
            .set_manifest_file("recursos/taller.manifest")
            .set("ProductName", "Taller")
            .set("FileDescription", "Taller")
            .compile()
            .expect("los recursos de Windows deben compilar");
    }
}

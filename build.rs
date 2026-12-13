fn main() {
    println!("cargo:rerun-if-changed=src/image.m");
    cc::Build::new()
        .file("src/image.m")
        .flag("-fobjc-arc")
        .compile("image");
    for framework in ["Foundation", "ImageIO", "CoreGraphics"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    tauri_build::build()
}

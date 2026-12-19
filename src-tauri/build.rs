use std::env;

fn main() {
    // Tauri adds the Windows manifest only to the app. Without it the tests do not even start,
    // so here the linker adds it to every executable instead.
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/windows-app-manifest.xml");
    println!("cargo:rerun-if-changed={manifest}");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{manifest}");
    }
    let windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)).expect("tauri-build failed");
}

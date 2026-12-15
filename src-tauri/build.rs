fn main() {
    // Shown on the About page of builds made for a distribution's packages.
    println!("cargo:rerun-if-env-changed=HIKARITERM_PACKAGED_BY");

    let mut attributes = tauri_build::Attributes::new();
    // The updater's permissions live in capabilities/self-update/. Without
    // the feature the plugin isn't compiled, so only the top-level
    // capability files are used (the default pattern includes subfolders).
    if std::env::var_os("CARGO_FEATURE_SELF_UPDATE").is_none() {
        attributes = attributes.capabilities_path_pattern("./capabilities/*.json");
    }
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}

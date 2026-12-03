// Embeds Windows version information (product name, version, copyright) into
// betterui.exe. SignPath requires every signed build to carry the project's
// product name and a product version, and checks them before signing.
// The version comes from `version` in Cargo.toml.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // The app icon, made by tools/make-icon.ps1 from assets/betterui.svg.
    // Naming files limits reruns to these, so Cargo.toml (the version) is
    // listed too.
    println!("cargo:rerun-if-changed=assets/betterui.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/betterui.ico");
    res.set("ProductName", "betterUI");
    res.set("FileDescription", "betterUI");
    res.set("CompanyName", "Thundr-cod");
    res.set("OriginalFilename", "betterui.exe");
    res.set("InternalName", "betterui");
    res.set(
        "LegalCopyright",
        "Copyright (C) 2026 Thundr-cod. Licensed under GPL-3.0.",
    );
    res.compile().expect("failed to embed Windows version resource");
}

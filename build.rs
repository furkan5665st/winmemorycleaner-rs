fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/win-memory-cleaner.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-env-changed=WMC_EMBED_MANIFEST");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/win-memory-cleaner.ico")
            .set("ProductName", "WinMemoryCleaner")
            .set("FileDescription", "Windows Memory Cleaner")
            .set("OriginalFilename", "WinMemoryCleaner.exe")
            .set("LegalCopyright", "GPL-3.0");

        // shortcut: embed requireAdministrator manifest only in release builds (or when WMC_EMBED_MANIFEST=1)
        // because cargo:rustc-link-arg-bin applies to `cargo test` binary targets too, which would fail with os error 740 on non-admin shells.
        let is_release = std::env::var("PROFILE").as_deref() == Ok("release");
        let force_manifest = std::env::var("WMC_EMBED_MANIFEST").as_deref() == Ok("1");
        if is_release || force_manifest {
            let manifest = std::fs::read_to_string("assets/app.manifest")
                .expect("failed to read assets/app.manifest");
            res.set_manifest(manifest.trim_start_matches('\u{feff}'));
        }

        res.compile_for("WinMemoryCleaner")
            .expect("failed to compile Windows resources");
    }
}

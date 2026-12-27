fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "Woodnote");
        res.set(
            "FileDescription",
            "Woodnote - a living tree for your software",
        );
        res.set("CompanyName", "mwell3671");
        res.set("LegalCopyright", "Copyright (c) 2026 mwell3671");
        if let Err(e) = res.compile() {
            // A missing resource compiler should not break development builds; the app still
            // works with the default icon. CI/release images have Windows SDK rc.exe available.
            println!("cargo:warning=icon resource skipped: {e}");
        }
    }
}

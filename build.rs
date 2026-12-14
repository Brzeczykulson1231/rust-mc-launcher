// Na Windows wbudowuje ikonę i opis w plik .exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=MCL_MSA_CLIENT_ID");
    println!("cargo:rerun-if-env-changed=MCL_DISCORD_APP_ID");
    // Mod Burg Badge (budowany w CI przez Gradle) – wbudowany, jeśli plik istnieje.
    println!("cargo:rustc-check-cfg=cfg(has_badge_jar)");
    println!("cargo:rerun-if-changed=assets/burg-badge.jar");
    if std::path::Path::new("assets/burg-badge.jar").exists() {
        println!("cargo:rustc-cfg=has_badge_jar");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "Burg Client")
            .set("FileDescription", "Burg Client – launcher Minecrafta");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Nie udało się dodać ikony: {e}");
        }
    }
}

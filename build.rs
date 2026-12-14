// Na Windows wbudowuje ikonę i opis w plik .exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=MCL_MSA_CLIENT_ID");
    println!("cargo:rerun-if-env-changed=MCL_DISCORD_APP_ID");
    println!("cargo:rerun-if-env-changed=MCL_BADGE_API");
    // Mod Burg Badge (budowany w CI przez Gradle): każdy plik assets/burg-badge-<wersja MC>.jar
    // trafia do launchera. Lista jest generowana do OUT_DIR/badge_jars.rs.
    println!("cargo:rerun-if-changed=assets");
    let mut jars = vec![];
    if let Ok(rd) = std::fs::read_dir("assets") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(ver) = name.strip_prefix("burg-badge-").and_then(|n| n.strip_suffix(".jar")) {
                let abs = std::fs::canonicalize(e.path()).unwrap();
                jars.push(format!("    ({ver:?}, include_bytes!({:?})),\n", abs.display().to_string()));
            }
        }
    }
    jars.sort();
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("badge_jars.rs");
    std::fs::write(out, format!("pub const JARS: &[(&str, &[u8])] = &[\n{}];\n", jars.concat())).unwrap();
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

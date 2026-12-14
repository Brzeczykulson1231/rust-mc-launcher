// Na Windows wbudowuje ikonę i opis w plik .exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=MCL_MSA_CLIENT_ID");
    println!("cargo:rerun-if-env-changed=MCL_DISCORD_APP_ID");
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

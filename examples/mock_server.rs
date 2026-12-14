//! Fałszywe serwery do ręcznego testowania GUI:
//! `cargo run --example mock_server` → potem launcher z `MCL_MOCK_BASE=<adres>`.

#[path = "../tests/support/mod.rs"]
mod support;

fn main() {
    let m = support::start_server();
    support::setup_mojang(&m);
    support::setup_fabric(&m);
    support::setup_modrinth(&m);
    support::setup_modpack(&m);
    m.add("/skin.png", support::skin_png());
    println!("{}", m.base);
    if let Some(p) = std::env::args().nth(1) {
        std::fs::write(p, &m.base).unwrap();
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

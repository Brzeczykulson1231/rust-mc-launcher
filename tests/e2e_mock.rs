//! Test end-to-end na lokalnym serwerze udającym Mojanga, Fabric, Modrinth
//! i logowanie Microsoft. Sprawdza całą ścieżkę: lista wersji → instalacja
//! (klient, biblioteki, natywne, zasoby, Java) → loader → logowanie →
//! uruchomienie „Javy” → mody z Modrinth → aktualizacje.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mc_launcher::auth::{self, AccountKind};
use mc_launcher::downloader::Progress;
#[cfg(unix)]
use mc_launcher::game::{GameEvent, RunningGame, SharedLog};
use mc_launcher::install::{self, InstallRequest};
use mc_launcher::instance::{self, NewInstance};
use mc_launcher::launch;
use mc_launcher::loaders::{self, LoaderKind};
use mc_launcher::modrinth::{self, SearchQuery, SortBy};
use mc_launcher::mods::{self, ContentKind};
use mc_launcher::net::{Endpoints, Net};
use mc_launcher::paths::Paths;
use support::{os_name, setup_fabric, setup_modpack, setup_modrinth, setup_mojang, start_server};

fn temp_root(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("mcl-e2e-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    p
}

#[test]
fn full_flow_on_mock_servers() {
    let m = start_server();
    setup_mojang(&m);
    setup_fabric(&m);
    setup_modrinth(&m);
    let net = Net::new(Endpoints::mock(&m.base)).unwrap();
    let root = temp_root("full");
    let paths = Paths::at(root.clone()).unwrap();
    let progress = Progress::default();

    // 1. Lista wersji (z zapisem do cache)
    let manifest = install::get_manifest(&net, &paths).unwrap();
    assert_eq!(manifest.latest.release, "1.21.4");
    assert!(install::cached_manifest(&paths).is_some());

    // 2. Profil Fabric z wybraną automatycznie stabilną wersją loadera
    let lv = loaders::loader_versions(&net, LoaderKind::Fabric, "1.21.4").unwrap();
    let loader_version = loaders::pick_default(&lv).unwrap();
    assert_eq!(loader_version, "0.16.9");
    let mut inst = instance::create(&paths, NewInstance {
        name: "Fabric test",
        version: "1.21.4",
        loader: LoaderKind::Fabric,
        loader_version: &loader_version,
        max_ram_mb: 2048,
    })
    .unwrap();

    // 3. Instalacja
    let v = install::prepare(&net, &paths, &inst.install_request(), Some(&manifest), &progress, false).unwrap();
    assert_eq!(v.id, "fabric-loader-0.16.9-1.21.4");
    assert_eq!(v.jar_id, "1.21.4");
    assert!(paths.version_jar("1.21.4").exists());
    assert!(paths.is_installed(&v.id));
    assert!(paths.libraries().join("com/example/lib/1.0/lib-1.0.jar").exists());
    assert!(paths.libraries().join("net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar").exists());
    assert!(!paths.libraries().join("other-os.jar").exists(), "biblioteka innego systemu nie powinna się pobrać");
    let natives = paths.natives(&v.id);
    let native_name = match os_name() {
        "windows" => "lwjgl.dll",
        "osx" => "liblwjgl.dylib",
        _ => "liblwjgl.so",
    };
    let native = natives.join(native_name);
    assert!(native.exists(), "brak {}", native.display());
    if cfg!(target_arch = "x86_64") && os_name() == "windows" {
        assert_eq!(fs::read(&native).unwrap(), b"dll64", "wersja ARM nadpisała x64");
    }
    assert!(!natives.join("MANIFEST.MF").exists());
    let objects: Vec<_> = walk(&paths.assets().join("objects"));
    assert_eq!(objects.len(), 2);
    let java = install::java_executable(&paths, "java-runtime-delta");
    assert!(java.exists(), "brak Javy {}", java.display());

    // Drugie wywołanie nie pobiera niczego (szybka ścieżka)
    let p2 = Progress::default();
    install::prepare(&net, &paths, &inst.install_request(), Some(&manifest), &p2, false).unwrap();
    assert_eq!(p2.total.load(Ordering::Relaxed), 0);

    // Naprawa: uszkodzony plik zostaje pobrany ponownie
    fs::write(paths.libraries().join("com/example/lib/1.0/lib-1.0.jar"), b"zepsute").unwrap();
    let p3 = Progress::default();
    install::prepare(&net, &paths, &inst.install_request(), Some(&manifest), &p3, true).unwrap();
    assert_eq!(p3.total.load(Ordering::Relaxed), 1);
    assert_ne!(fs::read(paths.libraries().join("com/example/lib/1.0/lib-1.0.jar")).unwrap(), b"zepsute");

    // 4. Logowanie Microsoft (kod urządzenia)
    let dc = auth::start_device_code(&net, "test-client").unwrap();
    assert_eq!(dc.user_code, "ABCD-1234");
    let tokens = auth::poll_device_code(&net, "test-client", &dc, &AtomicBool::new(false)).unwrap();
    assert!(m.token_polls.load(Ordering::SeqCst) >= 2);
    let acc = auth::finish_login(&net, tokens).unwrap();
    assert_eq!(acc.kind, AccountKind::Microsoft);
    assert_eq!(acc.username, "MockPlayer");
    assert_eq!(acc.access_token, "mc-token");
    assert_eq!(acc.skin_url.as_deref(), Some("https://textures.minecraft.net/texture/abc"));
    let mut store = auth::AccountStore::default();
    store.upsert(acc.clone());
    store.save(&paths).unwrap();
    assert_eq!(auth::AccountStore::load(&paths).selected().unwrap().username, "MockPlayer");

    // Odświeżenie wygasłego tokena
    let mut expired = acc.clone();
    expired.expires_at = 0;
    let fresh = auth::ensure_fresh(&net, "test-client", &expired).unwrap();
    assert_eq!(fresh.refresh_token, "msa-refresh-2");
    assert!(!fresh.needs_refresh());

    // 5. Uruchomienie (na Unixie „java” to skrypt wypisujący argumenty)
    inst.width = 1024;
    inst.height = 600;
    let spec = launch::build(&paths, &inst, &v, &acc).unwrap();
    let main = spec.args.iter().position(|a| a == "net.fabricmc.loader.impl.launch.knot.KnotClient").unwrap();
    assert!(spec.args[..main].iter().any(|a| a.starts_with("-DFabricMcEmu")));
    let cp = &spec.args[spec.args.iter().position(|a| a == "-cp").unwrap() + 1];
    assert!(cp.contains("fabric-loader-0.16.9.jar") && cp.contains("lib-1.0.jar") && cp.contains("1.21.4.jar"));
    assert!(spec.args.contains(&"msa".to_string()));
    #[cfg(unix)]
    {
        let log: SharedLog = Default::default();
        let mut g = RunningGame::spawn(&spec, inst.dir.clone(), inst.name.clone(), log.clone()).unwrap();
        let ok = loop {
            if let GameEvent::Exited { status, .. } = g.poll() {
                break status.success();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(ok);
        std::thread::sleep(std::time::Duration::from_millis(200));
        let lines = log.lock().unwrap();
        let out = lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
        assert!(out.contains("FAKEJAVA -Xmx2048M"), "{out}");
        assert!(out.contains("--username MockPlayer"), "{out}");
        assert!(out.contains("--accessToken mc-token"), "{out}");
        assert!(lines.iter().any(|l| l.level == mc_launcher::game::Level::Error));
    }

    // 6. Modrinth: wyszukiwanie, instalacja z zależnościami, aktualizacja
    let res = modrinth::search(&net, &SearchQuery {
        text: "sodium",
        kind: ContentKind::Mod,
        game_version: "1.21.4",
        loaders: LoaderKind::Fabric.modrinth_loaders(),
        sort: SortBy::Relevance,
        offset: 0,
    })
    .unwrap();
    assert_eq!(res.hits[0].title, "Sodium");
    let game_dir = inst.game_dir();
    let r = modrinth::install_project(&net, &game_dir, ContentKind::Mod, "sodium", "1.21.4", &["fabric"]).unwrap();
    assert_eq!(r.installed, ["sodium-1.jar", "fabric-api.jar"]);
    let installed = modrinth::InstalledIndex::load(&game_dir).installed_projects(&game_dir);
    assert!(installed.contains("sodium") && installed.contains("fabric-api"));
    let local = mods::list(&game_dir, ContentKind::Mod);
    assert_eq!(local.len(), 2);

    // Ponowna instalacja tego samego nie dubluje zależności
    let r2 = modrinth::install_project(&net, &game_dir, ContentKind::Mod, "sodium", "1.21.4", &["fabric"]).unwrap();
    assert_eq!(r2.installed, ["sodium-1.jar"]);

    // Wyłączony mod też da się zaktualizować (zostaje wyłączony)
    let sod = mods::list(&game_dir, ContentKind::Mod).into_iter().find(|f| f.file_name == "sodium-1.jar").unwrap();
    mods::set_enabled(&sod, false).unwrap();
    let ups = modrinth::check_updates(&net, &game_dir, "1.21.4", &["fabric"]).unwrap();
    assert_eq!(ups.len(), 1);
    modrinth::apply_update(&net, &game_dir, &ups[0]).unwrap();
    let names: Vec<_> = mods::list(&game_dir, ContentKind::Mod).into_iter().map(|f| f.file_name).collect();
    assert!(names.contains(&"sodium-2.jar.disabled".to_string()), "{names:?}");
    assert!(!names.contains(&"sodium-1.jar.disabled".to_string()));
    assert!(modrinth::check_updates(&net, &game_dir, "1.21.4", &["fabric"]).unwrap().is_empty());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn offline_cache_and_errors() {
    let m = start_server();
    setup_mojang(&m);
    let root = temp_root("offline");
    let paths = Paths::at(root.clone()).unwrap();
    let net = Net::new(Endpoints::mock(&m.base)).unwrap();
    install::get_manifest(&net, &paths).unwrap();

    // Serwer „znika” – lista wersji z cache
    let dead = Net::new(Endpoints::mock("http://127.0.0.1:9")).unwrap();
    assert!(install::get_manifest(&dead, &paths).is_ok());
    let req = InstallRequest {
        game: "9.9.9".into(),
        loader: LoaderKind::Vanilla,
        loader_version: String::new(),
        download_java: true,
    };
    let err = install::prepare(&net, &paths, &req, None, &Progress::default(), false).unwrap_err();
    assert!(format!("{err:#}").contains("9.9.9"));

    // Brak Client ID
    let e = auth::start_device_code(&net, "  ").unwrap_err();
    assert!(e.to_string().contains("Client ID"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn modpack_install() {
    let m = start_server();
    setup_mojang(&m);
    setup_fabric(&m);
    setup_modrinth(&m);
    setup_modpack(&m);
    let net = Net::new(Endpoints::mock(&m.base)).unwrap();
    let root = temp_root("pack");
    let paths = Paths::at(root.clone()).unwrap();

    // Z Modrinth
    let inst = mc_launcher::modpack::install_from_modrinth(&net, &paths, "fo", 3072, &Progress::default()).unwrap();
    assert_eq!(inst.name, "Optymalizacja 6.0");
    assert_eq!(inst.loader, LoaderKind::Fabric);
    assert_eq!(inst.loader_version, "0.16.9");
    assert_eq!(inst.max_ram_mb, 3072);
    let g = inst.game_dir();
    assert!(g.join("mods/sodium-1.jar").exists());
    assert!(!g.join("mods/server-only.jar").exists(), "plik tylko-serwerowy nie powinien się pobrać");
    assert_eq!(fs::read_to_string(g.join("options.txt")).unwrap(), "lang:pl_pl");
    assert!(g.join("config/sodium-options.json").exists());
    assert!(g.join("config/client.txt").exists());
    assert!(!paths.root.join("tmp/optymalizacja.mrpack").exists(), "plik tymczasowy usunięty");

    // Profil z modpacka da się normalnie zainstalować
    install::prepare(&net, &paths, &inst.install_request(), None, &Progress::default(), false).unwrap();

    // Złośliwa paczka: ścieżka wychodząca poza folder gry
    let evil = support::mrpack(&m, serde_json::json!([
        {"path": "../../evil.txt", "hashes": {}, "downloads": [format!("{}/files/lib.jar", m.base)], "fileSize": 0}
    ]));
    let evil_path = root.join("evil.mrpack");
    fs::write(&evil_path, evil).unwrap();
    let before = instance::load_all(&paths).len();
    let err = mc_launcher::modpack::install_mrpack(&net, &paths, &evil_path, 2048, &Progress::default()).unwrap_err();
    assert!(err.to_string().contains("Niebezpieczna"), "{err}");
    assert_eq!(instance::load_all(&paths).len(), before, "nieudany modpack nie zostawia profilu");
    assert!(!root.join("evil.txt").exists() && !root.parent().unwrap().join("evil.txt").exists());
    let _ = fs::remove_dir_all(root);
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

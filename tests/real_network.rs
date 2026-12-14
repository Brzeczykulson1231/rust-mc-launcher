//! Test na PRAWDZIWYCH serwerach Mojanga/Fabric/Quilt/Modrinth.
//! Domyślnie pominięty – uruchamiany w GitHub Actions:
//!
//! ```text
//! cargo test --release --test real_network -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Instaluje kilka wersji, uruchamia grę na koncie offline (tylko w teście)
//! i sprawdza w logach, że gra wystartowała (bez błędów klas i bibliotek).

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use mc_launcher::auth::Account;
use mc_launcher::downloader::Progress;
use mc_launcher::game::{GameEvent, RunningGame, SharedLog};
use mc_launcher::install;
use mc_launcher::instance::{self, NewInstance};
use mc_launcher::launch;
use mc_launcher::loaders::{self, LoaderKind};
use mc_launcher::modrinth;
use mc_launcher::mods::{self, ContentKind};
use mc_launcher::net::Net;
use mc_launcher::paths::Paths;

fn root() -> PathBuf {
    std::env::var("MCL_TEST_ROOT").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("mcl-real"))
}

/// Adnotacja widoczna w wynikach GitHub Actions.
fn annotate(level: &str, title: &str, body: &str) {
    let enc = body.replace('%', "%25").replace('\r', "").replace('\n', "%0A");
    // Nowa linia na początku: cargo wypisuje „test xyz ... ” bez końca linii.
    println!("\n::{level} title={title}::{enc}");
}

struct Outcome {
    started: bool,
    reached_game: bool,
    log_tail: String,
}

/// Uruchamia grę i czeka na znak, że wystartowała. Zabija ją po sukcesie.
fn run_game(paths: &Paths, inst: &instance::Instance, v: &mc_launcher::version::VersionJson) -> Outcome {
    let acc = Account::offline("CiTester");
    let spec = launch::build(paths, inst, v, &acc).unwrap();
    println!("KOMENDA: {}", spec.display(""));
    let log: SharedLog = Default::default();
    let mut g = RunningGame::spawn(&spec, inst.dir.clone(), inst.name.clone(), log.clone()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut exited = false;
    loop {
        let text: String = log.lock().unwrap().iter().map(|l| format!("{}\n", l.text)).collect();
        // Znaki, że gra doszła daleko: atlas tekstur / dźwięk / ekran tytułowy.
        let far = ["Created: ", "Sound engine started", "OpenAL initialized", "Reloading ResourceManager"]
            .iter()
            .any(|s| text.contains(s));
        if far || Instant::now() > deadline {
            break;
        }
        if let GameEvent::Exited { .. } = g.poll() {
            exited = true;
            std::thread::sleep(Duration::from_millis(500));
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if !exited {
        g.kill();
    }
    let lines: Vec<String> = log.lock().unwrap().iter().map(|l| l.text.clone()).collect();
    let all = lines.join("\n");
    // Forge/NeoForge: start ModLaunchera i załadowanie celu też liczy się jako start.
    let started = all.contains("Setting user: CiTester")
        || all.contains("Launching target 'forgeclient'")
        || all.contains("Launching target 'neoforgeclient'")
        || (all.contains("ModLauncher running") && all.contains("Found mod file"))
        || all.contains("Loading mods");
    let fatal = lines.iter().any(|l| is_fatal(l));
    let reached_game = ["Created: ", "Sound engine started", "OpenAL initialized", "Reloading ResourceManager"]
        .iter()
        .any(|s| all.contains(s));
    let tail = lines.iter().rev().take(60).rev().cloned().collect::<Vec<_>>().join("\n");
    Outcome { started: started && !fatal, reached_game, log_tail: tail }
}

/// Błędy, które oznaczają zły classpath lub brak bibliotek natywnych gry.
/// Brak `libflite` (lektor na Linuksie) jest nieszkodliwy i pomijany.
fn is_fatal(line: &str) -> bool {
    let l = line.to_lowercase();
    if l.contains("flite") || l.contains("narrator") || l.contains("text2speech") {
        return false;
    }
    line.contains("ClassNotFoundException")
        || line.contains("NoClassDefFoundError")
        || line.contains("Could not find or load main class")
        || (line.contains("UnsatisfiedLinkError")
            && (l.contains("lwjgl") || l.contains("glfw") || l.contains("openal") || l.contains("jemalloc")))
}

fn case(net: &Net, paths: &Paths, name: &str, game: &str, loader: LoaderKind) -> Result<String, String> {
    let t0 = Instant::now();
    let loader_version = if loader == LoaderKind::Vanilla {
        String::new()
    } else {
        let list = loaders::loader_versions(net, loader, game).map_err(|e| format!("{e:#}"))?;
        loaders::pick_default(&list).ok_or("brak wersji loadera")?
    };
    let mut inst = instance::create(
        paths,
        NewInstance { name, version: game, loader, loader_version: &loader_version, max_ram_mb: 2048 },
    )
    .map_err(|e| format!("{e:#}"))?;
    if loader.uses_installer() {
        // Bez okna wczesnego ładowania (serwery CI nie mają GPU) – FML czyta to z config/fml.toml.
        inst.jvm_args = "-Dfml.earlyWindowControl=false".into();
        let cfg = inst.game_dir().join("config");
        fs::create_dir_all(&cfg).map_err(|e| e.to_string())?;
        fs::write(cfg.join("fml.toml"), "earlyWindowControl = false\n").map_err(|e| e.to_string())?;
    }
    let progress = Progress::default();
    let v = install::prepare(net, paths, &inst.install_request(), None, &progress, false)
        .map_err(|e| format!("instalacja: {e:#}"))?;
    let install_secs = t0.elapsed().as_secs();

    // Drugi raz – musi być natychmiast (nic do pobrania)
    let p2 = Progress::default();
    install::prepare(net, paths, &inst.install_request(), None, &p2, false).map_err(|e| format!("{e:#}"))?;

    let out = run_game(paths, &inst, &v);
    let summary = format!(
        "{name}: wersja {} | instalacja {install_secs}s | start: {} | doszła do ładowania zasobów: {}",
        v.id,
        if out.started { "TAK" } else { "NIE" },
        if out.reached_game { "TAK" } else { "nie (brak GPU?)" }
    );
    // Szczegóły tylko przy błędzie (GitHub pokazuje maks. 10 adnotacji danego typu).
    if !out.started {
        annotate("error", name, &format!("{summary}\n---\n{}", out.log_tail));
    }
    if out.started {
        Ok(summary)
    } else {
        Err(summary)
    }
}

#[test]
fn fatal_detection() {
    assert!(!is_fatal("java.lang.UnsatisfiedLinkError: Unable to load library 'flite':"));
    assert!(is_fatal("java.lang.UnsatisfiedLinkError: no lwjgl in java.library.path"));
    assert!(is_fatal("Caused by: java.lang.ClassNotFoundException: net.minecraft.client.main.Main"));
    assert!(!is_fatal("[Render thread/INFO]: Setting user: CiTester"));
}

#[test]
#[ignore]
fn real_install_and_launch() {
    let root = root();
    let _ = fs::remove_dir_all(root.join("instances"));
    let paths = Paths::at(root).unwrap();
    let net = Net::from_env().unwrap();

    let manifest = install::get_manifest(&net, &paths).expect("lista wersji");
    let mut report =
        vec![format!("Najnowsza wersja: {} ({} wersji)", manifest.latest.release, manifest.versions.len())];

    let cases = [
        ("Vanilla 1.21.4", "1.21.4", LoaderKind::Vanilla),
        ("Vanilla 1.8.9", "1.8.9", LoaderKind::Vanilla),
        ("Fabric 1.21.4", "1.21.4", LoaderKind::Fabric),
        ("Quilt 1.20.1", "1.20.1", LoaderKind::Quilt),
        ("Forge 1.20.1", "1.20.1", LoaderKind::Forge),
        ("NeoForge 1.21.1", "1.21.1", LoaderKind::NeoForge),
        ("Najnowsza", manifest.latest.release.as_str(), LoaderKind::Vanilla),
    ];
    let mut failures = vec![];
    for (name, game, loader) in cases {
        match case(&net, &paths, name, game, loader) {
            Ok(s) => {
                println!("OK  {s}");
                report.push(format!("OK  {s}"));
            }
            Err(e) => {
                println!("ERR {e}");
                report.push(format!("ERR {e}"));
                failures.push(e);
            }
        }
    }
    annotate("notice", "Instalacja i start gry", &report.join("\n"));
    assert!(failures.is_empty(), "Nieudane: {failures:#?}");
}

#[test]
#[ignore]
fn real_modrinth() {
    let root = root().join("modrinth");
    let _ = fs::remove_dir_all(&root);
    let net = Net::from_env().unwrap();
    let res = modrinth::search(
        &net,
        &modrinth::SearchQuery {
            text: "sodium",
            kind: ContentKind::Mod,
            game_version: "1.21.4",
            loaders: &["fabric"],
            sort: modrinth::SortBy::Relevance,
            offset: 0,
        },
    )
    .unwrap();
    assert!(!res.hits.is_empty());
    // Mod Menu wymaga Fabric API? Instalujemy coś z zależnością: "modmenu" + coś bez.
    let r = modrinth::install_project(&net, &root, ContentKind::Mod, "modmenu", "1.21.4", &["fabric"]).unwrap();
    let r2 = modrinth::install_project(&net, &root, ContentKind::Mod, "sodium", "1.21.4", &["fabric"]).unwrap();
    // Logowanie w grze: In-Game Account Switcher musi się pobrać i zostać wykryty.
    assert!(!mods::has_account_switcher(&root));
    let ias =
        modrinth::install_project(&net, &root, ContentKind::Mod, mods::ACCOUNT_SWITCHER_SLUG, "1.21.4", &["fabric"])
            .unwrap();
    annotate("notice", "In-Game Account Switcher", &format!("{:?}", ias.installed));
    assert!(mods::has_account_switcher(&root), "nie wykryto IAS: {:?}", ias.installed);
    let local = mods::list(&root, ContentKind::Mod);
    let names: Vec<_> = local.iter().map(|f| format!("{} {}", f.name, f.version.clone().unwrap_or_default())).collect();
    let ups = modrinth::check_updates(&net, &root, "1.21.4", &["fabric"]).unwrap();
    annotate(
        "notice",
        "Modrinth",
        &format!(
            "Wyniki: {} | zainstalowano: {:?} + {:?} | mody: {:?} | aktualizacje: {}",
            res.total_hits,
            r.installed,
            r2.installed,
            names,
            ups.len()
        ),
    );
    assert!(local.len() >= 2);

    // Prawdziwy modpack (.mrpack) z Modrinth
    let paths = Paths::at(root.join("launcher")).unwrap();
    let inst =
        mc_launcher::modpack::install_from_modrinth(&net, &paths, "fabulously-optimized", 4096, &Progress::default())
            .unwrap();
    let mods = mods::list(&inst.game_dir(), ContentKind::Mod);
    annotate(
        "notice",
        "Modpack",
        &format!(
            "{} – {} | {} modów | config: {}",
            inst.name,
            inst.display_version(),
            mods.len(),
            inst.game_dir().join("config").exists()
        ),
    );
    assert!(mods.len() >= 5, "za mało modów w modpacku: {}", mods.len());
}

#[test]
#[ignore]
fn real_microsoft_endpoint() {
    // Nieistniejący Client ID: Microsoft musi odpowiedzieć błędem OAuth
    // (a nie 404) – to potwierdza poprawny adres i format zapytania.
    let net = Net::from_env().unwrap();
    let err = mc_launcher::auth::start_device_code(&net, "00000000-0000-0000-0000-000000000000").unwrap_err();
    let msg = format!("{err:#}");
    annotate("notice", "Microsoft", &msg);
    assert!(msg.contains("Microsoft odrzucił"), "{msg}");

    // Prawdziwy Client ID Burg Client: kod urządzenia musi zostać wydany,
    // a pierwsze odpytanie o token ma zwrócić „authorization_pending”
    // (to potwierdza, że w Azure włączono przepływy klienta publicznego).
    let id = mc_launcher::settings::Settings::default().client_id();
    let dc = mc_launcher::auth::start_device_code(&net, &id).expect("kod urządzenia dla wbudowanego Client ID");
    assert!(!dc.user_code.is_empty());
    let text = net
        .client
        .post(format!("{}/token", net.ep.msa))
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", id.as_str()),
            ("device_code", dc.device_code.as_str()),
        ])
        .send()
        .and_then(|r| r.text())
        .unwrap();
    annotate("notice", "Microsoft (Burg Client ID)", &text);
    assert!(text.contains("authorization_pending"), "{text}");
}

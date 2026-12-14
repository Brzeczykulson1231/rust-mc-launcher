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

// ---------------------------------------------------------------- mod Burg Badge

/// Mod Burg Badge w prawdziwej grze: lokalny serwer 1.21.4 (offline), dwóch graczy
/// na Fabric z modem, zrzut ekranu nicku nad głową i tabeli graczy (Tab).
/// Działa tylko na Linuksie z ekranami Xvfb :91 i :92 oraz ze zbudowanym modem
/// w `MCL_BADGE_JAR`. Zrzuty trafiają do `MCL_SCREENS` (domyślnie `<root>/screens`).
#[test]
#[ignore]
fn real_badge_mod() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};

    let Ok(jar) = std::env::var("MCL_BADGE_JAR") else {
        println!("Brak MCL_BADGE_JAR – pomijam");
        return;
    };
    let root = root().join("badge");
    let _ = fs::remove_dir_all(root.join("instances"));
    let screens = std::env::var("MCL_SCREENS").map(PathBuf::from).unwrap_or_else(|_| root.join("screens"));
    fs::create_dir_all(&screens).unwrap();
    let paths = Paths::at(root.clone()).unwrap();
    let net = Net::from_env().unwrap();
    let game_owned = std::env::var("MCL_BADGE_MC").unwrap_or_else(|_| "1.21.4".into());
    let game = game_owned.as_str();

    // --- dwa profile Fabric z modem i Fabric API
    let lv = loaders::pick_default(&loaders::loader_versions(&net, LoaderKind::Fabric, game).unwrap()).unwrap();
    let make = |name: &str, extra: &str| {
        let mut inst = instance::create(
            &paths,
            NewInstance { name, version: game, loader: LoaderKind::Fabric, loader_version: &lv, max_ram_mb: 1536 },
        )
        .unwrap();
        inst.join_server = "localhost:25599".into();
        inst.width = 1280;
        inst.height = 720;
        inst.jvm_args = extra.into();
        let gd = inst.game_dir();
        fs::create_dir_all(gd.join("mods")).unwrap();
        fs::copy(&jar, gd.join("mods").join("burg-badge.jar")).unwrap();
        modrinth::install_project(&net, &gd, ContentKind::Mod, "fabric-api", game, &["fabric"]).unwrap();
        fs::write(
            gd.join("options.txt"),
            "pauseOnLostFocus:false\nrenderDistance:3\nsimulationDistance:5\ngraphicsMode:0\nguiScale:2\n\
             onboardAccessibility:false\ntutorialStep:none\nskipMultiplayerWarning:true\njoinedFirstServer:true\n\
             narrator:0\nsoundCategory_master:0.0\nfullscreen:false\nhideServerAddress:true\n",
        )
        .unwrap();
        inst.save().unwrap();
        let v = install::prepare(&net, &paths, &inst.install_request(), None, &Progress::default(), false).unwrap();
        (inst, v)
    };
    // Z serwerem Burg (MCL_BADGE_API + atrapa sesji Mojang w MCL_SESSION_MOCK) gracze
    // muszą zobaczyć się nawzajem przez serwer. Bez niego – burger kolegi wpisany na sztywno.
    let api = std::env::var("MCL_BADGE_API").unwrap_or_default();
    let via_server = !api.is_empty();
    let (args_a, args_b) = if via_server {
        let mock = std::env::var("MCL_SESSION_MOCK").expect("MCL_SESSION_MOCK");
        let a = format!(
            "-Dburgbadge.api={api} -Dminecraft.api.session.host={mock} -Dminecraft.api.services.host={mock} \
             -Dminecraft.api.profiles.host={mock}"
        );
        (a.clone(), a)
    } else {
        let friend_uuid = mc_launcher::auth::offline_uuid("BurgFriend");
        (format!("-Dburgbadge.extra={friend_uuid}"), String::new())
    };
    let (inst_a, v_a) = make("Badge A", &args_a);
    let (inst_b, v_b) = make("Badge B", &args_b);
    // Z serwerem Burg gracze udają konta Microsoft: atrapa usług Mojang wydaje im certyfikaty
    // (token „uuid:<uuid>” mówi atrapie, dla kogo).
    let account = |name: &str| {
        let mut a = Account::offline(name);
        if via_server {
            a.kind = mc_launcher::auth::AccountKind::Microsoft;
            a.access_token = format!("uuid:{}", a.uuid);
        }
        a
    };
    let spec_a = launch::build(&paths, &inst_a, &v_a, &account("CiTester")).unwrap();
    let spec_b = launch::build(&paths, &inst_b, &v_b, &account("BurgFriend")).unwrap();

    // --- serwer vanilla 1.21.4 w trybie offline
    let manifest = install::get_manifest(&net, &paths).unwrap();
    let entry = manifest.versions.iter().find(|v| v.id == game).unwrap();
    let vjson: serde_json::Value = net.client.get(&entry.url).send().unwrap().json().unwrap();
    let server_url = vjson["downloads"]["server"]["url"].as_str().unwrap();
    let sdir = root.join("server");
    let _ = fs::remove_dir_all(&sdir);
    fs::create_dir_all(&sdir).unwrap();
    let bytes = net.client.get(server_url).send().unwrap().bytes().unwrap();
    fs::write(sdir.join("server.jar"), &bytes).unwrap();
    fs::write(sdir.join("eula.txt"), "eula=true\n").unwrap();
    fs::write(
        sdir.join("server.properties"),
        "online-mode=false\nserver-port=25599\nlevel-type=minecraft\\:flat\nspawn-protection=0\n\
         generate-structures=false\nspawn-monsters=false\nspawn-animals=false\nview-distance=3\n\
         enforce-secure-profile=false\n\
         simulation-distance=5\nmotd=Burg Badge test\n",
    )
    .unwrap();
    let server_log = Arc::new(Mutex::new(String::new()));
    // Serwer gry sprawdza certyfikaty graczy kluczami z usług Mojang – w teście z atrapy.
    let mut server_args: Vec<String> = vec!["-Xmx1G".into()];
    if let Ok(mock) = std::env::var("MCL_SESSION_MOCK") {
        if via_server {
            for h in ["session", "services", "profiles"] {
                server_args.push(format!("-Dminecraft.api.{h}.host={mock}"));
            }
        }
    }
    server_args.extend(["-jar".into(), "server.jar".into(), "nogui".into()]);
    let mut server = Command::new(&spec_a.java)
        .args(&server_args)
        .current_dir(&sdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    {
        let out = server.stdout.take().unwrap();
        let log = server_log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                println!("[serwer] {line}");
                log.lock().unwrap().push_str(&(line + "\n"));
            }
        });
    }
    let mut stdin = server.stdin.take().unwrap();
    let wait_for = |what: &str, secs: u64| {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            if server_log.lock().unwrap().contains(what) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        false
    };
    assert!(wait_for("Done (", 240), "serwer nie wystartował");

    // --- dwóch klientów, każdy na swoim ekranie Xvfb
    let log_a: SharedLog = Default::default();
    let log_b: SharedLog = Default::default();
    std::env::set_var("DISPLAY", ":92");
    let mut b = RunningGame::spawn(&spec_b, inst_b.dir.clone(), inst_b.name.clone(), log_b.clone()).unwrap();
    std::env::set_var("DISPLAY", ":91");
    let mut a = RunningGame::spawn(&spec_a, inst_a.dir.clone(), inst_a.name.clone(), log_a.clone()).unwrap();
    let joined = wait_for("CiTester joined the game", 420) && wait_for("BurgFriend joined the game", 120);

    let text_a = || log_a.lock().unwrap().iter().map(|l| format!("{}\n", l.text)).collect::<String>();
    let mut shots = vec![];
    if joined {
        std::thread::sleep(Duration::from_secs(20));
        for cmd in [
            "time set day",
            "weather clear",
            "gamerule doDaylightCycle false",
            "gamemode creative @a",
            "tp CiTester 0.5 -60 0.5 0 0",
            "tp BurgFriend 0.5 -60 4.5 180 0",
        ] {
            writeln!(stdin, "{cmd}").unwrap();
        }
        stdin.flush().unwrap();
        if via_server {
            // Czekamy, aż obaj zgłoszą się na serwerze Burg i zobaczą drugiego gracza.
            let end = Instant::now() + Duration::from_secs(150);
            while Instant::now() < end && !text_a().contains("Innych graczy Burg Client w pobliżu: 1") {
                std::thread::sleep(Duration::from_secs(1));
            }
            std::thread::sleep(Duration::from_secs(3));
        } else {
            std::thread::sleep(Duration::from_secs(12));
        }
        let shot = |name: &str| {
            let file = screens.join(name);
            let ok = Command::new("import")
                .args(["-display", ":91", "-window", "root"])
                .arg(&file)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            println!("zrzut {}: {ok}", file.display());
            ok
        };
        shots.push(("nick nad głową", shot("badge-nametag.png")));
        // Tab: trzymamy klawisz w oknie gry.
        let xdo = |args: &[&str]| {
            let _ = Command::new("xdotool").env("DISPLAY", ":91").args(args).status();
        };
        xdo(&["search", "--sync", "--name", "Minecraft", "windowfocus", "--sync"]);
        xdo(&["mousemove", "640", "360", "click", "1"]);
        std::thread::sleep(Duration::from_millis(500));
        xdo(&["keydown", "Tab"]);
        std::thread::sleep(Duration::from_millis(1500));
        shots.push(("tabela Tab", shot("badge-tab.png")));
        xdo(&["keyup", "Tab"]);
    }
    let all_a = text_a();
    fs::write(screens.join("klient-a.log"), &all_a).unwrap();
    fs::write(screens.join("serwer.log"), server_log.lock().unwrap().as_str()).unwrap();

    let _ = writeln!(stdin, "stop");
    a.kill();
    b.kill();
    std::thread::sleep(Duration::from_secs(3));
    let _ = server.kill();
    let _ = server.wait();

    let loaded = all_a.contains("[BurgBadge] Załadowano");
    let sees_friend = !via_server || all_a.contains("Innych graczy Burg Client w pobliżu: 1");
    let reported = !via_server || all_a.contains("Zgłoszono gracza CiTester");
    let mixin_err = all_a.lines().find(|l| l.contains("Mixin") && (l.contains("ERROR") || l.contains("failed")));
    let tail: String =
        all_a.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    annotate(
        if loaded && joined && mixin_err.is_none() && sees_friend { "notice" } else { "error" },
        &format!("Burg Badge w grze ({game}){}", if via_server { " przez serwer Burg" } else { "" }),
        &format!(
            "mod załadowany: {loaded} | obaj gracze na serwerze: {joined} | zgłoszony na serwerze Burg: {reported} | \
             widzi burgera kolegi: {sees_friend} | błąd mixinów: {:?} | zrzuty: {shots:?}\n---\n{tail}",
            mixin_err
        ),
    );
    assert!(loaded, "mod się nie załadował");
    assert!(mixin_err.is_none(), "błąd mixinów: {mixin_err:?}");
    assert!(joined, "gracze nie weszli na serwer");
    assert!(reported, "gracz nie zgłosił się na serwerze Burg");
    assert!(sees_friend, "gracz nie dostał z serwera Burg informacji o koledze");
}

/// Prawdziwy serwer Burg na Cloudflare: odpowiada, daje challenge, lookup działa,
/// a zgłoszenie bez logowania w Mojang jest odrzucane.
#[test]
#[ignore]
fn real_burg_server() {
    let net = Net::from_env().unwrap();
    let base = mc_launcher::settings::Settings::default().badge_api();
    assert!(!base.is_empty());
    let mut out = vec![format!("adres: {base}")];
    // Świeża subdomena workers.dev może potrzebować chwili na DNS.
    let mut home = None;
    for _ in 0..20 {
        match net.client.get(&base).send().and_then(|r| r.text()) {
            Ok(t) => {
                home = Some(t);
                break;
            }
            Err(e) => {
                out.push(format!("czekam: {e}"));
                std::thread::sleep(Duration::from_secs(15));
            }
        }
    }
    let home = home.expect("serwer Burg nie odpowiada");
    out.push(format!("GET / → {home}"));
    assert!(home.contains("\"ok\":true"), "{home}");
    let ch: serde_json::Value = net.client.get(format!("{base}/v1/challenge")).send().unwrap().json().unwrap();
    let sid = ch["serverId"].as_str().unwrap().to_string();
    assert_eq!(sid.len(), 40);
    let lk: serde_json::Value = net
        .client
        .post(format!("{base}/v1/lookup"))
        .json(&serde_json::json!({"ids": ["00000000-0000-0000-0000-000000000001"]}))
        .send()
        .unwrap()
        .json()
        .unwrap();
    out.push(format!("lookup → {lk}"));
    assert_eq!(lk["burg"], serde_json::json!([]));
    let hello = net
        .client
        .post(format!("{base}/v1/hello"))
        .json(&serde_json::json!({"name": "CiTester", "serverId": sid}))
        .send()
        .unwrap();
    out.push(format!("hello bez logowania → {}", hello.status()));
    assert_eq!(hello.status().as_u16(), 403);
    annotate("notice", "Serwer Burg (Cloudflare)", &out.join("\n"));
}

//! Test end-to-end na lokalnym serwerze udającym Mojanga, Fabric, Modrinth
//! i logowanie Microsoft. Sprawdza całą ścieżkę: lista wersji → instalacja
//! (klient, biblioteki, natywne, zasoby, Java) → loader → logowanie →
//! uruchomienie „Javy” → mody z Modrinth → aktualizacje.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mc_launcher::auth::{self, AccountKind};
use mc_launcher::downloader::{sha1_hex, Progress};
use mc_launcher::game::{GameEvent, RunningGame, SharedLog};
use mc_launcher::install::{self, InstallRequest};
use mc_launcher::instance::{self, NewInstance};
use mc_launcher::launch;
use mc_launcher::loaders::{self, LoaderKind};
use mc_launcher::modrinth::{self, SearchQuery, SortBy};
use mc_launcher::mods::{self, ContentKind};
use mc_launcher::net::{Endpoints, Net};
use mc_launcher::paths::Paths;
use serde_json::{json, Value};

type Routes = Arc<Mutex<HashMap<String, Vec<u8>>>>;

fn jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        for (name, body) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
    }
    buf.into_inner()
}

fn os_name() -> &'static str {
    mc_launcher::manifest::os_name()
}

struct Mock {
    base: String,
    routes: Routes,
    token_polls: Arc<AtomicUsize>,
}

impl Mock {
    fn add(&self, path: &str, body: impl Into<Vec<u8>>) -> String {
        self.routes.lock().unwrap().insert(path.to_string(), body.into());
        format!("{}{}", self.base, path)
    }

    fn add_json(&self, path: &str, v: &Value) -> (String, String, u64) {
        let body = serde_json::to_vec(v).unwrap();
        let sha = sha1_hex(&body);
        let size = body.len() as u64;
        (self.add(path, body), sha, size)
    }

    fn file(&self, path: &str, body: Vec<u8>) -> Value {
        let sha = sha1_hex(&body);
        let size = body.len();
        let url = self.add(path, body);
        json!({"url": url, "sha1": sha, "size": size})
    }
}

fn start_server() -> Mock {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let routes: Routes = Default::default();
    let token_polls = Arc::new(AtomicUsize::new(0));
    let (r, polls, b) = (routes.clone(), token_polls.clone(), base.clone());
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let url = req.url().to_string();
            let path = url.split('?').next().unwrap().to_string();
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let (status, out) = handle(&r, &polls, &b, req.method().as_str(), &path, &url, &body);
            let resp = tiny_http::Response::from_data(out).with_status_code(status);
            let _ = req.respond(resp);
        }
    });
    Mock { base, routes, token_polls }
}

fn handle(routes: &Routes, polls: &AtomicUsize, base: &str, method: &str, path: &str, full: &str, body: &str) -> (u16, Vec<u8>) {
    let j = |v: Value| serde_json::to_vec(&v).unwrap();
    match (method, path) {
        ("POST", "/msa/devicecode") => {
            assert!(body.contains("client_id=test-client"), "brak client_id: {body}");
            assert!(body.contains("XboxLive.signin"), "zły scope: {body}");
            (200, j(json!({
                "user_code": "ABCD-1234", "device_code": "dev-123",
                "verification_uri": "https://www.microsoft.com/link",
                "expires_in": 60, "interval": 1, "message": "Wpisz kod"
            })))
        }
        ("POST", "/msa/token") => {
            if body.contains("grant_type=refresh_token") {
                return (200, j(json!({"access_token": "msa-access-2", "refresh_token": "msa-refresh-2"})));
            }
            assert!(body.contains("device_code=dev-123"));
            if polls.fetch_add(1, Ordering::SeqCst) == 0 {
                (400, j(json!({"error": "authorization_pending"})))
            } else {
                (200, j(json!({"access_token": "msa-access", "refresh_token": "msa-refresh"})))
            }
        }
        ("POST", "/xbl/user/authenticate") => {
            let v: Value = serde_json::from_str(body).unwrap();
            let ticket = v["Properties"]["RpsTicket"].as_str().unwrap();
            assert!(ticket.starts_with("d=msa-access"), "zły RpsTicket {ticket}");
            (200, j(json!({"Token": "xbl-token", "DisplayClaims": {"xui": [{"uhs": "userhash"}]}})))
        }
        ("POST", "/xsts/xsts/authorize") => {
            let v: Value = serde_json::from_str(body).unwrap();
            assert_eq!(v["Properties"]["UserTokens"][0], "xbl-token");
            assert_eq!(v["RelyingParty"], "rp://api.minecraftservices.com/");
            (200, j(json!({"Token": "xsts-token", "DisplayClaims": {"xui": [{"uhs": "userhash"}]}})))
        }
        ("POST", "/mcs/authentication/login_with_xbox") => {
            let v: Value = serde_json::from_str(body).unwrap();
            if v["identityToken"] != "XBL3.0 x=userhash;xsts-token" {
                return (400, b"bad identity token".to_vec());
            }
            (200, j(json!({"access_token": "mc-token", "expires_in": 86400})))
        }
        ("GET", "/mcs/minecraft/profile") => (200, j(json!({
            "id": "0123456789abcdef0123456789abcdef", "name": "MockPlayer",
            "skins": [{"url": "http://textures.minecraft.net/texture/abc", "state": "ACTIVE"}]
        }))),
        ("GET", "/modrinth/v2/search") => {
            assert!(full.contains("facets="), "brak facets");
            (200, j(json!({"hits": [{"project_id": "sodium", "slug": "sodium", "title": "Sodium",
                "description": "Szybki renderer", "downloads": 1000, "author": "jellysquid"}],
                "total_hits": 1, "offset": 0})))
        }
        ("POST", "/modrinth/v2/version_files/update") => {
            let v: Value = serde_json::from_str(body).unwrap();
            let r = routes.lock().unwrap();
            let old_hash = sha1_hex(r.get("/files/sodium-1.jar").unwrap());
            let new_body = r.get("/files/sodium-2.jar").unwrap();
            let mut out = serde_json::Map::new();
            if v["hashes"].as_array().unwrap().iter().any(|h| h == &json!(old_hash)) {
                out.insert(old_hash, json!({
                    "id": "sod-v2", "project_id": "sodium", "name": "Sodium 2", "version_number": "2",
                    "version_type": "release",
                    "files": [{"url": format!("{base}/files/sodium-2.jar"), "filename": "sodium-2.jar",
                               "primary": true, "size": new_body.len(), "hashes": {"sha1": sha1_hex(new_body)}}],
                    "dependencies": []
                }));
            }
            (200, j(Value::Object(out)))
        }
        _ => match routes.lock().unwrap().get(path) {
            Some(b) => (200, b.clone()),
            None => (404, format!("brak {path}").into_bytes()),
        },
    }
}

/// Buduje fałszywy świat Mojanga. Zwraca id wersji.
fn setup_mojang(m: &Mock) {
    let os = os_name();
    // Klient i biblioteki
    let client = m.file("/files/client.jar", jar(&[("net/minecraft/Main.class", b"cafebabe")]));
    let lib = m.file("/files/lib.jar", jar(&[("lib/A.class", b"x")]));
    let natives = m.file(
        "/files/natives.jar",
        jar(&[
            ("META-INF/MANIFEST.MF", b"x"),
            ("windows/x64/org/lwjgl/lwjgl.dll", b"dll64"),
            ("linux/x64/org/lwjgl/liblwjgl.so", b"so64"),
            ("macos/arm64/org/lwjgl/liblwjgl.dylib", b"dylib"),
        ]),
    );
    let natives_arm = m.file("/files/natives-arm.jar", jar(&[("windows/arm64/org/lwjgl/lwjgl.dll", b"ARM")]));

    // Zasoby
    let mut objects = serde_json::Map::new();
    for (name, content) in [("minecraft/sounds/a.ogg", "dzwiek"), ("minecraft/lang/pl_pl.json", "{}")] {
        let hash = sha1_hex(content.as_bytes());
        m.add(&format!("/resources/{}/{}", &hash[..2], hash), content);
        objects.insert(name.into(), json!({"hash": hash, "size": content.len()}));
    }
    let (idx_url, idx_sha, idx_size) = m.add_json("/mojang/assets/19.json", &json!({"objects": objects}));

    let mk_lib = |name: &str, art: &Value, path: &str, rules: Value| {
        let mut a = art.clone();
        a["path"] = json!(path);
        json!({"name": name, "downloads": {"artifact": a}, "rules": rules})
    };
    let version = json!({
        "id": "1.21.4", "type": "release", "mainClass": "net.minecraft.client.main.Main",
        "assetIndex": {"id": "19", "sha1": idx_sha, "size": idx_size, "url": idx_url},
        "downloads": {"client": client},
        "javaVersion": {"component": "java-runtime-delta", "majorVersion": 21},
        "libraries": [
            mk_lib("com.example:lib:1.0", &lib, "com/example/lib/1.0/lib-1.0.jar", json!([])),
            mk_lib(&format!("org.lwjgl:lwjgl:3.3.3:natives-{}", if os == "osx" { "macos" } else { os }),
                   &natives, "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives.jar",
                   json!([{"action": "allow", "os": {"name": os}}])),
            mk_lib(&format!("org.lwjgl:lwjgl:3.3.3:natives-{}-arm64", if os == "osx" { "macos" } else { os }),
                   &natives_arm, "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-arm64.jar",
                   json!([{"action": "allow", "os": {"name": os}}])),
            mk_lib("com.example:other-os:1.0", &lib, "other-os.jar",
                   json!([{"action": "allow", "os": {"name": "nonexistent-os"}}])),
        ],
        "arguments": {
            "game": ["--username", "${auth_player_name}", "--uuid", "${auth_uuid}", "--accessToken",
                     "${auth_access_token}", "--version", "${version_name}", "--gameDir", "${game_directory}",
                     "--assetsDir", "${assets_root}", "--assetIndex", "${assets_index_name}",
                     "--userType", "${user_type}"],
            "jvm": ["-Djava.library.path=${natives_directory}", "-cp", "${classpath}"]
        }
    });
    let (vurl, vsha, _) = m.add_json("/mojang/v/1.21.4.json", &version);
    m.add_json("/mojang/version_manifest_v2.json", &json!({
        "latest": {"release": "1.21.4", "snapshot": "1.21.4"},
        "versions": [{"id": "1.21.4", "type": "release", "url": vurl, "sha1": vsha}]
    }));

    // Java: „java” to skrypt wypisujący argumenty.
    let script = b"#!/bin/sh\necho \"FAKEJAVA $*\"\necho '[main/ERROR]: test bledu' 1>&2\nexit 0\n".to_vec();
    let java_file = m.file("/java/files/java", script.clone());
    let javaw_file = m.file("/java/files/javaw.exe", b"MZ fake".to_vec());
    let (murl, msha, msize) = m.add_json("/java/manifest.json", &json!({"files": {
        "bin": {"type": "directory"},
        "bin/java": {"type": "file", "executable": true, "downloads": {"raw": java_file}},
        "bin/javaw.exe": {"type": "file", "executable": true, "downloads": {"raw": javaw_file}},
        "jre.bundle/Contents/Home/bin/java": {"type": "file", "executable": true, "downloads": {"raw": java_file}},
        "legal/link": {"type": "link", "target": "../x"}
    }}));
    let entry = json!([{"manifest": {"url": murl, "sha1": msha, "size": msize}}]);
    let mut all = serde_json::Map::new();
    for p in ["windows-x64", "windows-arm64", "windows-x86", "linux", "linux-i386", "mac-os", "mac-os-arm64"] {
        all.insert(p.into(), json!({"java-runtime-delta": entry}));
    }
    m.add_json("/java/all.json", &Value::Object(all));
}

fn setup_fabric(m: &Mock) {
    m.add_json("/fabric/v2/versions/loader/1.21.4", &json!([
        {"loader": {"version": "0.17.0-beta.1", "stable": false}},
        {"loader": {"version": "0.16.9", "stable": true}}
    ]));
    let loader_jar = jar(&[("net/fabricmc/loader/Knot.class", b"x")]);
    let sha = sha1_hex(&loader_jar);
    m.add("/maven/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar", loader_jar);
    m.add_json("/fabric/v2/versions/loader/1.21.4/0.16.9/profile/json", &json!({
        "id": "fabric-loader-0.16.9-1.21.4", "inheritsFrom": "1.21.4", "type": "release",
        "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
        "arguments": {"game": [], "jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main "]},
        "libraries": [{"name": "net.fabricmc:fabric-loader:0.16.9", "url": format!("{}/maven/", m.base), "sha1": sha}]
    }));
}

fn setup_modrinth(m: &Mock) {
    let fmj = |id: &str, ver: &str| format!(r#"{{"id":"{id}","name":"{id}","version":"{ver}"}}"#);
    let sod1 = jar(&[("fabric.mod.json", fmj("Sodium", "1").as_bytes())]);
    let sod2 = jar(&[("fabric.mod.json", fmj("Sodium", "2").as_bytes())]);
    let api = jar(&[("fabric.mod.json", fmj("Fabric API", "0.110").as_bytes())]);
    let ver = |id: &str, pid: &str, file: &str, body: &[u8], deps: Value| json!({
        "id": id, "project_id": pid, "name": id, "version_number": "1", "version_type": "release",
        "files": [{"url": format!("{}/files/{file}", m.base), "filename": file, "primary": true,
                   "size": body.len(), "hashes": {"sha1": sha1_hex(body)}}],
        "dependencies": deps
    });
    m.add_json("/modrinth/v2/project/sodium/version", &json!([ver("sod-v1", "sodium", "sodium-1.jar", &sod1,
        json!([{"project_id": "fabric-api", "dependency_type": "required"},
               {"project_id": "optional-thing", "dependency_type": "optional"}]))]));
    m.add_json("/modrinth/v2/project/fabric-api/version", &json!([ver("api-v1", "fabric-api", "fabric-api.jar", &api, json!([]))]));
    m.add("/files/sodium-1.jar", sod1);
    m.add("/files/sodium-2.jar", sod2);
    m.add("/files/fabric-api.jar", api);
}

fn temp_root(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("mcl-e2e-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    p
}

fn file_text(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default()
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
    let _ = file_text(Path::new("/nonexistent"));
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

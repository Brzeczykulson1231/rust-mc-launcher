//! Fałszywe serwery Mojanga/Fabric/Modrinth/Microsoft do testów i zrzutów GUI.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mc_launcher::downloader::sha1_hex;
use serde_json::{json, Value};

type Routes = Arc<Mutex<HashMap<String, Vec<u8>>>>;

pub fn jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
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

pub fn os_name() -> &'static str {
    mc_launcher::manifest::os_name()
}

pub struct Mock {
    pub base: String,
    pub routes: Routes,
    pub token_polls: Arc<AtomicUsize>,
}

impl Mock {
    pub fn add(&self, path: &str, body: impl Into<Vec<u8>>) -> String {
        self.routes.lock().unwrap().insert(path.to_string(), body.into());
        format!("{}{}", self.base, path)
    }

    pub fn add_json(&self, path: &str, v: &Value) -> (String, String, u64) {
        let body = serde_json::to_vec(v).unwrap();
        let sha = sha1_hex(&body);
        let size = body.len() as u64;
        (self.add(path, body), sha, size)
    }

    pub fn file(&self, path: &str, body: Vec<u8>) -> Value {
        let sha = sha1_hex(&body);
        let size = body.len();
        let url = self.add(path, body);
        json!({"url": url, "sha1": sha, "size": size})
    }
}

/// Minimalny serwer HTTP/1.1 (wątek na połączenie, `Connection: close`).
/// Własny zamiast tiny_http, bo jego pula wątków potrafiła gubić połączenia.
pub fn start_server() -> Mock {
    use std::io::{BufRead, BufReader, Read};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let routes: Routes = Default::default();
    let token_polls = Arc::new(AtomicUsize::new(0));
    let (r, polls, b) = (routes.clone(), token_polls.clone(), base.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (r, polls, b) = (r.clone(), polls.clone(), b.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    return;
                }
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let url = parts.next().unwrap_or("/").to_string();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" || h == "\n" {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                let mut body = vec![0u8; len];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).to_string();
                let path = url.split('?').next().unwrap().to_string();
                let (status, out) = handle(&r, &polls, &b, &method, &path, &url, &body);
                let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&out);
                let _ = stream.flush();
            });
        }
    });
    Mock { base, routes, token_polls }
}

fn handle(
    routes: &Routes,
    polls: &AtomicUsize,
    base: &str,
    method: &str,
    path: &str,
    full: &str,
    body: &str,
) -> (u16, Vec<u8>) {
    let j = |v: Value| serde_json::to_vec(&v).unwrap();
    match (method, path) {
        ("POST", "/msa/devicecode") => {
            assert!(body.contains("client_id=test-client"), "brak client_id: {body}");
            assert!(body.contains("XboxLive.signin"), "zły scope: {body}");
            (
                200,
                j(json!({
                    "user_code": "ABCD-1234", "device_code": "dev-123",
                    "verification_uri": "https://www.microsoft.com/link",
                    "expires_in": 60, "interval": 1, "message": "Wpisz kod"
                })),
            )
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
        ("POST", "/mcs/minecraft/profile/skins") => {
            assert!(body.contains("name=\"variant\""), "brak wariantu");
            assert!(body.contains("slim"), "oczekiwano slim");
            (
                200,
                j(json!({"id": "0123456789abcdef0123456789abcdef", "name": "MockPlayer",
                "skins": [{"url": "http://textures.minecraft.net/texture/nowy", "state": "ACTIVE"}]})),
            )
        }
        ("GET", "/mcs/minecraft/profile") => (
            200,
            j(json!({
                "id": "0123456789abcdef0123456789abcdef", "name": "MockPlayer",
                "skins": [{"url": "http://textures.minecraft.net/texture/abc", "state": "ACTIVE"}]
            })),
        ),
        ("GET", "/modrinth/v2/search") if full.contains("modpack") => (
            200,
            j(json!({"hits": [
                {"project_id": "fo", "slug": "fabulously-optimized", "title": "Optymalizacja",
                 "description": "Prosty modpack zwiększający FPS, z lepszą grafiką i ustawieniami.", "downloads": 9_800_000, "author": "robotkoer"},
                {"project_id": "fo", "slug": "x", "title": "Przygoda+",
                 "description": "Nowe biomy, struktury i potwory – na Fabric.", "downloads": 1_250_000, "author": "autor"}],
                "total_hits": 2, "offset": 0})),
        ),
        ("GET", "/modrinth/v2/search") => {
            assert!(full.contains("facets="), "brak facets");
            (
                200,
                j(json!({"hits": [
                {"project_id": "sodium", "slug": "sodium", "title": "Sodium",
                 "description": "Nowoczesny silnik renderowania – dużo więcej FPS.", "downloads": 61_500_000, "author": "jellysquid3"},
                {"project_id": "fabric-api", "slug": "fabric-api", "title": "Fabric API",
                 "description": "Podstawowa biblioteka potrzebna większości modów Fabric.", "downloads": 98_200_000, "author": "modmuss50"},
                {"project_id": "iris", "slug": "iris", "title": "Iris Shaders",
                 "description": "Shadery kompatybilne z OptiFine, działające z Sodium.", "downloads": 47_000_000, "author": "coderbot"},
                {"project_id": "modmenu", "slug": "modmenu", "title": "Mod Menu",
                 "description": "Menu z listą zainstalowanych modów i ich ustawieniami.", "downloads": 52_300_000, "author": "Prospector"}],
                "total_hits": 4, "offset": 0})),
            )
        }
        ("POST", "/modrinth/v2/version_files") => {
            let v: Value = serde_json::from_str(body).unwrap();
            let r = routes.lock().unwrap();
            let mut out = serde_json::Map::new();
            for (path, file) in [("/files/sodium-1.jar", "sodium-1.jar"), ("/files/fabric-api.jar", "fabric-api.jar")] {
                let Some(bytes) = r.get(path) else { continue };
                let h = sha1_hex(bytes);
                if v["hashes"].as_array().unwrap().iter().any(|x| x == &json!(h)) {
                    out.insert(
                        h.clone(),
                        json!({
                            "id": format!("v-{file}"), "project_id": file, "name": file, "version_number": "1",
                            "version_type": "release",
                            "files": [{"url": format!("{base}{path}"), "filename": file, "primary": true,
                                       "size": bytes.len(), "hashes": {"sha1": h}}],
                            "dependencies": []
                        }),
                    );
                }
            }
            (200, j(Value::Object(out)))
        }
        ("POST", "/modrinth/v2/version_files/update") => {
            let v: Value = serde_json::from_str(body).unwrap();
            let r = routes.lock().unwrap();
            let old_hash = sha1_hex(r.get("/files/sodium-1.jar").unwrap());
            let new_body = r.get("/files/sodium-2.jar").unwrap();
            let mut out = serde_json::Map::new();
            if v["hashes"].as_array().unwrap().iter().any(|h| h == &json!(old_hash)) {
                out.insert(
                    old_hash,
                    json!({
                        "id": "sod-v2", "project_id": "sodium", "name": "Sodium 2", "version_number": "2",
                        "version_type": "release",
                        "files": [{"url": format!("{base}/files/sodium-2.jar"), "filename": "sodium-2.jar",
                                   "primary": true, "size": new_body.len(), "hashes": {"sha1": sha1_hex(new_body)}}],
                        "dependencies": []
                    }),
                );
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
pub fn setup_mojang(m: &Mock) {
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
    m.add_json(
        "/mojang/version_manifest_v2.json",
        &json!({
            "latest": {"release": "1.21.4", "snapshot": "1.21.4"},
            "versions": [{"id": "1.21.4", "type": "release", "url": vurl, "sha1": vsha}]
        }),
    );

    // Java: „java” to skrypt wypisujący argumenty.
    let script = b"#!/bin/sh\necho \"FAKEJAVA $*\"\necho '[12:00:01] [Render thread/INFO]: Setting user: Gracz'\necho '[12:00:02] [Render thread/INFO]: Backend library: LWJGL version 3.3.3'\necho '[12:00:03] [Render thread/WARN]: Missing sound for event: minecraft:item.goat_horn.play'\necho '[main/ERROR]: test bledu' 1>&2\necho '[12:00:04] [Render thread/INFO]: Sound engine started'\nsleep ${MCL_FAKE_SLEEP:-0}\nexit ${MCL_FAKE_EXIT:-0}\n".to_vec();
    let java_file = m.file("/java/files/java", script.clone());
    let javaw_file = m.file("/java/files/javaw.exe", b"MZ fake".to_vec());
    let (murl, msha, msize) = m.add_json(
        "/java/manifest.json",
        &json!({"files": {
            "bin": {"type": "directory"},
            "bin/java": {"type": "file", "executable": true, "downloads": {"raw": java_file}},
            "bin/javaw.exe": {"type": "file", "executable": true, "downloads": {"raw": javaw_file}},
            "jre.bundle/Contents/Home/bin/java": {"type": "file", "executable": true, "downloads": {"raw": java_file}},
            "legal/link": {"type": "link", "target": "../x"}
        }}),
    );
    let entry = json!([{"manifest": {"url": murl, "sha1": msha, "size": msize}}]);
    let mut all = serde_json::Map::new();
    for p in ["windows-x64", "windows-arm64", "windows-x86", "linux", "linux-i386", "mac-os", "mac-os-arm64"] {
        all.insert(p.into(), json!({"java-runtime-delta": entry}));
    }
    m.add_json("/java/all.json", &Value::Object(all));
}

/// Skórka 64x64 do podglądu awatara (twarz + czapka).
pub fn skin_png() -> Vec<u8> {
    let mut img = image::RgbaImage::new(64, 64);
    for y in 8..16 {
        for x in 8..16 {
            let c = if y < 10 {
                [70, 45, 25, 255]
            } else if (y == 12) && (x == 10 || x == 13) {
                [255, 255, 255, 255]
            } else {
                [200, 150, 110, 255]
            };
            img.put_pixel(x, y, image::Rgba(c));
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

pub fn setup_fabric(m: &Mock) {
    m.add_json(
        "/fabric/v2/versions/loader/1.21.4",
        &json!([
            {"loader": {"version": "0.17.0-beta.1", "stable": false}},
            {"loader": {"version": "0.16.9", "stable": true}}
        ]),
    );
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

pub fn setup_modrinth(m: &Mock) {
    let fmj = |id: &str, ver: &str| format!(r#"{{"id":"{id}","name":"{id}","version":"{ver}"}}"#);
    let sod1 = jar(&[("fabric.mod.json", fmj("Sodium", "1").as_bytes())]);
    let sod2 = jar(&[("fabric.mod.json", fmj("Sodium", "2").as_bytes())]);
    let api = jar(&[("fabric.mod.json", fmj("Fabric API", "0.110").as_bytes())]);
    let ver = |id: &str, pid: &str, file: &str, body: &[u8], deps: Value| {
        json!({
            "id": id, "project_id": pid, "name": id, "version_number": "1", "version_type": "release",
            "files": [{"url": format!("{}/files/{file}", m.base), "filename": file, "primary": true,
                       "size": body.len(), "hashes": {"sha1": sha1_hex(body)}}],
            "dependencies": deps
        })
    };
    m.add_json(
        "/modrinth/v2/project/sodium/version",
        &json!([ver(
            "sod-v1",
            "sodium",
            "sodium-1.jar",
            &sod1,
            json!([{"project_id": "fabric-api", "dependency_type": "required"},
               {"project_id": "optional-thing", "dependency_type": "optional"}])
        )]),
    );
    m.add_json(
        "/modrinth/v2/project/fabric-api/version",
        &json!([ver("api-v1", "fabric-api", "fabric-api.jar", &api, json!([]))]),
    );
    m.add("/files/sodium-1.jar", sod1);
    m.add("/files/sodium-2.jar", sod2);
    m.add("/files/fabric-api.jar", api);
}

/// Modpack „Optymalizacja” (Fabric 1.21.4) dostępny jako projekt `fo` na Modrinth.
pub fn mrpack(m: &Mock, files: Value) -> Vec<u8> {
    let index = json!({
        "formatVersion": 1, "game": "minecraft", "versionId": "6.0", "name": "Optymalizacja",
        "files": files,
        "dependencies": {"minecraft": "1.21.4", "fabric-loader": "0.16.9"}
    });
    let _ = m;
    jar(&[
        ("modrinth.index.json", serde_json::to_vec(&index).unwrap().as_slice()),
        ("overrides/config/sodium-options.json", b"{\"quality\":\"fast\"}"),
        ("overrides/options.txt", b"lang:pl_pl"),
        ("client-overrides/config/client.txt", b"client"),
    ])
}

pub fn setup_modpack(m: &Mock) {
    let sod = m.routes.lock().unwrap().get("/files/sodium-1.jar").cloned().expect("najpierw setup_modrinth");
    let files = json!([
        {"path": "mods/sodium-1.jar", "hashes": {"sha1": sha1_hex(&sod)}, "downloads": [format!("{}/files/sodium-1.jar", m.base)], "fileSize": sod.len()},
        {"path": "mods/server-only.jar", "hashes": {}, "env": {"client": "unsupported", "server": "required"}, "downloads": [format!("{}/files/nie-ma.jar", m.base)], "fileSize": 1}
    ]);
    let pack = mrpack(m, files);
    let sha = sha1_hex(&pack);
    let size = pack.len();
    m.add("/files/optymalizacja.mrpack", pack);
    m.add_json(
        "/modrinth/v2/project/fo/version",
        &json!([{
            "id": "fo-6", "project_id": "fo", "name": "6.0", "version_number": "6.0", "version_type": "release",
            "files": [{"url": format!("{}/files/optymalizacja.mrpack", m.base), "filename": "optymalizacja.mrpack",
                       "primary": true, "size": size, "hashes": {"sha1": sha}}],
            "dependencies": []
        }]),
    );
}

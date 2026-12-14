//! Składanie komendy uruchamiającej grę.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::auth::Account;
use crate::install::{java_component, java_executable};
use crate::instance::Instance;
use crate::manifest::{resolve_args, AssetIndex};
use crate::paths::Paths;
use crate::version::VersionJson;

#[derive(Clone, Debug)]
pub struct LaunchSpec {
    pub java: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

impl LaunchSpec {
    /// Komenda do logów – z ukrytym tokenem.
    pub fn display(&self, secret: &str) -> String {
        let mut out = format!("\"{}\"", self.java.display());
        for a in &self.args {
            let a = if !secret.is_empty() && secret != "0" { a.replace(secret, "********") } else { a.clone() };
            if a.contains(' ') {
                out.push_str(&format!(" \"{a}\""));
            } else {
                out.push(' ');
                out.push_str(&a);
            }
        }
        out
    }
}

pub fn build(paths: &Paths, inst: &Instance, v: &VersionJson, acc: &Account) -> Result<LaunchSpec> {
    let java = if inst.java_path.trim().is_empty() {
        java_executable(paths, &java_component(v))
    } else {
        PathBuf::from(inst.java_path.trim())
    };
    let game_dir = inst.game_dir();
    let natives = paths.natives(&v.id);

    // Classpath: biblioteki (bez duplikatów) + klient.
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut seen = HashSet::new();
    let mut cp: Vec<String> = Vec::new();
    for lib in v.libraries.iter().filter(|l| l.allowed()) {
        for f in lib.files().into_iter().filter(|f| f.on_classpath) {
            let p = paths.libraries().join(&f.path);
            if seen.insert(p.clone()) {
                cp.push(p.display().to_string());
            }
        }
    }
    // Wersje potomne (Fabric/Forge) mają własną kopię jara klienta.
    let own_jar = paths.version_jar(&v.id);
    let client_jar = if v.id != v.jar_id && own_jar.exists() { own_jar } else { paths.version_jar(&v.jar_id) };
    cp.push(client_jar.display().to_string());

    // Stare wersje trzymają zasoby w folderze „virtual” lub „resources”.
    let index_path = paths.assets().join("indexes").join(format!("{}.json", v.asset_index.id));
    let index: Option<AssetIndex> = fs::read(&index_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let virt = paths.assets().join("virtual").join(&v.asset_index.id);
    let game_assets = match &index {
        Some(i) if i.map_to_resources => {
            let res = game_dir.join("resources");
            copy_dir_if_missing(&virt, &res)?;
            res
        }
        Some(i) if i.is_virtual => virt,
        _ => paths.assets(),
    };

    let custom_res = inst.width > 0 && inst.height > 0;
    let server = inst.join_server.trim();
    let s = |p: &Path| p.display().to_string();
    let vars: HashMap<&str, String> = HashMap::from([
        ("auth_player_name", acc.username.clone()),
        ("auth_uuid", acc.uuid.clone()),
        ("auth_access_token", acc.access_token.clone()),
        ("auth_session", format!("token:{}:{}", acc.access_token, acc.uuid)),
        ("auth_xuid", acc.xuid.clone()),
        ("clientid", String::new()),
        ("user_type", acc.user_type().to_string()),
        ("user_properties", "{}".to_string()),
        ("version_name", v.id.clone()),
        ("version_type", v.kind.clone()),
        ("game_directory", s(&game_dir)),
        ("assets_root", s(&paths.assets())),
        ("game_assets", s(&game_assets)),
        ("assets_index_name", v.asset_index.id.clone()),
        ("natives_directory", s(&natives)),
        ("library_directory", s(&paths.libraries())),
        ("classpath_separator", sep.to_string()),
        ("launcher_name", "rust-mc-launcher".to_string()),
        ("launcher_version", env!("CARGO_PKG_VERSION").to_string()),
        ("classpath", cp.join(sep)),
        ("resolution_width", inst.width.to_string()),
        ("resolution_height", inst.height.to_string()),
        ("quickPlayMultiplayer", server.to_string()),
    ]);

    // Dołączanie do serwera: nowe wersje mają „quick play”, stare – --server/--port.
    let quick_play = !server.is_empty()
        && v.arguments.as_ref().is_some_and(|a| has_arg(&a.game, "--quickPlayMultiplayer"));
    let features = HashMap::from([
        ("has_custom_resolution".to_string(), custom_res),
        ("is_quick_play_multiplayer".to_string(), quick_play),
    ]);
    let mut args = vec![format!("-Xmx{}M", inst.max_ram_mb)];
    args.extend(inst.jvm_args.split_whitespace().map(String::from));

    // JVM: nowe wersje mają listę w `arguments.jvm`; stare – stałe argumenty.
    let mut jvm = v
        .arguments
        .as_ref()
        .map(|a| resolve_args(&a.jvm, &features))
        .unwrap_or_default();
    if !jvm.iter().any(|a| a == "-cp" || a == "-classpath") {
        let mut legacy = vec![
            "-Djava.library.path=${natives_directory}".to_string(),
            "-cp".to_string(),
            "${classpath}".to_string(),
        ];
        legacy.append(&mut jvm);
        jvm = legacy;
    }

    // Gra: `arguments.game`, a jeśli puste – stare `minecraftArguments`.
    let modern_game = v
        .arguments
        .as_ref()
        .map(|a| resolve_args(&a.game, &features))
        .unwrap_or_default();
    let mut game: Vec<String> = match &v.minecraft_arguments {
        Some(legacy) if modern_game.is_empty() || !modern_game.iter().any(|a| a == "--username") => {
            let mut g: Vec<String> = legacy.split_whitespace().map(String::from).collect();
            g.extend(modern_game);
            g
        }
        _ => modern_game,
    };
    if v.arguments.is_none() || v.minecraft_arguments.is_some() {
        // Stare wersje nie znają reguły has_custom_resolution.
        if custom_res && !game.iter().any(|a| a == "--width") {
            game.extend(["--width".into(), "${resolution_width}".into(), "--height".into(), "${resolution_height}".into()]);
        }
    }
    if inst.fullscreen {
        game.push("--fullscreen".into());
    }
    if !server.is_empty() && !quick_play {
        let (host, port) = split_server(server);
        game.extend(["--server".into(), host, "--port".into(), port]);
    }

    args.extend(jvm.iter().map(|a| substitute(a, &vars)));
    args.push(v.main_class.clone());
    args.extend(game.iter().map(|a| substitute(a, &vars)));

    Ok(LaunchSpec { java, args, cwd: game_dir })
}

fn has_arg(args: &[crate::manifest::ArgValue], name: &str) -> bool {
    use crate::manifest::{ArgValue, StrOrVec};
    args.iter().any(|a| match a {
        ArgValue::Plain(s) => s == name,
        ArgValue::Conditional { value: StrOrVec::One(s), .. } => s == name,
        ArgValue::Conditional { value: StrOrVec::Many(v), .. } => v.iter().any(|s| s == name),
    })
}

/// `play.example.com:25566` → (host, port); domyślny port 25565.
pub fn split_server(s: &str) -> (String, String) {
    match s.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && p.parse::<u16>().is_ok() => (h.to_string(), p.to_string()),
        _ => (s.to_string(), "25565".to_string()),
    }
}

/// Podmienia `${klucz}` na wartości; nieznane klucze zostawia bez zmian.
fn substitute(s: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                let key = &after[..end];
                match vars.get(key) {
                    Some(val) => out.push_str(val),
                    None => out.push_str(&rest[start..start + 3 + end]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn copy_dir_if_missing(src: &Path, dst: &Path) -> Result<()> {
    if !src.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_if_missing(&entry.path(), &target)?;
        } else if !target.exists() {
            fs::create_dir_all(dst)?;
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loaders::LoaderKind;
    use crate::manifest::RawVersion;
    use crate::version::resolve_chain;

    const MODERN: &str = r#"{
      "id": "1.21.4", "type": "release", "mainClass": "net.minecraft.client.main.Main",
      "assetIndex": {"id":"19","sha1":"x","size":1,"url":"u"},
      "downloads": {"client": {"sha1":"x","size":1,"url":"u"}},
      "javaVersion": {"component":"java-runtime-delta","majorVersion":21},
      "libraries": [
        {"name":"com.mojang:brigadier:1.3.10","downloads":{"artifact":{"path":"com/mojang/brigadier/1.3.10/brigadier-1.3.10.jar","sha1":"x","size":1,"url":"u"}}},
        {"name":"org.lwjgl:lwjgl:3.3.3:natives-macos","downloads":{"artifact":{"path":"mac.jar","sha1":"x","size":1,"url":"u"}},"rules":[{"action":"allow","os":{"name":"osx"}}]}
      ],
      "arguments": {
        "game": ["--username","${auth_player_name}","--version","${version_name}","--accessToken","${auth_access_token}",
                 {"rules":[{"action":"allow","features":{"has_custom_resolution":true}}],"value":["--width","${resolution_width}","--height","${resolution_height}"]}],
        "jvm": [{"rules":[{"action":"allow","os":{"arch":"x86"}}],"value":"-Xss1M"},
                "-Djava.library.path=${natives_directory}","-cp","${classpath}"]
      }
    }"#;

    const LEGACY: &str = r#"{
      "id": "1.8.9", "type": "release", "mainClass": "net.minecraft.client.main.Main",
      "assetIndex": {"id":"1.8","sha1":"x","size":1,"url":"u"},
      "downloads": {"client": {"sha1":"x","size":1,"url":"u"}},
      "libraries": [],
      "minecraftArguments": "--username ${auth_player_name} --session ${auth_session} --userProperties ${user_properties}"
    }"#;

    fn v(json: &str) -> VersionJson {
        resolve_chain(vec![serde_json::from_str::<RawVersion>(json).unwrap()]).unwrap()
    }

    fn setup(tag: &str) -> (Paths, Instance, Account) {
        let tmp = std::env::temp_dir().join(format!("mcl-launch-{tag}-{}", std::process::id()));
        let paths = Paths::at(tmp.clone()).unwrap();
        let inst = Instance {
            name: "T".into(),
            version: "x".into(),
            loader: LoaderKind::Vanilla,
            loader_version: String::new(),
            max_ram_mb: 3072,
            java_path: String::new(),
            jvm_args: "-XX:+UseG1GC".into(),
            width: 0,
            height: 0,
            fullscreen: false,
            join_server: String::new(),
            play_time_secs: 0,
            last_played: 0,
            dir: tmp.join("instances/T"),
        };
        let mut acc = Account::offline("Steve");
        acc.access_token = "tok".into();
        (paths, inst, acc)
    }

    #[test]
    fn modern_args() {
        let (paths, inst, acc) = setup("m");
        let spec = build(&paths, &inst, &v(MODERN), &acc).unwrap();
        let a = &spec.args;
        assert_eq!(a[0], "-Xmx3072M");
        assert_eq!(a[1], "-XX:+UseG1GC");
        assert!(!a.contains(&"-Xss1M".to_string()), "reguła x86 nie powinna przejść");
        assert!(!a.contains(&"--width".to_string()), "własna rozdzielczość wyłączona");
        let main = a.iter().position(|x| x == "net.minecraft.client.main.Main").unwrap();
        assert_eq!(&a[main + 1..main + 7], ["--username", "Steve", "--version", "1.21.4", "--accessToken", "tok"]);
        let cp = &a[a.iter().position(|x| x == "-cp").unwrap() + 1];
        assert!(cp.contains("brigadier-1.3.10.jar"));
        assert!(cp.ends_with("1.21.4.jar"));
        assert_eq!(cp.contains("mac.jar"), cfg!(target_os = "macos"));
        assert!(spec.java.to_string_lossy().contains("java-runtime-delta"));
        assert!(!spec.display("tok").contains("tok"));
    }

    #[test]
    fn resolution() {
        let (paths, mut inst, acc) = setup("r");
        inst.width = 1280;
        inst.height = 720;
        inst.fullscreen = true;
        let a = build(&paths, &inst, &v(MODERN), &acc).unwrap().args;
        let w = a.iter().position(|x| x == "--width").unwrap();
        assert_eq!(&a[w..w + 4], ["--width", "1280", "--height", "720"]);
        assert!(a.contains(&"--fullscreen".to_string()));
        let l = build(&paths, &inst, &v(LEGACY), &acc).unwrap().args;
        assert!(l.contains(&"1280".to_string()));
    }

    #[test]
    fn legacy_args() {
        let (paths, inst, acc) = setup("l");
        let spec = build(&paths, &inst, &v(LEGACY), &acc).unwrap();
        assert!(spec.args.iter().any(|x| x.starts_with("-Djava.library.path=")));
        assert!(spec.args.contains(&format!("token:tok:{}", acc.uuid)));
        assert!(spec.args.contains(&"{}".to_string()));
        assert!(spec.java.to_string_lossy().contains("jre-legacy"));
    }

    #[test]
    fn legacy_with_loader() {
        let (paths, inst, acc) = setup("lf");
        let child = r#"{"id":"fabric-loader-x-1.8.9","inheritsFrom":"1.8.9","mainClass":"Knot",
            "arguments":{"game":[],"jvm":["-DFabricMcEmu= net.minecraft.client.main.Main "]},"libraries":[]}"#;
        let v = resolve_chain(vec![
            serde_json::from_str(child).unwrap(),
            serde_json::from_str(LEGACY).unwrap(),
        ])
        .unwrap();
        let a = build(&paths, &inst, &v, &acc).unwrap().args;
        let main = a.iter().position(|x| x == "Knot").unwrap();
        assert!(a[..main].iter().any(|x| x == "-cp"));
        assert!(a[..main].iter().any(|x| x.starts_with("-DFabricMcEmu")));
        assert_eq!(&a[main + 1..main + 3], ["--username", "Steve"]);
    }

    #[test]
    fn join_server() {
        let (paths, mut inst, acc) = setup("srv");
        inst.join_server = "mc.example.pl:25570".into();
        // Wersja z quick play
        let qp = MODERN.replace(
            r#""--accessToken","${auth_access_token}","#,
            r#""--accessToken","${auth_access_token}",{"rules":[{"action":"allow","features":{"is_quick_play_multiplayer":true}}],"value":["--quickPlayMultiplayer","${quickPlayMultiplayer}"]},"#,
        );
        let a = build(&paths, &inst, &v(&qp), &acc).unwrap().args;
        assert!(a.windows(2).any(|w| w == ["--quickPlayMultiplayer", "mc.example.pl:25570"]), "{a:?}");
        assert!(!a.contains(&"--server".to_string()));
        // Stara wersja
        let l = build(&paths, &inst, &v(LEGACY), &acc).unwrap().args;
        assert!(l.windows(4).any(|w| w == ["--server", "mc.example.pl", "--port", "25570"]));
        assert_eq!(split_server("play.pl"), ("play.pl".into(), "25565".into()));
        assert_eq!(split_server("[::1]:x"), ("[::1]:x".into(), "25565".into()));
    }

    #[test]
    fn substitution() {
        let vars = HashMap::from([("a", "1".to_string())]);
        assert_eq!(substitute("x${a}y${b}z", &vars), "x1y${b}z");
        assert_eq!(substitute("${a", &vars), "${a");
    }
}

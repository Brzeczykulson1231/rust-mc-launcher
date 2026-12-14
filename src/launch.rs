//! Składanie komendy uruchamiającej grę.
//!
//! Gotowe do użycia – brakuje tylko źródła konta (`Account`). Gdy dodamy
//! logowanie Microsoft, przycisk „Graj” wywoła po prostu `launch(...)`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use anyhow::{bail, Result};

use crate::install::{java_component, java_executable};
use crate::instance::Instance;
use crate::manifest::{resolve_args, AssetIndex, VersionJson};
use crate::paths::Paths;

/// Dane zalogowanego konta (wypełni je logowanie Microsoft).
#[derive(Clone, Debug)]
pub struct Account {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub xuid: String,
}

pub struct LaunchSpec {
    pub java: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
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
    cp.push(paths.version_jar(&v.id).display().to_string());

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

    let s = |p: &Path| p.display().to_string();
    let vars: HashMap<&str, String> = HashMap::from([
        ("auth_player_name", acc.username.clone()),
        ("auth_uuid", acc.uuid.clone()),
        ("auth_access_token", acc.access_token.clone()),
        ("auth_session", format!("token:{}:{}", acc.access_token, acc.uuid)),
        ("auth_xuid", acc.xuid.clone()),
        ("clientid", String::new()),
        ("user_type", "msa".to_string()),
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
    ]);

    let features = HashMap::new(); // brak demo, własnej rozdzielczości, quick play
    let mut args = vec![format!("-Xmx{}M", inst.max_ram_mb)];
    args.extend(inst.jvm_args.split_whitespace().map(String::from));

    let (jvm, game) = match (&v.arguments, &v.minecraft_arguments) {
        (Some(a), _) => (resolve_args(&a.jvm, &features), resolve_args(&a.game, &features)),
        (None, Some(legacy)) => (
            vec![
                "-Djava.library.path=${natives_directory}".to_string(),
                "-cp".to_string(),
                "${classpath}".to_string(),
            ],
            legacy.split_whitespace().map(String::from).collect(),
        ),
        (None, None) => bail!("Plik wersji {} nie zawiera argumentów", v.id),
    };
    args.extend(jvm.iter().map(|a| substitute(a, &vars)));
    args.push(v.main_class.clone());
    args.extend(game.iter().map(|a| substitute(a, &vars)));

    Ok(LaunchSpec { java, args, cwd: game_dir })
}

pub fn launch(spec: &LaunchSpec) -> Result<Child> {
    if !spec.java.exists() {
        bail!("Nie znaleziono Javy: {}", spec.java.display());
    }
    fs::create_dir_all(&spec.cwd)?;
    Ok(Command::new(&spec.java).args(&spec.args).current_dir(&spec.cwd).spawn()?)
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

    const MODERN: &str = r#"{
      "id": "1.21.4", "type": "release", "mainClass": "net.minecraft.client.main.Main",
      "assets": "19", "assetIndex": {"id":"19","sha1":"x","size":1,"url":"u"},
      "downloads": {"client": {"sha1":"x","size":1,"url":"u"}},
      "javaVersion": {"component":"java-runtime-delta","majorVersion":21},
      "libraries": [
        {"name":"com.mojang:brigadier:1.3.10","downloads":{"artifact":{"path":"com/mojang/brigadier/1.3.10/brigadier-1.3.10.jar","sha1":"x","size":1,"url":"u"}}},
        {"name":"org.lwjgl:lwjgl:3.3.3:natives-macos","downloads":{"artifact":{"path":"mac.jar","sha1":"x","size":1,"url":"u"}},"rules":[{"action":"allow","os":{"name":"osx"}}]}
      ],
      "arguments": {
        "game": ["--username","${auth_player_name}","--version","${version_name}","--accessToken","${auth_access_token}",
                 {"rules":[{"action":"allow","features":{"has_custom_resolution":true}}],"value":["--width","${resolution_width}"]}],
        "jvm": [{"rules":[{"action":"allow","os":{"arch":"x86"}}],"value":"-Xss1M"},
                "-Djava.library.path=${natives_directory}","-cp","${classpath}"]
      }
    }"#;

    const LEGACY: &str = r#"{
      "id": "1.8.9", "type": "release", "mainClass": "net.minecraft.client.main.Main",
      "assets": "1.8", "assetIndex": {"id":"1.8","sha1":"x","size":1,"url":"u"},
      "downloads": {"client": {"sha1":"x","size":1,"url":"u"}},
      "libraries": [],
      "minecraftArguments": "--username ${auth_player_name} --session ${auth_session} --userProperties ${user_properties}"
    }"#;

    fn setup() -> (Paths, Instance, Account) {
        let tmp = std::env::temp_dir().join(format!("mcl-launch-{}", std::process::id()));
        let paths = Paths::at(tmp.clone()).unwrap();
        let inst = Instance {
            name: "T".into(),
            version: "x".into(),
            max_ram_mb: 3072,
            java_path: String::new(),
            jvm_args: "-XX:+UseG1GC".into(),
            dir: tmp.join("instances/T"),
        };
        let acc = Account {
            username: "Steve".into(),
            uuid: "uuid-1".into(),
            access_token: "tok".into(),
            xuid: "0".into(),
        };
        (paths, inst, acc)
    }

    #[test]
    fn modern_args() {
        let (paths, inst, acc) = setup();
        let v: VersionJson = serde_json::from_str(MODERN).unwrap();
        let spec = build(&paths, &inst, &v, &acc).unwrap();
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
    }

    #[test]
    fn legacy_args() {
        let (paths, inst, acc) = setup();
        let v: VersionJson = serde_json::from_str(LEGACY).unwrap();
        let spec = build(&paths, &inst, &v, &acc).unwrap();
        assert!(spec.args.iter().any(|x| x.starts_with("-Djava.library.path=")));
        assert!(spec.args.contains(&"token:tok:uuid-1".to_string()));
        assert!(spec.args.contains(&"{}".to_string()));
        assert!(spec.java.to_string_lossy().contains("jre-legacy"));
    }

    #[test]
    fn substitution() {
        let vars = HashMap::from([("a", "1".to_string())]);
        assert_eq!(substitute("x${a}y${b}z", &vars), "x1y${b}z");
        assert_eq!(substitute("${a", &vars), "${a");
    }
}

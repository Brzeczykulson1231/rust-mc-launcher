//! Forge i NeoForge: lista wersji i instalacja przez oficjalny instalator
//! uruchamiany w tle (`--installClient`). Instalator zapisuje pliki w układzie
//! Mojanga (versions/, libraries/), który launcher już rozumie.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;

use crate::downloader::{self, DlTask, Progress};
use crate::loaders::{LoaderKind, LoaderVersion};
use crate::net::Net;
use crate::paths::Paths;

/// Id wersji, które tworzy instalator.
pub fn version_id(kind: LoaderKind, game: &str, loader_version: &str) -> String {
    match kind {
        LoaderKind::Forge => format!("{game}-forge-{loader_version}"),
        LoaderKind::NeoForge => format!("neoforge-{loader_version}"),
        _ => game.to_string(),
    }
}

/// Prefiks wersji NeoForge dla wersji gry: 1.21.4 → „21.4.”, 1.21 → „21.0.”, 26.1 → „26.1.”.
pub fn neoforge_prefix(game: &str) -> Option<String> {
    let parts: Vec<&str> = game.split('.').collect();
    if parts.first() == Some(&"1") {
        let major = parts.get(1)?;
        let minor = parts.get(2).copied().unwrap_or("0");
        Some(format!("{major}.{minor}."))
    } else if parts.len() >= 2 && parts[0].parse::<u32>().is_ok() {
        let minor = parts.get(2).map(|p| format!(".{p}")).unwrap_or_default();
        Some(format!("{}.{}{minor}.", parts[0], parts[1]))
    } else {
        None
    }
}

/// Wersje Forge z maven-metadata.xml (format `1.20.1-47.3.0`).
pub fn parse_forge_metadata(xml: &str, game: &str) -> Vec<String> {
    let prefix = format!("{game}-");
    let mut out: Vec<String> = xml
        .split("<version>")
        .skip(1)
        .filter_map(|s| s.split("</version>").next())
        .filter_map(|v| v.strip_prefix(&prefix))
        // Pomijamy dziwne gałęzie typu „1.7.10-10.13.4.1614-1.7.10”.
        .filter(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .map(String::from)
        .collect();
    out.reverse(); // najnowsze pierwsze
    out
}

#[derive(Deserialize)]
struct Promotions {
    promos: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
struct NeoVersions {
    versions: Vec<String>,
}

pub fn loader_versions(net: &Net, kind: LoaderKind, game: &str) -> Result<Vec<LoaderVersion>> {
    match kind {
        LoaderKind::Forge => {
            let xml = downloader::get_text(
                &net.client,
                &format!("{}/net/minecraftforge/forge/maven-metadata.xml", net.ep.forge_maven),
            )
            .context("Nie udało się pobrać listy wersji Forge")?;
            let recommended = downloader::get_json::<Promotions>(&net.client, &net.ep.forge_promotions)
                .ok()
                .and_then(|p| p.promos.get(&format!("{game}-recommended")).cloned());
            let list = parse_forge_metadata(&xml, game);
            Ok(list
                .into_iter()
                .map(|v| LoaderVersion { stable: Some(recommended.as_deref() == Some(v.as_str())), version: v })
                .collect())
        }
        LoaderKind::NeoForge => {
            let Some(prefix) = neoforge_prefix(game) else { return Ok(vec![]) };
            let r: NeoVersions = downloader::get_json(
                &net.client,
                &format!("{}/api/maven/versions/releases/net/neoforged/neoforge", net.ep.neoforge_maven),
            )
            .context("Nie udało się pobrać listy wersji NeoForge")?;
            let mut list: Vec<LoaderVersion> = r
                .versions
                .into_iter()
                .filter(|v| v.starts_with(&prefix))
                .map(|v| LoaderVersion { stable: Some(!v.contains("beta") && !v.contains("alpha")), version: v })
                .collect();
            list.reverse();
            Ok(list)
        }
        _ => Ok(vec![]),
    }
}

fn installer_url(net: &Net, kind: LoaderKind, game: &str, v: &str) -> String {
    match kind {
        LoaderKind::Forge => {
            format!("{}/net/minecraftforge/forge/{game}-{v}/forge-{game}-{v}-installer.jar", net.ep.forge_maven)
        }
        _ => format!("{}/releases/net/neoforged/neoforge/{v}/neoforge-{v}-installer.jar", net.ep.neoforge_maven),
    }
}

/// Id wersji zapisane w instalatorze (`version.json` w środku jara).
fn installer_version_id(installer: &Path) -> Result<String> {
    let mut zip = zip::ZipArchive::new(fs::File::open(installer)?)?;
    let mut s = String::new();
    zip.by_name("version.json").map_err(|_| anyhow!("Instalator nie zawiera version.json"))?.read_to_string(&mut s)?;
    let v: serde_json::Value = serde_json::from_str(&s)?;
    v.get("id").and_then(|x| x.as_str()).map(String::from).ok_or_else(|| anyhow!("Brak id w version.json instalatora"))
}

/// Uruchamia instalator Forge/NeoForge. Wymaga zainstalowanej wersji bazowej
/// (jar klienta) i działającej Javy. Zwraca id utworzonej wersji.
pub fn install(
    net: &Net,
    paths: &Paths,
    kind: LoaderKind,
    game: &str,
    loader_version: &str,
    java: &Path,
    progress: &Progress,
) -> Result<String> {
    let id = version_id(kind, game, loader_version);
    if paths.version_json(&id).exists() {
        return Ok(id);
    }
    let label = kind.label();
    progress.set_status(format!("Pobieranie instalatora {label} {loader_version}…"));
    let tmp = paths.root.join("tmp");
    fs::create_dir_all(&tmp)?;
    let installer = tmp.join(format!("{}-{game}-{loader_version}-installer.jar", kind.short()));
    downloader::download_one(
        &net.client,
        &DlTask {
            url: installer_url(net, kind, game, loader_version),
            dest: installer.clone(),
            sha1: None,
            size: None,
        },
    )
    .with_context(|| format!("{label} {loader_version} nie jest dostępny dla Minecraft {game}"))?;
    let installer_id = installer_version_id(&installer)?;

    // Instalator wymaga pliku launcher_profiles.json w folderze docelowym.
    let profiles = paths.root.join("launcher_profiles.json");
    if !profiles.exists() {
        fs::write(&profiles, r#"{"profiles":{},"selectedProfile":null}"#)?;
    }

    progress.set_status(format!("Instalowanie {label} {loader_version} (to może potrwać kilka minut)…"));
    let log_path = paths.root.join("logs").join(format!("installer-{id}.log"));
    fs::create_dir_all(log_path.parent().unwrap())?;
    let mut last_output = String::new();
    let mut ok = false;
    // Forge używa `--installClient`, nowsze NeoForge również `--install-client`.
    for flag in ["--installClient", "--install-client"] {
        let out = run_java(java, &installer, flag, &paths.root)?;
        fs::write(&log_path, &out.1)?;
        last_output = out.1;
        if out.0 && paths.version_json(&installer_id).exists() {
            ok = true;
            break;
        }
        let unknown_flag =
            last_output.contains("is not a recognized option") || last_output.contains("UnrecognizedOption");
        if !unknown_flag {
            break;
        }
    }
    let _ = fs::remove_file(&installer);
    if !ok {
        let tail: Vec<&str> = last_output.lines().rev().take(15).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        bail!("Instalator {label} zakończył się błędem (log: {}):\n{}", log_path.display(), tail.join("\n"));
    }

    // Upewniamy się, że wersja istnieje pod przewidywalnym id.
    if installer_id != id {
        let text = fs::read_to_string(paths.version_json(&installer_id))?;
        let mut json: serde_json::Value = serde_json::from_str(&text)?;
        json["id"] = serde_json::Value::String(id.clone());
        fs::create_dir_all(paths.version_dir(&id))?;
        fs::write(paths.version_json(&id), serde_json::to_string_pretty(&json)?)?;
    }
    Ok(id)
}

fn run_java(java: &Path, installer: &Path, flag: &str, target: &PathBuf) -> Result<(bool, String)> {
    let mut cmd = Command::new(java);
    cmd.arg("-jar")
        .arg(installer)
        .arg(flag)
        .arg(target)
        .current_dir(target)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().with_context(|| format!("Nie udało się uruchomić Javy: {}", java.display()))?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((out.status.success(), text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(version_id(LoaderKind::Forge, "1.20.1", "47.3.0"), "1.20.1-forge-47.3.0");
        assert_eq!(version_id(LoaderKind::NeoForge, "1.21.4", "21.4.140"), "neoforge-21.4.140");
    }

    #[test]
    fn neo_prefix() {
        assert_eq!(neoforge_prefix("1.21.4").as_deref(), Some("21.4."));
        assert_eq!(neoforge_prefix("1.21").as_deref(), Some("21.0."));
        assert_eq!(neoforge_prefix("1.20.2").as_deref(), Some("20.2."));
        assert_eq!(neoforge_prefix("26.1").as_deref(), Some("26.1."));
        assert_eq!(neoforge_prefix("26.1.2").as_deref(), Some("26.1.2."));
        assert_eq!(neoforge_prefix("24w14a"), None);
    }

    #[test]
    fn forge_metadata() {
        let xml = "<metadata><versioning><versions>\
            <version>1.20.1-46.0.1</version><version>1.20.1-47.3.0</version>\
            <version>1.20.10-1.0</version><version>1.7.10-10.13.4.1614-1.7.10</version>\
            <version>1.20.1-47.4.1</version></versions></versioning></metadata>";
        assert_eq!(parse_forge_metadata(xml, "1.20.1"), ["47.4.1", "47.3.0", "46.0.1"]);
        assert_eq!(parse_forge_metadata(xml, "1.7.10"), Vec::<String>::new());
    }
}

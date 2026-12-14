//! Modpacki w formacie Modrinth (`.mrpack`): instalacja jako nowy profil.
//! Specyfikacja: https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;

use crate::downloader::{self, DlTask, Progress};
use crate::instance::{self, Instance, NewInstance};
use crate::loaders::LoaderKind;
use crate::modrinth;
use crate::net::Net;
use crate::paths::Paths;

#[derive(Deserialize, Debug)]
pub struct PackIndex {
    #[serde(rename = "formatVersion")]
    pub format_version: u32,
    pub game: String,
    #[serde(rename = "versionId", default)]
    pub version_id: String,
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub files: Vec<PackFile>,
    pub dependencies: HashMap<String, String>,
}

#[derive(Deserialize, Debug)]
pub struct PackFile {
    pub path: String,
    #[serde(default)]
    pub hashes: HashMap<String, String>,
    #[serde(default)]
    pub env: Option<PackEnv>,
    #[serde(default)]
    pub downloads: Vec<String>,
    #[serde(rename = "fileSize", default)]
    pub file_size: u64,
}

#[derive(Deserialize, Debug)]
pub struct PackEnv {
    #[serde(default)]
    pub client: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackInfo {
    pub name: String,
    pub version_id: String,
    pub game_version: String,
    pub loader: LoaderKind,
    pub loader_version: String,
}

/// Ścieżka względna bez `..`, bez dysku i bez ukośnika na początku.
pub fn safe_relative(p: &str) -> Option<PathBuf> {
    if p.is_empty() || p.contains('\\') && p.contains(':') {
        return None;
    }
    let path = Path::new(p);
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                if s.contains(':') {
                    return None; // np. „C:” lub strumienie NTFS
                }
                out.push(&*s);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

pub fn read_index(mrpack: &Path) -> Result<PackIndex> {
    let file = fs::File::open(mrpack).with_context(|| format!("Nie można otworzyć {}", mrpack.display()))?;
    let mut zip = zip::ZipArchive::new(file).context("To nie jest poprawny plik .mrpack (zip)")?;
    let entry = zip.by_name("modrinth.index.json").map_err(|_| anyhow!("W paczce brakuje modrinth.index.json"))?;
    let index: PackIndex = serde_json::from_reader(entry).context("Uszkodzony modrinth.index.json")?;
    if index.game != "minecraft" {
        bail!("To nie jest modpack do Minecrafta");
    }
    Ok(index)
}

pub fn pack_info(index: &PackIndex) -> Result<PackInfo> {
    let game_version =
        index.dependencies.get("minecraft").cloned().ok_or_else(|| anyhow!("Modpack nie podaje wersji Minecrafta"))?;
    let (loader, loader_version) = if let Some(v) = index.dependencies.get("fabric-loader") {
        (LoaderKind::Fabric, v.clone())
    } else if let Some(v) = index.dependencies.get("quilt-loader") {
        (LoaderKind::Quilt, v.clone())
    } else if let Some(v) = index.dependencies.get("neoforge") {
        (LoaderKind::NeoForge, v.clone())
    } else if let Some(v) = index.dependencies.get("forge") {
        (LoaderKind::Forge, v.clone())
    } else {
        (LoaderKind::Vanilla, String::new())
    };
    Ok(PackInfo {
        name: index.name.clone(),
        version_id: index.version_id.clone(),
        game_version,
        loader,
        loader_version,
    })
}

/// Instaluje modpack z pliku jako nowy profil.
pub fn install_mrpack(net: &Net, paths: &Paths, mrpack: &Path, ram_mb: u32, progress: &Progress) -> Result<Instance> {
    progress.set_status("Czytanie modpacka…");
    let index = read_index(mrpack)?;
    let info = pack_info(&index)?;
    let name =
        if info.version_id.is_empty() { info.name.clone() } else { format!("{} {}", info.name, info.version_id) };
    let inst = instance::create(
        paths,
        NewInstance {
            name: &name,
            version: &info.game_version,
            loader: info.loader,
            loader_version: &info.loader_version,
            max_ram_mb: ram_mb,
        },
    )?;
    let game_dir = inst.game_dir();

    let result = (|| -> Result<()> {
        let mut tasks = Vec::new();
        for f in &index.files {
            if f.env.as_ref().is_some_and(|e| e.client == "unsupported") {
                continue; // tylko po stronie serwera
            }
            let rel = safe_relative(&f.path).ok_or_else(|| anyhow!("Niebezpieczna ścieżka w modpacku: {}", f.path))?;
            let url = f.downloads.first().ok_or_else(|| anyhow!("Brak adresu dla {}", f.path))?;
            tasks.push(DlTask {
                url: url.clone(),
                dest: game_dir.join(rel),
                sha1: f.hashes.get("sha1").cloned(),
                size: Some(f.file_size).filter(|s| *s > 0),
            });
        }
        progress.set_status(format!("Pobieranie modów z „{}”…", info.name));
        downloader::run_parallel(&net.client, tasks, progress)?;

        progress.set_status("Kopiowanie konfiguracji modpacka…");
        extract_overrides(mrpack, &game_dir)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = inst.delete(); // nie zostawiamy połowicznego profilu
        return Err(e);
    }
    Ok(inst)
}

/// Rozpakowuje `overrides/` i `client-overrides/` do folderu gry.
fn extract_overrides(mrpack: &Path, game_dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(mrpack)?)?;
    for prefix in ["overrides/", "client-overrides/"] {
        for i in 0..zip.len() {
            let mut e = zip.by_index(i)?;
            let name = e.name().to_string();
            let Some(rest) = name.strip_prefix(prefix) else { continue };
            if e.is_dir() || rest.is_empty() {
                continue;
            }
            let rel = safe_relative(rest).ok_or_else(|| anyhow!("Niebezpieczna ścieżka w modpacku: {name}"))?;
            let dest = game_dir.join(rel);
            if let Some(d) = dest.parent() {
                fs::create_dir_all(d)?;
            }
            io::copy(&mut e, &mut fs::File::create(&dest)?)?;
        }
    }
    Ok(())
}

/// Pobiera najnowszą wersję modpacka z Modrinth i instaluje go.
pub fn install_from_modrinth(
    net: &Net,
    paths: &Paths,
    project_id: &str,
    ram_mb: u32,
    progress: &Progress,
) -> Result<Instance> {
    progress.set_status("Szukanie wersji modpacka…");
    let versions: Vec<modrinth::Version> = net
        .client
        .get(format!("{}/project/{project_id}/version", net.ep.modrinth))
        .send()?
        .error_for_status()
        .context("Modrinth: nie znaleziono modpacka")?
        .json()?;
    let v = modrinth::pick_version(&versions).ok_or_else(|| anyhow!("Modpack nie ma żadnych wersji"))?;
    let file = v
        .files
        .iter()
        .find(|f| f.filename.ends_with(".mrpack"))
        .or_else(|| v.primary_file())
        .ok_or_else(|| anyhow!("Brak pliku .mrpack"))?;
    let tmp = paths.root.join("tmp");
    fs::create_dir_all(&tmp)?;
    let dest = tmp.join(&file.filename);
    progress.set_status(format!("Pobieranie {}…", file.filename));
    downloader::download_one(
        &net.client,
        &DlTask { url: file.url.clone(), dest: dest.clone(), sha1: file.hashes.get("sha1").cloned(), size: None },
    )?;
    let r = install_mrpack(net, paths, &dest, ram_mb, progress);
    let _ = fs::remove_file(&dest);
    r
}

// ---------------------------------------------------------------- eksport

#[derive(Debug, Default)]
pub struct ExportSummary {
    /// Pliki pobierane z Modrinth (tylko odnośniki w paczce).
    pub linked: usize,
    /// Pliki dołączone w całości (spoza Modrinth, konfiguracja).
    pub embedded: usize,
}

/// Foldery i pliki profilu dołączane do eksportu (bez światów i logów).
const EXPORT_DIRS: [&str; 5] = ["mods", "config", "resourcepacks", "shaderpacks", "defaultconfigs"];
const EXPORT_FILES: [&str; 2] = ["options.txt", "servers.dat"];

fn sha512_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha512};
    format!("{:x}", Sha512::digest(bytes))
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_files(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

/// Eksportuje profil do `.mrpack`. Pliki znane Modrinthowi trafiają do paczki
/// jako odnośniki, reszta w całości do `overrides/`. Wyłączone mody są pomijane.
pub fn export_mrpack(net: &Net, inst: &Instance, dest: &Path, include_options: bool) -> Result<ExportSummary> {
    use std::io::Write;
    let game_dir = inst.game_dir();
    let mut files = Vec::new();
    for d in EXPORT_DIRS {
        walk_files(&game_dir.join(d), &mut files);
    }
    if include_options {
        for f in EXPORT_FILES {
            let p = game_dir.join(f);
            if p.is_file() {
                files.push(p);
            }
        }
    }
    files.retain(|p| !p.to_string_lossy().ends_with(".disabled"));

    // Które pliki zna Modrinth (po SHA-1)?
    let mut by_hash: HashMap<String, (PathBuf, Vec<u8>)> = HashMap::new();
    for p in &files {
        let rel = p.strip_prefix(&game_dir).unwrap_or(p);
        let top = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_string());
        if matches!(top.as_deref(), Some("mods" | "resourcepacks" | "shaderpacks")) {
            let bytes = fs::read(p)?;
            by_hash.insert(downloader::sha1_hex(&bytes), (p.clone(), bytes));
        }
    }
    let known: HashMap<String, modrinth::Version> = if by_hash.is_empty() {
        HashMap::new()
    } else {
        net.client
            .post(format!("{}/version_files", net.ep.modrinth))
            .json(&serde_json::json!({ "hashes": by_hash.keys().collect::<Vec<_>>(), "algorithm": "sha1" }))
            .send()?
            .error_for_status()
            .context("Modrinth: nie udało się rozpoznać plików")?
            .json()?
    };

    let mut index_files = Vec::new();
    let mut linked_paths = std::collections::HashSet::new();
    for (hash, (path, bytes)) in &by_hash {
        let Some(v) = known.get(hash) else { continue };
        let Some(file) = v.files.iter().find(|f| f.hashes.get("sha1").is_some_and(|h| h.eq_ignore_ascii_case(hash)))
        else {
            continue;
        };
        let rel = path.strip_prefix(&game_dir).unwrap_or(path).to_string_lossy().replace('\\', "/");
        index_files.push(serde_json::json!({
            "path": rel,
            "hashes": { "sha1": hash, "sha512": sha512_hex(bytes) },
            "env": { "client": "required", "server": "required" },
            "downloads": [file.url],
            "fileSize": bytes.len(),
        }));
        linked_paths.insert(path.clone());
    }
    index_files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));

    let mut deps = serde_json::Map::new();
    deps.insert("minecraft".into(), inst.version.clone().into());
    let loader_key = match inst.loader {
        LoaderKind::Fabric => Some("fabric-loader"),
        LoaderKind::Quilt => Some("quilt-loader"),
        LoaderKind::Forge => Some("forge"),
        LoaderKind::NeoForge => Some("neoforge"),
        LoaderKind::Vanilla => None,
    };
    if let Some(k) = loader_key {
        if inst.loader_version.is_empty() {
            bail!("Najpierw uruchom profil raz, żeby ustalić wersję loadera");
        }
        deps.insert(k.into(), inst.loader_version.clone().into());
    }
    let index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": "1.0.0",
        "name": inst.name,
        "summary": "Wyeksportowano z Rust MC Launcher",
        "files": index_files,
        "dependencies": deps,
    });

    let tmp = dest.with_extension("mrpack.part");
    let mut zip = zip::ZipWriter::new(fs::File::create(&tmp)?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("modrinth.index.json", opts)?;
    zip.write_all(serde_json::to_string_pretty(&index)?.as_bytes())?;
    let mut summary = ExportSummary { linked: linked_paths.len(), embedded: 0 };
    for p in &files {
        if linked_paths.contains(p) {
            continue;
        }
        let rel = p.strip_prefix(&game_dir).unwrap_or(p).to_string_lossy().replace('\\', "/");
        zip.start_file(format!("overrides/{rel}"), opts)?;
        zip.write_all(&fs::read(p)?)?;
        summary.embedded += 1;
    }
    zip.finish()?;
    fs::rename(&tmp, dest)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_paths() {
        assert_eq!(safe_relative("mods/sodium.jar"), Some(PathBuf::from("mods").join("sodium.jar")));
        assert_eq!(safe_relative("./config/a.txt"), Some(PathBuf::from("config").join("a.txt")));
        assert_eq!(safe_relative("../evil.txt"), None);
        assert_eq!(safe_relative("mods/../../evil.txt"), None);
        assert_eq!(safe_relative("/etc/passwd"), None);
        assert_eq!(safe_relative("C:\\Windows\\x.dll"), None);
        assert_eq!(safe_relative("C:/Windows/x.dll"), None);
        assert_eq!(safe_relative(""), None);
    }

    #[test]
    fn info() {
        let idx: PackIndex = serde_json::from_str(
            r#"{"formatVersion":1,"game":"minecraft","versionId":"6.0","name":"FO",
               "files":[],"dependencies":{"minecraft":"1.21.4","fabric-loader":"0.16.9"}}"#,
        )
        .unwrap();
        let i = pack_info(&idx).unwrap();
        assert_eq!(i.loader, LoaderKind::Fabric);
        assert_eq!(i.game_version, "1.21.4");
        let forge: PackIndex = serde_json::from_str(
            r#"{"formatVersion":1,"game":"minecraft","name":"F","dependencies":{"minecraft":"1.20.1","forge":"47.3.0"}}"#,
        )
        .unwrap();
        let i = pack_info(&forge).unwrap();
        assert_eq!((i.loader, i.loader_version.as_str()), (LoaderKind::Forge, "47.3.0"));
    }
}

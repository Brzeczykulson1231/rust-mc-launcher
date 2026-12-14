//! Instalacja wersji gry: plik wersji, klient, biblioteki, zasoby, natywne i Java.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use reqwest::blocking::Client;
use serde::Deserialize;

use crate::downloader::{self, DlTask, Progress};
use crate::manifest::{os_arch, Artifact, AssetIndex, VersionEntry, VersionJson, VersionManifest};
use crate::paths::Paths;

pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const RESOURCES_URL: &str = "https://resources.download.minecraft.net";
const JAVA_ALL_URL: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";

pub fn fetch_manifest(client: &Client) -> Result<VersionManifest> {
    downloader::get_json(client, MANIFEST_URL).context("Nie udało się pobrać listy wersji")
}

/// Wczytuje plik wersji z dysku (np. przy uruchamianiu bez internetu).
pub fn load_local_version(paths: &Paths, id: &str) -> Result<VersionJson> {
    let p = paths.version_json(id);
    let text = fs::read_to_string(&p).with_context(|| format!("Brak pliku {}", p.display()))?;
    Ok(serde_json::from_str(&text)?)
}

fn load_or_fetch_version_json(client: &Client, paths: &Paths, entry: &VersionEntry) -> Result<VersionJson> {
    let path = paths.version_json(&entry.id);
    let local_ok = match (fs::read(&path), &entry.sha1) {
        (Ok(bytes), Some(sha)) => downloader::sha1_hex(&bytes).eq_ignore_ascii_case(sha),
        _ => false,
    };
    if !local_ok {
        let text = downloader::get_text(client, &entry.url)?;
        fs::create_dir_all(paths.version_dir(&entry.id))?;
        fs::write(&path, &text)?;
    }
    load_local_version(paths, &entry.id)
}

pub fn install_version(client: &Client, paths: &Paths, entry: &VersionEntry, progress: &Progress) -> Result<()> {
    progress.set_status(format!("Pobieranie informacji o wersji {}…", entry.id));
    let v = load_or_fetch_version_json(client, paths, entry)?;
    let mut tasks = Vec::new();

    // Klient gry
    tasks.push(artifact_task(&v.downloads.client, paths.version_jar(&v.id)));

    // Biblioteki
    for lib in v.libraries.iter().filter(|l| l.allowed()) {
        for f in lib.files() {
            tasks.push(DlTask {
                url: f.url,
                dest: paths.libraries().join(&f.path),
                sha1: f.sha1,
                size: f.size,
            });
        }
    }

    // Indeks zasobów + zasoby
    progress.set_status("Pobieranie indeksu zasobów…");
    let index_path = paths
        .assets()
        .join("indexes")
        .join(format!("{}.json", v.asset_index.id));
    let index_task = DlTask {
        url: v.asset_index.url.clone(),
        dest: index_path.clone(),
        sha1: Some(v.asset_index.sha1.clone()),
        size: Some(v.asset_index.size),
    };
    if downloader::needs_download(&index_task) {
        downloader::download_one(client, &index_task)?;
    }
    let index: AssetIndex = serde_json::from_slice(&fs::read(&index_path)?)?;
    for obj in index.objects.values() {
        tasks.push(DlTask {
            url: format!("{RESOURCES_URL}/{}/{}", &obj.hash[..2], obj.hash),
            dest: asset_object_path(paths, &obj.hash),
            sha1: Some(obj.hash.clone()),
            size: Some(obj.size),
        });
    }

    // Java
    progress.set_status("Sprawdzanie Javy…");
    let component = java_component(&v);
    let java = java_runtime_tasks(client, paths, &component)?;
    tasks.extend(java.tasks);

    progress.set_status(format!("Pobieranie plików gry {}…", v.id));
    downloader::run_parallel(client, tasks, progress)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for exe in &java.executables {
            if let Ok(meta) = fs::metadata(exe) {
                let mut perm = meta.permissions();
                perm.set_mode(0o755);
                let _ = fs::set_permissions(exe, perm);
            }
        }
    }

    progress.set_status("Rozpakowywanie bibliotek natywnych…");
    extract_natives(paths, &v)?;

    if index.is_virtual || index.map_to_resources {
        progress.set_status("Przygotowywanie starych zasobów…");
        let virt = paths.assets().join("virtual").join(&v.asset_index.id);
        for (name, obj) in &index.objects {
            let dest = virt.join(name);
            if !dest.exists() {
                if let Some(d) = dest.parent() {
                    fs::create_dir_all(d)?;
                }
                fs::copy(asset_object_path(paths, &obj.hash), &dest)?;
            }
        }
    }

    fs::write(paths.installed_marker(&v.id), "ok")?;
    progress.set_status(format!("Wersja {} gotowa", v.id));
    Ok(())
}

fn artifact_task(a: &Artifact, dest: PathBuf) -> DlTask {
    DlTask {
        url: a.url.clone(),
        dest,
        sha1: Some(a.sha1.clone()),
        size: Some(a.size),
    }
}

fn asset_object_path(paths: &Paths, hash: &str) -> PathBuf {
    paths.assets().join("objects").join(&hash[..2]).join(hash)
}

// ---------------------------------------------------------------- natywne

/// Czy plik natywny pasuje do architektury tego komputera.
fn native_arch_ok(s: &str) -> bool {
    let s = s.to_lowercase();
    let arm64 = s.contains("arm64") || s.contains("aarch64");
    let x86_32 = s.contains("x86") && !s.contains("x86_64") && !s.contains("x86-64");
    match os_arch() {
        "x86_64" => !arm64 && !x86_32,
        "arm64" => !x86_32 && !s.contains("/x64/") && !s.contains("x86_64"),
        _ => true,
    }
}

pub fn extract_natives(paths: &Paths, v: &VersionJson) -> Result<()> {
    let dir = paths.natives(&v.id);
    fs::create_dir_all(&dir)?;
    for lib in v.libraries.iter().filter(|l| l.allowed()) {
        for f in lib.files().into_iter().filter(|f| f.is_native) {
            if !native_arch_ok(&lib.name) {
                continue;
            }
            let jar = paths.libraries().join(&f.path);
            let file = fs::File::open(&jar).with_context(|| format!("Brak {}", jar.display()))?;
            let mut zip = zip::ZipArchive::new(file)?;
            for i in 0..zip.len() {
                let mut entry = zip.by_index(i)?;
                if entry.is_dir() {
                    continue;
                }
                let name = entry.name().to_string();
                if name.starts_with("META-INF") || !native_arch_ok(&name) {
                    continue;
                }
                let is_lib = [".dll", ".so", ".dylib", ".jnilib"]
                    .iter()
                    .any(|ext| name.ends_with(ext));
                if !is_lib {
                    continue;
                }
                // Spłaszczamy strukturę: LWJGL szuka plików bezpośrednio w folderze natives.
                let Some(fname) = Path::new(&name).file_name() else { continue };
                let mut out = fs::File::create(dir.join(fname))?;
                io::copy(&mut entry, &mut out)?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- Java

pub fn java_component(v: &VersionJson) -> String {
    v.java_version
        .as_ref()
        .map(|j| j.component.clone())
        .unwrap_or_else(|| "jre-legacy".to_string())
}

fn java_platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64",
        ("windows", "aarch64") => "windows-arm64",
        ("windows", _) => "windows-x86",
        ("macos", "aarch64") => "mac-os-arm64",
        ("macos", _) => "mac-os",
        ("linux", "x86") => "linux-i386",
        _ => "linux",
    }
}

pub fn java_executable(paths: &Paths, component: &str) -> PathBuf {
    let root = paths.runtimes().join(component);
    if cfg!(target_os = "windows") {
        root.join("bin").join("javaw.exe")
    } else if cfg!(target_os = "macos") {
        root.join("jre.bundle/Contents/Home/bin/java")
    } else {
        root.join("bin").join("java")
    }
}

#[derive(Deserialize)]
struct RuntimeEntry {
    manifest: Artifact,
}

#[derive(Deserialize)]
struct RuntimeManifest {
    files: HashMap<String, RuntimeFile>,
}

#[derive(Deserialize)]
struct RuntimeFile {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    executable: bool,
    #[serde(default)]
    downloads: Option<RuntimeDownloads>,
}

#[derive(Deserialize)]
struct RuntimeDownloads {
    raw: Artifact,
}

struct JavaTasks {
    tasks: Vec<DlTask>,
    #[cfg_attr(not(unix), allow(dead_code))]
    executables: Vec<PathBuf>,
}

fn java_runtime_tasks(client: &Client, paths: &Paths, component: &str) -> Result<JavaTasks> {
    let all: HashMap<String, HashMap<String, Vec<RuntimeEntry>>> = downloader::get_json(client, JAVA_ALL_URL)?;
    let entry = all
        .get(java_platform())
        .and_then(|p| p.get(component))
        .and_then(|v| v.first())
        .ok_or_else(|| {
            anyhow!("Mojang nie udostępnia Javy „{component}” dla {} – ustaw własną ścieżkę do Javy w profilu", java_platform())
        })?;
    let manifest: RuntimeManifest = downloader::get_json(client, &entry.manifest.url)?;

    let root = paths.runtimes().join(component);
    let mut tasks = Vec::new();
    let mut executables = Vec::new();
    for (rel, file) in manifest.files {
        let dest = root.join(&rel);
        match file.kind.as_str() {
            "directory" => fs::create_dir_all(&dest)?,
            "file" => {
                let Some(dl) = file.downloads else { continue };
                if file.executable {
                    executables.push(dest.clone());
                }
                tasks.push(artifact_task(&dl.raw, dest));
            }
            _ => {} // dowiązania symboliczne – niepotrzebne do działania
        }
    }
    if tasks.is_empty() {
        bail!("Pusty manifest Javy dla {component}");
    }
    Ok(JavaTasks { tasks, executables })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn native_filter_x64() {
        assert!(native_arch_ok("org.lwjgl:lwjgl:3.3.3:natives-windows"));
        assert!(!native_arch_ok("org.lwjgl:lwjgl:3.3.3:natives-windows-arm64"));
        assert!(!native_arch_ok("org.lwjgl:lwjgl:3.3.3:natives-windows-x86"));
        assert!(native_arch_ok("windows/x64/org/lwjgl/lwjgl.dll"));
        assert!(!native_arch_ok("windows/x86/org/lwjgl/lwjgl32.dll"));
        assert!(native_arch_ok("linux/x64/org/lwjgl/liblwjgl.so"));
    }
}

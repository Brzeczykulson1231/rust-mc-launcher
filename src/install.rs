//! Instalacja wersji gry: plik wersji, loader, klient, biblioteki, zasoby,
//! biblioteki natywne i Java.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;

use crate::downloader::{self, DlTask, Progress};
use crate::forge;
use crate::loaders::{self, LoaderKind};
use crate::manifest::{os_arch, Artifact, AssetIndex, VersionManifest};
use crate::net::Net;
use crate::paths::Paths;
use crate::version::{self, VersionJson};

/// Pobiera listę wersji i zapisuje ją na dysk; bez internetu używa kopii.
pub fn get_manifest(net: &Net, paths: &Paths) -> Result<VersionManifest> {
    match downloader::get_text(&net.client, &net.ep.version_manifest) {
        Ok(text) => {
            let m: VersionManifest = serde_json::from_str(&text).context("Niepoprawna lista wersji")?;
            let _ = fs::create_dir_all(paths.versions());
            let _ = fs::write(paths.manifest_cache(), &text);
            Ok(m)
        }
        Err(e) => cached_manifest(paths)
            .ok_or_else(|| e.context("Nie udało się pobrać listy wersji (brak internetu?)")),
    }
}

pub fn cached_manifest(paths: &Paths) -> Option<VersionManifest> {
    let text = fs::read_to_string(paths.manifest_cache()).ok()?;
    serde_json::from_str(&text).ok()
}

#[derive(Clone, Debug)]
pub struct InstallRequest {
    pub game: String,
    pub loader: LoaderKind,
    /// Pusta = najnowsza stabilna.
    pub loader_version: String,
    pub download_java: bool,
    /// Własna Java z profilu (używana też do instalatora Forge).
    pub java_override: Option<PathBuf>,
}

/// Plik wersji podstawowej: pobierany, gdy go brak albo zmienił się u Mojanga.
fn ensure_vanilla_json(net: &Net, paths: &Paths, game: &str, manifest: Option<&VersionManifest>) -> Result<()> {
    let path = paths.version_json(game);
    let local = fs::read(&path).ok();
    let owned;
    let manifest = match manifest {
        Some(m) => Some(m),
        None if local.is_some() => None,
        None => {
            owned = get_manifest(net, paths)?;
            Some(&owned)
        }
    };
    let Some(m) = manifest else { return Ok(()) };
    let Some(entry) = m.versions.iter().find(|v| v.id == game) else {
        if local.is_some() {
            return Ok(()); // wersja spoza listy (np. dodana ręcznie)
        }
        bail!("Nie ma wersji {game} na liście Mojanga");
    };
    let up_to_date = match (&local, &entry.sha1) {
        (Some(bytes), Some(sha)) => downloader::sha1_hex(bytes).eq_ignore_ascii_case(sha),
        (Some(_), None) => true,
        _ => false,
    };
    if !up_to_date {
        let text = downloader::get_text(&net.client, &entry.url)
            .with_context(|| format!("Nie udało się pobrać pliku wersji {game}"))?;
        fs::create_dir_all(paths.version_dir(game))?;
        fs::write(&path, text)?;
        // Nowy plik wersji = trzeba sprawdzić pliki od nowa.
        let _ = fs::remove_file(paths.installed_marker(game));
    }
    Ok(())
}

/// Przygotowuje wersję do uruchomienia. Gdy `force` = false i wersja była już
/// zainstalowana, kończy się od razu (bez sieci, jeśli pliki są na dysku).
pub fn prepare(
    net: &Net,
    paths: &Paths,
    req: &InstallRequest,
    manifest: Option<&VersionManifest>,
    progress: &Progress,
    force: bool,
) -> Result<VersionJson> {
    progress.set_status(format!("Sprawdzanie wersji {}…", req.game));
    ensure_vanilla_json(net, paths, &req.game, manifest)?;

    let loader_version = if req.loader == LoaderKind::Vanilla || !req.loader_version.is_empty() {
        req.loader_version.clone()
    } else {
        progress.set_status(format!("Szukanie wersji {}…", req.loader.label()));
        let list = loaders::loader_versions(net, req.loader, &req.game)?;
        loaders::pick_default(&list)
            .ok_or_else(|| anyhow!("{} nie obsługuje wersji {}", req.loader.label(), req.game))?
    };

    let id = match req.loader {
        LoaderKind::Vanilla => req.game.clone(),
        LoaderKind::Fabric | LoaderKind::Quilt => {
            progress.set_status(format!("Instalowanie {} {loader_version}…", req.loader.label()));
            loaders::install_profile(net, paths, req.loader, &req.game, &loader_version)?
        }
        LoaderKind::Forge | LoaderKind::NeoForge => {
            let fid = forge::version_id(req.loader, &req.game, &loader_version);
            if !paths.version_json(&fid).exists() {
                // Instalator potrzebuje gotowej wersji bazowej i Javy.
                let base = version::load_resolved(paths, &req.game)?;
                download_all(net, paths, &base, req.java_override.is_none(), progress)?;
                fs::write(paths.installed_marker(&base.id), "ok")?;
                let java = match &req.java_override {
                    Some(j) => j.clone(),
                    None => java_executable(paths, &java_component(&base)),
                };
                forge::install(net, paths, req.loader, &req.game, &loader_version, &java, progress)?;
            }
            fid
        }
    };

    let v = version::load_resolved(paths, &id)?;
    let java_ok = !req.download_java || java_executable(paths, &java_component(&v)).exists();
    let jar_ok = paths.version_jar(&v.jar_id).exists() && (v.id == v.jar_id || paths.version_jar(&v.id).exists());
    if !force && paths.is_installed(&v.id) && jar_ok && java_ok {
        return Ok(v);
    }
    download_all(net, paths, &v, req.download_java, progress)?;
    // Jak oficjalny launcher: wersja potomna ma własną kopię jara klienta
    // (Forge na niej polega – `ignoreList` zawiera `${version_name}.jar`).
    if v.id != v.jar_id {
        let (src, dst) = (paths.version_jar(&v.jar_id), paths.version_jar(&v.id));
        let same = fs::metadata(&src).ok().map(|m| m.len()) == fs::metadata(&dst).ok().map(|m| m.len());
        if !same {
            fs::copy(&src, &dst).context("Nie udało się skopiować jara klienta")?;
        }
    }
    fs::write(paths.installed_marker(&v.id), "ok")?;
    progress.set_status(format!("Wersja {} gotowa", v.id));
    Ok(v)
}

fn download_all(net: &Net, paths: &Paths, v: &VersionJson, with_java: bool, progress: &Progress) -> Result<()> {
    let client = &net.client;
    let mut tasks = Vec::new();

    // Klient gry
    let client_jar = v
        .client
        .as_ref()
        .ok_or_else(|| anyhow!("Wersja {} nie ma pliku klienta", v.id))?;
    tasks.push(artifact_task(client_jar, paths.version_jar(&v.jar_id)));

    // Biblioteki
    for lib in v.libraries.iter().filter(|l| l.allowed()) {
        for f in lib.files() {
            if f.url.is_empty() {
                // Pliki tworzone przez instalator Forge (brak adresu do pobrania).
                if !paths.libraries().join(&f.path).exists() {
                    bail!("Brak pliku {} – zainstaluj ponownie loader (usuń wersję i uruchom jeszcze raz)", f.path);
                }
                continue;
            }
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
            url: format!("{}/{}/{}", net.ep.resources, &obj.hash[..2], obj.hash),
            dest: asset_object_path(paths, &obj.hash),
            sha1: Some(obj.hash.clone()),
            size: Some(obj.size),
        });
    }

    // Java
    let mut java_execs = Vec::new();
    if with_java {
        progress.set_status("Sprawdzanie Javy…");
        let java = java_runtime_tasks(net, paths, &java_component(v))?;
        tasks.extend(java.tasks);
        java_execs = java.executables;
    }

    progress.set_status(format!("Pobieranie plików gry {}…", v.id));
    downloader::run_parallel(client, tasks, progress)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for exe in &java_execs {
            if let Ok(meta) = fs::metadata(exe) {
                let mut perm = meta.permissions();
                perm.set_mode(0o755);
                let _ = fs::set_permissions(exe, perm);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = java_execs;

    progress.set_status("Rozpakowywanie bibliotek natywnych…");
    extract_natives(paths, v)?;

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
    executables: Vec<PathBuf>,
}

fn java_runtime_tasks(net: &Net, paths: &Paths, component: &str) -> Result<JavaTasks> {
    let client = &net.client;
    let all: HashMap<String, HashMap<String, Vec<RuntimeEntry>>> =
        downloader::get_json(client, &net.ep.java_runtimes).context("Nie udało się pobrać listy Javy")?;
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

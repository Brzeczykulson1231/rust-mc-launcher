//! Lokalne mody, paczki zasobów i shadery w folderze profilu.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentKind {
    Mod,
    ResourcePack,
    Shader,
}

impl ContentKind {
    pub const ALL: [ContentKind; 3] = [ContentKind::Mod, ContentKind::ResourcePack, ContentKind::Shader];

    pub fn folder(self) -> &'static str {
        match self {
            ContentKind::Mod => "mods",
            ContentKind::ResourcePack => "resourcepacks",
            ContentKind::Shader => "shaderpacks",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ContentKind::Mod => "Mody",
            ContentKind::ResourcePack => "Paczki zasobów",
            ContentKind::Shader => "Shadery",
        }
    }

    pub fn project_type(self) -> &'static str {
        match self {
            ContentKind::Mod => "mod",
            ContentKind::ResourcePack => "resourcepack",
            ContentKind::Shader => "shader",
        }
    }

    fn extensions(self) -> &'static [&'static str] {
        match self {
            ContentKind::Mod => &["jar"],
            ContentKind::ResourcePack | ContentKind::Shader => &["zip"],
        }
    }
}

#[derive(Clone, Debug)]
pub struct LocalFile {
    pub path: PathBuf,
    pub file_name: String,
    pub enabled: bool,
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    /// Identyfikator moda z metadanych (np. `sodium`).
    pub mod_id: Option<String>,
    pub size: u64,
}

impl LocalFile {
    /// Nazwa pliku bez końcówki `.disabled`.
    pub fn base_name(&self) -> &str {
        self.file_name.strip_suffix(".disabled").unwrap_or(&self.file_name)
    }
}

pub fn list(game_dir: &Path, kind: ContentKind) -> Vec<LocalFile> {
    let dir = game_dir.join(kind.folder());
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&dir) else { return out };
    for e in rd.flatten() {
        let path = e.path();
        let file_name = e.file_name().to_string_lossy().to_string();
        let (base, enabled) = match file_name.strip_suffix(".disabled") {
            Some(b) => (b.to_string(), false),
            None => (file_name.clone(), true),
        };
        let is_dir = path.is_dir();
        let ext_ok = kind.extensions().iter().any(|ext| base.to_lowercase().ends_with(&format!(".{ext}")));
        // Paczki zasobów i shadery mogą być też rozpakowanymi folderami.
        if !(ext_ok || (is_dir && kind != ContentKind::Mod)) {
            continue;
        }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        let mut f = LocalFile {
            name: base.clone(),
            path,
            file_name,
            enabled,
            version: None,
            description: None,
            mod_id: None,
            size,
        };
        if kind == ContentKind::Mod && !is_dir {
            if let Some(meta) = read_mod_meta(&f.path) {
                f.name = meta.name;
                f.version = meta.version;
                f.description = meta.description;
                f.mod_id = meta.id;
            }
        }
        out.push(f);
    }
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

pub fn set_enabled(f: &LocalFile, enabled: bool) -> Result<PathBuf> {
    if f.enabled == enabled {
        return Ok(f.path.clone());
    }
    let dir = f.path.parent().unwrap_or(Path::new("."));
    let target = if enabled { dir.join(f.base_name()) } else { dir.join(format!("{}.disabled", f.file_name)) };
    if target.exists() {
        bail!("Plik {} już istnieje", target.display());
    }
    fs::rename(&f.path, &target)?;
    Ok(target)
}

pub fn delete(f: &LocalFile) -> Result<()> {
    if f.path.is_dir() {
        fs::remove_dir_all(&f.path)?;
    } else {
        fs::remove_file(&f.path)?;
    }
    Ok(())
}

/// Kopiuje wybrane przez użytkownika pliki do folderu profilu.
pub fn import_files(game_dir: &Path, kind: ContentKind, files: &[PathBuf]) -> Result<usize> {
    let dir = game_dir.join(kind.folder());
    fs::create_dir_all(&dir)?;
    let mut n = 0;
    for f in files {
        let Some(name) = f.file_name() else { continue };
        fs::copy(f, dir.join(name))?;
        n += 1;
    }
    Ok(n)
}

pub struct ModMeta {
    pub id: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
}

#[derive(Deserialize)]
struct FabricModJson {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct QuiltModJson {
    quilt_loader: QuiltLoader,
}

#[derive(Deserialize)]
struct QuiltLoader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    metadata: Option<QuiltMeta>,
}

#[derive(Deserialize)]
struct QuiltMeta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

/// Czyta nazwę/wersję z `fabric.mod.json`, `quilt.mod.json` albo `mods.toml`.
pub fn read_mod_meta(jar: &Path) -> Option<ModMeta> {
    let file = fs::File::open(jar).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let mut read = |name: &str| -> Option<String> {
        let mut e = zip.by_name(name).ok()?;
        let mut s = String::new();
        e.read_to_string(&mut s).ok()?;
        Some(s)
    };
    if let Some(text) = read("fabric.mod.json") {
        // Niektóre mody mają w JSON-ie znaki sterujące – usuwamy je.
        let clean: String = text.chars().filter(|c| !c.is_control() || *c == '\n').collect();
        if let Ok(m) = serde_json::from_str::<FabricModJson>(&clean) {
            return Some(ModMeta {
                id: Some(m.id.clone()).filter(|i| !i.is_empty()),
                name: m.name.filter(|n| !n.is_empty()).unwrap_or(m.id),
                version: m.version,
                description: m.description,
            });
        }
    }
    if let Some(text) = read("quilt.mod.json") {
        if let Ok(m) = serde_json::from_str::<QuiltModJson>(&text) {
            let meta = m.quilt_loader.metadata;
            return Some(ModMeta {
                id: Some(m.quilt_loader.id.clone()).filter(|i| !i.is_empty()),
                name: meta.as_ref().and_then(|x| x.name.clone()).unwrap_or(m.quilt_loader.id),
                version: m.quilt_loader.version,
                description: meta.and_then(|x| x.description),
            });
        }
    }
    if let Some(text) = read("META-INF/mods.toml").or_else(|| read("META-INF/neoforge.mods.toml")) {
        let find = |key: &str| {
            text.lines()
                .map(str::trim)
                .find(|l| l.starts_with(key) && l[key.len()..].trim_start().starts_with('='))
                .and_then(|l| l.split_once('='))
                .map(|(_, v)| v.trim().trim_matches('"').to_string())
        };
        if let Some(name) = find("displayName") {
            return Some(ModMeta {
                id: find("modId"),
                name,
                version: find("version").filter(|v| !v.contains("${")),
                description: None,
            });
        }
    }
    None
}

/// Slug moda „In-Game Account Switcher” na Modrinth.
pub const ACCOUNT_SWITCHER_SLUG: &str = "in-game-account-switcher";

/// Czy w profilu jest włączony mod do logowania się w grze
/// (In-Game Account Switcher albo inny „account switcher”).
pub fn has_account_switcher(game_dir: &Path) -> bool {
    list(game_dir, ContentKind::Mod).iter().filter(|f| f.enabled).any(|f| {
        let name = f.name.to_lowercase().replace(['-', ' ', '_'], "");
        f.mod_id.as_deref() == Some("ias") || name.contains("accountswitcher")
    })
}

pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KB * KB {
        format!("{:.1} MB", b / KB / KB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
pub(crate) fn write_test_jar(path: &Path, entries: &[(&str, &str)]) {
    use std::io::Write;
    let f = fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    for (name, body) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_account_switcher() {
        let game = std::env::temp_dir().join(format!("mcl-ias-{}", std::process::id()));
        let mods = game.join("mods");
        fs::create_dir_all(&mods).unwrap();
        assert!(!has_account_switcher(&game));
        write_test_jar(&mods.join("other.jar"), &[("fabric.mod.json", r#"{"id":"sodium","name":"Sodium"}"#)]);
        assert!(!has_account_switcher(&game));
        let ias = mods.join("IAS-Fabric.jar");
        write_test_jar(&ias, &[("fabric.mod.json", r#"{"id":"ias","name":"In-Game Account Switcher"}"#)]);
        assert!(has_account_switcher(&game));
        // Wyłączony mod się nie liczy.
        fs::rename(&ias, mods.join("IAS-Fabric.jar.disabled")).unwrap();
        assert!(!has_account_switcher(&game));
        write_test_jar(
            &mods.join("ias-forge.jar"),
            &[("META-INF/mods.toml", "modLoader=\"javafml\"\n[[mods]]\nmodId=\"ias\"\ndisplayName=\"IAS\"\n")],
        );
        assert!(has_account_switcher(&game));
        let _ = fs::remove_dir_all(&game);
    }

    #[test]
    fn list_toggle_delete() {
        let game = std::env::temp_dir().join(format!("mcl-mods-{}", std::process::id()));
        let mods = game.join("mods");
        fs::create_dir_all(&mods).unwrap();
        write_test_jar(
            &mods.join("sodium.jar"),
            &[("fabric.mod.json", r#"{"id":"sodium","name":"Sodium","version":"0.6.0","description":"Szybciej"}"#)],
        );
        write_test_jar(
            &mods.join("q.jar.disabled"),
            &[("quilt.mod.json", r#"{"quilt_loader":{"id":"qq","version":"1.0","metadata":{"name":"Quilty"}}}"#)],
        );
        write_test_jar(
            &mods.join("forge.jar"),
            &[(
                "META-INF/mods.toml",
                "[[mods]]\nmodId=\"jei\"\nversion=\"${file.jarVersion}\"\ndisplayName=\"Just Enough Items\"\n",
            )],
        );
        fs::write(mods.join("notes.txt"), "x").unwrap();

        let l = list(&game, ContentKind::Mod);
        let names: Vec<_> = l.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Just Enough Items", "Quilty", "Sodium"]);
        assert_eq!(l[2].version.as_deref(), Some("0.6.0"));
        assert!(l[0].version.is_none());
        assert!(!l[1].enabled);

        let p = set_enabled(&l[1], true).unwrap();
        assert!(p.ends_with("q.jar"));
        let l = list(&game, ContentKind::Mod);
        assert!(l.iter().all(|f| f.enabled));
        let p = set_enabled(&l[2], false).unwrap();
        assert!(p.to_string_lossy().ends_with("sodium.jar.disabled"));

        let l = list(&game, ContentKind::Mod);
        delete(&l[0]).unwrap();
        assert_eq!(list(&game, ContentKind::Mod).len(), 2);
        fs::remove_dir_all(game).unwrap();
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(500), "500 B");
        assert_eq!(human_size(2048), "2 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}

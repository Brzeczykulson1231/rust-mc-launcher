//! Modrinth: wyszukiwanie, instalacja z zależnościami i aktualizacje.
//! Dokumentacja API: https://docs.modrinth.com

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::downloader::{self, DlTask};
use crate::mods::{self, ContentKind};
use crate::net::Net;

#[derive(Deserialize, Clone, Debug)]
pub struct SearchResponse {
    pub hits: Vec<Hit>,
    #[serde(default)]
    pub total_hits: u64,
    #[serde(default)]
    pub offset: u64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Hit {
    pub project_id: String,
    #[serde(default)]
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub author: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version_number: String,
    #[serde(default)]
    pub version_type: String,
    pub files: Vec<VersionFile>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct VersionFile {
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub size: u64,
    pub hashes: HashMap<String, String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Dependency {
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    pub dependency_type: String,
}

impl Version {
    pub fn primary_file(&self) -> Option<&VersionFile> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Relevance,
    Downloads,
    Updated,
}

impl SortBy {
    pub fn api(self) -> &'static str {
        match self {
            SortBy::Relevance => "relevance",
            SortBy::Downloads => "downloads",
            SortBy::Updated => "updated",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SortBy::Relevance => "Trafność",
            SortBy::Downloads => "Pobrania",
            SortBy::Updated => "Ostatnio aktualizowane",
        }
    }
}

pub struct SearchQuery<'a> {
    pub text: &'a str,
    pub kind: ContentKind,
    pub game_version: &'a str,
    /// Loadery modów (np. `["quilt", "fabric"]`); puste = bez filtra.
    pub loaders: &'a [&'a str],
    pub sort: SortBy,
    pub offset: u64,
}

pub const PAGE: u64 = 20;

fn facets(q: &SearchQuery) -> String {
    let mut f = vec![
        vec![format!("project_type:{}", q.kind.project_type())],
        vec![format!("versions:{}", q.game_version)],
    ];
    if q.kind == ContentKind::Mod && !q.loaders.is_empty() {
        f.push(q.loaders.iter().map(|l| format!("categories:{l}")).collect());
    }
    serde_json::to_string(&f).unwrap()
}

pub fn search(net: &Net, q: &SearchQuery) -> Result<SearchResponse> {
    let resp = net
        .client
        .get(format!("{}/search", net.ep.modrinth))
        .query(&[
            ("query", q.text.to_string()),
            ("facets", facets(q)),
            ("index", q.sort.api().to_string()),
            ("limit", PAGE.to_string()),
            ("offset", q.offset.to_string()),
        ])
        .send()?
        .error_for_status()
        .context("Modrinth: błąd wyszukiwania")?;
    Ok(resp.json()?)
}

/// Modpacki (na loaderach, które launcher umie zainstalować).
pub fn search_modpacks(net: &Net, text: &str, sort: SortBy, offset: u64) -> Result<SearchResponse> {
    let facets = r#"[["project_type:modpack"],["categories:fabric","categories:quilt","categories:forge","categories:neoforge"]]"#;
    let resp = net
        .client
        .get(format!("{}/search", net.ep.modrinth))
        .query(&[
            ("query", text.to_string()),
            ("facets", facets.to_string()),
            ("index", sort.api().to_string()),
            ("limit", PAGE.to_string()),
            ("offset", offset.to_string()),
        ])
        .send()?
        .error_for_status()
        .context("Modrinth: błąd wyszukiwania modpacków")?;
    Ok(resp.json()?)
}

fn loaders_for(kind: ContentKind, mod_loaders: &[&str]) -> Vec<String> {
    match kind {
        ContentKind::Mod => mod_loaders.iter().map(|s| s.to_string()).collect(),
        ContentKind::ResourcePack => vec!["minecraft".into()],
        ContentKind::Shader => vec![],
    }
}

/// Wersje projektu zgodne z grą i loaderem (od najnowszej).
pub fn project_versions(net: &Net, project: &str, kind: ContentKind, game_version: &str, mod_loaders: &[&str]) -> Result<Vec<Version>> {
    let mut query = vec![("game_versions", serde_json::to_string(&[game_version])?)];
    let loaders = loaders_for(kind, mod_loaders);
    if !loaders.is_empty() {
        query.push(("loaders", serde_json::to_string(&loaders)?));
    }
    let resp = net
        .client
        .get(format!("{}/project/{project}/version", net.ep.modrinth))
        .query(&query)
        .send()?
        .error_for_status()
        .with_context(|| format!("Modrinth: nie znaleziono projektu {project}"))?;
    Ok(resp.json()?)
}

/// Najnowsza wersja stabilna, a gdy jej brak – najnowsza w ogóle.
pub fn pick_version(versions: &[Version]) -> Option<&Version> {
    versions
        .iter()
        .find(|v| v.version_type == "release")
        .or_else(|| versions.first())
}

pub fn get_version(net: &Net, id: &str) -> Result<Version> {
    Ok(net
        .client
        .get(format!("{}/version/{id}", net.ep.modrinth))
        .send()?
        .error_for_status()?
        .json()?)
}

// ---------------------------------------------------------------- indeks

/// Które pliki pochodzą z jakich projektów Modrinth (do oznaczeń „zainstalowany”).
#[derive(Serialize, Deserialize, Default, Debug)]
pub struct InstalledIndex {
    /// nazwa pliku -> (project_id, version_id)
    pub files: HashMap<String, InstalledEntry>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct InstalledEntry {
    pub project_id: String,
    pub version_id: String,
}

fn index_path(game_dir: &Path) -> PathBuf {
    game_dir.join(".modrinth-index.json")
}

impl InstalledIndex {
    pub fn load(game_dir: &Path) -> Self {
        fs::read_to_string(index_path(game_dir))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, game_dir: &Path) -> Result<()> {
        fs::create_dir_all(game_dir)?;
        fs::write(index_path(game_dir), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    /// Projekty, których pliki nadal leżą na dysku (włączone lub wyłączone).
    pub fn installed_projects(&self, game_dir: &Path) -> HashSet<String> {
        self.files
            .iter()
            .filter(|(name, _)| {
                ContentKind::ALL.iter().any(|k| {
                    let d = game_dir.join(k.folder());
                    d.join(name).exists() || d.join(format!("{name}.disabled")).exists()
                })
            })
            .map(|(_, e)| e.project_id.clone())
            .collect()
    }
}

// ---------------------------------------------------------------- instalacja

pub struct InstallResult {
    pub installed: Vec<String>,
    pub skipped: Vec<String>,
}

/// Instaluje projekt i (dla modów) jego wymagane zależności.
pub fn install_project(
    net: &Net,
    game_dir: &Path,
    kind: ContentKind,
    project_id: &str,
    game_version: &str,
    mod_loaders: &[&str],
) -> Result<InstallResult> {
    let mut index = InstalledIndex::load(game_dir);
    let mut done: HashSet<String> = index.installed_projects(game_dir);
    let mut result = InstallResult { installed: vec![], skipped: vec![] };
    // (projekt, konkretna wersja?)
    let mut queue: Vec<(String, Option<String>)> = vec![(project_id.to_string(), None)];
    let mut first = true;

    while let Some((pid, vid)) = queue.pop() {
        if !first && done.contains(&pid) {
            continue;
        }
        let version = match &vid {
            Some(v) => get_version(net, v)?,
            None => {
                let list = project_versions(net, &pid, kind, game_version, mod_loaders)?;
                match pick_version(&list) {
                    Some(v) => v.clone(),
                    None if first => {
                        return Err(anyhow!("Ten projekt nie ma wersji dla Minecraft {game_version}"));
                    }
                    None => {
                        result.skipped.push(format!("{pid} (brak wersji dla {game_version})"));
                        continue;
                    }
                }
            }
        };
        let pid = version.project_id.clone();
        if !first && done.contains(&pid) {
            continue;
        }
        first = false;
        done.insert(pid.clone());

        let file = version
            .primary_file()
            .ok_or_else(|| anyhow!("Wersja {} nie ma plików", version.name))?;
        let dest = game_dir.join(kind.folder()).join(&file.filename);
        downloader::download_one(
            &net.client,
            &DlTask {
                url: file.url.clone(),
                dest: dest.clone(),
                sha1: file.hashes.get("sha1").cloned(),
                size: Some(file.size).filter(|s| *s > 0),
            },
        )
        .with_context(|| format!("Nie udało się pobrać {}", file.filename))?;
        index.files.insert(
            file.filename.clone(),
            InstalledEntry { project_id: pid.clone(), version_id: version.id.clone() },
        );
        result.installed.push(file.filename.clone());

        if kind == ContentKind::Mod {
            for d in version.dependencies.iter().filter(|d| d.dependency_type == "required") {
                match (&d.project_id, &d.version_id) {
                    (Some(p), _) if done.contains(p) => {}
                    (Some(p), _) => queue.push((p.clone(), None)),
                    (None, Some(v)) => queue.push((String::new(), Some(v.clone()))),
                    (None, None) => {}
                }
            }
        }
    }
    index.save(game_dir)?;
    Ok(result)
}

// ---------------------------------------------------------------- aktualizacje

#[derive(Clone, Debug)]
pub struct Update {
    pub local: mods::LocalFile,
    pub new_version: Version,
}

pub fn check_updates(net: &Net, game_dir: &Path, game_version: &str, mod_loaders: &[&str]) -> Result<Vec<Update>> {
    let local = mods::list(game_dir, ContentKind::Mod);
    let mut by_hash = HashMap::new();
    for f in local {
        if let Ok(bytes) = fs::read(&f.path) {
            by_hash.insert(downloader::sha1_hex(&bytes), f);
        }
    }
    if by_hash.is_empty() {
        return Ok(vec![]);
    }
    let hashes: Vec<&String> = by_hash.keys().collect();
    let resp: HashMap<String, Version> = net
        .client
        .post(format!("{}/version_files/update", net.ep.modrinth))
        .json(&json!({
            "hashes": hashes,
            "algorithm": "sha1",
            "loaders": mod_loaders,
            "game_versions": [game_version],
        }))
        .send()?
        .error_for_status()
        .context("Modrinth: błąd sprawdzania aktualizacji")?
        .json()?;

    let mut out = Vec::new();
    for (hash, version) in resp {
        let Some(local) = by_hash.get(&hash) else { continue };
        let newest_hash = version.primary_file().and_then(|f| f.hashes.get("sha1"));
        if newest_hash.is_some_and(|h| !h.eq_ignore_ascii_case(&hash)) {
            out.push(Update { local: local.clone(), new_version: version });
        }
    }
    out.sort_by_key(|u| u.local.name.to_lowercase());
    Ok(out)
}

pub fn apply_update(net: &Net, game_dir: &Path, u: &Update) -> Result<()> {
    let file = u
        .new_version
        .primary_file()
        .ok_or_else(|| anyhow!("Brak pliku w aktualizacji"))?;
    let dir = game_dir.join(ContentKind::Mod.folder());
    let name = if u.local.enabled { file.filename.clone() } else { format!("{}.disabled", file.filename) };
    let dest = dir.join(&name);
    downloader::download_one(
        &net.client,
        &DlTask {
            url: file.url.clone(),
            dest: dest.clone(),
            sha1: file.hashes.get("sha1").cloned(),
            size: None,
        },
    )?;
    if u.local.path != dest {
        let _ = fs::remove_file(&u.local.path);
    }
    let mut index = InstalledIndex::load(game_dir);
    index.files.remove(u.local.base_name());
    index.files.insert(
        file.filename.clone(),
        InstalledEntry { project_id: u.new_version.project_id.clone(), version_id: u.new_version.id.clone() },
    );
    index.save(game_dir)?;
    Ok(())
}

pub fn format_downloads(n: u64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1} mln", n as f64 / 1e6),
        n if n >= 1_000 => format!("{:.0} tys.", n as f64 / 1e3),
        n => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facet_building() {
        let q = SearchQuery {
            text: "sodium",
            kind: ContentKind::Mod,
            game_version: "1.21.4",
            loaders: &["quilt", "fabric"],
            sort: SortBy::Relevance,
            offset: 0,
        };
        assert_eq!(
            facets(&q),
            r#"[["project_type:mod"],["versions:1.21.4"],["categories:quilt","categories:fabric"]]"#
        );
        let q = SearchQuery { kind: ContentKind::Shader, ..q };
        assert_eq!(facets(&q), r#"[["project_type:shader"],["versions:1.21.4"]]"#);
    }

    #[test]
    fn version_pick() {
        let v: Vec<Version> = serde_json::from_str(
            r#"[{"id":"b","project_id":"p","version_type":"beta","files":[]},
                {"id":"r","project_id":"p","version_type":"release","files":[]}]"#,
        )
        .unwrap();
        assert_eq!(pick_version(&v).unwrap().id, "r");
        assert!(pick_version(&[]).is_none());
    }

    #[test]
    fn downloads_fmt() {
        assert_eq!(format_downloads(950), "950");
        assert_eq!(format_downloads(12_400), "12 tys.");
        assert_eq!(format_downloads(3_250_000), "3.2 mln");
    }
}

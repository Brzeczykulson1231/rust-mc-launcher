//! Mod loadery: Fabric i Quilt (oba udostępniają gotowe profile wersji).

use std::fs;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::downloader;
use crate::net::Net;
use crate::paths::Paths;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
#[serde(rename_all = "lowercase")]
pub enum LoaderKind {
    #[default]
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    #[serde(rename = "neoforge")]
    NeoForge,
}

impl LoaderKind {
    pub const ALL: [LoaderKind; 5] =
        [LoaderKind::Vanilla, LoaderKind::Fabric, LoaderKind::Quilt, LoaderKind::Forge, LoaderKind::NeoForge];

    pub fn label(self) -> &'static str {
        match self {
            LoaderKind::Vanilla => "Vanilla (bez modów)",
            LoaderKind::Fabric => "Fabric",
            LoaderKind::Quilt => "Quilt",
            LoaderKind::Forge => "Forge",
            LoaderKind::NeoForge => "NeoForge",
        }
    }

    /// Forge i NeoForge instalują się oficjalnym instalatorem.
    pub fn uses_installer(self) -> bool {
        matches!(self, LoaderKind::Forge | LoaderKind::NeoForge)
    }

    pub fn short(self) -> &'static str {
        match self {
            LoaderKind::Vanilla => "vanilla",
            LoaderKind::Fabric => "fabric",
            LoaderKind::Quilt => "quilt",
            LoaderKind::Forge => "forge",
            LoaderKind::NeoForge => "neoforge",
        }
    }

    /// Loadery, których mody pasują do tej instancji (dla Modrinth).
    pub fn modrinth_loaders(self) -> &'static [&'static str] {
        match self {
            LoaderKind::Vanilla => &[],
            LoaderKind::Fabric => &["fabric"],
            LoaderKind::Quilt => &["quilt", "fabric"],
            LoaderKind::Forge => &["forge"],
            LoaderKind::NeoForge => &["neoforge"],
        }
    }

    pub fn supports_mods(self) -> bool {
        self != LoaderKind::Vanilla
    }

    fn meta_base(self, net: &Net) -> Option<&str> {
        match self {
            LoaderKind::Vanilla => None,
            LoaderKind::Fabric => Some(&net.ep.fabric_meta),
            LoaderKind::Quilt => Some(&net.ep.quilt_meta),
            LoaderKind::Forge | LoaderKind::NeoForge => None,
        }
    }
}

/// Id wersji na dysku dla danego loadera.
pub fn version_id(kind: LoaderKind, game: &str, loader_version: &str) -> String {
    match kind {
        LoaderKind::Vanilla => game.to_string(),
        LoaderKind::Forge | LoaderKind::NeoForge => crate::forge::version_id(kind, game, loader_version),
        k => format!("{}-loader-{loader_version}-{game}", k.short()),
    }
}

/// Odwrotność `version_id`: wyciąga wersję loadera z id wersji.
pub fn loader_version_from_id(kind: LoaderKind, id: &str, game: &str) -> Option<String> {
    match kind {
        LoaderKind::Vanilla => None,
        LoaderKind::Forge => id.strip_prefix(&format!("{game}-forge-")).map(String::from),
        LoaderKind::NeoForge => id.strip_prefix("neoforge-").map(String::from),
        _ => {
            let rest = id.strip_prefix(&format!("{}-loader-", kind.short()))?;
            rest.strip_suffix(&format!("-{game}")).map(String::from)
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct LoaderVersion {
    pub version: String,
    #[serde(default)]
    pub stable: Option<bool>,
}

impl LoaderVersion {
    pub fn is_stable(&self) -> bool {
        self.stable.unwrap_or_else(|| !self.version.contains("beta") && !self.version.contains("pre"))
    }
}

#[derive(Deserialize)]
struct LoaderForGame {
    loader: LoaderVersion,
}

/// Wersje loadera dostępne dla danej wersji gry (najnowsze pierwsze).
pub fn loader_versions(net: &Net, kind: LoaderKind, game: &str) -> Result<Vec<LoaderVersion>> {
    if kind.uses_installer() {
        return crate::forge::loader_versions(net, kind, game);
    }
    let Some(base) = kind.meta_base(net) else { return Ok(vec![]) };
    let url = format!("{base}/versions/loader/{game}");
    let list: Vec<LoaderForGame> = downloader::get_json(&net.client, &url)
        .with_context(|| format!("Nie udało się pobrać wersji {} dla {game}", kind.label()))?;
    Ok(list.into_iter().map(|l| l.loader).collect())
}

/// Najnowsza stabilna wersja loadera (albo po prostu najnowsza).
pub fn pick_default(versions: &[LoaderVersion]) -> Option<String> {
    versions
        .iter()
        .find(|v| v.is_stable())
        .or_else(|| versions.first())
        .map(|v| v.version.clone())
}

/// Pobiera profil loadera i zapisuje jako plik wersji dziedziczący po grze.
pub fn install_profile(net: &Net, paths: &Paths, kind: LoaderKind, game: &str, loader_version: &str) -> Result<String> {
    let Some(base) = kind.meta_base(net) else { return Ok(game.to_string()) };
    let id = version_id(kind, game, loader_version);
    let path = paths.version_json(&id);
    if path.exists() {
        return Ok(id);
    }
    let url = format!("{base}/versions/loader/{game}/{loader_version}/profile/json");
    let mut json: serde_json::Value = downloader::get_json(&net.client, &url)
        .with_context(|| format!("{} {loader_version} nie jest dostępny dla {game}", kind.label()))?;
    let Some(obj) = json.as_object_mut() else { bail!("Niepoprawny profil loadera") };
    obj.insert("id".into(), serde_json::Value::String(id.clone()));
    obj.insert("inheritsFrom".into(), serde_json::Value::String(game.to_string()));
    fs::create_dir_all(paths.version_dir(&id))?;
    fs::write(&path, serde_json::to_string_pretty(&json)?)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(version_id(LoaderKind::Vanilla, "1.21.4", ""), "1.21.4");
        assert_eq!(version_id(LoaderKind::Fabric, "1.21.4", "0.16.9"), "fabric-loader-0.16.9-1.21.4");
        assert_eq!(version_id(LoaderKind::Quilt, "1.20.1", "0.27.1"), "quilt-loader-0.27.1-1.20.1");
        assert_eq!(
            loader_version_from_id(LoaderKind::Fabric, "fabric-loader-0.16.9-1.21.4", "1.21.4").as_deref(),
            Some("0.16.9")
        );
        assert_eq!(loader_version_from_id(LoaderKind::Vanilla, "1.21.4", "1.21.4"), None);
        assert_eq!(
            loader_version_from_id(LoaderKind::Forge, "1.20.1-forge-47.3.0", "1.20.1").as_deref(),
            Some("47.3.0")
        );
        assert_eq!(
            loader_version_from_id(LoaderKind::NeoForge, "neoforge-21.4.1", "1.21.4").as_deref(),
            Some("21.4.1")
        );
        let k: LoaderKind = serde_json::from_str("\"neoforge\"").unwrap();
        assert_eq!(k, LoaderKind::NeoForge);
    }

    #[test]
    fn default_pick() {
        let v: Vec<LoaderVersion> = serde_json::from_str(
            r#"[{"version":"0.17.0-beta.1","stable":false},{"version":"0.16.9","stable":true}]"#,
        )
        .unwrap();
        assert_eq!(pick_default(&v).as_deref(), Some("0.16.9"));
        let q: Vec<LoaderVersion> =
            serde_json::from_str(r#"[{"version":"0.28.0-beta.2"},{"version":"0.27.1"}]"#).unwrap();
        assert_eq!(pick_default(&q).as_deref(), Some("0.27.1"));
    }
}

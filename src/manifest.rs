//! Typy plików JSON od Mojanga oraz reguły (system/architektura/funkcje).

use std::collections::HashMap;

use serde::Deserialize;

// ---------------------------------------------------------------- lista wersji

#[derive(Deserialize, Clone, Debug)]
pub struct VersionManifest {
    pub latest: Latest,
    pub versions: Vec<VersionEntry>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Latest {
    pub release: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct VersionEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
}

// ---------------------------------------------------------------- plik wersji

/// Plik wersji tak, jak leży na dysku. Wersje loaderów (Fabric/Quilt)
/// dziedziczą po wersji podstawowej (`inheritsFrom`) i mają tylko część pól.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RawVersion {
    pub id: String,
    #[serde(default)]
    pub inherits_from: Option<String>,
    #[serde(default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub downloads: Option<VersionDownloads>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub java_version: Option<JavaVersion>,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct AssetIndexRef {
    pub id: String,
    pub sha1: String,
    pub size: u64,
    pub url: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct VersionDownloads {
    #[serde(default)]
    pub client: Option<Artifact>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Artifact {
    #[serde(default)]
    pub path: Option<String>,
    pub sha1: String,
    pub size: u64,
    pub url: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersion {
    pub component: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<ArgValue>,
    #[serde(default)]
    pub jvm: Vec<ArgValue>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum ArgValue {
    Plain(String),
    Conditional { rules: Vec<Rule>, value: StrOrVec },
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum StrOrVec {
    One(String),
    Many(Vec<String>),
}

/// Rozwija listę argumentów, pomijając te, których reguły nie pasują.
pub fn resolve_args(args: &[ArgValue], features: &HashMap<String, bool>) -> Vec<String> {
    let mut out = Vec::new();
    for a in args {
        match a {
            ArgValue::Plain(s) => out.push(s.clone()),
            ArgValue::Conditional { rules, value } => {
                if rules_allow(rules, features) {
                    match value {
                        StrOrVec::One(s) => out.push(s.clone()),
                        StrOrVec::Many(v) => out.extend(v.iter().cloned()),
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- biblioteki

#[derive(Deserialize, Clone, Debug)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibDownloads>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    /// Biblioteki w stylu Mavena (np. Fabric) podają sam adres repozytorium.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct LibDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: Option<HashMap<String, Artifact>>,
}

/// Jeden plik .jar wynikający z biblioteki.
#[derive(Clone, Debug)]
pub struct LibFile {
    /// Ścieżka względem folderu `libraries`.
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    /// Zawiera biblioteki natywne (.dll/.so/.dylib) do rozpakowania.
    pub is_native: bool,
    /// Czy trafia na classpath.
    pub on_classpath: bool,
}

impl Library {
    pub fn allowed(&self) -> bool {
        rules_allow(&self.rules, &HashMap::new())
    }

    pub fn files(&self) -> Vec<LibFile> {
        let mut out = Vec::new();
        let arch_bits = if cfg!(target_pointer_width = "64") { "64" } else { "32" };
        let native_classifier = self
            .natives
            .as_ref()
            .and_then(|m| m.get(os_name()))
            .map(|c| c.replace("${arch}", arch_bits));

        match &self.downloads {
            Some(d) => {
                if let Some(a) = &d.artifact {
                    let is_native = self
                        .name
                        .split(':')
                        .nth(3)
                        .is_some_and(|c| c.starts_with("natives-"));
                    out.push(LibFile {
                        path: a.path.clone().unwrap_or_else(|| maven_path(&self.name)),
                        url: a.url.clone(),
                        sha1: Some(a.sha1.clone()),
                        size: Some(a.size),
                        is_native,
                        on_classpath: true,
                    });
                }
                if let (Some(cls), Some(classifiers)) = (&native_classifier, &d.classifiers) {
                    if let Some(a) = classifiers.get(cls) {
                        let path = a
                            .path
                            .clone()
                            .unwrap_or_else(|| maven_path(&format!("{}:{cls}", self.name)));
                        out.push(LibFile {
                            path,
                            url: a.url.clone(),
                            sha1: Some(a.sha1.clone()),
                            size: Some(a.size),
                            is_native: true,
                            on_classpath: false,
                        });
                    }
                }
            }
            None => {
                let base = self
                    .url
                    .clone()
                    .unwrap_or_else(|| "https://libraries.minecraft.net/".to_string());
                let base = if base.ends_with('/') { base } else { format!("{base}/") };
                let path = maven_path(&self.name);
                out.push(LibFile {
                    url: format!("{base}{path}"),
                    path,
                    sha1: self.sha1.clone(),
                    size: self.size,
                    is_native: false,
                    on_classpath: true,
                });
            }
        }
        out
    }
}

impl Library {
    /// Klucz bez wersji – do usuwania duplikatów przy łączeniu wersji.
    pub fn key(&self) -> String {
        let p: Vec<&str> = self.name.split('@').next().unwrap_or("").split(':').collect();
        match p.len() {
            0..=2 => self.name.clone(),
            3 => format!("{}:{}", p[0], p[1]),
            _ => format!("{}:{}:{}", p[0], p[1], p[3]),
        }
    }
}

/// `grupa:artefakt:wersja[:klasyfikator]` -> `grupa/.../artefakt/wersja/artefakt-wersja[-klasyfikator].jar`
pub fn maven_path(name: &str) -> String {
    let (name, ext) = match name.split_once('@') {
        Some((n, e)) => (n, e),
        None => (name, "jar"),
    };
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return name.replace(':', "/");
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let file = match parts.get(3) {
        Some(c) => format!("{artifact}-{version}-{c}.{ext}"),
        None => format!("{artifact}-{version}.{ext}"),
    };
    format!("{group}/{artifact}/{version}/{file}")
}

// ---------------------------------------------------------------- reguły

#[derive(Deserialize, Clone, Debug)]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
}

pub fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

pub fn os_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "unknown"
    }
}

impl Rule {
    fn matches(&self, features: &HashMap<String, bool>) -> bool {
        if let Some(os) = &self.os {
            if os.name.as_deref().is_some_and(|n| n != os_name()) {
                return false;
            }
            if os.arch.as_deref().is_some_and(|a| a != os_arch()) {
                return false;
            }
        }
        if let Some(f) = &self.features {
            for (k, v) in f {
                if features.get(k).copied().unwrap_or(false) != *v {
                    return false;
                }
            }
        }
        true
    }
}

/// Reguły Mojanga: bez reguł = dozwolone; inaczej decyduje ostatnia pasująca.
pub fn rules_allow(rules: &[Rule], features: &HashMap<String, bool>) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for r in rules {
        if r.matches(features) {
            allowed = r.action == "allow";
        }
    }
    allowed
}

// ---------------------------------------------------------------- zasoby

#[derive(Deserialize, Clone, Debug)]
pub struct AssetIndex {
    pub objects: HashMap<String, AssetObject>,
    #[serde(default, rename = "virtual")]
    pub is_virtual: bool,
    #[serde(default)]
    pub map_to_resources: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_paths() {
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.3.3"),
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar"
        );
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.3.3:natives-windows"),
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"
        );
        assert_eq!(maven_path("a.b:c:1@zip"), "a/b/c/1/c-1.zip");
    }

    #[test]
    fn rules() {
        let r: Vec<Rule> = serde_json::from_str(
            r#"[{"action":"allow"},{"action":"disallow","os":{"name":"osx"}}]"#,
        )
        .unwrap();
        assert_eq!(rules_allow(&r, &HashMap::new()), os_name() != "osx");

        let only_this_os: Vec<Rule> =
            serde_json::from_str(&format!(r#"[{{"action":"allow","os":{{"name":"{}"}}}}]"#, os_name()))
                .unwrap();
        assert!(rules_allow(&only_this_os, &HashMap::new()));

        let feature: Vec<Rule> = serde_json::from_str(
            r#"[{"action":"allow","features":{"has_custom_resolution":true}}]"#,
        )
        .unwrap();
        assert!(!rules_allow(&feature, &HashMap::new()));
    }
}

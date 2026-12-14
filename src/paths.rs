//! Układ folderów launchera.
//!
//! Wszystko trafia do `%APPDATA%\.rust-mc-launcher` (na Windows):
//!
//! ```text
//! versions/<id>/<id>.json, <id>.jar, natives/
//! libraries/...            (wspólne dla wszystkich profili)
//! assets/indexes, objects  (wspólne dla wszystkich profili)
//! runtimes/<komponent>/    (Java pobrana od Mojanga)
//! settings.json, accounts.json
//! instances/<profil>/      (instance.json + folder gry "minecraft")
//! ```

use std::path::PathBuf;

use anyhow::{anyhow, Result};

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn new() -> Result<Self> {
        let base = dirs::data_dir().ok_or_else(|| anyhow!("Nie można ustalić folderu danych"))?;
        Self::at(base.join(".rust-mc-launcher"))
    }

    pub fn at(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }
    pub fn version_dir(&self, id: &str) -> PathBuf {
        self.versions().join(id)
    }
    pub fn version_json(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{id}.json"))
    }
    pub fn version_jar(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{id}.jar"))
    }
    pub fn natives(&self, id: &str) -> PathBuf {
        self.version_dir(id).join("natives")
    }
    pub fn installed_marker(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(".installed")
    }
    pub fn libraries(&self) -> PathBuf {
        self.root.join("libraries")
    }
    pub fn assets(&self) -> PathBuf {
        self.root.join("assets")
    }
    pub fn runtimes(&self) -> PathBuf {
        self.root.join("runtimes")
    }
    pub fn instances(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn manifest_cache(&self) -> PathBuf {
        self.versions().join("version_manifest_v2.json")
    }
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn accounts_file(&self) -> PathBuf {
        self.root.join("accounts.json")
    }

    pub fn is_installed(&self, id: &str) -> bool {
        self.installed_marker(id).exists()
    }
}

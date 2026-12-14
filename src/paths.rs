//! Układ folderów launchera.
//!
//! Wszystko trafia do `%APPDATA%\.burg-client` (na Windows):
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
        Self::in_base(&base)
    }

    /// Folder launchera w podanym katalogu danych (z migracją starej nazwy).
    pub fn in_base(base: &std::path::Path) -> Result<Self> {
        let root = base.join(".burg-client");
        // Przeniesienie danych ze starej nazwy launchera (Rust MC Launcher).
        let old = base.join(".rust-mc-launcher");
        if !root.exists() && old.is_dir() {
            let _ = std::fs::rename(&old, &root);
        }
        Self::at(root)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_old_folder() {
        let base = std::env::temp_dir().join(format!("mcl-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".rust-mc-launcher/instances/A")).unwrap();
        std::fs::write(base.join(".rust-mc-launcher/accounts.json"), "{}").unwrap();
        let p = Paths::in_base(&base).unwrap();
        assert_eq!(p.root, base.join(".burg-client"));
        assert!(p.accounts_file().exists());
        assert!(p.instances().join("A").is_dir());
        assert!(!base.join(".rust-mc-launcher").exists());
        // Druga próba niczego nie psuje
        assert!(Paths::in_base(&base).unwrap().accounts_file().exists());
        std::fs::remove_dir_all(base).unwrap();
    }
}

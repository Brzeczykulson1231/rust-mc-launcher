//! Profile (instancje): każdy ma własny folder gry, wersję i ustawienia.

use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::paths::Paths;

fn default_ram() -> u32 {
    4096
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Instance {
    pub name: String,
    pub version: String,
    #[serde(default = "default_ram")]
    pub max_ram_mb: u32,
    /// Pusta = Java pobrana automatycznie od Mojanga.
    #[serde(default)]
    pub java_path: String,
    #[serde(default)]
    pub jvm_args: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Instance {
    /// Folder gry (zapisy, mody, resourcepacki, options.txt).
    pub fn game_dir(&self) -> PathBuf {
        self.dir.join("minecraft")
    }

    pub fn save(&self) -> Result<()> {
        fs::create_dir_all(self.game_dir())?;
        fs::write(self.dir.join("instance.json"), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn delete(&self) -> Result<()> {
        if self.dir.exists() {
            fs::remove_dir_all(&self.dir)?;
        }
        Ok(())
    }
}

pub fn load_all(paths: &Paths) -> Vec<Instance> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(paths.instances()) else { return out };
    for e in rd.flatten() {
        let dir = e.path();
        let Ok(text) = fs::read_to_string(dir.join("instance.json")) else { continue };
        if let Ok(mut inst) = serde_json::from_str::<Instance>(&text) {
            inst.dir = dir;
            out.push(inst);
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

pub fn create(paths: &Paths, name: &str, version: &str, max_ram_mb: u32) -> Result<Instance> {
    let base = sanitize(name);
    let mut dir = paths.instances().join(&base);
    let mut n = 2;
    while dir.exists() {
        dir = paths.instances().join(format!("{base} ({n})"));
        n += 1;
    }
    let inst = Instance {
        name: name.trim().to_string(),
        version: version.to_string(),
        max_ram_mb,
        java_path: String::new(),
        jvm_args: String::new(),
        dir,
    };
    inst.save()?;
    Ok(inst)
}

/// Nazwa folderu bezpieczna dla Windowsa.
pub fn sanitize(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    let s = s.trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() {
        "profil".to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_names() {
        assert_eq!(sanitize("Mój świat: 1.21?"), "Mój świat_ 1.21_");
        assert_eq!(sanitize("  ...  "), "profil");
        assert_eq!(sanitize("abc."), "abc");
    }

    #[test]
    fn create_load_delete() {
        let tmp = std::env::temp_dir().join(format!("mcl-test-{}", std::process::id()));
        let paths = Paths::at(tmp.clone()).unwrap();
        let a = create(&paths, "Test", "1.21.4", 2048).unwrap();
        let b = create(&paths, "Test", "1.8.9", 1024).unwrap();
        assert_ne!(a.dir, b.dir);
        let all = load_all(&paths);
        assert_eq!(all.len(), 2);
        a.delete().unwrap();
        assert_eq!(load_all(&paths).len(), 1);
        fs::remove_dir_all(tmp).unwrap();
    }
}

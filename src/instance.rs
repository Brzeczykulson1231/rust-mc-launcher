//! Profile (instancje): każdy ma własny folder gry, wersję, loader i ustawienia.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use crate::install::InstallRequest;
use crate::loaders::{self, LoaderKind};
use crate::paths::Paths;

fn default_ram() -> u32 {
    4096
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Instance {
    pub name: String,
    /// Wersja gry, np. `1.21.4`.
    pub version: String,
    #[serde(default)]
    pub loader: LoaderKind,
    /// Wersja loadera; pusta = najnowsza stabilna przy instalacji.
    #[serde(default)]
    pub loader_version: String,
    #[serde(default = "default_ram")]
    pub max_ram_mb: u32,
    /// Pusta = Java pobrana automatycznie od Mojanga.
    #[serde(default)]
    pub java_path: String,
    #[serde(default)]
    pub jvm_args: String,
    /// Rozdzielczość okna gry (0 = domyślna).
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub fullscreen: bool,
    /// Serwer, do którego gra dołączy po starcie (np. `play.example.pl`).
    #[serde(default)]
    pub join_server: String,
    /// Łączny czas gry w sekundach.
    #[serde(default)]
    pub play_time_secs: u64,
    #[serde(default)]
    pub last_played: u64,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Instance {
    /// Folder gry (zapisy, mody, resourcepacki, options.txt).
    pub fn game_dir(&self) -> PathBuf {
        self.dir.join("minecraft")
    }

    pub fn mods_dir(&self) -> PathBuf {
        self.game_dir().join("mods")
    }

    pub fn version_id(&self) -> String {
        loaders::version_id(self.loader, &self.version, &self.loader_version)
    }

    pub fn install_request(&self) -> InstallRequest {
        InstallRequest {
            game: self.version.clone(),
            loader: self.loader,
            loader_version: self.loader_version.clone(),
            download_java: self.java_path.trim().is_empty(),
            java_override: Some(self.java_path.trim()).filter(|p| !p.is_empty()).map(PathBuf::from),
        }
    }

    pub fn display_version(&self) -> String {
        match self.loader {
            LoaderKind::Vanilla => self.version.clone(),
            k => format!("{} · {}", self.version, k.label()),
        }
    }

    pub fn save(&self) -> Result<()> {
        fs::create_dir_all(self.game_dir())?;
        let tmp = self.dir.join("instance.json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, self.dir.join("instance.json"))?;
        Ok(())
    }

    pub fn delete(&self) -> Result<()> {
        if self.dir.exists() {
            fs::remove_dir_all(&self.dir)?;
        }
        Ok(())
    }

    /// Kopia profilu razem ze światami i modami.
    pub fn duplicate(&self, paths: &Paths) -> Result<Instance> {
        let name = format!("{} (kopia)", self.name);
        let dir = unique_dir(paths, &name);
        copy_dir(&self.dir, &dir)?;
        let mut inst = self.clone();
        inst.name = name;
        inst.dir = dir;
        inst.play_time_secs = 0;
        inst.last_played = 0;
        inst.save()?;
        Ok(inst)
    }
}

/// Folder gry oficjalnego launchera (`.minecraft`).
pub fn official_minecraft_dir() -> Option<PathBuf> {
    let p = if cfg!(target_os = "macos") {
        dirs::data_dir()?.join("minecraft")
    } else if cfg!(windows) {
        dirs::data_dir()?.join(".minecraft")
    } else {
        dirs::home_dir()?.join(".minecraft")
    };
    p.is_dir().then_some(p)
}

#[derive(Debug, Default, PartialEq)]
pub struct ImportSummary {
    pub worlds: usize,
    pub packs: usize,
    pub files: usize,
}

/// Kopiuje światy, paczki zasobów, shadery i ustawienia z innego folderu gry.
/// Niczego nie nadpisuje.
pub fn import_game_data(src: &Path, inst: &Instance) -> Result<ImportSummary> {
    let dst = inst.game_dir();
    let mut sum = ImportSummary::default();
    for (folder, is_world) in [("saves", true), ("resourcepacks", false), ("shaderpacks", false)] {
        let Ok(rd) = fs::read_dir(src.join(folder)) else { continue };
        fs::create_dir_all(dst.join(folder))?;
        for e in rd.flatten() {
            let target = dst.join(folder).join(e.file_name());
            if target.exists() {
                continue;
            }
            if e.path().is_dir() {
                copy_dir(&e.path(), &target)?;
            } else {
                fs::copy(e.path(), &target)?;
            }
            if is_world {
                sum.worlds += 1;
            } else {
                sum.packs += 1;
            }
        }
    }
    for f in ["options.txt", "servers.dat"] {
        let (s, d) = (src.join(f), dst.join(f));
        if s.is_file() && !d.exists() {
            fs::create_dir_all(&dst)?;
            fs::copy(s, d)?;
            sum.files += 1;
        }
    }
    Ok(sum)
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
    // Ostatnio grane na górze, potem alfabetycznie.
    out.sort_by(|a, b| {
        b.last_played.cmp(&a.last_played).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn unique_dir(paths: &Paths, name: &str) -> PathBuf {
    let base = sanitize(name);
    let mut dir = paths.instances().join(&base);
    let mut n = 2;
    while dir.exists() {
        dir = paths.instances().join(format!("{base} ({n})"));
        n += 1;
    }
    dir
}

pub struct NewInstance<'a> {
    pub name: &'a str,
    pub version: &'a str,
    pub loader: LoaderKind,
    pub loader_version: &'a str,
    pub max_ram_mb: u32,
}

pub fn create(paths: &Paths, n: NewInstance) -> Result<Instance> {
    if n.version.is_empty() {
        bail!("Nie wybrano wersji gry");
    }
    let inst = Instance {
        name: n.name.trim().to_string(),
        version: n.version.to_string(),
        loader: n.loader,
        loader_version: n.loader_version.to_string(),
        max_ram_mb: n.max_ram_mb,
        java_path: String::new(),
        jvm_args: String::new(),
        width: 0,
        height: 0,
        fullscreen: false,
        join_server: String::new(),
        play_time_secs: 0,
        last_played: 0,
        dir: unique_dir(paths, n.name),
    };
    inst.save()?;
    Ok(inst)
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Nazwa folderu bezpieczna dla Windowsa.
pub fn sanitize(name: &str) -> String {
    let s: String =
        name.trim().chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim_end_matches(['.', ' ']).to_string();
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let upper = s.to_uppercase();
    if s.is_empty() {
        "profil".to_string()
    } else if RESERVED.contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.chars().last().is_some_and(|c| c.is_ascii_digit()))
    {
        format!("{s}_")
    } else {
        s
    }
}

pub fn format_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    if h > 0 {
        format!("{h} godz. {m} min")
    } else if m > 0 {
        format!("{m} min")
    } else if secs > 0 {
        "< 1 min".to_string()
    } else {
        "jeszcze nie grano".to_string()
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
        assert_eq!(sanitize("con"), "con_");
        assert_eq!(sanitize("COM1"), "COM1_");
        assert_eq!(sanitize("Combat"), "Combat");
    }

    #[test]
    fn import_data() {
        let tmp = std::env::temp_dir().join(format!("mcl-import-{}", std::process::id()));
        let src = tmp.join("dotminecraft");
        fs::create_dir_all(src.join("saves/Moj Swiat/region")).unwrap();
        fs::write(src.join("saves/Moj Swiat/level.dat"), b"lvl").unwrap();
        fs::write(src.join("saves/Moj Swiat/region/r.0.0.mca"), b"mca").unwrap();
        fs::create_dir_all(src.join("resourcepacks")).unwrap();
        fs::write(src.join("resourcepacks/Faithful.zip"), b"zip").unwrap();
        fs::write(src.join("options.txt"), b"fov:90").unwrap();
        let paths = Paths::at(tmp.join("data")).unwrap();
        let inst = create(
            &paths,
            NewInstance {
                name: "I",
                version: "1.21.4",
                loader: LoaderKind::Vanilla,
                loader_version: "",
                max_ram_mb: 1024,
            },
        )
        .unwrap();
        fs::write(inst.game_dir().join("options.txt"), b"fov:70").unwrap();
        let s = import_game_data(&src, &inst).unwrap();
        assert_eq!(s, ImportSummary { worlds: 1, packs: 1, files: 0 });
        assert!(inst.game_dir().join("saves/Moj Swiat/region/r.0.0.mca").exists());
        assert_eq!(fs::read_to_string(inst.game_dir().join("options.txt")).unwrap(), "fov:70", "nie nadpisuje");
        // Drugi import nic nie kopiuje
        assert_eq!(import_game_data(&src, &inst).unwrap(), ImportSummary::default());
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(0), "jeszcze nie grano");
        assert_eq!(format_duration(30), "< 1 min");
        assert_eq!(format_duration(125), "2 min");
        assert_eq!(format_duration(3 * 3600 + 61), "3 godz. 1 min");
    }

    #[test]
    fn create_load_duplicate_delete() {
        let tmp = std::env::temp_dir().join(format!("mcl-inst-{}", std::process::id()));
        let paths = Paths::at(tmp.clone()).unwrap();
        let mk = |name| NewInstance {
            name,
            version: "1.21.4",
            loader: LoaderKind::Fabric,
            loader_version: "0.16.9",
            max_ram_mb: 2048,
        };
        let a = create(&paths, mk("Test")).unwrap();
        let b = create(&paths, mk("Test")).unwrap();
        assert_ne!(a.dir, b.dir);
        assert_eq!(a.version_id(), "fabric-loader-0.16.9-1.21.4");
        fs::create_dir_all(a.mods_dir()).unwrap();
        fs::write(a.mods_dir().join("x.jar"), b"jar").unwrap();
        let c = a.duplicate(&paths).unwrap();
        assert!(c.mods_dir().join("x.jar").exists());
        assert_eq!(c.name, "Test (kopia)");
        assert_eq!(load_all(&paths).len(), 3);
        a.delete().unwrap();
        assert_eq!(load_all(&paths).len(), 2);
        fs::remove_dir_all(tmp).unwrap();
    }
}

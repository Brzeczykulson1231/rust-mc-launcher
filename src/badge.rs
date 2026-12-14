//! Mod Burg Badge: burger obok nicku graczy Burg Client (nad głową i w Tab).
//!
//! Mod jest budowany w CI (Gradle, katalog `badge-mod/`) i wbudowany w launcher.
//! Przed startem gry launcher kopiuje go do profili Fabric w obsługiwanej wersji
//! i dokłada Fabric API, którego mod potrzebuje.

use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::loaders::LoaderKind;
use crate::modrinth;
use crate::mods::{self, ContentKind};
use crate::net::Net;

/// Nazwa pliku moda w folderze `mods`.
pub const FILE_NAME: &str = "burg-badge.jar";

// `JARS`: (wersja Minecrafta, plik moda) – wygenerowane przez build.rs.
include!(concat!(env!("OUT_DIR"), "/badge_jars.rs"));

/// Wersje Minecrafta, dla których launcher ma wbudowany mod.
pub fn game_versions() -> Vec<&'static str> {
    JARS.iter().map(|(v, _)| *v).collect()
}

/// Mod dla danej wersji gry (jeśli jest wbudowany).
pub fn jar_for(game_version: &str) -> Option<&'static [u8]> {
    JARS.iter().find(|(v, _)| *v == game_version).map(|(_, b)| *b)
}

/// Czy mod pasuje do profilu.
pub fn supported(loader: LoaderKind, game_version: &str) -> bool {
    loader == LoaderKind::Fabric && jar_for(game_version).is_some()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Sync {
    /// Mod jest na miejscu (świeżo skopiowany albo aktualny).
    Installed {
        updated: bool,
    },
    /// Usunięto mod (wyłączony albo profil go nie obsługuje).
    Removed,
    Nothing,
}

/// Kopiuje albo usuwa plik moda. Rusza tylko własny plik `burg-badge.jar`.
pub fn sync_file(game_dir: &Path, jar: Option<&[u8]>, want: bool) -> Result<Sync> {
    let dir = game_dir.join(ContentKind::Mod.folder());
    let path = dir.join(FILE_NAME);
    let disabled = dir.join(format!("{FILE_NAME}.disabled"));
    match (want, jar) {
        (true, Some(bytes)) => {
            if disabled.exists() {
                // Gracz sam wyłączył mod w zakładce Mody – szanujemy to.
                return Ok(Sync::Nothing);
            }
            if fs::read(&path).ok().as_deref() == Some(bytes) {
                return Ok(Sync::Installed { updated: false });
            }
            fs::create_dir_all(&dir)?;
            let tmp = dir.join(format!("{FILE_NAME}.part"));
            fs::write(&tmp, bytes)?;
            fs::rename(&tmp, &path)?;
            Ok(Sync::Installed { updated: true })
        }
        _ if path.exists() => {
            fs::remove_file(&path)?;
            Ok(Sync::Removed)
        }
        _ => Ok(Sync::Nothing),
    }
}

/// Czy w profilu jest Fabric API (włączone).
pub fn has_fabric_api(game_dir: &Path) -> bool {
    mods::list(game_dir, ContentKind::Mod).iter().any(|f| f.enabled && f.mod_id.as_deref() == Some("fabric-api"))
}

/// Argument JVM z adresem serwera Burg (dla moda), jeśli mod będzie w grze.
pub fn jvm_arg(loader: LoaderKind, game_version: &str, enabled: bool, api: &str) -> Option<String> {
    let api = api.trim();
    (enabled && supported(loader, game_version) && !api.is_empty() && !api.contains(char::is_whitespace))
        .then(|| format!("-Dburgbadge.api={api}"))
}

/// Przygotowanie profilu przed startem gry. Zwraca opis zmian do dziennika.
pub fn prepare(
    net: &Net,
    game_dir: &Path,
    loader: LoaderKind,
    game_version: &str,
    enabled: bool,
) -> Result<Vec<String>> {
    let want = enabled && supported(loader, game_version);
    let jar = jar_for(game_version);
    let mut notes = vec![];
    match sync_file(game_dir, jar, want)? {
        Sync::Installed { updated: true } => notes.push("Dodano mod Burg Badge (burger przy nicku)".to_string()),
        Sync::Removed => notes.push("Usunięto mod Burg Badge".to_string()),
        _ => {}
    }
    if want && jar.is_some() && game_dir.join("mods").join(FILE_NAME).exists() && !has_fabric_api(game_dir) {
        let r = modrinth::install_project(net, game_dir, ContentKind::Mod, "fabric-api", game_version, &["fabric"])?;
        notes.push(format!("Dodano Fabric API dla Burg Badge: {}", r.installed.join(", ")));
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_profiles() {
        // Bez zbudowanych modów lista jest pusta – wtedy nic nie jest obsługiwane.
        for v in game_versions() {
            assert!(supported(LoaderKind::Fabric, v));
            assert!(!supported(LoaderKind::Vanilla, v));
            assert!(!supported(LoaderKind::Forge, v));
        }
        assert!(!supported(LoaderKind::Fabric, "1.8.9"));
    }

    #[test]
    fn jvm_arg_only_for_supported_profiles() {
        assert_eq!(jvm_arg(LoaderKind::Vanilla, "1.21.4", true, "https://x.dev"), None);
        assert_eq!(jvm_arg(LoaderKind::Fabric, "1.8.9", true, "https://x.dev"), None);
        for v in game_versions() {
            assert_eq!(
                jvm_arg(LoaderKind::Fabric, v, true, "https://x.dev"),
                Some("-Dburgbadge.api=https://x.dev".into())
            );
            assert_eq!(jvm_arg(LoaderKind::Fabric, v, false, "https://x.dev"), None);
            assert_eq!(jvm_arg(LoaderKind::Fabric, v, true, ""), None);
            assert_eq!(jvm_arg(LoaderKind::Fabric, v, true, "https://a b"), None);
        }
    }

    #[test]
    fn sync_copies_updates_and_removes() {
        let game = std::env::temp_dir().join(format!("mcl-badge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&game);
        let path = game.join("mods").join(FILE_NAME);
        // Bez wbudowanego moda nic się nie dzieje.
        assert_eq!(sync_file(&game, None, true).unwrap(), Sync::Nothing);
        assert_eq!(sync_file(&game, Some(b"v1"), true).unwrap(), Sync::Installed { updated: true });
        assert_eq!(fs::read(&path).unwrap(), b"v1");
        assert_eq!(sync_file(&game, Some(b"v1"), true).unwrap(), Sync::Installed { updated: false });
        assert_eq!(sync_file(&game, Some(b"v2"), true).unwrap(), Sync::Installed { updated: true });
        assert_eq!(fs::read(&path).unwrap(), b"v2");
        // Wyłączony w ustawieniach albo profil bez obsługi – plik znika.
        assert_eq!(sync_file(&game, Some(b"v2"), false).unwrap(), Sync::Removed);
        assert!(!path.exists());
        // Gracz wyłączył mod ręcznie (.disabled) – nie dokładamy go z powrotem.
        fs::write(game.join("mods").join(format!("{FILE_NAME}.disabled")), b"v2").unwrap();
        assert_eq!(sync_file(&game, Some(b"v2"), true).unwrap(), Sync::Nothing);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&game);
    }
}

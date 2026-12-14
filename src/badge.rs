//! Sprzątanie po usuniętym modzie Burg Badge: launcher kiedyś sam dokładał
//! `burg-badge.jar` do profili Fabric, więc przy starcie gry usuwamy ten plik.

use std::fs;
use std::path::Path;

use anyhow::Result;

/// Nazwa pliku, który dawniej dodawał launcher.
const FILE_NAME: &str = "burg-badge.jar";

/// Usuwa stary mod z folderu `mods` profilu. Zwraca `true`, jeśli coś usunięto.
pub fn remove_leftovers(game_dir: &Path) -> Result<bool> {
    let dir = game_dir.join("mods");
    let mut removed = false;
    for name in [FILE_NAME.to_string(), format!("{FILE_NAME}.disabled")] {
        let path = dir.join(name);
        if path.exists() {
            fs::remove_file(&path)?;
            removed = true;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_old_badge_mod() {
        let game = std::env::temp_dir().join(format!("mcl-badge-clean-{}", std::process::id()));
        let mods = game.join("mods");
        fs::create_dir_all(&mods).unwrap();
        assert!(!remove_leftovers(&game).unwrap());
        fs::write(mods.join(FILE_NAME), b"x").unwrap();
        fs::write(mods.join("sodium.jar"), b"x").unwrap();
        assert!(remove_leftovers(&game).unwrap());
        assert!(!mods.join(FILE_NAME).exists());
        assert!(mods.join("sodium.jar").exists());
        fs::write(mods.join(format!("{FILE_NAME}.disabled")), b"x").unwrap();
        assert!(remove_leftovers(&game).unwrap());
        let _ = fs::remove_dir_all(&game);
    }
}

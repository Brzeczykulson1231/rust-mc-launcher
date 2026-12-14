//! Ustawienia globalne launchera.

use std::fs;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::paths::Paths;

/// Client ID wbudowany przy kompilacji (np. w GitHub Actions z sekretu).
pub const BUILTIN_CLIENT_ID: Option<&str> = option_env!("MCL_MSA_CLIENT_ID");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Client ID aplikacji Azure do logowania Microsoft.
    pub msa_client_id: String,
    pub default_ram_mb: u32,
    /// Zamknij launcher po uruchomieniu gry.
    pub close_on_launch: bool,
    /// Pokaż konsolę logów po uruchomieniu gry.
    pub open_console_on_launch: bool,
    pub dark_theme: bool,
    pub ui_scale: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            msa_client_id: String::new(),
            default_ram_mb: 4096,
            close_on_launch: false,
            open_console_on_launch: true,
            dark_theme: true,
            ui_scale: 1.0,
        }
    }
}

impl Settings {
    pub fn load(paths: &Paths) -> Self {
        fs::read_to_string(paths.settings_file())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        fs::write(paths.settings_file(), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    /// Client ID z ustawień, a gdy puste – wbudowany.
    pub fn client_id(&self) -> String {
        let own = self.msa_client_id.trim();
        if !own.is_empty() {
            own.to_string()
        } else {
            BUILTIN_CLIENT_ID.unwrap_or("").trim().to_string()
        }
    }
}

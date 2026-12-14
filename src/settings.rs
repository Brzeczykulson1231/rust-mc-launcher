//! Ustawienia globalne launchera.

use std::fs;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::paths::Paths;

/// Client ID wbudowany przy kompilacji (np. w GitHub Actions z sekretu).
pub const BUILTIN_CLIENT_ID: Option<&str> = match option_env!("MCL_MSA_CLIENT_ID") {
    // Pusty sekret w CI też oznacza „użyj domyślnego”.
    Some(id) if !id.is_empty() => Some(id),
    _ => Some(DEFAULT_CLIENT_ID),
};
/// Client ID aplikacji „Burg Client” zarejestrowanej w Azure (klient publiczny,
/// to nie jest sekret – tak samo robią inne launchery open source).
pub const DEFAULT_CLIENT_ID: &str = "44b2c1ae-c47b-444e-bb22-317a9cebed9d";
/// Adres serwera Burg (burgery przy nickach innych graczy), wbudowany przy kompilacji
/// z `MCL_BADGE_API` – ustawia go automat wdrożenia serwera w GitHub Actions.
pub const BUILTIN_BADGE_API: &str = match option_env!("MCL_BADGE_API") {
    Some(u) if !u.is_empty() => u,
    _ => DEFAULT_BADGE_API,
};
/// Serwer Burg na Cloudflare Workers (konto właściciela projektu).
pub const DEFAULT_BADGE_API: &str = "https://burg-badge.burgclient.workers.dev";
/// Application ID aplikacji Discord wbudowane przy kompilacji.
pub const BUILTIN_DISCORD_APP_ID: Option<&str> = match option_env!("MCL_DISCORD_APP_ID") {
    Some(id) if !id.is_empty() => Some(id),
    _ => Some(DEFAULT_DISCORD_APP_ID),
};
/// Application ID aplikacji „Burg Client” na Discordzie (publiczny identyfikator).
pub const DEFAULT_DISCORD_APP_ID: &str = "1582054703175311463";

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
    /// Pokazuj status „Gra w Burg Client” na Discordzie.
    pub discord_rpc: bool,
    /// Mod Burg Badge (burger przy nicku) w profilach Fabric 1.21.4.
    pub burg_badge: bool,
    /// Własny adres serwera Burg (pusty = wbudowany).
    pub badge_api: String,
    /// Application ID z Discord Developer Portal (puste = wbudowane).
    pub discord_app_id: String,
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
            discord_rpc: true,
            burg_badge: true,
            badge_api: String::new(),
            discord_app_id: String::new(),
        }
    }
}

impl Settings {
    pub fn load(paths: &Paths) -> Self {
        fs::read_to_string(paths.settings_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        fs::write(paths.settings_file(), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    /// Application ID Discorda z ustawień, a gdy puste – wbudowane.
    pub fn discord_app_id(&self) -> String {
        let own = self.discord_app_id.trim();
        if !own.is_empty() {
            own.to_string()
        } else {
            BUILTIN_DISCORD_APP_ID.unwrap_or("").trim().to_string()
        }
    }

    /// Client ID z ustawień, a gdy puste – wbudowany.
    /// Adres serwera Burg albo pusty, jeśli go nie ma.
    pub fn badge_api(&self) -> String {
        let own = self.badge_api.trim();
        let url = if own.is_empty() { BUILTIN_BADGE_API.trim() } else { own };
        if url.starts_with("https://") || url.starts_with("http://") {
            url.trim_end_matches('/').to_string()
        } else {
            String::new()
        }
    }

    pub fn client_id(&self) -> String {
        let own = self.msa_client_id.trim();
        if !own.is_empty() {
            own.to_string()
        } else {
            BUILTIN_CLIENT_ID.unwrap_or("").trim().to_string()
        }
    }
}

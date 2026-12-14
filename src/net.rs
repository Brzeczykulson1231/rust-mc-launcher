//! Klient HTTP i adresy serwerów.
//!
//! Wszystkie adresy są w jednym miejscu, żeby testy mogły podstawić lokalny
//! serwer (zmienna środowiskowa `MCL_MOCK_BASE`).

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use reqwest::blocking::Client;

pub const USER_AGENT: &str = concat!(
    "Brzeczykulson1231/rust-mc-launcher/",
    env!("CARGO_PKG_VERSION"),
    " (github.com/Brzeczykulson1231/rust-mc-launcher)"
);

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub version_manifest: String,
    pub resources: String,
    pub java_runtimes: String,
    pub fabric_meta: String,
    pub quilt_meta: String,
    pub forge_maven: String,
    pub forge_promotions: String,
    pub neoforge_maven: String,
    pub modrinth: String,
    pub msa: String,
    pub xbl_auth: String,
    pub xsts_auth: String,
    pub mc_services: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            version_manifest: "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json".into(),
            resources: "https://resources.download.minecraft.net".into(),
            java_runtimes: "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json".into(),
            fabric_meta: "https://meta.fabricmc.net/v2".into(),
            quilt_meta: "https://meta.quiltmc.org/v3".into(),
            forge_maven: "https://maven.minecraftforge.net".into(),
            forge_promotions: "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json".into(),
            neoforge_maven: "https://maven.neoforged.net".into(),
            modrinth: "https://api.modrinth.com/v2".into(),
            msa: "https://login.microsoftonline.com/consumers/oauth2/v2.0".into(),
            xbl_auth: "https://user.auth.xboxlive.com/user/authenticate".into(),
            xsts_auth: "https://xsts.auth.xboxlive.com/xsts/authorize".into(),
            mc_services: "https://api.minecraftservices.com".into(),
        }
    }
}

impl Endpoints {
    /// Wszystkie usługi pod jednym adresem (lokalny serwer testowy).
    pub fn mock(base: &str) -> Self {
        let b = base.trim_end_matches('/');
        Self {
            version_manifest: format!("{b}/mojang/version_manifest_v2.json"),
            resources: format!("{b}/resources"),
            java_runtimes: format!("{b}/java/all.json"),
            fabric_meta: format!("{b}/fabric/v2"),
            quilt_meta: format!("{b}/quilt/v3"),
            forge_maven: format!("{b}/forge"),
            forge_promotions: format!("{b}/forge/promotions_slim.json"),
            neoforge_maven: format!("{b}/neoforge"),
            modrinth: format!("{b}/modrinth/v2"),
            msa: format!("{b}/msa"),
            xbl_auth: format!("{b}/xbl/user/authenticate"),
            xsts_auth: format!("{b}/xsts/xsts/authorize"),
            mc_services: format!("{b}/mcs"),
        }
    }

    pub fn from_env() -> Self {
        match std::env::var("MCL_MOCK_BASE") {
            Ok(b) if !b.is_empty() => Self::mock(&b),
            _ => Self::default(),
        }
    }
}

/// Klient HTTP + adresy – tanie do klonowania, przekazywane do wątków.
#[derive(Clone)]
pub struct Net {
    pub client: Client,
    pub ep: Arc<Endpoints>,
}

impl Net {
    pub fn new(ep: Endpoints) -> Result<Self> {
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(300))
            .build()?;
        Ok(Self { client, ep: Arc::new(ep) })
    }

    pub fn from_env() -> Result<Self> {
        Self::new(Endpoints::from_env())
    }
}

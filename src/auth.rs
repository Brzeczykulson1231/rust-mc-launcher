//! Konta: logowanie Microsoft (kod urządzenia) oraz konta offline.
//!
//! Łańcuch logowania:
//! Microsoft (OAuth, kod urządzenia) → Xbox Live → XSTS → Minecraft → profil.

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::net::Net;
use crate::paths::Paths;

const SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Microsoft,
    Offline,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Account {
    pub kind: AccountKind,
    pub username: String,
    /// UUID bez myślników (tak jak zwraca Mojang).
    pub uuid: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    /// Kiedy wygasa token Minecrafta (sekundy od 1970).
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub skin_url: Option<String>,
    #[serde(default)]
    pub xuid: String,
}

impl Account {
    pub fn offline(name: &str) -> Self {
        Self {
            kind: AccountKind::Offline,
            username: name.to_string(),
            uuid: offline_uuid(name),
            access_token: "0".into(),
            refresh_token: String::new(),
            expires_at: u64::MAX,
            skin_url: None,
            xuid: "0".into(),
        }
    }

    pub fn user_type(&self) -> &'static str {
        match self.kind {
            AccountKind::Microsoft => "msa",
            AccountKind::Offline => "legacy",
        }
    }

    pub fn needs_refresh(&self) -> bool {
        self.kind == AccountKind::Microsoft && now() + 300 >= self.expires_at
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Tak samo jak Minecraft: `UUID.nameUUIDFromBytes("OfflinePlayer:" + nick)`.
pub fn offline_uuid(name: &str) -> String {
    let mut h: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    h[6] = (h[6] & 0x0f) | 0x30; // wersja 3
    h[8] = (h[8] & 0x3f) | 0x80; // wariant IETF
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// Nick Minecrafta: 3–16 znaków, litery, cyfry i podkreślnik.
pub fn valid_username(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn dashed_uuid(u: &str) -> String {
    if u.len() == 32 {
        format!("{}-{}-{}-{}-{}", &u[0..8], &u[8..12], &u[12..16], &u[16..20], &u[20..])
    } else {
        u.to_string()
    }
}

// ---------------------------------------------------------------- zapis kont

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct AccountStore {
    pub accounts: Vec<Account>,
    /// UUID wybranego konta.
    #[serde(default)]
    pub selected: Option<String>,
}

impl AccountStore {
    pub fn load(paths: &Paths) -> Self {
        fs::read_to_string(paths.accounts_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        let tmp = paths.accounts_file().with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, paths.accounts_file())?;
        Ok(())
    }

    pub fn selected(&self) -> Option<&Account> {
        let sel = self.selected.as_ref()?;
        self.accounts.iter().find(|a| &a.uuid == sel)
    }

    /// Dodaje albo podmienia konto (po UUID i rodzaju) i je wybiera.
    pub fn upsert(&mut self, acc: Account) {
        self.selected = Some(acc.uuid.clone());
        match self.accounts.iter_mut().find(|a| a.uuid == acc.uuid && a.kind == acc.kind) {
            Some(a) => *a = acc,
            None => self.accounts.push(acc),
        }
    }

    pub fn remove(&mut self, uuid: &str) {
        self.accounts.retain(|a| a.uuid != uuid);
        if self.selected.as_deref() == Some(uuid) {
            self.selected = self.accounts.first().map(|a| a.uuid.clone());
        }
    }

    /// Konta offline są dostępne dopiero po dodaniu konta Microsoft
    /// (tak jak w Prism Launcher) – launcher nie służy do grania bez licencji.
    pub fn offline_allowed(&self) -> bool {
        self.accounts.iter().any(|a| a.kind == AccountKind::Microsoft)
    }
}

// ---------------------------------------------------------------- Microsoft

#[derive(Deserialize, Clone, Debug)]
pub struct DeviceCode {
    pub user_code: String,
    pub device_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    #[serde(default = "default_interval")]
    pub interval: u64,
    #[serde(default)]
    pub message: String,
}

fn default_interval() -> u64 {
    5
}

#[derive(Deserialize, Clone, Debug)]
pub struct MsaTokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
}

#[derive(Deserialize, Debug)]
struct OAuthError {
    error: String,
    #[serde(default)]
    error_description: String,
}

pub fn start_device_code(net: &Net, client_id: &str) -> Result<DeviceCode> {
    if client_id.trim().is_empty() {
        bail!("Brak Client ID aplikacji Azure – wpisz go w Ustawieniach (instrukcja w README)");
    }
    let resp = net
        .client
        .post(format!("{}/devicecode", net.ep.msa))
        .form(&[("client_id", client_id.trim()), ("scope", SCOPE)])
        .send()?;
    let status = resp.status();
    let text = resp.text()?;
    if !status.is_success() {
        if let Ok(e) = serde_json::from_str::<OAuthError>(&text) {
            bail!("Microsoft odrzucił żądanie – {}", describe_oauth_error(&e.error, &e.error_description));
        }
        bail!("Microsoft zwrócił błąd {status}");
    }
    Ok(serde_json::from_str(&text)?)
}

/// Czeka, aż użytkownik wpisze kod w przeglądarce.
pub fn poll_device_code(net: &Net, client_id: &str, dc: &DeviceCode, cancel: &AtomicBool) -> Result<MsaTokens> {
    let deadline = now() + dc.expires_in;
    let mut interval = dc.interval.max(1);
    loop {
        for _ in 0..interval * 10 {
            if cancel.load(Ordering::Relaxed) {
                bail!("Anulowano logowanie");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if now() > deadline {
            bail!("Kod wygasł – spróbuj jeszcze raz");
        }
        let resp = net
            .client
            .post(format!("{}/token", net.ep.msa))
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", client_id.trim()),
                ("device_code", dc.device_code.as_str()),
            ])
            .send()?;
        let ok = resp.status().is_success();
        let text = resp.text()?;
        if ok {
            return Ok(serde_json::from_str(&text)?);
        }
        let err: OAuthError = serde_json::from_str(&text).context("Nieznana odpowiedź Microsoftu")?;
        match err.error.as_str() {
            "authorization_pending" => continue,
            "slow_down" => interval += 5,
            "authorization_declined" => bail!("Logowanie odrzucone w przeglądarce"),
            "expired_token" => bail!("Kod wygasł – spróbuj jeszcze raz"),
            other => bail!("{}", describe_oauth_error(other, &err.error_description)),
        }
    }
}

/// Czytelny opis błędu OAuth, z podpowiedzią dla typowych pomyłek w Azure.
pub fn describe_oauth_error(code: &str, description: &str) -> String {
    let hint = if description.contains("AADSTS7000218") {
        "\nW Azure: Uwierzytelnianie → „Zezwalaj na przepływy klienta publicznego” → Tak → Zapisz."
    } else if description.contains("AADSTS700016") || code == "unauthorized_client" {
        "\nSprawdź Client ID i czy aplikacja w Azure obsługuje osobiste konta Microsoft."
    } else {
        ""
    };
    format!("Błąd logowania ({code}): {}{hint}", first_line(description))
}

pub fn refresh_msa(net: &Net, client_id: &str, refresh_token: &str) -> Result<MsaTokens> {
    let resp = net
        .client
        .post(format!("{}/token", net.ep.msa))
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id.trim()),
            ("refresh_token", refresh_token),
            ("scope", SCOPE),
        ])
        .send()?;
    let ok = resp.status().is_success();
    let text = resp.text()?;
    if !ok {
        let desc = serde_json::from_str::<OAuthError>(&text)
            .map(|e| format!("{}: {}", e.error, first_line(&e.error_description)))
            .unwrap_or(text);
        bail!("Sesja Microsoft wygasła – zaloguj się ponownie ({desc})");
    }
    Ok(serde_json::from_str(&text)?)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct XboxResponse {
    token: String,
    display_claims: DisplayClaims,
}

#[derive(Deserialize)]
struct DisplayClaims {
    xui: Vec<Xui>,
}

#[derive(Deserialize)]
struct Xui {
    uhs: String,
    #[serde(default)]
    xid: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct XstsError {
    #[serde(default)]
    x_err: u64,
}

#[derive(Deserialize)]
struct McLogin {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct McProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub skins: Vec<McSkin>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct McSkin {
    pub url: String,
    #[serde(default)]
    pub state: String,
}

fn xsts_message(code: u64) -> String {
    match code {
        2148916227 => "To konto Xbox jest zablokowane.".into(),
        2148916233 => {
            "To konto Microsoft nie ma profilu Xbox. Zaloguj się raz na minecraft.net lub xbox.com i spróbuj ponownie."
                .into()
        }
        2148916235 => "Xbox Live jest niedostępny w Twoim kraju.".into(),
        2148916236 | 2148916237 => "Konto wymaga weryfikacji wieku na xbox.com.".into(),
        2148916238 => {
            "To konto dziecka – dorosły musi dodać je do rodziny Microsoft (account.microsoft.com/family).".into()
        }
        c => format!("Xbox odrzucił logowanie (kod {c})."),
    }
}

/// Microsoft → Xbox → XSTS → token Minecrafta.
pub fn minecraft_login(net: &Net, msa_access: &str) -> Result<(String, u64, String)> {
    let c = &net.client;
    let xbl: XboxResponse = c
        .post(&net.ep.xbl_auth)
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={msa_access}")
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()?
        .error_for_status()
        .context("Logowanie do Xbox Live nie powiodło się")?
        .json()?;

    let resp = c
        .post(&net.ep.xsts_auth)
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl.token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()?;
    if resp.status().as_u16() == 401 {
        let code = resp.json::<XstsError>().map(|e| e.x_err).unwrap_or(0);
        bail!(xsts_message(code));
    }
    let xsts: XboxResponse = resp.error_for_status().context("Błąd XSTS")?.json()?;
    let claim = xsts.display_claims.xui.first().ok_or_else(|| anyhow!("Brak danych użytkownika Xbox"))?;
    let xuid = claim.xid.clone().unwrap_or_default();

    let resp = c
        .post(format!("{}/authentication/login_with_xbox", net.ep.mc_services))
        .json(&json!({ "identityToken": format!("XBL3.0 x={};{}", claim.uhs, xsts.token) }))
        .send()?;
    let status = resp.status();
    if status.as_u16() == 403 {
        bail!(
            "Mojang nie pozwala jeszcze tej aplikacji (Client ID) logować się do Minecrafta. \
             Nowe aplikacje Azure trzeba zgłosić do akceptacji: https://aka.ms/mce-reviewappid"
        );
    }
    if !status.is_success() {
        bail!("Serwer Minecrafta odrzucił logowanie ({status})");
    }
    let mc: McLogin = resp.json()?;
    Ok((mc.access_token, mc.expires_in, xuid))
}

pub fn fetch_profile(net: &Net, mc_token: &str) -> Result<McProfile> {
    let resp = net.client.get(format!("{}/minecraft/profile", net.ep.mc_services)).bearer_auth(mc_token).send()?;
    if resp.status().as_u16() == 404 {
        bail!("To konto nie ma kupionego Minecraft: Java Edition (albo nie ustawiono jeszcze nicku na minecraft.net).");
    }
    Ok(resp.error_for_status().context("Nie udało się pobrać profilu")?.json()?)
}

/// Sprawdza, czy PNG ma wymiary skina (64×64 albo stare 64×32).
pub fn validate_skin(png: &[u8]) -> Result<()> {
    let img =
        image::load_from_memory_with_format(png, image::ImageFormat::Png).context("To nie jest poprawny plik PNG")?;
    match (img.width(), img.height()) {
        (64, 64) | (64, 32) => Ok(()),
        (w, h) => bail!("Skin musi mieć 64×64 piksele (ten ma {w}×{h})"),
    }
}

/// Wysyła nowy skin na konto. Zwraca adres nowej tekstury.
pub fn upload_skin(net: &Net, acc: &Account, png: Vec<u8>, slim: bool) -> Result<Option<String>> {
    if acc.kind != AccountKind::Microsoft {
        bail!("Skina można zmienić tylko na koncie Microsoft");
    }
    validate_skin(&png)?;
    let part = reqwest::blocking::multipart::Part::bytes(png).file_name("skin.png").mime_str("image/png")?;
    let form = reqwest::blocking::multipart::Form::new()
        .text("variant", if slim { "slim" } else { "classic" })
        .part("file", part);
    let resp = net
        .client
        .post(format!("{}/minecraft/profile/skins", net.ep.mc_services))
        .bearer_auth(&acc.access_token)
        .multipart(form)
        .send()?;
    match resp.status().as_u16() {
        401 => bail!("Sesja wygasła – uruchom grę albo zaloguj się ponownie"),
        429 => bail!("Za dużo zmian skina – spróbuj za kilka minut"),
        s if s >= 400 => bail!("Serwer odrzucił skina (kod {s})"),
        _ => {}
    }
    let profile: McProfile = resp.json()?;
    Ok(profile
        .skins
        .iter()
        .find(|s| s.state.eq_ignore_ascii_case("active"))
        .map(|s| s.url.replace("http://textures.minecraft.net", "https://textures.minecraft.net")))
}

/// Z tokenów Microsoftu robi pełne konto Minecrafta.
pub fn finish_login(net: &Net, msa: MsaTokens) -> Result<Account> {
    let (token, expires_in, xuid) = minecraft_login(net, &msa.access_token)?;
    let profile = fetch_profile(net, &token)?;
    let skin = profile
        .skins
        .iter()
        .find(|s| s.state.eq_ignore_ascii_case("active"))
        .or(profile.skins.first())
        .map(|s| s.url.replace("http://textures.minecraft.net", "https://textures.minecraft.net"));
    Ok(Account {
        kind: AccountKind::Microsoft,
        username: profile.name,
        uuid: profile.id,
        access_token: token,
        refresh_token: msa.refresh_token,
        expires_at: now() + expires_in,
        skin_url: skin,
        xuid,
    })
}

/// Odświeża token, jeśli wygasa w ciągu 5 minut.
pub fn ensure_fresh(net: &Net, client_id: &str, acc: &Account) -> Result<Account> {
    if !acc.needs_refresh() {
        return Ok(acc.clone());
    }
    if acc.refresh_token.is_empty() {
        bail!("Sesja konta {} wygasła – zaloguj się ponownie", acc.username);
    }
    let msa = refresh_msa(net, client_id, &acc.refresh_token)?;
    let mut fresh = finish_login(net, msa)?;
    if fresh.refresh_token.is_empty() {
        fresh.refresh_token = acc.refresh_token.clone();
    }
    Ok(fresh)
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_uuid_matches_java() {
        // Wartości policzone w Javie: UUID.nameUUIDFromBytes("OfflinePlayer:<nick>")
        assert_eq!(offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
        assert_eq!(offline_uuid("Steve"), "5627dd98e6be3c21b8a8e92344183641");
    }

    #[test]
    fn usernames() {
        assert!(valid_username("Steve_123"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("ąćę"));
        assert!(!valid_username("a b c"));
        assert!(!valid_username("abcdefghijklmnopq"));
    }

    #[test]
    fn store_rules() {
        let mut s = AccountStore::default();
        assert!(!s.offline_allowed());
        s.upsert(Account::offline("Alex"));
        assert!(!s.offline_allowed());
        let mut ms = Account::offline("Real");
        ms.kind = AccountKind::Microsoft;
        ms.uuid = "abc".into();
        s.upsert(ms);
        assert!(s.offline_allowed());
        assert_eq!(s.selected().unwrap().username, "Real");
        s.remove("abc");
        assert_eq!(s.selected().unwrap().username, "Alex");
    }

    #[test]
    fn skin_validation() {
        let png = |w, h| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(w, h).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        assert!(validate_skin(&png(64, 64)).is_ok());
        assert!(validate_skin(&png(64, 32)).is_ok());
        assert!(validate_skin(&png(128, 128)).unwrap_err().to_string().contains("128"));
        assert!(validate_skin(b"nie png").is_err());
    }

    #[test]
    fn dashes() {
        assert_eq!(dashed_uuid("b50ad385829d3141a2167e7d7539ba7f"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
    }
}

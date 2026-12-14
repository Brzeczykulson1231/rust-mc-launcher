//! Status na Discordzie (Rich Presence): „Gra w Burg Client”.
//!
//! Działa w osobnym wątku: łączy się z Discordem (gdy jest uruchomiony),
//! a gdy Discord zostanie zamknięty lub włączony później – próbuje ponownie.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use discord_rich_presence::activity::{Activity, Assets, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

/// Klucz obrazka wgranego w Discord Developer Portal → Rich Presence → Art Assets.
pub const LARGE_IMAGE: &str = "burger";
const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presence {
    /// Górna linijka (np. „Gra w Minecraft 1.21.4”).
    pub details: String,
    /// Dolna linijka (np. „Fabric · profil Survival”).
    pub state: String,
    /// Początek aktywności (sekundy od 1970) – Discord pokaże licznik czasu.
    /// Wysyłany w milisekundach, jak wymaga Discord.
    pub start: Option<i64>,
}

enum Msg {
    Set(Option<Presence>),
    Config { app_id: String, enabled: bool },
}

/// Uchwyt do wątku Discorda – tani do klonowania.
#[derive(Clone)]
pub struct DiscordRpc {
    tx: Sender<Msg>,
    connected: Arc<AtomicBool>,
}

impl DiscordRpc {
    pub fn start(app_id: &str, enabled: bool) -> Self {
        let (tx, rx) = channel();
        let connected = Arc::new(AtomicBool::new(false));
        let flag = connected.clone();
        let mut app_id = app_id.trim().to_string();
        let mut enabled = enabled;
        std::thread::Builder::new()
            .name("discord-rpc".into())
            .spawn(move || {
                let mut desired: Option<Presence> = None;
                let mut sent: Option<Presence> = None;
                let mut client: Option<DiscordIpcClient> = None;
                let mut last_try: Option<Instant> = None;
                loop {
                    match rx.recv_timeout(Duration::from_secs(2)) {
                        Ok(Msg::Set(p)) => desired = p,
                        Ok(Msg::Config { app_id: id, enabled: en }) => {
                            let id = id.trim().to_string();
                            if id != app_id || en != enabled {
                                // Zmiana aplikacji – rozłącz i połącz od nowa.
                                if let Some(mut c) = client.take() {
                                    let _ = c.clear_activity();
                                    let _ = c.close();
                                }
                                sent = None;
                                last_try = None;
                            }
                            app_id = id;
                            enabled = en;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    let active = enabled && !app_id.is_empty() && desired.is_some();
                    if !active {
                        if let Some(mut c) = client.take() {
                            let _ = c.clear_activity();
                            let _ = c.close();
                        }
                        sent = None;
                        flag.store(false, Ordering::Relaxed);
                        continue;
                    }
                    if client.is_none() && last_try.is_none_or(|t| t.elapsed() >= RETRY) {
                        last_try = Some(Instant::now());
                        let mut c = DiscordIpcClient::new(&app_id);
                        if c.connect().is_ok() {
                            client = Some(c);
                            sent = None;
                        }
                    }
                    if let Some(c) = &mut client {
                        if sent != desired {
                            let p = desired.clone().unwrap();
                            if c.set_activity(activity(&p)).is_ok() {
                                sent = desired.clone();
                            } else {
                                // Discord zamknięty – spróbujemy później.
                                client = None;
                                sent = None;
                            }
                        }
                    }
                    flag.store(client.is_some(), Ordering::Relaxed);
                }
                if let Some(mut c) = client {
                    let _ = c.clear_activity();
                    let _ = c.close();
                }
            })
            .expect("wątek Discorda");
        Self { tx, connected }
    }

    pub fn set(&self, p: Option<Presence>) {
        let _ = self.tx.send(Msg::Set(p));
    }

    pub fn configure(&self, app_id: &str, enabled: bool) {
        let _ = self.tx.send(Msg::Config { app_id: app_id.to_string(), enabled });
    }

    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }
}

fn activity(p: &Presence) -> Activity<'_> {
    let mut a = Activity::new()
        .details(p.details.as_str())
        .state(p.state.as_str())
        .assets(Assets::new().large_image(LARGE_IMAGE).large_text(concat!("Burg Client ", env!("CARGO_PKG_VERSION"))));
    if let Some(start) = p.start {
        a = a.timestamps(Timestamps::new().start(start * 1000));
    }
    a
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;

    fn read_frame(s: &mut std::os::unix::net::UnixStream) -> (u32, serde_json::Value) {
        let mut h = [0u8; 8];
        s.read_exact(&mut h).unwrap();
        let op = u32::from_le_bytes(h[0..4].try_into().unwrap());
        let len = u32::from_le_bytes(h[4..8].try_into().unwrap());
        let mut d = vec![0u8; len as usize];
        s.read_exact(&mut d).unwrap();
        (op, serde_json::from_slice(&d).unwrap())
    }

    fn write_frame(s: &mut std::os::unix::net::UnixStream, op: u32, v: serde_json::Value) {
        let d = v.to_string();
        let mut out = op.to_le_bytes().to_vec();
        out.extend((d.len() as u32).to_le_bytes());
        out.extend(d.as_bytes());
        s.write_all(&out).unwrap();
    }

    #[test]
    fn talks_to_discord() {
        // Fałszywy Discord: gniazdo discord-ipc-0 w XDG_RUNTIME_DIR.
        let dir = std::env::temp_dir().join(format!("mcl-discord-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_RUNTIME_DIR", &dir);
        let listener = UnixListener::bind(dir.join("discord-ipc-0")).unwrap();

        let rpc = DiscordRpc::start("1234567890", true);
        rpc.set(Some(Presence {
            details: "Gra w Minecraft 1.21.4".into(),
            state: "Fabric".into(),
            start: Some(1_700_000_000),
        }));

        let (mut s, _) = listener.accept().unwrap();
        let (op, hello) = read_frame(&mut s);
        assert_eq!(op, 0);
        assert_eq!(hello["client_id"], "1234567890");
        write_frame(&mut s, 1, serde_json::json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1}}));

        let (op, msg) = read_frame(&mut s);
        assert_eq!(op, 1);
        assert_eq!(msg["cmd"], "SET_ACTIVITY");
        let act = &msg["args"]["activity"];
        assert_eq!(act["details"], "Gra w Minecraft 1.21.4");
        assert_eq!(act["state"], "Fabric");
        assert_eq!(act["assets"]["large_image"], "burger");
        assert_eq!(act["timestamps"]["start"], 1_700_000_000_000i64);

        // Ten sam status nie jest wysyłany ponownie; nowy – tak.
        rpc.set(Some(Presence {
            details: "Gra w Minecraft 1.21.4".into(),
            state: "Fabric".into(),
            start: Some(1_700_000_000),
        }));
        rpc.set(Some(Presence { details: "W launcherze".into(), state: "Wybiera profil".into(), start: None }));
        let (_, msg) = read_frame(&mut s);
        assert_eq!(msg["args"]["activity"]["details"], "W launcherze");
        assert!(msg["args"]["activity"].get("timestamps").is_none());

        // Wyłączenie – czyści status
        rpc.configure("1234567890", false);
        let (_, msg) = read_frame(&mut s);
        assert!(msg["args"]["activity"].is_null());
        let _ = std::fs::remove_dir_all(dir);
    }
}

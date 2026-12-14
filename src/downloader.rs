//! Równoległe pobieranie plików z weryfikacją SHA-1 i postępem dla GUI.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::blocking::Client;
use serde::de::DeserializeOwned;
use sha1::{Digest, Sha1};

const THREADS: usize = 8;
const RETRIES: usize = 3;

/// Stan zadania współdzielony między wątkiem roboczym a GUI.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
    status: Mutex<String>,
}

impl Progress {
    pub fn set_status(&self, s: impl Into<String>) {
        *self.status.lock().unwrap() = s.into();
    }
    pub fn status(&self) -> String {
        self.status.lock().unwrap().clone()
    }
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            0.0
        } else {
            self.done.load(Ordering::Relaxed) as f32 / total as f32
        }
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug)]
pub struct DlTask {
    pub url: String,
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}


pub fn get_text(client: &Client, url: &str) -> Result<String> {
    let resp = client.get(url).send()?.error_for_status()?;
    Ok(resp.text()?)
}

pub fn get_json<T: DeserializeOwned>(client: &Client, url: &str) -> Result<T> {
    let text = get_text(client, url)?;
    serde_json::from_str(&text).with_context(|| format!("Niepoprawny JSON z {url}"))
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha1::digest(bytes))
}

/// Plik trzeba pobrać, jeśli go nie ma albo ma zły rozmiar.
pub fn needs_download(t: &DlTask) -> bool {
    match fs::metadata(&t.dest) {
        Ok(m) => t.size.is_some_and(|s| m.len() != s),
        Err(_) => true,
    }
}

pub fn download_one(client: &Client, t: &DlTask) -> Result<()> {
    let mut last_err = anyhow!("nieznany błąd");
    for _ in 0..RETRIES {
        match try_download(client, t) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = e,
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(last_err)
}

/// Limit czasu zależny od rozmiaru: zawieszone połączenie nie blokuje
/// instalacji na długo (zakładamy minimum ~100 KB/s).
fn timeout_for(size: Option<u64>) -> Duration {
    match size {
        Some(s) => Duration::from_secs(30 + s / 100_000),
        None => Duration::from_secs(120),
    }
}

fn try_download(client: &Client, t: &DlTask) -> Result<()> {
    let bytes = client
        .get(&t.url)
        .timeout(timeout_for(t.size))
        .send()?
        .error_for_status()?
        .bytes()?;
    if let Some(expected) = &t.sha1 {
        let got = sha1_hex(&bytes);
        if !got.eq_ignore_ascii_case(expected) {
            bail!("zła suma SHA-1 (oczekiwano {expected}, jest {got})");
        }
    }
    if let Some(dir) = t.dest.parent() {
        fs::create_dir_all(dir)?;
    }
    // Zapis do pliku tymczasowego i podmiana – przerwane pobieranie nie zostawi śmieci.
    let tmp = t.dest.with_extension("part");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
    }
    fs::rename(&tmp, &t.dest)?;
    Ok(())
}

/// Pobiera wszystkie brakujące pliki na kilku wątkach.
pub fn run_parallel(client: &Client, tasks: Vec<DlTask>, progress: &Progress) -> Result<()> {
    // Usuwamy duplikaty (np. te same zasoby pod różnymi nazwami).
    let mut seen = std::collections::HashSet::new();
    let queue: Vec<DlTask> = tasks
        .into_iter()
        .filter(|t| seen.insert(t.dest.clone()))
        .filter(needs_download)
        .collect();

    progress.done.store(0, Ordering::Relaxed);
    progress.total.store(queue.len() as u64, Ordering::Relaxed);
    if queue.is_empty() {
        return Ok(());
    }

    let queue = Mutex::new(queue);
    let errors = Mutex::new(Vec::<String>::new());

    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| loop {
                if progress.cancelled() {
                    break;
                }
                let Some(task) = queue.lock().unwrap().pop() else { break };
                if let Err(e) = download_one(client, &task) {
                    errors.lock().unwrap().push(format!("{}: {e:#}", task.url));
                }
                progress.done.fetch_add(1, Ordering::Relaxed);
            });
        }
    });

    if progress.cancelled() {
        bail!("Anulowano");
    }
    let errors = errors.into_inner().unwrap();
    if !errors.is_empty() {
        let shown: Vec<_> = errors.iter().take(5).cloned().collect();
        bail!(
            "Nie udało się pobrać {} plików:\n{}",
            errors.len(),
            shown.join("\n")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeouts() {
        assert_eq!(timeout_for(Some(1000)), Duration::from_secs(30));
        assert_eq!(timeout_for(Some(30_000_000)), Duration::from_secs(330));
        assert_eq!(timeout_for(None), Duration::from_secs(120));
    }

    #[test]
    fn needs_download_by_size() {
        let dir = std::env::temp_dir().join(format!("mcl-dl-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.bin");
        let t = |size| DlTask { url: String::new(), dest: f.clone(), sha1: None, size };
        assert!(needs_download(&t(Some(3))));
        fs::write(&f, b"abc").unwrap();
        assert!(!needs_download(&t(Some(3))));
        assert!(needs_download(&t(Some(4))));
        assert!(!needs_download(&t(None)));
        fs::remove_dir_all(dir).unwrap();
    }
}

//! Uruchomiona gra: proces, logi na żywo, czas gry, wykrywanie crashy.

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{bail, Context, Result};

use crate::launch::LaunchSpec;

const MAX_LINES: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
    Launcher,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub level: Level,
    pub text: String,
}

pub type SharedLog = Arc<Mutex<VecDeque<LogLine>>>;

pub fn push_line(log: &SharedLog, level: Level, text: impl Into<String>) {
    let mut l = log.lock().unwrap();
    if l.len() >= MAX_LINES {
        l.pop_front();
    }
    l.push_back(LogLine { level, text: text.into() });
}

pub fn classify(line: &str, stderr: bool) -> Level {
    let upper = line.to_ascii_uppercase();
    if upper.contains("/ERROR]") || upper.contains("[ERROR]") || upper.contains("/FATAL]")
        || line.contains("Exception") || line.starts_with("\tat ") || line.starts_with("Caused by")
    {
        Level::Error
    } else if upper.contains("/WARN]") || upper.contains("[WARN]") {
        Level::Warn
    } else if stderr {
        Level::Warn
    } else {
        Level::Info
    }
}

pub struct RunningGame {
    pub instance_dir: PathBuf,
    pub instance_name: String,
    pub child: Child,
    pub log: SharedLog,
    pub started: Instant,
}

pub enum GameEvent {
    Running,
    Exited { status: ExitStatus, secs: u64, crash_report: Option<PathBuf> },
}

impl RunningGame {
    pub fn spawn(spec: &LaunchSpec, instance_dir: PathBuf, instance_name: String, log: SharedLog) -> Result<Self> {
        if !spec.java.exists() {
            bail!("Nie znaleziono Javy: {}", spec.java.display());
        }
        fs::create_dir_all(&spec.cwd)?;
        let mut cmd = Command::new(&spec.java);
        cmd.args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().context("Nie udało się uruchomić Javy")?;
        if let Some(out) = child.stdout.take() {
            pipe_reader(out, log.clone(), false);
        }
        if let Some(err) = child.stderr.take() {
            pipe_reader(err, log.clone(), true);
        }
        Ok(Self {
            instance_dir,
            instance_name,
            child,
            log,
            started: Instant::now(),
        })
    }

    pub fn poll(&mut self) -> GameEvent {
        match self.child.try_wait() {
            Ok(Some(status)) => GameEvent::Exited {
                status,
                secs: self.started.elapsed().as_secs(),
                crash_report: if status.success() { None } else { self.newest_crash_report() },
            },
            Ok(None) => GameEvent::Running,
            Err(_) => GameEvent::Running,
        }
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }

    /// Raport z crasha utworzony w czasie tej sesji.
    fn newest_crash_report(&self) -> Option<PathBuf> {
        let dir = self.instance_dir.join("minecraft").join("crash-reports");
        let started = std::time::SystemTime::now() - self.started.elapsed();
        fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .filter(|(t, _)| *t >= started)
            .max_by_key(|(t, _)| *t)
            .map(|(_, p)| p)
    }
}

fn pipe_reader<R: Read + Send + 'static>(r: R, log: SharedLog, stderr: bool) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    // Java na Windows potrafi pisać w cp1250 – nie panikujemy.
                    let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                    let level = classify(&line, stderr);
                    push_line(&log, level, line);
                }
            }
        }
    });
}

/// Typowe przyczyny crashy z podpowiedzią po polsku.
pub fn diagnose(lines: &[LogLine]) -> Option<&'static str> {
    let has = |needle: &str| lines.iter().any(|l| l.text.contains(needle));
    if has("java.lang.OutOfMemoryError") {
        Some("Grze zabrakło pamięci – zwiększ RAM w ustawieniach profilu.")
    } else if has("UnsupportedClassVersionError") || has("has been compiled by a more recent version of the Java Runtime") {
        Some("Zła wersja Javy – wyczyść pole „Java” w profilu, launcher pobierze właściwą.")
    } else if has("Could not reserve enough space") || has("Invalid maximum heap size") {
        Some("Za dużo RAM dla tej Javy/komputera – zmniejsz przydział pamięci.")
    } else if has("Incompatible mods found") || has("Mod resolution failed") || has("requires version") {
        Some("Mody są ze sobą niezgodne albo brakuje zależności – sprawdź konsolę i listę modów.")
    } else if has("Pixel format not accelerated") || has("GLFW error 65542") || has("WGL: The driver does not appear to support OpenGL") {
        Some("Problem ze sterownikiem karty graficznej – zaktualizuj sterowniki GPU.")
    } else if has("UnsatisfiedLinkError") {
        Some("Brakuje bibliotek natywnych – użyj „Napraw pliki gry”.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        assert_eq!(classify("[12:00:00] [Render thread/WARN]: x", false), Level::Warn);
        assert_eq!(classify("[12:00:00] [main/ERROR]: x", false), Level::Error);
        assert_eq!(classify("\tat net.minecraft.Foo", false), Level::Error);
        assert_eq!(classify("[12:00:00] [main/INFO]: x", false), Level::Info);
    }

    #[test]
    fn diagnosis() {
        let l = vec![LogLine { level: Level::Error, text: "java.lang.OutOfMemoryError: Java heap space".into() }];
        assert!(diagnose(&l).unwrap().contains("RAM"));
        assert!(diagnose(&[]).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn spawn_and_capture() {
        let dir = std::env::temp_dir().join(format!("mcl-game-{}", std::process::id()));
        let spec = LaunchSpec {
            java: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "echo '[main/INFO]: hej'; echo '[main/ERROR]: zle' 1>&2; exit 3".into()],
            cwd: dir.join("minecraft"),
        };
        let log: SharedLog = Default::default();
        let mut g = RunningGame::spawn(&spec, dir.clone(), "T".into(), log.clone()).unwrap();
        let status = loop {
            if let GameEvent::Exited { status, .. } = g.poll() {
                break status;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(3));
        std::thread::sleep(std::time::Duration::from_millis(100));
        let lines = log.lock().unwrap();
        assert!(lines.iter().any(|l| l.text.contains("hej") && l.level == Level::Info));
        assert!(lines.iter().any(|l| l.text.contains("zle") && l.level == Level::Error));
        let _ = fs::remove_dir_all(dir);
    }
}

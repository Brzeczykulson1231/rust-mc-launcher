//! Zadania w tle: wynik odbierany w pętli GUI bez blokowania.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

pub struct Task<T> {
    rx: Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let r = f().map_err(|e| format!("{e:#}"));
            let _ = tx.send(r);
        });
        Self { rx }
    }

    pub fn poll(&mut self) -> Option<Result<T, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Zadanie zostało przerwane".into())),
        }
    }
}

/// Odbiera wynik zadania z opcjonalnego slotu (i czyści slot).
pub fn take_done<T: Send + 'static>(slot: &mut Option<Task<T>>) -> Option<Result<T, String>> {
    let r = slot.as_mut()?.poll()?;
    *slot = None;
    Some(r)
}

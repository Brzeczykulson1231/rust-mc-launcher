//! Informacje o komputerze (ilość pamięci RAM).

/// Całkowita pamięć RAM w MB (None, gdy nie da się ustalić).
pub fn total_ram_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut st: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: struktura ma ustawione dwLength, zgodnie z dokumentacją WinAPI.
        let ok = unsafe { GlobalMemoryStatusEx(&mut st) };
        if ok != 0 {
            return Some(st.ullTotalPhys / 1024 / 1024);
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        parse_meminfo(&text)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

/// Ostrzeżenie, gdy przydział RAM jest za duży dla tego komputera.
pub fn ram_warning(requested_mb: u32, total_mb: Option<u64>) -> Option<String> {
    let total = total_mb?;
    let req = requested_mb as u64;
    if req + 1024 > total {
        Some(format!(
            "Komputer ma tylko {:.1} GB RAM – gra może się nie uruchomić. Ustaw mniej.",
            total as f64 / 1024.0
        ))
    } else if req * 4 > total * 3 {
        Some(format!("To ponad 75% pamięci komputera ({:.1} GB) – system może zwalniać.", total as f64 / 1024.0))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo() {
        assert_eq!(parse_meminfo("MemTotal:       16314416 kB\nMemFree: 1 kB"), Some(15932));
        assert_eq!(parse_meminfo("nic"), None);
    }

    #[test]
    fn warnings() {
        assert!(ram_warning(4096, Some(16384)).is_none());
        assert!(ram_warning(8192, Some(8192)).unwrap().contains("tylko"));
        assert!(ram_warning(13000, Some(16384)).unwrap().contains("75%"));
        assert!(ram_warning(4096, None).is_none());
    }

    #[test]
    fn detect() {
        if cfg!(any(windows, target_os = "linux")) {
            assert!(total_ram_mb().unwrap() > 256);
        }
    }
}

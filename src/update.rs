//! Sprawdzanie, czy na GitHubie jest nowsza wersja launchera.
//! Gdy repozytorium jest prywatne albo nie ma internetu – po cichu nic nie robi.

use serde::Deserialize;

use crate::net::Net;

pub const RELEASES_API: &str = "https://api.github.com/repos/Brzeczykulson1231/rust-mc-launcher/releases/latest";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
}

/// `v0.3.0` > `0.2.0`? Porównanie liczb w wersji.
pub fn is_newer(tag: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v')
            .split(['.', '-'])
            .map_while(|p| p.parse().ok())
            .collect()
    };
    parse(tag) > parse(current)
}

pub fn check(net: &Net) -> Option<(String, String)> {
    if std::env::var("MCL_MOCK_BASE").is_ok() {
        return None;
    }
    let r: Release = net.client.get(RELEASES_API).send().ok()?.error_for_status().ok()?.json().ok()?;
    is_newer(&r.tag_name, env!("CARGO_PKG_VERSION")).then_some((r.tag_name, r.html_url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.3.0", "0.2.0"));
        assert!(is_newer("v0.2.1", "0.2.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
        assert!(!is_newer("nightly", "0.2.0"));
    }
}

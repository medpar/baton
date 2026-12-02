//! Troubleshooting switches: `BATON_DIAG=nohud,noicon,nomenu,notooltip`
//! turns off individual native UI updates, to isolate a crash.

use std::sync::OnceLock;

pub fn off(what: &str) -> bool {
    static FLAGS: OnceLock<Vec<String>> = OnceLock::new();
    FLAGS
        .get_or_init(|| {
            std::env::var("BATON_DIAG")
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .iter()
        .any(|f| f == &format!("no{what}"))
}

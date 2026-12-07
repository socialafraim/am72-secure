//! Product version, shared by the app, the player and every package.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `AM72 Secure 0.1.0` for the About panel and the log header.
pub fn version_string() -> String {
    format!("AM72 Secure {VERSION}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_semverish() {
        let v = super::VERSION;
        assert_eq!(v.split('.').count(), 3, "version must be major.minor.patch");
    }
}

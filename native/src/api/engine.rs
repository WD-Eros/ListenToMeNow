//! Public engine API exposed to Dart through flutter_rust_bridge.

/// Returns the audio engine version (taken from Cargo.toml at compile time).
///
/// Used as the first end-to-end check that Dart can call into Rust.
#[flutter_rust_bridge::frb(sync)]
pub fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_version_matches_cargo_manifest() {
        let manifest = include_str!("../../Cargo.toml");
        let expected = format!("version = \"{}\"", engine_version());
        assert!(
            manifest.contains(&expected),
            "version not found in Cargo.toml"
        );
    }
}

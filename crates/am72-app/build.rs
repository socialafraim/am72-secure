//! Embeds the player binary in the studio, so the studio ships as one file and
//! can protect anything without the owner picking a template by hand.
//!
//! The build takes the player from `AM72_PLAYER_STUB` when it is set (CI builds
//! the player first and points at it). Without it, an empty placeholder is
//! embedded and the studio falls back to a player file next to itself, so a
//! developer build still runs.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=AM72_PLAYER_STUB");
    let out_dir = match std::env::var("OUT_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => PathBuf::from("target"),
    };
    let placeholder = out_dir.join("no-player.bin");

    let chosen = match std::env::var("AM72_PLAYER_STUB") {
        Ok(path) if !path.trim().is_empty() && PathBuf::from(&path).is_file() => {
            println!("cargo:rerun-if-changed={path}");
            PathBuf::from(path)
        }
        _ => {
            if std::fs::write(&placeholder, b"").is_err() {
                println!("cargo:warning=could not write the placeholder player");
            }
            placeholder
        }
    };
    println!("cargo:rustc-env=AM72_EMBEDDED_PLAYER={}", chosen.display());
}

//! `am72-secure` — Phase 1 scaffold. Prints the version and exits; the UI arrives in
//! its own phase so that no half-built window ships.
#![forbid(unsafe_code)]

fn main() {
    println!("{} (phase 1 scaffold)", am72_core::version_string());
}

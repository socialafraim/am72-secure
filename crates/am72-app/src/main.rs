//! `am72-studio` - the owner's side: pick a file, protect it into a single
//! executable, and mint an activation code for the recipient's machine.
//!
//! Windows desktop application (egui). The flow it drives lives in
//! `am72-packager` and `am72-crypto`, both of which are tested on CI; this file
//! is the window over them.
#![cfg_attr(not(test), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

#[cfg(windows)]
mod studio;

#[cfg(windows)]
fn main() -> eframe::Result<()> {
    studio::run()
}

#[cfg(not(windows))]
fn main() {
    println!("AM72 Studio is a Windows application.");
}

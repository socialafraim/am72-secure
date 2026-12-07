//! `am72-player` - the recipient's side. It is the stub the studio appends the
//! encrypted content to: run it on its own and it says it holds no package; run
//! it as a package and it asks for the activation code, then opens the content
//! from memory.
#![cfg_attr(not(test), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

#[cfg(windows)]
mod player;
#[cfg(windows)]
mod plays;

#[cfg(windows)]
fn main() -> eframe::Result<()> {
    player::run()
}

#[cfg(not(windows))]
fn main() {
    println!("AM72 Player is a Windows application.");
}

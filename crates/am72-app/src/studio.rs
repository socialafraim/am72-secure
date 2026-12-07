//! The studio window: three steps on one screen - choose the stub and the file,
//! set the master password, then protect and mint.

use std::path::{Path, PathBuf};

use am72_core::{Am72Error, Code};
use am72_crypto::{Binding, MasterPasswordScheme};
use am72_packager::{build_package, PackageRequest};
use eframe::egui;

/// Launch the studio.
pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([780.0, 700.0])
            .with_min_inner_size([620.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "AM72 Studio",
        options,
        Box::new(|cc| {
            am72_ui::install_arabic_font(&cc.egui_ctx);
            Ok(Box::new(Studio::new()))
        }),
    )
}

struct Studio {
    stub_path: String,
    content_path: String,
    output_path: String,
    master_password: String,
    watermark_text: String,
    prompt_message: String,
    binding: Binding,
    expiry: String,
    recipient_tag: String,
    machine_tag: String,
    code: String,
    status: Status,
}

enum Status {
    Idle,
    Ok(String),
    Failed(String),
}

impl Studio {
    fn new() -> Self {
        let machine_tag = am72_machine_id::tag().unwrap_or_else(|_| String::from("(unavailable)"));
        let stub = default_stub_path();
        Self {
            stub_path: stub.to_string_lossy().to_string(),
            content_path: String::new(),
            output_path: String::new(),
            master_password: String::new(),
            watermark_text: String::new(),
            prompt_message: String::from("Paste the activation code you were given."),
            binding: Binding::Device,
            expiry: String::new(),
            recipient_tag: String::new(),
            machine_tag,
            code: String::new(),
            status: Status::Idle,
        }
    }

    fn protect(&mut self) {
        let stub_path = PathBuf::from(self.stub_path.trim());
        let content_path = PathBuf::from(self.content_path.trim());
        if !stub_path.is_file() {
            self.fail("The stub player path is not a file.");
            return;
        }
        if !content_path.is_file() {
            self.fail("Choose the file you want to protect.");
            return;
        }
        if self.master_password.trim().is_empty() {
            self.fail("The master password cannot be empty.");
            return;
        }

        let stub = match std::fs::read(&stub_path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.fail(&format!("Cannot read the stub player: {error}"));
                return;
            }
        };
        let content = match std::fs::read(&content_path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.fail(&format!("Cannot read the file: {error}"));
                return;
            }
        };

        let filename = content_path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| String::from("content"));
        let ext = content_path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default();

        let request = PackageRequest {
            stub,
            content,
            filename,
            ext,
            binding: self.binding,
            master_password: self.master_password.clone(),
            created_ts: 0,
        };

        let package = match build_package(&request) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.fail(&describe(&error));
                return;
            }
        };

        let output = if self.output_path.trim().is_empty() {
            default_output_path(&content_path)
        } else {
            PathBuf::from(self.output_path.trim())
        };
        match std::fs::write(&output, &package) {
            Ok(()) => {
                self.output_path = output.to_string_lossy().to_string();
                self.ok(&format!(
                    "Protected file written: {} ({} bytes)",
                    output.display(),
                    package.len()
                ));
            }
            Err(error) => self.fail(&format!("Cannot write the protected file: {error}")),
        }
    }

    fn mint_code(&mut self) {
        if self.master_password.trim().is_empty() {
            self.fail("Type the master password first: the code is derived from it.");
            return;
        }
        let tag = if self.recipient_tag.trim().is_empty() {
            self.machine_tag.clone()
        } else {
            self.recipient_tag.trim().to_string()
        };
        let scheme = MasterPasswordScheme::from_master_password(&self.master_password);
        match scheme.generate_code_for(self.binding, &tag, &self.expiry) {
            Ok(code) => {
                self.code = code;
                self.ok("Code minted. Send it to the recipient with the protected file.");
            }
            Err(error) => self.fail(&describe(&error)),
        }
    }

    fn fail(&mut self, message: &str) {
        self.status = Status::Failed(message.to_string());
    }

    fn ok(&mut self, message: &str) {
        self.status = Status::Ok(message.to_string());
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("AM72 Studio");
            ui.label(format!(
                "This machine: {}   -   {}",
                self.machine_tag,
                am72_core::version_string()
            ));
            ui.separator();

            ui.group(|ui| {
                ui.label("1. Files");
                ui.horizontal(|ui| {
                    ui.label("Stub player");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.stub_path)
                            .desired_width(460.0)
                            .hint_text("stub_player.exe"),
                    );
                    if ui.button("Browse").clicked() {
                        if let Some(path) =
                            rfd::FileDialog::new().add_filter("executable", &["exe"]).pick_file()
                        {
                            self.stub_path = path.to_string_lossy().to_string();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("File to protect");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.content_path)
                            .desired_width(460.0)
                            .hint_text("any file: video, PDF, image, document"),
                    );
                    if ui.button("Browse").clicked() {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            self.content_path = path.to_string_lossy().to_string();
                            self.output_path.clear();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Write to");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.output_path)
                            .desired_width(460.0)
                            .hint_text("empty: <file>_protected.exe next to the original"),
                    );
                });
            });

            ui.add_space(6.0);
            ui.group(|ui| {
                ui.label("2. Protection");
                ui.horizontal(|ui| {
                    ui.label("Master password");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.master_password)
                            .password(true)
                            .desired_width(300.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Binding");
                    egui::ComboBox::from_id_salt("binding")
                        .selected_text(binding_label(self.binding))
                        .show_ui(ui, |ui| {
                            for option in [Binding::Device, Binding::AnyDevice, Binding::ExeOnly] {
                                ui.selectable_value(
                                    &mut self.binding,
                                    option,
                                    binding_label(option),
                                );
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Watermark text");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.watermark_text)
                            .desired_width(300.0)
                            .hint_text("shown over the content"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Activation prompt");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.prompt_message).desired_width(400.0),
                    );
                });
                if ui.button("ENCRYPT AND PACKAGE").clicked() {
                    self.protect();
                }
            });

            ui.add_space(6.0);
            ui.group(|ui| {
                ui.label("3. Activation code");
                ui.horizontal(|ui| {
                    ui.label("Recipient HWID");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.recipient_tag)
                            .desired_width(300.0)
                            .hint_text("empty: this machine"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Expiry");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.expiry)
                            .desired_width(140.0)
                            .hint_text("YYYY-MM-DD, empty = lifetime"),
                    );
                    if ui.button("MINT CODE").clicked() {
                        self.mint_code();
                    }
                });
                if !self.code.is_empty() {
                    ui.horizontal(|ui| {
                        let mut shown = self.code.clone();
                        ui.add(
                            egui::TextEdit::singleline(&mut shown)
                                .desired_width(460.0)
                                .font(egui::TextStyle::Monospace),
                        );
                        if ui.button("Copy").clicked() {
                            if let Ok(mut clipboard) = arboard::Clipboard::new() {
                                let _ = clipboard.set_text(self.code.clone());
                            }
                        }
                    });
                }
            });

            ui.add_space(8.0);
            match &self.status {
                Status::Idle => {
                    ui.label("Ready.");
                }
                Status::Ok(message) => {
                    ui.colored_label(egui::Color32::from_rgb(40, 140, 60), message);
                }
                Status::Failed(message) => {
                    ui.colored_label(egui::Color32::from_rgb(180, 50, 50), message);
                }
            }
        });
    }
}

fn binding_label(binding: Binding) -> &'static str {
    match binding {
        Binding::Device => "Bound to one device (code needed)",
        Binding::AnyDevice => "Any device (code needed)",
        Binding::ExeOnly => "No code (opens directly)",
    }
}

fn describe(error: &Am72Error) -> String {
    match error.code() {
        Code::TokenExpired => format!("Expired: {}", error),
        Code::TokenSignature => format!("Wrong code or wrong machine: {}", error),
        Code::PackageDamaged => format!("Damaged package: {}", error),
        _ => format!("{error}"),
    }
}

fn default_stub_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .map(|dir| dir.join("stub_player.exe"))
        .unwrap_or_else(|| PathBuf::from("stub_player.exe"))
}

fn default_output_path(content: &Path) -> PathBuf {
    let stem = content
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| String::from("content"));
    let directory = content.parent().unwrap_or_else(|| Path::new("."));
    directory.join(format!("{stem}_protected.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_output_sits_next_to_the_content() {
        let output = default_output_path(Path::new("/tmp/lecture.mp4"));
        assert_eq!(output, PathBuf::from("/tmp/lecture_protected.exe"));
    }

    #[test]
    fn every_binding_has_a_label() {
        for binding in [Binding::Device, Binding::AnyDevice, Binding::ExeOnly] {
            assert!(!binding_label(binding).is_empty());
        }
    }
}

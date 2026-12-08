//! The studio window: three steps on one screen - choose the stub and the file,
//! set the master password, then protect and mint.

use std::path::{Path, PathBuf};

use am72_core::{Am72Error, Code};
use am72_crypto::{Binding, CodeClaims, MasterPasswordScheme};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Protect,
    Advance,
    Code,
    Restore,
}

struct Studio {
    content_path: String,
    output_path: String,
    master_password: String,
    watermark_enabled: bool,
    watermark_text: String,
    block_recorders: bool,
    prompt_message: String,
    binding: Binding,
    limit_expiry: bool,
    limit_plays: bool,
    expiry: String,
    recipient_tag: String,
    machine_tag: String,
    code: String,
    code_key: String,
    student: String,
    max_plays: String,
    batch_paths: Vec<PathBuf>,
    /// Where the two big buttons landed on the last frame. The layout test reads
    /// it to prove nothing sits outside the default window.
    button_rects: [egui::Rect; 2],
    delete_originals: bool,
    show_password: bool,
    tab: Tab,
    restore_path: String,
    restore_password: String,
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
        Self {
            content_path: String::new(),
            output_path: String::new(),
            master_password: String::new(),
            watermark_enabled: true,
            watermark_text: String::from("Machine ID: {MACHINE_ID}"),
            block_recorders: true,
            prompt_message: String::from("Paste the activation code you were given."),
            binding: Binding::Device,
            limit_expiry: false,
            limit_plays: false,
            expiry: String::new(),
            recipient_tag: String::new(),
            machine_tag,
            code: String::new(),
            code_key: String::new(),
            student: String::new(),
            max_plays: String::new(),
            batch_paths: Vec::new(),
            button_rects: [egui::Rect::NOTHING; 2],
            delete_originals: false,
            show_password: false,
            tab: Tab::Protect,
            restore_path: String::new(),
            restore_password: String::new(),
            status: Status::Idle,
        }
    }

    fn protect(&mut self) {
        let content_path = PathBuf::from(self.content_path.trim());
        let output = if self.output_path.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.output_path.trim()))
        };
        let settings = self.settings();
        match protect_file(&content_path, &settings, output.as_deref()) {
            Ok(written) => {
                self.output_path = written.to_string_lossy().to_string();
                let size = std::fs::metadata(&written).map(|meta| meta.len()).unwrap_or(0);
                let mut message =
                    format!("Protected file written: {} ({size} bytes)", written.display());
                if self.delete_originals && content_path != written {
                    match std::fs::remove_file(&content_path) {
                        Ok(()) => message.push_str(" - original deleted"),
                        Err(error) => {
                            message.push_str(&format!(" - could not delete the original: {error}"))
                        }
                    }
                }
                self.ok(&message);
            }
            Err(message) => self.fail(&message),
        }
    }

    fn mint_code(&mut self) {
        let key = self.effective_code_key();
        if key.is_empty() {
            self.fail("Type the encryption key first: the code is derived from it.");
            return;
        }
        let plays = if !self.limit_plays {
            0
        } else {
            match self.max_plays.trim() {
                "" => 0,
                text => match text.parse::<u32>() {
                    Ok(plays) => plays,
                    Err(_) => {
                        self.fail("Max play count must be a whole number, 0 for unlimited.");
                        return;
                    }
                },
            }
        };
        let tag = if self.recipient_tag.trim().is_empty() {
            self.machine_tag.clone()
        } else {
            self.recipient_tag.trim().to_string()
        };
        let claims = CodeClaims { student: self.student.trim().to_string(), max_plays: plays };
        let scheme = MasterPasswordScheme::from_master_password(&key);
        let expiry = if self.limit_expiry { self.expiry.as_str() } else { "" };
        match scheme.generate_code_with_claims(self.binding, &tag, expiry, &claims) {
            Ok(code) => {
                self.code = code;
                self.ok("Code minted. Send it to the recipient with the protected file.");
            }
            Err(error) => self.fail(&describe(&error)),
        }
    }

    /// The key the code tab works with: its own field, filled from the protect
    /// tab until the owner types something else.
    fn effective_code_key(&mut self) -> String {
        if self.code_key.trim().is_empty() {
            self.code_key = self.master_password.clone();
        }
        self.code_key.trim().to_string()
    }

    /// What the Encrypt tab and the Advance Setting tab together describe.
    fn settings(&self) -> ProtectSettings<'_> {
        ProtectSettings {
            password: &self.master_password,
            binding: self.binding,
            watermark_enabled: self.watermark_enabled,
            watermark_text: &self.watermark_text,
            prompt_message: &self.prompt_message,
            block_recorders: self.block_recorders,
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
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Protect,
                    bilingual("Encrypt Files", "تشفير الملفات"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Advance,
                    bilingual("Advance Setting", "إعدادات متقدمة"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Code,
                    bilingual("Create Playback Password", "إنشاء كلمة تشغيل"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Restore,
                    bilingual("Restore Encrypted Files", "استعادة الملفات"),
                );
            });
            ui.separator();

            match self.tab {
                Tab::Protect => self.protect_ui(ui),
                Tab::Advance => self.advance_ui(ui),
                Tab::Code => self.code_ui(ui),
                Tab::Restore => self.restore_ui(ui),
            }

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

impl Studio {
    fn protect_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(egui::RichText::new(bilingual("File List", "قائمة الملفات")).strong());
            let mut remove_file: Option<usize> = None;
            let mut remove_batch: Option<usize> = None;
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(150.0);
                    if self.content_path.trim().is_empty() && self.batch_paths.is_empty() {
                        ui.label("No files yet. Use Choose Files... below.");
                    }
                    if !self.content_path.trim().is_empty() {
                        let path = PathBuf::from(self.content_path.trim());
                        ui.horizontal(|ui| {
                            ui.label(am72_i18n::visual(
                                &file_label(&path),
                                am72_i18n::Direction::Rtl,
                            ));
                            ui.label(human_size(metadata_len(&path)));
                            if ui.button("Remove").clicked() {
                                remove_file = Some(0);
                            }
                        });
                    }
                    for (index, path) in self.batch_paths.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(am72_i18n::visual(
                                &file_label(path),
                                am72_i18n::Direction::Rtl,
                            ));
                            ui.label(human_size(metadata_len(path)));
                            if ui.button("Remove").clicked() {
                                remove_batch = Some(index);
                            }
                        });
                    }
                });
            });
            if remove_file.is_some() {
                self.content_path.clear();
                self.output_path.clear();
            }
            if let Some(index) = remove_batch {
                self.batch_paths.remove(index);
            }
            if ui.button(bilingual("Clear the list", "تفريغ القائمة")).clicked() {
                self.content_path.clear();
                self.output_path.clear();
                self.batch_paths.clear();
            }

            ui.add_space(6.0);
            // Two fixed columns instead of one long row: the key section keeps a
            // width that leaves the two buttons whole inside the default window.
            let total = ui.available_width();
            // At 150% display scaling the default window is only ~520 points
            // wide, so the split is proportional and the buttons never squeeze
            // the key section out of the window.
            let buttons_width = (total * 0.38).clamp(170.0, 260.0);
            let key_width = (total - buttons_width - 12.0).max(220.0);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(key_width, 130.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.label(
                            egui::RichText::new(bilingual(
                                "Set the encryption key",
                                "حدد مفتاح التشفير",
                            ))
                            .strong(),
                        );
                        ui.label("Encryption Key:");
                        ui.add_sized(
                            [ui.available_width(), 26.0],
                            egui::TextEdit::singleline(&mut self.master_password)
                                .password(!self.show_password),
                        );
                        ui.horizontal(|ui| {
                            let label = if self.show_password { "Hide" } else { "Show" };
                            if ui.button(label).clicked() {
                                self.show_password = !self.show_password;
                            }
                            if ui
                                .button("Auto")
                                .on_hover_text("Generate a strong random key")
                                .clicked()
                            {
                                self.master_password = random_key();
                                self.show_password = true;
                                self.code_key.clear();
                                self.ok("New encryption key generated. Save it: without it the files cannot be opened.");
                            }
                        });
                        ui.checkbox(
                            &mut self.delete_originals,
                            bilingual("Delete the original file", "حذف الملف الأصلي"),
                        );
                    },
                );
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(buttons_width, 130.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let choose = ui.add_sized(
                            [buttons_width, 40.0],
                            egui::Button::new(bilingual("Choose Files...", "اختيار الملفات")),
                        );
                        self.button_rects[0] = choose.rect;
                        if choose.clicked() {
                            if let Some(paths) = rfd::FileDialog::new().pick_files() {
                                self.content_path.clear();
                                for path in paths {
                                    if !self.batch_paths.contains(&path) {
                                        self.batch_paths.push(path);
                                    }
                                }
                            }
                        }
                        ui.add_space(8.0);
                        let encrypt = ui.add_sized(
                            [buttons_width, 40.0],
                            egui::Button::new(
                                egui::RichText::new(bilingual("Encrypt", "تشفير")).size(16.0),
                            ),
                        );
                        self.button_rects[1] = encrypt.rect;
                        if encrypt.clicked() {
                            self.encrypt_everything();
                        }
                    },
                );
            });

            ui.add_space(6.0);
            ui.group(|ui| {
                ui.label(
                    egui::RichText::new(bilingual("Choose Encryption Mode", "اختر وضع الحماية"))
                        .strong(),
                );
                ui.radio_value(
                    &mut self.binding,
                    Binding::AnyDevice,
                    bilingual(
                        "Non PC Binding, All Computer, One Password",
                        "بدون ربط جهاز: أي كمبيوتر، كلمة واحدة",
                    ),
                );
                ui.radio_value(
                    &mut self.binding,
                    Binding::Device,
                    bilingual(
                        "PC Binding, One Computer, One Password",
                        "ربط جهاز: كمبيوتر واحد، كلمة واحدة",
                    ),
                );
                ui.radio_value(
                    &mut self.binding,
                    Binding::ExeOnly,
                    bilingual("Convert File to Exe Only", "تحويل الملف إلى exe فقط"),
                );
            });
        });
    }

    fn advance_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(
                egui::RichText::new(bilingual("Watermark & Security", "العلامة المائية والحماية"))
                    .strong(),
            );
            ui.checkbox(
                &mut self.watermark_enabled,
                bilingual("Enable Dynamic Moving Watermark", "تشغيل العلامة المائية المتحركة"),
            );
            field(
                ui, "Default watermark text:", &mut self.watermark_text,
                "type {MACHINE_ID} to draw the student's machine id",
            );
            ui.checkbox(
                &mut self.block_recorders,
                bilingual(
                    "Disable Screen Capture & Block Recording Software",
                    "منع تصوير الشاشة وبرامج التسجيل",
                ),
            );
            ui.add_space(6.0);
            ui.label(bilingual(
                "Prompt message shown in the activation window:", "رسالة التواصل التي تظهر للطالب",
            ));
            ui.add(
                egui::TextEdit::multiline(&mut self.prompt_message)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
        });
    }

    fn code_ui(&mut self, ui: &mut egui::Ui) {
        if self.code_key.trim().is_empty() {
            self.code_key = self.master_password.clone();
        }
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(
                egui::RichText::new(bilingual("Create Playback Password", "إنشاء كلمة تشغيل"))
                    .strong(),
            );
            ui.label(
                "Mint a code without re-encrypting anything, so a package made earlier can still get codes.",
            );
            ui.label("Encryption Key:");
            ui.horizontal(|ui| {
                let buttons = 90.0;
                ui.add_sized(
                    [ui.available_width() - buttons, 26.0],
                    egui::TextEdit::singleline(&mut self.code_key).password(!self.show_password),
                );
                let label = if self.show_password { "Hide" } else { "Show" };
                if ui.button(label).clicked() {
                    self.show_password = !self.show_password;
                }
            });
            field(ui, "Machine ID:", &mut self.recipient_tag, "empty: this machine");
            field(
                ui,
                "Watermark display on playback (optional):",
                &mut self.student,
                "the student's name or number, drawn while the file plays",
            );
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut self.limit_plays,
                    "Maximum playback count (0 = unlimited):",
                );
                ui.add_enabled(
                    self.limit_plays,
                    egui::TextEdit::singleline(&mut self.max_plays).desired_width(90.0),
                );
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.limit_expiry, "Expiry date (YYYY-MM-DD):");
                ui.add_enabled(
                    self.limit_expiry,
                    egui::TextEdit::singleline(&mut self.expiry).desired_width(140.0),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_sized(
                        [180.0, 30.0],
                        egui::Button::new(bilingual("Create Password", "إنشاء كلمة التشغيل")),
                    )
                    .clicked()
                {
                    self.mint_code();
                }
                ui.label(egui::RichText::new("Playback Password is:").strong());
                let mut shown = self.code.clone();
                ui.add_sized(
                    [ui.available_width() - 80.0, 28.0],
                    egui::TextEdit::singleline(&mut shown).font(egui::TextStyle::Monospace),
                );
                if ui.button("Copy").clicked() && !self.code.is_empty() {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(self.code.clone());
                    }
                }
            });
        });
    }

    fn restore_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(
                egui::RichText::new(bilingual(
                    "Restore Encrypted Files",
                    "استعادة الملفات المشفرة",
                ))
                .strong(),
            );
            ui.label(
                "Give back the original file from a package you made, using the same master password.",
            );
            field(ui, "Protected file", &mut self.restore_path, "the *_protected.exe you made");
            if ui.button("Choose a protected file").clicked() {
                if let Some(path) =
                    rfd::FileDialog::new().add_filter("executable", &["exe"]).pick_file()
                {
                    self.restore_path = path.to_string_lossy().to_string();
                }
            }
            ui.label("Encryption Key:");
            ui.add_sized(
                [ui.available_width(), 26.0],
                egui::TextEdit::singleline(&mut self.restore_password)
                    .password(!self.show_password),
            );
            ui.add_space(4.0);
            if ui.add_sized([ui.available_width(), 32.0], egui::Button::new("RESTORE")).clicked() {
                self.restore();
            }
        });
    }

    /// Encrypt whatever the list holds: one file, or the batch.
    fn encrypt_everything(&mut self) {
        if self.batch_paths.is_empty() {
            self.protect();
        } else {
            self.protect_batch();
        }
    }

    fn protect_batch(&mut self) {
        let paths = self.batch_paths.clone();
        if paths.is_empty() {
            self.fail("Add files to the batch first.");
            return;
        }
        if self.master_password.trim().is_empty() {
            self.fail("Type the encryption key first: every file is protected with it.");
            return;
        }
        let settings = self.settings();
        let (done, first_error) = protect_many(&paths, &settings);
        let mut message = match first_error {
            None => format!("Protected {done} files, each next to its original."),
            Some(message) => format!("Protected {done} files, then stopped at {message}"),
        };
        if self.delete_originals {
            let mut removed = 0;
            for path in &paths {
                if std::fs::remove_file(path).is_ok() {
                    removed += 1;
                }
            }
            message.push_str(&format!(" Originals deleted: {removed} of {}.", paths.len()));
        }
        if done == paths.len() {
            self.batch_paths.clear();
            self.ok(&message);
        } else {
            self.fail(&message);
        }
    }

    fn restore(&mut self) {
        let path = PathBuf::from(self.restore_path.trim());
        if !path.is_file() {
            self.fail("Choose the protected file you want to restore.");
            return;
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.fail(&format!("Cannot read that file: {error}"));
                return;
            }
        };
        let opened =
            match am72_packager::restore_with_master_password(&bytes, &self.restore_password) {
                Ok(opened) => opened,
                Err(error) => {
                    self.fail(&describe(&error));
                    return;
                }
            };
        let original = path.with_file_name(opened.metadata.filename.clone());
        match std::fs::write(&original, &opened.plaintext) {
            Ok(()) => self.ok(&format!("Restored: {}", original.display())),
            Err(error) => self.fail(&format!("Cannot write the restored file: {error}")),
        }
    }
}

/// One label, one language. The owner's rule: English and Arabic on the same line
/// overflow the window and clip the controls on the right, so the window speaks
/// English and a language toggle belongs in the top bar if he wants Arabic back.
fn bilingual(english: &str, _arabic: &str) -> String {
    english.to_string()
}

/// A fresh 32-character key from the system's random source: 190 bits of
/// entropy, so guessing it is not a thing that happens.
fn random_key() -> String {
    use rand::Rng;
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    (0..32).map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char).collect()
}

/// A file's name, or its whole path when it has none.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

fn metadata_len(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// Bytes as a size a person reads at a glance.
fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A label with a full-width field under it, so nothing is crammed into a corner.
fn field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(label);
    ui.add_sized([ui.available_width(), 26.0], egui::TextEdit::singleline(value).hint_text(hint));
}

fn describe(error: &Am72Error) -> String {
    match error.code() {
        Code::TokenExpired => format!("Expired: {}", error),
        Code::TokenSignature => format!("Wrong code or wrong machine: {}", error),
        Code::PackageDamaged => format!("Damaged package: {}", error),
        _ => format!("{error}"),
    }
}

/// Protect one file: the exact path the ENCRYPT button takes.
///
/// Kept as a plain function so a Windows test can run the same code the button
/// runs, with the embedded template and the real packager, instead of trusting
/// that the button is wired correctly.
struct ProtectSettings<'a> {
    password: &'a str,
    binding: Binding,
    watermark_enabled: bool,
    watermark_text: &'a str,
    prompt_message: &'a str,
    block_recorders: bool,
}

fn protect_file(
    content_path: &Path,
    settings: &ProtectSettings<'_>,
    output: Option<&Path>,
) -> Result<PathBuf, String> {
    let master_password = settings.password;
    let binding = settings.binding;
    let watermark_text = settings.watermark_text;
    let prompt_message = settings.prompt_message;
    if !content_path.is_file() {
        return Err(String::from("Choose the file you want to protect."));
    }
    if master_password.trim().is_empty() {
        return Err(String::from("The master password cannot be empty."));
    }

    let stub = player_template()?;
    let content =
        std::fs::read(content_path).map_err(|error| format!("Cannot read the file: {error}"))?;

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
        binding,
        master_password: master_password.to_string(),
        watermark_enabled: settings.watermark_enabled,
        watermark_text: watermark_text.to_string(),
        prompt_message: prompt_message.to_string(),
        block_recorders: settings.block_recorders,
        created_ts: 0,
    };
    let package = build_package(&request).map_err(|error| describe(&error))?;

    let written = match output {
        Some(path) => path.to_path_buf(),
        None => default_output_path(content_path),
    };
    std::fs::write(&written, &package)
        .map_err(|error| format!("Cannot write the protected file: {error}"))?;
    Ok(written)
}

/// Protect every file in a batch, reporting how many worked and the first failure.
fn protect_many(paths: &[PathBuf], settings: &ProtectSettings<'_>) -> (usize, Option<String>) {
    let mut done = 0usize;
    let mut first_error = None;
    for path in paths {
        match protect_file(path, settings, None) {
            Ok(_) => done += 1,
            Err(message) => {
                if first_error.is_none() {
                    first_error = Some(format!("{}: {message}", path.display()));
                }
            }
        }
    }
    (done, first_error)
}

/// The player binary that every protected file carries.
///
/// It is embedded in the studio at build time (see `build.rs`), so pressing
/// ENCRYPT works on a clean machine with nothing else installed. A developer
/// build without one falls back to a player file sitting next to the studio.
fn player_template() -> Result<Vec<u8>, String> {
    const EMBEDDED: &[u8] = include_bytes!(env!("AM72_EMBEDDED_PLAYER"));
    if !EMBEDDED.is_empty() {
        return Ok(EMBEDDED.to_vec());
    }
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .map(|dir| dir.join("am72-player.exe"))
        .unwrap_or_else(|| PathBuf::from("am72-player.exe"));
    std::fs::read(&sibling).map_err(|error| {
        format!(
            "This studio was built without a player template and none sits next to it ({}): {error}",
            sibling.display()
        )
    })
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
    fn test_settings<'a>(password: &'a str, binding: Binding) -> ProtectSettings<'a> {
        ProtectSettings {
            password,
            binding,
            watermark_enabled: true,
            watermark_text: "watermark",
            prompt_message: "prompt",
            block_recorders: true,
        }
    }

    use super::*;
    use am72_packager::open_package;

    #[test]
    fn the_encrypt_tab_fits_the_default_window() {
        // The default window is 780x700, but a student can shrink it and a large
        // system font makes every label wider, so the tab is laid out at both
        // the default size and a narrow one. Nothing may leave the window at
        // either: the owner saw "Sho" and a clipped Encrypt button.
        let ctx = egui::Context::default();
        for width in [780.0_f32, 640.0] {
            let mut studio = Studio::new();
            studio.tab = Tab::Protect;
            let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, 700.0));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut content_right = 0.0_f32;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    studio.protect_ui(ui);
                    content_right = ui.min_rect().max.x;
                });
            });

            for (index, rect) in studio.button_rects.iter().enumerate() {
                assert!(rect.width() > 0.0, "button {index} was never drawn at {width} wide");
                assert!(
                    rect.max.x <= screen.max.x + 0.5,
                    "button {index} ends at {} but the window is {} wide",
                    rect.max.x,
                    screen.max.x
                );
                assert!(rect.min.x >= screen.min.x, "button {index} starts left of the window");
                assert!(
                    rect.width() >= rect.height(),
                    "button {index} is squeezed to {} points, too narrow for its word",
                    rect.width()
                );
            }
            assert!(
                content_right <= screen.max.x + 0.5,
                "the tab draws out to {content_right} in a {width}-wide window"
            );
        }
    }

    #[test]
    fn the_default_output_sits_next_to_the_content() {
        let output = default_output_path(Path::new("/tmp/lecture.mp4"));
        assert_eq!(output, PathBuf::from("/tmp/lecture_protected.exe"));
    }

    #[test]
    fn the_restore_tab_gives_the_original_bytes_back() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("am72-restore-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let content = dir.join("lecture.pdf");
        let original = b"%PDF-1.4 the bytes the owner wants back".to_vec();
        std::fs::write(&content, &original)?;

        let written =
            protect_file(&content, &test_settings("restore password", Binding::Device), None)
                .map_err(|message| format!("protect: {message}"))?;
        let package = std::fs::read(&written)?;

        // The Restore tab path.
        let opened = am72_packager::restore_with_master_password(&package, "restore password")
            .map_err(|error| format!("restore: {:?}", error.code()))?;
        assert_eq!(opened.plaintext, original);
        assert_eq!(opened.metadata.filename, "lecture.pdf");

        // A wrong master password must refuse rather than hand back rubbish.
        let refused = am72_packager::restore_with_master_password(&package, "not the password");
        assert!(refused.is_err(), "restore accepted the wrong master password");

        std::fs::remove_dir_all(&dir).ok();
        Ok(())
    }

    #[test]
    fn the_batch_button_protects_every_file() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("am72-batch-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut paths = Vec::new();
        for index in 0..3 {
            let path = dir.join(format!("lesson-{index}.txt"));
            std::fs::write(&path, format!("lesson number {index}"))?;
            paths.push(path);
        }
        // One path that cannot be protected, to prove the batch reports it.
        paths.push(dir.join("missing.txt"));

        let (done, first_error) =
            protect_many(&paths, &test_settings("batch password", Binding::AnyDevice));
        assert_eq!(done, 3, "three files should have been protected");
        assert!(first_error.is_some(), "the missing file should be reported");

        for path in &paths[..3] {
            let protected = path.with_file_name(format!(
                "{}_protected.exe",
                path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
            ));
            assert!(protected.is_file(), "missing output for {}", path.display());
            let package = std::fs::read(&protected)?;
            let opened = am72_packager::restore_with_master_password(&package, "batch password")?;
            let expected = std::fs::read(path)?;
            assert_eq!(opened.plaintext, expected);
        }

        std::fs::remove_dir_all(&dir).ok();
        Ok(())
    }

    #[test]
    fn the_encrypt_button_protects_a_file_and_the_player_reopens_it(
    ) -> Result<(), Box<dyn std::error::Error>> {
        // The template has to be the real one embedded at build time; an empty
        // one means the shipped studio would fall back to a file on disk.
        let template = player_template().map_err(|message| format!("template: {message}"))?;
        assert!(template.starts_with(b"MZ"), "the studio has no embedded player");

        let dir = std::env::temp_dir().join(format!("am72-encrypt-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let content = dir.join("lesson.txt");
        let original = b"the exact bytes the owner hands to the student".to_vec();
        std::fs::write(&content, &original)?;

        let settings = ProtectSettings {
            password: "owner master password",
            binding: Binding::AnyDevice,
            watermark_enabled: true,
            watermark_text: "AM72 watermark",
            prompt_message: "Paste the activation code you were given.",
            block_recorders: true,
        };
        let written = protect_file(&content, &settings, None)
            .map_err(|message| format!("protect: {message}"))?;

        assert!(written.is_file(), "no protected file was written");
        let package = std::fs::read(&written)?;
        assert!(package.starts_with(b"MZ"), "the protected file is not an executable");
        assert!(package.len() > template.len(), "the content was not appended");

        // The player side: the same call the player makes when the student opens it.
        let code = MasterPasswordScheme::from_master_password("owner master password")
            .generate_code_for(Binding::AnyDevice, "ANY", "")?;
        let opened = open_package(&package, "HWID-0000-0000-0000-0000", &code)?;
        assert_eq!(opened.plaintext, original, "the bytes did not survive the round trip");
        assert_eq!(opened.metadata.filename, "lesson.txt");
        assert_eq!(opened.metadata.watermark_text, "AM72 watermark");

        std::fs::remove_dir_all(&dir).ok();
        Ok(())
    }
}

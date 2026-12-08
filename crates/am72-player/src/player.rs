//! The player window: activation, then the content from memory.
//!
//! Nothing is written to disk except the activation code the recipient already
//! has, so they do not retype it. Content is decrypted into RAM, shown from RAM,
//! and dropped when the window closes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use am72_crypto::{Binding, CodeClaims, MasterPasswordScheme};
use am72_package::Metadata;
use am72_packager::{open_package, package_secrets, PackageSecrets};
use am72_state::{FileStore, RegistryStore, StateStore};
use eframe::egui;
use sha2::{Digest, Sha256};

/// Launch the player on the file it was started from.
pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        // The activation window is small: four lines of text and two buttons.
        // It grows only when the content actually opens (see `update`).
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 380.0])
            .with_min_inner_size([480.0, 340.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Playback password authentication",
        options,
        Box::new(|cc| Ok(Box::new(Player::new(cc)))),
    )
}

enum Opened {
    /// Content that needs a frame's drawing surface before it can appear.
    Starting,
    Image(egui::TextureHandle),
    Text(String),
    Video(crate::video_surface::VideoSurface),
    Pdf {
        bytes: Vec<u8>,
        page: usize,
        pages: usize,
        texture: egui::TextureHandle,
    },
    Unsupported(String),
}

struct Player {
    bytes: Vec<u8>,
    metadata: Option<Metadata>,
    secrets: Option<PackageSecrets>,
    machine_tag: String,
    problem: Option<String>,
    code_input: String,
    claims: CodeClaims,
    error: String,
    unlocked: bool,
    opened: Option<Opened>,
    watermark_at: egui::Pos2,
    watermark_step: egui::Vec2,
    shield_applied: bool,
    pending_unlock: bool,
    pending_exe_only: bool,
    /// Decrypted video waiting for a frame that has a drawing surface.
    pending_video: Option<Vec<u8>>,
    centered: bool,
    volume: f64,
    speed: f64,
    seeking: Option<f64>,
    paused: bool,
    remember: bool,
    grown: bool,
    recorder: Arc<AtomicBool>,
}

impl Player {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        am72_ui::install_arabic_font(&cc.egui_ctx);
        cc.egui_ctx.style_mut(|style| {
            for font in style.text_styles.values_mut() {
                font.size *= 1.1;
            }
        });
        let machine_tag = am72_machine_id::tag().unwrap_or_else(|_| String::from("(unavailable)"));

        let bytes = match std::env::current_exe().and_then(std::fs::read) {
            Ok(bytes) => bytes,
            Err(error) => {
                return Self::broken(format!("Cannot read this program: {error}"), machine_tag);
            }
        };

        let (metadata, secrets) = match package_secrets(&bytes) {
            Ok(parsed) => parsed,
            Err(_) => {
                return Self::broken(
                    "This program holds no protected file. Open the protected file you were sent."
                        .to_string(),
                    machine_tag,
                );
            }
        };

        let recorder = Arc::new(AtomicBool::new(false));
        if metadata.block_recorders {
            let flag = Arc::clone(&recorder);
            std::thread::spawn(move || loop {
                if am72_shield::blocked_process_running().is_some() {
                    flag.store(true, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_secs(2));
            });
        }

        let mut player = Self {
            bytes,
            metadata: Some(metadata),
            secrets: Some(secrets),
            machine_tag,
            problem: None,
            code_input: String::new(),
            claims: CodeClaims::default(),
            error: String::new(),
            unlocked: false,
            opened: None,
            watermark_at: egui::pos2(60.0, 60.0),
            watermark_step: egui::vec2(1.4, 0.9),
            shield_applied: false,
            pending_unlock: false,
            pending_exe_only: false,
            pending_video: None,
            centered: false,
            volume: 100.0,
            speed: 1.0,
            seeking: None,
            paused: false,
            remember: false,
            grown: false,
            recorder,
        };

        // An exe-only package, or a code this machine already activated with.
        //
        // Both are only *asked for* here. The unlock itself has to happen inside a
        // frame, because a video needs this window's OpenGL context and there is
        // none yet at construction time - which is exactly the failure the owner
        // saw ("no drawing surface").
        let binding = player.metadata.as_ref().and_then(|m| m.binding().ok());
        if binding == Some(Binding::ExeOnly) {
            player.pending_exe_only = true;
        } else if let Some(code) = player.cached_code() {
            player.code_input = code;
            player.remember = true;
            player.pending_unlock = true;
        }
        player
    }

    fn broken(message: String, machine_tag: String) -> Self {
        Self {
            bytes: Vec::new(),
            metadata: None,
            secrets: None,
            machine_tag,
            problem: Some(message),
            code_input: String::new(),
            claims: CodeClaims::default(),
            error: String::new(),
            unlocked: false,
            opened: None,
            watermark_at: egui::pos2(60.0, 60.0),
            watermark_step: egui::vec2(1.4, 0.9),
            shield_applied: false,
            pending_unlock: false,
            pending_exe_only: false,
            pending_video: None,
            centered: false,
            volume: 100.0,
            speed: 1.0,
            seeking: None,
            paused: false,
            remember: false,
            grown: false,
            recorder: Arc::new(AtomicBool::new(false)),
        }
    }

    fn attempt(&mut self, ctx: &egui::Context, gl: Option<&eframe::glow::Context>) {
        self.error.clear();
        let (Some(metadata), Some(secrets)) = (self.metadata.as_ref(), self.secrets.as_ref())
        else {
            return;
        };

        let registry = RegistryStore;
        let file = FileStore::new(clock_file_path());
        let stores: [&dyn StateStore; 2] = [&registry, &file];
        if let Err(error) = am72_state::check_and_advance(
            &secrets.auth,
            metadata.created_ts,
            am72_crypto::unix_secs_now(),
            &stores,
        ) {
            self.error = error.to_string();
            return;
        }

        let binding = match metadata.binding() {
            Ok(binding) => binding,
            Err(error) => {
                self.error = error.to_string();
                return;
            }
        };
        let scheme = MasterPasswordScheme::from_auth_secret(secrets.auth);
        let claims = match scheme.verify_code_claims_on(
            &self.machine_tag,
            binding,
            &self.code_input,
            am72_crypto::today_yyyymmdd(),
        ) {
            Ok(claims) => claims,
            Err(error) => {
                self.error = match error.code() {
                    am72_core::Code::TokenExpired => {
                        "This activation code has expired.".to_string()
                    }
                    _ => "That code is not valid for this machine.".to_string(),
                };
                return;
            }
        };

        // A code can say how many times it may be opened. The count lives beside
        // the runtime, not inside the package, because the same code can be used
        // on a package the owner made earlier.
        if crate::plays::register_play(&self.code_input, claims.max_plays).is_err() {
            self.error =
                format!("This code has been used all {} times it was given.", claims.max_plays);
            return;
        }

        self.claims = claims;
        if self.remember {
            self.save_cached_code();
        } else {
            self.forget_cached_code();
        }
        self.unlock(ctx, gl);
    }

    fn unlock(&mut self, ctx: &egui::Context, _gl: Option<&eframe::glow::Context>) {
        let code = self.code_input.clone();
        let opened = open_package(&self.bytes, &self.machine_tag, &code);
        match opened {
            Ok(package) => {
                let ext = package.metadata.ext.to_lowercase();
                self.opened = Some(match ext.as_str() {
                    "png" | "jpg" | "jpeg" | "bmp" | "webp" => match image::load_from_memory(
                        &package.plaintext,
                    ) {
                        Ok(dynamic) => {
                            let rgba = dynamic.to_rgba8();
                            let size = [rgba.width() as usize, rgba.height() as usize];
                            let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                            Opened::Image(ctx.load_texture(
                                "am72-content",
                                image,
                                egui::TextureOptions::LINEAR,
                            ))
                        }
                        Err(error) => Opened::Unsupported(format!("Image could not be read: {error}")),
                    },
                    "txt" | "md" | "json" | "csv" | "xml" | "log" => {
                        Opened::Text(String::from_utf8_lossy(&package.plaintext).to_string())
                    }
                    "pdf" => match pdf_texture(ctx, &package.plaintext, 0) {
                        Ok((texture, pages)) => Opened::Pdf {
                            bytes: package.plaintext.clone(),
                            page: 0,
                            pages,
                            texture,
                        },
                        Err(code) => Opened::Unsupported(format!(
                            "The PDF could not be opened ({code:?})."
                        )),
                    },
                    "mp4" | "mkv" | "avi" | "mov" | "webm" => {
                        // mpv needs this window's OpenGL context, and the context
                        // only exists while a frame is being drawn. The bytes wait
                        // here and the surface is built in the frame loop.
                        self.pending_video = Some(package.plaintext);
                        Opened::Starting
                    }
                    other => Opened::Unsupported(format!(
                        "No viewer for .{other} files yet. The content stays in memory and is not written to disk."
                    )),
                });
                self.unlocked = true;
            }
            Err(error) => self.error = error.to_string(),
        }
    }

    fn cached_code(&self) -> Option<String> {
        std::fs::read_to_string(self.cache_path()).ok().map(|code| code.trim().to_string())
    }

    fn forget_cached_code(&self) {
        let _ = std::fs::remove_file(self.cache_path());
    }

    fn save_cached_code(&self) {
        let path = self.cache_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, self.code_input.trim());
    }

    fn cache_path(&self) -> PathBuf {
        let mut hasher = Sha256::new();
        if let Some(metadata) = self.metadata.as_ref() {
            hasher.update(metadata.filename.as_bytes());
            hasher.update(metadata.nonce.as_bytes());
        }
        let digest = hex(&hasher.finalize());
        cache_dir().join(format!("{}.lic", &digest[..16]))
    }
}

impl eframe::App for Player {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.shield_applied {
            self.shield_applied = true;
            apply_shield(frame);
        }
        if !self.centered {
            self.centered = true;
            // Open as a dialog in the middle of the screen, the way the owner's
            // competitor does, instead of wherever Windows drops the window.
            if let Some(monitor) = ctx.input(|input| input.viewport().monitor_size) {
                let dialog = egui::vec2(520.0, 380.0);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                    ((monitor.x - dialog.x) / 2.0).max(0.0),
                    ((monitor.y - dialog.y) / 2.0).max(0.0),
                )));
            }
        }

        if self.recorder.load(Ordering::SeqCst) && self.unlocked {
            // Recording software appeared: drop the content and say so.
            self.opened = None;
            self.unlocked = false;
            self.error =
                "A screen recorder or debugger was detected. Close it, then open the file again."
                    .into();
        }

        let gl = frame.gl().map(std::convert::AsRef::as_ref);
        if self.pending_exe_only {
            self.pending_exe_only = false;
            self.unlock(ctx, gl);
        }
        if self.pending_unlock {
            self.pending_unlock = false;
            self.attempt(ctx, gl);
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(problem) = &self.problem {
                ui.add_space(20.0);
                ui.heading("Playback password authentication");
                ui.label(shape(problem));
                return;
            }

            if !self.unlocked {
                self.activation_ui(ui, ctx);
                return;
            }
            self.content_ui(ui);
        });

        // A video keeps drawing: mpv decodes on its own thread and this call
        // moves the frame it has ready into the window's texture.
        let mut video_problem = None;
        if let Some(gl) = gl {
            if let Some(bytes) = self.pending_video.take() {
                match am72_stream::serve(Arc::new(bytes), "video/mp4") {
                    Ok(stream) => {
                        match crate::video_surface::VideoSurface::open(gl, ctx, stream, 1280, 720) {
                            Ok(surface) => {
                                let _ = surface.set_volume(self.volume);
                                let _ = surface.set_speed(self.speed);
                                self.opened = Some(Opened::Video(surface));
                            }
                            Err(error) => {
                                video_problem =
                                    Some(format!("The video engine could not start: {error}"));
                            }
                        }
                    }
                    Err(error) => video_problem = Some(format!("The video stream failed: {error}")),
                }
            }
        }
        if let Some(Opened::Video(surface)) = self.opened.as_mut() {
            match gl {
                Some(gl) => {
                    if let Err(error) = surface.paint(gl) {
                        video_problem = Some(format!("The video stopped: {error}"));
                    }
                }
                None => video_problem = Some("This window has no drawing surface.".to_string()),
            }
            ctx.request_repaint();
        }
        if let Some(problem) = video_problem {
            self.opened = None;
            self.error = problem;
        }

        if self.unlocked {
            if !self.grown {
                self.grown = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1000.0, 760.0)));
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
}

impl Player {
    fn activation_ui(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let prompt = self
            .metadata
            .as_ref()
            .map(|metadata| metadata.prompt_message.clone())
            .unwrap_or_default();
        let filename =
            self.metadata.as_ref().map(|metadata| metadata.filename.clone()).unwrap_or_default();

        ui.add_space(10.0);
        ui.label(egui::RichText::new(shape(&filename)).weak());
        ui.add_space(6.0);
        // The teacher's message sits in a scrollable box: it can be long, and it
        // carries the WhatsApp number a student needs when the password fails.
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(110.0);
                if prompt.is_empty() {
                    ui.label("Paste the playback password you were given.");
                } else {
                    for line in prompt.lines() {
                        ui.label(shape(line));
                    }
                }
            });
        });
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Machine ID:").strong());
            // The Copy button is placed first, at the right edge, and the value
            // fills whatever space is left, so a larger font cannot push it off
            // the edge of the 520-wide activation window.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Copy").clicked() {
                    copy_to_clipboard(&self.machine_tag);
                }
                let mut shown = self.machine_tag.clone();
                ui.add(
                    egui::TextEdit::singleline(&mut shown)
                        .desired_width(ui.available_width())
                        .interactive(false),
                );
            });
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Playback Password:").strong());
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.code_input)
                    .hint_text("paste the password here")
                    .desired_width(ui.available_width()),
            );
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                self.pending_unlock = true;
            }
        });
        if !self.error.is_empty() {
            ui.add_space(8.0);
            ui.colored_label(egui::Color32::from_rgb(220, 80, 80), for_display(&self.error));
        }

        ui.add_space(12.0);
        // Bottom row, the order the owner asked for: the remember box on the
        // left, the two buttons together on the right.
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.remember, "Remember playback password");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_sized([90.0, 30.0], egui::Button::new("Cancel")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.add_sized([90.0, 30.0], egui::Button::new("OK")).clicked() {
                    // The GL context only exists while a frame is being built,
                    // so the click is remembered and the unlock happens there.
                    self.pending_unlock = true;
                }
            });
        });
    }

    fn content_ui(&mut self, ui: &mut egui::Ui) {
        match self.opened.as_mut() {
            Some(Opened::Image(texture)) => {
                let available = ui.available_size();
                ui.add(egui::Image::new(&*texture).max_size(available));
            }
            Some(Opened::Text(text)) => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.monospace(text.clone());
                });
            }
            Some(Opened::Pdf { bytes, page, pages, texture }) => {
                let available = ui.available_size();
                ui.add(egui::Image::new(&*texture).max_size(available));
                let mut wanted = None;
                ui.horizontal(|ui| {
                    if ui.add_enabled(*page > 0, egui::Button::new("Previous page")).clicked() {
                        wanted = Some(page.saturating_sub(1));
                    }
                    ui.label(format!("Page {} of {}", *page + 1, *pages));
                    if ui.add_enabled(*page + 1 < *pages, egui::Button::new("Next page")).clicked()
                    {
                        wanted = Some(*page + 1);
                    }
                });
                if let Some(target) = wanted {
                    match pdf_texture(ui.ctx(), bytes, target) {
                        Ok((fresh, count)) => {
                            *texture = fresh;
                            *page = target;
                            *pages = count;
                        }
                        Err(code) => {
                            *page = 0;
                            ui.label(format!("That page could not be drawn ({code:?})."));
                        }
                    }
                }
            }
            Some(Opened::Starting) => {
                ui.add_space(20.0);
                ui.label("Starting the video...");
            }
            Some(Opened::Video(surface)) => {
                // The picture is drawn by mpv into a framebuffer this window
                // owns and painted here, so the shield and the watermark sit on
                // top of it and no other window ever shows it (ADR-0012).
                let available = ui.available_size();
                ui.add(egui::Image::new(surface.texture()).max_size(available));
                let position = surface.position();
                let duration = surface.duration();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = if self.paused { "Play" } else { "Pause" };
                    if ui.add_sized([70.0, 26.0], egui::Button::new(label)).clicked() {
                        self.paused = !self.paused;
                        let _ = surface.set_paused(self.paused);
                    }
                    let mut at = self.seeking.unwrap_or(position);
                    let span = duration.max(1.0);
                    let bar =
                        ui.add(egui::Slider::new(&mut at, 0.0..=span).show_value(false).text(""));
                    if bar.dragged() {
                        self.seeking = Some(at);
                    }
                    if bar.drag_stopped() {
                        let _ = surface.seek(at);
                        self.seeking = None;
                    }
                    ui.label(format!("{} / {}", clock(position), clock(duration)));
                });
                ui.horizontal(|ui| {
                    ui.label("Volume");
                    if ui
                        .add(egui::Slider::new(&mut self.volume, 0.0..=100.0).show_value(true))
                        .changed()
                    {
                        let _ = surface.set_volume(self.volume);
                    }
                    ui.add_space(12.0);
                    ui.label("Speed");
                    let mut speed = self.speed;
                    egui::ComboBox::from_id_salt("am72-speed")
                        .width(70.0)
                        .selected_text(format!("{speed:.2}x"))
                        .show_ui(ui, |ui| {
                            for option in [1.0, 1.25, 1.5, 1.75, 2.0] {
                                ui.selectable_value(&mut speed, option, format!("{option:.2}x"));
                            }
                        });
                    if (speed - self.speed).abs() > f64::EPSILON {
                        self.speed = speed;
                        let _ = surface.set_speed(speed);
                    }
                });
            }
            Some(Opened::Unsupported(message)) => {
                ui.add_space(20.0);
                ui.label(message.clone());
            }
            None => {
                ui.label("Nothing to show.");
            }
        }

        self.draw_watermark(ui);
    }

    fn draw_watermark(&mut self, ui: &mut egui::Ui) {
        let text = self
            .metadata
            .as_ref()
            .filter(|metadata| metadata.watermark_enabled)
            .map(|metadata| metadata.watermark_text.replace("{MACHINE_ID}", &self.machine_tag))
            .unwrap_or_default();
        // The student's own label rides along, so a screen recording shows whose
        // code was used even when the general watermark is empty.
        let student = self.claims.student.trim().to_string();
        if text.is_empty() && student.is_empty() {
            return;
        }
        let text = match (text.is_empty(), student.is_empty()) {
            (false, false) => format!("{text}  -  {student}"),
            (false, true) => text,
            (true, false) => student,
            (true, true) => String::new(),
        };
        let rect = ui.max_rect();
        let position = self.watermark_at;
        ui.painter().text(
            position,
            egui::Align2::LEFT_TOP,
            shape(&text),
            egui::FontId::proportional(22.0),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 55),
        );

        let next = position + self.watermark_step;
        self.watermark_at = egui::pos2(
            clamp(next.x, rect.left(), rect.right() - 220.0, &mut self.watermark_step.x),
            clamp(next.y, rect.top(), rect.bottom() - 40.0, &mut self.watermark_step.y),
        );
    }
}

fn clamp(value: f32, low: f32, high: f32, step: &mut f32) -> f32 {
    if value < low || value > high {
        *step = -*step;
        return value.clamp(low, high);
    }
    value
}

fn apply_shield(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if let Ok(handle) = frame.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            am72_shield::exclude_from_capture(win32.hwnd.get());
        }
    }
}

fn copy_to_clipboard(text: &str) {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let _ = clipboard.set_text(text.to_string());
    }
}

fn cache_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join(obfstr::obfstr!("UDRM_Licenses"))
}

fn clock_file_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join(obfstr::obfstr!("UDRM_Licenses")).join(obfstr::obfstr!("clock.state"))
}

/// Seconds as m:ss, which is what a viewer reads off a video bar.
fn clock(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 { seconds as u64 } else { 0 };
    format!("{}:{:02}", total / 60, total % 60)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Draw one page of an in-memory PDF into a texture the window can paint.
fn pdf_texture(
    ctx: &egui::Context,
    bytes: &[u8],
    page: usize,
) -> Result<(egui::TextureHandle, usize), am72_core::Code> {
    let pages = am72_media::pdf::page_count(bytes).map_err(|error| error.code())?;
    let rendered = am72_media::pdf::render_page(bytes, page, 1200).map_err(|error| error.code())?;
    let size = [rendered.width as usize, rendered.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &rendered.rgba);
    Ok((ctx.load_texture(format!("am72-pdf-{page}"), image, egui::TextureOptions::LINEAR), pages))
}

/// Shapes one line of stored text for display: Arabic letters become the forms
/// their neighbours ask for, and the line is put in visual order. Stored text
/// stays logical; only what is drawn goes through here.
/// Shaping is for Arabic. An English sentence run through it gets its full stop
/// moved to the wrong end, which is exactly what the owner saw.
fn for_display(text: &str) -> String {
    if text.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c)) {
        shape(text)
    } else {
        text.to_string()
    }
}

fn shape(text: &str) -> String {
    am72_i18n::visual(text, am72_i18n::Direction::Rtl)
}

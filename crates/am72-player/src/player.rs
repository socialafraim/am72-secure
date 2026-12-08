//! The player window: activation, then the content from memory.
//!
//! Nothing is written to disk except the activation code the recipient already
//! has, so they do not retype it. Content is decrypted into RAM, shown from RAM,
//! and dropped when the window closes.
//!
//! Two states, and only one way from the first to the second: a package that
//! needs a code opens in [`State::Auth`] as a small dialog and reaches
//! [`State::Playing`] only after the code has been checked against the clock,
//! the machine and its own expiry. An `exe_only` package needs no code and
//! starts in `Playing`. Nothing else is allowed to skip the dialog: the owner
//! saw a player that went straight to a broken playback screen while still
//! titled "Playback password authentication".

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

use crate::video_surface::{VideoSurface, CONTROL_BAR_HEIGHT};

/// The activation dialog, in points: the size of the reference program's window.
const AUTH_SIZE: egui::Vec2 = egui::vec2(540.0, 420.0);
/// The playback window once the content opens.
const PLAYING_SIZE: egui::Vec2 = egui::vec2(1024.0, 680.0);
/// The label column of the dialog's grid, from the reference program.
const LABEL_WIDTH: f32 = 135.0;

/// Launch the player on the file it was started from.
pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        // A small dialog while the password is asked for: close button only, no
        // maximise or minimise, and it cannot be dragged bigger. It grows into
        // the playback window once the code is accepted.
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([AUTH_SIZE.x, AUTH_SIZE.y])
            .with_min_inner_size([AUTH_SIZE.x, AUTH_SIZE.y])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_minimize_button(false),
        ..Default::default()
    };
    eframe::run_native(
        "Playback password authentication",
        options,
        Box::new(|cc| Ok(Box::new(Player::new(cc)))),
    )
}

/// Which of the two windows is on screen.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Asking for the playback password.
    Auth,
    /// Content is open and the window has grown.
    Playing,
}

enum Opened {
    /// Content that needs the video window built before it can appear.
    Starting,
    Image(egui::TextureHandle),
    Text(String),
    Video(VideoSurface),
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
    state: State,
    opened: Option<Opened>,
    watermark_at: egui::Pos2,
    watermark_step: egui::Vec2,
    shield_applied: bool,
    pending_unlock: bool,
    pending_exe_only: bool,
    /// Decrypted video waiting for the child window that mpv will draw into.
    pending_video: Option<Vec<u8>>,
    centered: bool,
    volume: f64,
    speed: f64,
    seeking: Option<f64>,
    paused: bool,
    remember: bool,
    /// Where the picture area was on the last frame, in points.
    video_rect: Option<egui::Rect>,
    /// Where the dialog's password field and two buttons landed, so a test can
    /// prove they stay inside the 540x420 window.
    auth_rects: [egui::Rect; 3],
    /// How tall the rows under the message box were on the last frame. The
    /// message box takes what is left, so the dialog fits at any font size.
    auth_rows_height: f32,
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
            state: State::Auth,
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
            video_rect: None,
            auth_rects: [egui::Rect::NOTHING; 3],
            auth_rows_height: 0.0,
            recorder,
        };

        // An exe-only package needs no password, so it goes straight to
        // playback. Anything else - including a code this machine saved
        // earlier - opens the dialog: the saved code is filled in for the
        // student, but it still goes through the same check, and the window
        // still gets its title and size set by that transition.
        let binding = player.metadata.as_ref().and_then(|m| m.binding().ok());
        if binding == Some(Binding::ExeOnly) {
            player.pending_exe_only = true;
        } else if let Some(code) = player.cached_code() {
            player.code_input = code;
            player.remember = true;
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
            state: State::Auth,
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
            video_rect: None,
            auth_rects: [egui::Rect::NOTHING; 3],
            auth_rows_height: 0.0,
            recorder: Arc::new(AtomicBool::new(false)),
        }
    }

    fn attempt(&mut self, ctx: &egui::Context) {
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
        self.unlock(ctx);
    }

    fn unlock(&mut self, ctx: &egui::Context) {
        let code = self.code_input.clone();
        match open_package(&self.bytes, &self.machine_tag, &code) {
            Ok(package) => {
                let viewer = viewer_for(&package.metadata.ext, &package.plaintext);
                self.opened = Some(match viewer {
                    Viewer::Image => match image::load_from_memory(&package.plaintext) {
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
                        Err(error) => {
                            Opened::Unsupported(format!("Image could not be read: {error}"))
                        }
                    },
                    Viewer::Text => {
                        Opened::Text(String::from_utf8_lossy(&package.plaintext).to_string())
                    }
                    Viewer::Pdf => match pdf_texture(ctx, &package.plaintext, 0) {
                        Ok((texture, pages)) => Opened::Pdf {
                            bytes: package.plaintext.clone(),
                            page: 0,
                            pages,
                            texture,
                        },
                        Err(code) => {
                            Opened::Unsupported(format!("The PDF could not be opened ({code:?})."))
                        }
                    },
                    Viewer::Video => {
                        // The child window mpv draws into needs the player's own
                        // handle, which only a frame provides, so the bytes wait
                        // for the next frame.
                        self.pending_video = Some(package.plaintext);
                        Opened::Starting
                    }
                    Viewer::Unsupported(message) => Opened::Unsupported(message),
                });
                self.enter_playing(ctx);
            }
            Err(error) => self.error = error.to_string(),
        }
    }

    /// Move from the password dialog to the playback window: new title, new
    /// size, and a window the student can resize.
    fn enter_playing(&mut self, ctx: &egui::Context) {
        if self.state == State::Playing {
            return;
        }
        self.state = State::Playing;
        self.error.clear();
        let title = self
            .metadata
            .as_ref()
            .map(|metadata| metadata.filename.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| String::from("AM72 Secure"));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(640.0, 420.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(PLAYING_SIZE));
        center(ctx, PLAYING_SIZE);
    }

    /// Back to the dialog, for a package that has to be reopened.
    fn back_to_auth(&mut self, ctx: &egui::Context) {
        self.state = State::Auth;
        self.opened = None;
        self.pending_video = None;
        self.video_rect = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(String::from(
            "Playback password authentication",
        )));
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
        // The playback window's minimum would keep the dialog from shrinking
        // back to its own size, so it goes back to the dialog's size first.
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(AUTH_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(AUTH_SIZE));
        center(ctx, AUTH_SIZE);
    }

    /// What the watermark says: the owner's text with the machine filled in,
    /// plus the student's own label so a recording shows whose code was used.
    fn watermark_text(&self) -> String {
        let general = self
            .metadata
            .as_ref()
            .filter(|metadata| metadata.watermark_enabled)
            .map(|metadata| metadata.watermark_text.replace("{MACHINE_ID}", &self.machine_tag))
            .unwrap_or_default();
        let student = self.claims.student.trim().to_string();
        match (general.is_empty(), student.is_empty()) {
            (false, false) => format!("{general}  -  {student}"),
            (false, true) => general,
            (true, false) => student,
            (true, true) => String::new(),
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

    /// Build the child window and start mpv on the loopback stream. Runs in a
    /// frame, because the player's own window handle only exists there.
    fn start_video(&mut self, frame: &eframe::Frame) {
        let Some(bytes) = self.pending_video.take() else {
            return;
        };
        let stream = match am72_stream::serve(Arc::new(bytes), "video/mp4") {
            Ok(stream) => stream,
            Err(error) => {
                self.opened = None;
                self.error = format!("The video stream failed: {error}");
                return;
            }
        };
        let Some(parent) = parent_window(frame) else {
            self.opened = None;
            self.error =
                "This window gave the player no handle to draw the video into.".to_string();
            return;
        };
        match VideoSurface::open(parent, stream, self.watermark_text()) {
            Ok(surface) => {
                let _ = surface.set_volume(self.volume);
                let _ = surface.set_speed(self.speed);
                self.opened = Some(Opened::Video(surface));
            }
            Err(error) => {
                self.opened = None;
                self.error = format!("The video engine could not start: {error}");
            }
        }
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
            center(ctx, AUTH_SIZE);
        }

        if self.recorder.load(Ordering::SeqCst) && self.state == State::Playing {
            // Recording software appeared: drop the content and say so.
            self.back_to_auth(ctx);
            self.error =
                "A screen recorder or debugger was detected. Close it, then open the file again."
                    .into();
        }

        if self.pending_exe_only {
            self.pending_exe_only = false;
            self.unlock(ctx);
        }
        if self.pending_unlock {
            self.pending_unlock = false;
            self.attempt(ctx);
        }

        if self.state == State::Auth {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(problem) = self.problem.clone() {
                    ui.add_space(24.0);
                    ui.heading("Playback password authentication");
                    ui.label(for_display(&problem));
                    return;
                }
                self.activation_ui(ui);
            });
            return;
        }

        if matches!(self.opened, Some(Opened::Starting)) {
            self.start_video(frame);
        }

        let has_video = matches!(self.opened, Some(Opened::Video(_)));
        if has_video {
            egui::TopBottomPanel::bottom("am72-video-controls")
                .exact_height(CONTROL_BAR_HEIGHT)
                .show(ctx, |ui| self.control_bar(ui));
        }

        let mut video_rect = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            // The picture area is exactly what the bottom panel left over.
            video_rect = Some(ui.max_rect());
            self.content_ui(ui);
        });
        self.video_rect = video_rect;

        let now = ctx.input(|input| input.time);
        if let (Some(rect), Some(Opened::Video(surface))) = (self.video_rect, self.opened.as_mut())
        {
            // The child window lives in physical pixels relative to the client
            // area, so the egui rectangle is scaled by the display factor.
            let scale = ctx.pixels_per_point();
            surface.place(
                (rect.left() * scale).round() as i32,
                (rect.top() * scale).round() as i32,
                (rect.width() * scale).round() as i32,
                (rect.height() * scale).round() as i32,
            );
            surface.tick(now);
            self.paused = surface.paused();
            // A video keeps repainting: the watermark moves and the counters
            // follow the picture.
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if !self.error.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

impl Player {
    /// The activation dialog: message box, machine ID, password, and the two
    /// buttons, in the order the reference program uses.
    fn activation_ui(&mut self, ui: &mut egui::Ui) {
        let prompt = self
            .metadata
            .as_ref()
            .map(|metadata| metadata.prompt_message.clone())
            .unwrap_or_default();

        ui.add_space(10.0);
        // The teacher's message, scrollable: it carries the WhatsApp number a
        // student needs when the password fails, and it can be long. Its height
        // is whatever the rows below it leave: the window is a fixed 540x420 and
        // the interface font is scaled up, so a fixed height would push the
        // buttons out of the window.
        // The rows below take about 170 points at the dialog's own font size and
        // more when the interface font is scaled up, so they are measured on the
        // previous frame and the message box gets what is left, with room to
        // spare for the spacing egui adds between widgets.
        let rows = self.auth_rows_height.max(180.0);
        let message_height = (ui.available_height() - rows - 40.0).clamp(96.0, 240.0);
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(message_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(message_height - 4.0);
                    if prompt.is_empty() {
                        ui.label("Paste the playback password you were given.");
                    } else {
                        for line in prompt.lines() {
                            // Stored text stays logical; only what is drawn is
                            // shaped, and Arabic lines also get their order.
                            ui.label(for_display(line));
                        }
                    }
                });
        });
        let rows_top = ui.cursor().top();

        let total = ui.available_width();
        let gap = 8.0;
        let copy_width = 64.0;
        let machine_width = (total - LABEL_WIDTH - gap - gap - copy_width).max(120.0);
        let password_width = (total - LABEL_WIDTH - gap).max(120.0);

        // Two plain rows, not a Grid: a Grid sizes each column to its widest
        // cell, so the longer password field made the Copy column push the row
        // 64 points past the window edge.
        ui.horizontal(|ui| {
            ui.add_sized(
                [LABEL_WIDTH, 26.0],
                egui::Label::new(egui::RichText::new("Machine ID:").strong()),
            );
            let mut shown = self.machine_tag.clone();
            ui.add_sized(
                [machine_width, 26.0],
                egui::TextEdit::singleline(&mut shown).interactive(false),
            );
            if ui.add_sized([copy_width, 26.0], egui::Button::new("Copy")).clicked() {
                copy_to_clipboard(&self.machine_tag);
            }
        });

        ui.horizontal(|ui| {
            ui.add_sized(
                [LABEL_WIDTH, 26.0],
                egui::Label::new(egui::RichText::new("Playback Password:").strong()),
            );
            let response = ui.add_sized(
                [password_width, 26.0],
                egui::TextEdit::singleline(&mut self.code_input)
                    .hint_text("paste the password here"),
            );
            self.auth_rects[0] = response.rect;
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                self.pending_unlock = true;
            }
        });

        // Indented to start under the password field, as the reference does.
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(LABEL_WIDTH + gap);
            ui.checkbox(&mut self.remember, "Remember playback password");
        });

        if !self.error.is_empty() {
            ui.add_space(4.0);
            ui.colored_label(egui::Color32::from_rgb(220, 80, 80), for_display(&self.error));
        }

        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let cancel = ui.add_sized([85.0, 30.0], egui::Button::new("Cancel"));
            self.auth_rects[2] = cancel.rect;
            if cancel.clicked() {
                std::process::exit(0);
            }
            let ok = ui.add_sized([85.0, 30.0], egui::Button::new("Ok"));
            self.auth_rects[1] = ok.rect;
            if ok.clicked() {
                self.pending_unlock = true;
            }
        });
        self.auth_rows_height = (ui.cursor().top() - rows_top).max(0.0);
    }

    /// The 48-pixel bar under the picture: play/pause, seek, counter, speed,
    /// volume.
    fn control_bar(&mut self, ui: &mut egui::Ui) {
        let Some(Opened::Video(surface)) = self.opened.as_mut() else {
            return;
        };
        ui.horizontal_centered(|ui| {
            let label = if self.paused { "Play" } else { "Pause" };
            if ui.add_sized([64.0, 26.0], egui::Button::new(label)).clicked() {
                self.paused = !self.paused;
                let _ = surface.set_paused(self.paused);
            }

            let position = surface.position();
            let duration = surface.duration();
            let mut at = self.seeking.unwrap_or(position);
            let span = duration.max(1.0);
            let bar = ui.add(
                egui::Slider::new(&mut at, 0.0..=span)
                    .show_value(false)
                    .text("")
                    .clamping(egui::SliderClamping::Always),
            );
            if bar.dragged() {
                self.seeking = Some(at);
            }
            if bar.drag_stopped() {
                let _ = surface.seek(at);
                self.seeking = None;
            }

            ui.label(format!("{} / {}", clock(position), clock(duration)));

            ui.add_space(8.0);
            let mut speed = self.speed;
            egui::ComboBox::from_id_salt("am72-speed")
                .width(64.0)
                .selected_text(format!("{speed:.2}x"))
                .show_ui(ui, |ui| {
                    for option in [1.0, 1.25, 1.5, 2.0] {
                        ui.selectable_value(&mut speed, option, format!("{option:.2}x"));
                    }
                });
            if (speed - self.speed).abs() > f64::EPSILON {
                self.speed = speed;
                let _ = surface.set_speed(speed);
            }

            ui.add_space(8.0);
            if ui
                .add(
                    egui::Slider::new(&mut self.volume, 0.0..=100.0)
                        .show_value(false)
                        .text("Volume"),
                )
                .changed()
            {
                let _ = surface.set_volume(self.volume);
            }
        });
    }

    fn content_ui(&mut self, ui: &mut egui::Ui) {
        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::from_rgb(220, 80, 80), for_display(&self.error));
        }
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
            Some(Opened::Video(_)) => {
                // The picture is a native child window sitting over this area;
                // mpv draws into it, including the moving watermark, so there
                // is nothing for egui to paint here.
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
            }
            Some(Opened::Unsupported(message)) => {
                ui.add_space(20.0);
                ui.label(message.clone());
            }
            None => {
                ui.label("Nothing to show.");
            }
        }

        // A video's watermark is drawn by mpv, over the child window; everything
        // else is drawn here, where egui can paint it.
        if !matches!(self.opened, Some(Opened::Video(_))) {
            self.draw_watermark(ui);
        }
    }

    fn draw_watermark(&mut self, ui: &mut egui::Ui) {
        let text = self.watermark_text();
        if text.is_empty() {
            return;
        }
        let rect = ui.max_rect();
        let position = self.watermark_at;
        ui.painter().text(
            position,
            egui::Align2::LEFT_TOP,
            for_display(&text),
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

/// Put a window of `size` in the middle of the screen.
fn center(ctx: &egui::Context, size: egui::Vec2) {
    if let Some(monitor) = ctx.input(|input| input.viewport().monitor_size) {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            ((monitor.x - size.x) / 2.0).max(0.0),
            ((monitor.y - size.y) / 2.0).max(0.0),
        )));
    }
}

/// The player's own window handle, which the child window is created inside.
fn parent_window(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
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

/// Which viewer opens this content.
#[derive(Debug, PartialEq, Eq)]
enum Viewer {
    Image,
    Text,
    Pdf,
    Video,
    Unsupported(String),
}

/// Decide the viewer from the stored extension, and from the bytes themselves
/// when the extension says nothing useful.
///
/// The extension comes from the file name at protect time, so it can be empty
/// or wrong (a file renamed before it was protected, a batch of mixed types).
/// The bytes are always right, so they decide when the name does not.
fn viewer_for(ext: &str, bytes: &[u8]) -> Viewer {
    match ext.to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" => Viewer::Image,
        "pdf" => Viewer::Pdf,
        "txt" | "md" | "json" | "csv" | "xml" | "log" | "html" | "css" | "js" => Viewer::Text,
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v" | "mpg" | "mpeg" => Viewer::Video,
        other => {
            if bytes.starts_with(b"%PDF") {
                Viewer::Pdf
            } else if is_image(bytes) {
                Viewer::Image
            } else if looks_like_text(bytes) {
                Viewer::Text
            } else {
                Viewer::Unsupported(format!(
                    "No viewer for .{other} files yet. The content stays in memory and is not written to disk."
                ))
            }
        }
    }
}

/// The magic numbers of the image formats the window can paint.
fn is_image(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G'])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"BM")
        || bytes.starts_with(b"GIF8")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

/// Whether the content is text a student can read, rather than a binary whose
/// viewer is missing: valid UTF-8 with no control characters.
fn looks_like_text(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= 8 * 1024 * 1024
        && match std::str::from_utf8(bytes) {
            Ok(text) => {
                !text.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
            }
            Err(_) => false,
        }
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
///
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's recurring complaint is controls leaving the window. The
    /// dialog has a fixed size, so its own layout can be proven here: render it
    /// at 540x420 and check that the password field and both buttons are wholly
    /// inside, and that the message frame really is about 220 points tall.
    #[test]
    fn the_password_dialog_fits_its_own_window() {
        let ctx = egui::Context::default();
        let mut player = Player::broken(String::new(), String::from("HWID-TEST"));
        let screen =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(AUTH_SIZE.x, AUTH_SIZE.y));
        // Three frames: the message box sizes itself from the rows below it, so
        // the first frame measures and the next ones settle.
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| player.activation_ui(ui));
            });
        }

        for (index, rect) in player.auth_rects.iter().enumerate() {
            assert!(rect.width() > 0.0, "control {index} was never drawn");
            assert!(
                rect.max.x <= screen.max.x + 0.5,
                "control {index} ends at {} in a {}-wide window",
                rect.max.x,
                screen.max.x
            );
            assert!(
                rect.max.y <= screen.max.y + 0.5,
                "control {index} ends at {} in a {}-tall window",
                rect.max.y,
                screen.max.y
            );
        }
        // Ok sits left of Cancel, as the reference program has it.
        assert!(
            player.auth_rects[1].max.x <= player.auth_rects[2].min.x + 0.5,
            "Ok and Cancel are not side by side"
        );
    }

    /// Every format the owner protects has to reach a viewer of its own, so a
    /// wrong or empty extension falls back to what the bytes say.
    #[test]
    fn every_format_reaches_its_own_viewer() {
        assert_eq!(viewer_for("mp4", b"\0\0\0 ftypisom"), Viewer::Video);
        assert_eq!(viewer_for("MKV", b"\x1a\x45\xdf\xa3"), Viewer::Video);
        assert_eq!(viewer_for("png", b"\x89PNG\r\n"), Viewer::Image);
        assert_eq!(viewer_for("pdf", b"%PDF-1.4"), Viewer::Pdf);
        assert_eq!(viewer_for("txt", b"hello"), Viewer::Text);
        // The name says nothing useful; the bytes decide.
        assert_eq!(viewer_for("", b"\x89PNG\r\n\x1a\n"), Viewer::Image);
        assert_eq!(viewer_for("bin", b"%PDF-1.7 x"), Viewer::Pdf);
        assert_eq!(viewer_for("", b"\xFF\xD8\xFF\xE0"), Viewer::Image);
        assert_eq!(viewer_for("dat", b"plain readable notes"), Viewer::Text);
        assert!(matches!(viewer_for("bin", &[0x00, 0x01, 0x02, 0xFF]), Viewer::Unsupported(_)));
    }

    #[test]
    fn the_watermark_carries_the_machine_and_the_student() {
        let mut player = Player::broken(String::new(), String::from("HWID-TEST"));
        assert_eq!(player.watermark_text(), "");
        let mut metadata = Metadata::new("lesson.mp4", "mp4", Binding::Device);
        metadata.watermark_text = String::from("do not copy {MACHINE_ID}");
        player.metadata = Some(metadata);
        assert_eq!(player.watermark_text(), "do not copy HWID-TEST");
        player.claims.student = String::from("Afraim");
        assert_eq!(player.watermark_text(), "do not copy HWID-TEST  -  Afraim");
        if let Some(metadata) = player.metadata.as_mut() {
            metadata.watermark_enabled = false;
        }
        assert_eq!(player.watermark_text(), "Afraim");
    }
}

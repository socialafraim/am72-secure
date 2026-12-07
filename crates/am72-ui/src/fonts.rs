//! Fonts bundled into the applications.
//!
//! egui ships with Latin fonts only. Without an Arabic face the activation
//! message, the watermark and any Arabic document draw as empty boxes, so the
//! bundled Amiri face is appended to both font families: the Latin fonts stay
//! first and Amiri is used for the characters they do not have.

/// Install the bundled Arabic face on an egui context.
pub fn install_arabic_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("amiri".to_owned(), egui::FontData::from_static(am72_i18n::ARABIC_FONT_TTF));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.push("amiri".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

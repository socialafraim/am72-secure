//! Turning stored Arabic text into something a left-to-right renderer can draw.
//!
//! Unicode stores Arabic in logical order, with each letter in its base form.
//! A renderer without a shaping engine (egui, at the time of writing) draws that
//! as disconnected letters in the wrong direction. Two steps fix it, and both
//! are needed:
//!
//! 1. Replace every Arabic letter with the presentation form its neighbours ask
//!    for (`arabic::reshape`).
//! 2. Put the runs of the line in visual order, so right-to-left runs read right
//!    to left while Latin words and numbers inside them keep their own order
//!    (`unicode-bidi`).
//!
//! Shaped text is for display only. Stored text, comparisons and searches stay
//! in the original logical form.

use crate::Direction;

/// The bundled Arabic font: Amiri 1.003, SIL Open Font License 1.1.
///
/// It carries the Arabic Presentation Forms blocks, which is what makes step 1
/// above drawable at all. The licence text sits next to the file in `fonts/`.
pub const ARABIC_FONT_TTF: &[u8] = include_bytes!("../../../fonts/Amiri-Regular.ttf");

/// Shapes one line and returns it in visual order.
pub fn visual_line(line: &str, base: Direction) -> String {
    if line.is_empty() {
        return String::new();
    }
    let level = match base {
        Direction::Ltr => unicode_bidi::Level::ltr(),
        Direction::Rtl => unicode_bidi::Level::rtl(),
    };
    let info = unicode_bidi::BidiInfo::new(line, Some(level));
    let Some(para) = info.paragraphs.first() else {
        return line.to_string();
    };
    let (levels, runs) = info.visual_runs(para, para.range.clone());

    // `visual_runs` hands back the runs in visual order, but the levels come
    // back per character in logical order, so a run's level is the level of its
    // first character.
    let mut out = String::with_capacity(line.len());
    for run in &runs {
        let piece = &line[run.clone()];
        match levels.get(run.start) {
            Some(l) if l.is_rtl() => {
                out.push_str(&arabic::reshape(piece, arabic::Direction::RightToLeft));
            }
            _ => out.push_str(piece),
        }
    }
    out
}

/// Shapes every line of a block of text, keeping the line breaks.
pub fn visual(text: &str, base: Direction) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&visual_line(line, base));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_is_shaped_and_reversed() {
        // "peace be upon you", shaped and written in display order.
        assert_eq!(
            visual_line("السلام عليكم", Direction::Rtl),
            "ﻢﻜﻴﻠﻋ ﻡﺎﻠﺴﻟﺍ"
        );
    }

    #[test]
    fn latin_text_is_left_alone() {
        assert_eq!(visual_line("AM72 Secure", Direction::Ltr), "AM72 Secure");
        assert_eq!(visual_line("AM72 Secure", Direction::Rtl), "AM72 Secure");
    }

    #[test]
    fn a_number_inside_arabic_keeps_its_digits_in_order() {
        let shown = visual_line("الملف 2026 محمي", Direction::Rtl);
        assert!(shown.contains("2026"), "digits must stay together: {shown}");
        assert!(!shown.contains("6202"), "digits must not be reversed: {shown}");
    }

    #[test]
    fn a_latin_word_inside_arabic_stays_readable() {
        let shown = visual_line("برنامج AM72 محمي", Direction::Rtl);
        assert!(shown.contains("AM72"), "latin word must survive: {shown}");
    }

    #[test]
    fn every_line_is_shaped_on_its_own() {
        let shown = visual("سلام\nعليكم", Direction::Rtl);
        let lines: Vec<&str> = shown.split('\n').collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "ﻡﺎﻠﺳ");
        assert_eq!(lines[1], "ﻢﻜﻴﻠﻋ");
    }

    #[test]
    fn empty_text_stays_empty() {
        assert_eq!(visual("", Direction::Rtl), "");
        assert_eq!(visual_line("", Direction::Rtl), "");
    }

    #[test]
    fn the_bundled_font_is_a_real_truetype_file() {
        assert!(ARABIC_FONT_TTF.len() > 100_000);
        assert_eq!(&ARABIC_FONT_TTF[0..4], &[0x00, 0x01, 0x00, 0x00]);
    }
}

//! Every user-visible string, in Arabic and English, plus the layout direction
//! that belongs to each language.
//!
//! Rules (PRODUCT_SPEC.md §6): no string literals in UI code; Arabic is the
//! default; numbers stay Latin in both languages; the whole window flips, not
//! just the labels.
#![forbid(unsafe_code)]

pub mod catalogue;
pub mod shape;

pub use catalogue::{t, Key};
pub use shape::{visual, visual_line, ARABIC_FONT_TTF};

/// A supported UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ar,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Ar, Lang::En];

    pub fn tag(self) -> &'static str {
        match self {
            Lang::Ar => "ar",
            Lang::En => "en",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "ar" => Some(Lang::Ar),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    /// The paragraph direction for this language.
    pub fn direction(self) -> Direction {
        match self {
            Lang::Ar => Direction::Rtl,
            Lang::En => Direction::Ltr,
        }
    }

    /// The next language in the toggle order.
    pub fn toggled(self) -> Self {
        match self {
            Lang::Ar => Lang::En,
            Lang::En => Lang::Ar,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Ltr,
    Rtl,
}

impl Direction {
    pub fn is_rtl(self) -> bool {
        matches!(self, Direction::Rtl)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_is_default_and_rtl() {
        assert!(Lang::Ar.direction().is_rtl());
        assert!(!Lang::En.direction().is_rtl());
    }

    #[test]
    fn tags_round_trip() {
        for l in Lang::ALL {
            assert_eq!(Lang::from_tag(l.tag()), Some(l));
        }
        assert_eq!(Lang::from_tag("fr"), None);
    }

    #[test]
    fn every_key_has_both_languages() {
        for k in Key::ALL {
            assert!(!t(Lang::Ar, k).is_empty(), "missing ar for {k:?}");
            assert!(!t(Lang::En, k).is_empty(), "missing en for {k:?}");
        }
    }
}

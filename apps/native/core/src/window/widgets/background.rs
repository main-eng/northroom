//! What a widget stands on, as the person has it. It is the pin's and not the page's: the file is
//! left as it is, and the same page in a tab keeps its own.

use serde::{Deserialize, Serialize};

/// The longest a background of the person's own is, in bytes: room for a gradient of many
/// colours, and for a small picture written out in it.
const MOST: usize = 16 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Background {
    /// As the theme and the page have it: glass over a living picture, the theme's panel without
    /// one, and whatever the page paints over that.
    #[default]
    Theme,
    /// The theme's glass, whatever the page paints. Without a living picture it is the panel.
    Glass,
    /// The theme's panel colour, which nothing shows through.
    Solid,
    /// Nothing: what the page says stands on Home itself.
    Clear,
    /// Any CSS background: a colour, a gradient, a picture beside the page.
    Own(String),
}

impl Background {
    /// Those with a name, as they are written down and as a menu lists them.
    pub const NAMED: [(&'static str, Self); 4] = [
        ("theme", Self::Theme),
        ("glass", Self::Glass),
        ("solid", Self::Solid),
        ("none", Self::Clear),
    ];

    /// `None` for one that is too long to keep.
    pub fn read(said: &str) -> Option<Self> {
        let said = said.trim();
        if said.is_empty() {
            return Some(Self::Theme);
        }
        let named = Self::NAMED
            .into_iter()
            .find(|(name, _)| said.eq_ignore_ascii_case(name));
        match named {
            Some((_, background)) => Some(background),
            None => (said.len() <= MOST).then(|| Self::Own(said.to_owned())),
        }
    }

    pub fn written(&self) -> &str {
        match self {
            Self::Theme => "theme",
            Self::Glass => "glass",
            Self::Solid => "solid",
            Self::Clear => "none",
            Self::Own(css) => css,
        }
    }

    pub fn is_theme(&self) -> bool {
        *self == Self::Theme
    }

    /// Whether it stands on glass where the theme has any.
    pub fn on_glass(&self) -> bool {
        matches!(self, Self::Theme | Self::Glass)
    }
}

impl From<String> for Background {
    /// One that can't be read costs the person no more than itself.
    fn from(kept: String) -> Self {
        Self::read(&kept).unwrap_or_default()
    }
}

impl From<Background> for String {
    fn from(background: Background) -> Self {
        background.written().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_background_is_read_as_it_is_written() {
        for (name, background) in Background::NAMED {
            assert_eq!(background.written(), name);
            assert_eq!(Background::read(name), Some(background));
        }
        assert_eq!(Background::read(" None "), Some(Background::Clear));
        assert_eq!(Background::read(""), Some(Background::Theme));
        let own = "linear-gradient(#fff, #000)";
        assert_eq!(Background::read(own), Some(Background::Own(own.into())));
        assert_eq!(Background::read(&"a".repeat(MOST + 1)), None);
    }
}

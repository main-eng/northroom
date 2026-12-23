//! What a web page asks the person (`alert`, `confirm` and `prompt`), which holds the page still
//! until it is answered. It is drawn over the page and not over the window: the rest of the app
//! goes on, another tab can be used meanwhile, and a page that asks again and again holds only
//! itself, until its tab is closed.

use crate::board::Frame;
use crate::dialog::layout::{self, Asked, AskedLayout, Measure};
use crate::menus::Buttons;
use crate::strings::{self, key};

/// What a page asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    /// To be read (`alert`).
    Nothing,
    /// A yes or a no (`confirm`).
    YesOrNo,
    /// Words (`prompt`).
    Words,
}

/// Something a page asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// Which it is of those its tab was asked: an answer names it.
    pub number: u64,
    pub wants: Wants,
    /// The host of the page, or of the frame in it, that asks; empty when it has none.
    pub site: String,
    pub words: String,
    /// What the field holds, when it wants words: what the page gave, until the person types.
    pub given: String,
    /// The person has typed in the field.
    pub typed: bool,
}

/// The name over what a page asks: who asks it, so that a page can't pass for the app.
pub fn title(site: &str, language: &str) -> String {
    if site.is_empty() {
        return strings::text(language, key::WEB_SAYS_PAGE).to_owned();
    }
    strings::text(language, key::WEB_SAYS).replace("{site}", site)
}

/// `title` within `room`. A host too long for it loses its start: its end says whose it is, and
/// its start can be made to read as another site's.
pub fn title_within(site: &str, language: &str, room: f64, measure: &mut Measure) -> String {
    let whole = title(site, language);
    let mut fits = |title: &str| measure(title, layout::TITLE_FONT) <= room;
    if site.is_empty() || fits(&whole) {
        return whole;
    }
    let cut = |at: usize| title(&format!("\u{2026}{}", &site[at..]), language);
    let starts: Vec<usize> = site.char_indices().map(|(at, _)| at).skip(1).collect();
    let at = starts.partition_point(|&at| !fits(&cut(at)));
    cut(starts.get(at).copied().unwrap_or(site.len()))
}

/// Lays `question` out over the page at `page`, in window points from the page's own corner.
pub fn lay_out(question: &Question, page: Frame) -> AskedLayout {
    let language = crate::ffi::interface_language();
    let measure = &mut crate::text::typeset::width;
    let room = layout::asked_room(page.width);
    let asked = Asked {
        title: &title_within(&question.site, language, room, measure),
        words: &question.words,
        typed: question.wants == Wants::Words,
        buttons: Buttons {
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
            action: strings::text(language, key::UPDATE_OK),
        },
        cancels: question.wants != Wants::Nothing,
    };
    layout::asked(&asked, page.width, page.height, measure)
}

//! What a web page asks the person (`alert`, `confirm` and `prompt`), which holds the page still
//! until it is answered. It is drawn over the page and not over the window: the rest of the app
//! goes on, another tab can be used meanwhile, and a page that asks again and again holds only
//! itself, until its tab is closed.

use crate::board::Frame;
use crate::dialog::layout::{self, Asked, AskedLayout};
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
    /// What the field holds at first, when it wants words.
    pub given: String,
}

/// The name over what a page asks: who asks it, so that a page can't pass for the app.
pub fn title(site: &str, language: &str) -> String {
    if site.is_empty() {
        return strings::text(language, key::WEB_SAYS_PAGE).to_owned();
    }
    strings::text(language, key::WEB_SAYS).replace("{site}", site)
}

/// Lays `question` out over the page at `page`, in window points from the page's own corner.
pub fn lay_out(question: &Question, page: Frame) -> AskedLayout {
    let language = crate::ffi::interface_language();
    let asked = Asked {
        title: &title(&question.site, language),
        words: &question.words,
        typed: question.wants == Wants::Words,
        buttons: Buttons {
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
            action: strings::text(language, key::UPDATE_OK),
        },
        cancels: question.wants != Wants::Nothing,
    };
    layout::asked(
        &asked,
        page.width,
        page.height,
        &mut crate::text::typeset::width,
    )
}

//! A file with no dedicated view, shown the way Finder's Quick Look shows it. The core decides
//! what shows and where (`nr_details_load`, `details_layout`). A picture, video or sound shows
//! alone, as large as the pane allows, beside the sidebar or filling the tab (on black,
//! `NrWindowLayout::details_fills`). Any other file shows its system thumbnail or kind glyph
//! above its name, kind and size, with a button under them (`details::button`): it opens the
//! file in its own application, or puts on the theme the file is, as a double click on its row
//! does. A press on its row shows the file, as a press on any row does, and starts nothing.
//!
//! Edit ▸ Copy and a right click's menu copy a picture as a picture, to paste elsewhere.
//!
//! Video and sound play in the core's preview. Its player (`preview`) sits where the layout puts
//! the media (`Layout::media`), laid out again at the video's own size once it opens.

use super::preview::Player;
use super::{Ask, Screen};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Render, Styled,
    Window, canvas, point, prelude::FluentBuilder, px, size,
};
use kit::controls::button::{Button, Look, Pressed, Words};
use kit::controls::input::Copy;
use kit::controls::{Drawn, Frame, at_window_frames, placed};
use kit::core::{text, zeroed};
use kit::icons::{self, Glyph};
use kit::lists::thumbs;
use kit::nr::*;
use kit::platform::{COPIES_PICTURES, copy_picture};
use kit::theme::{Token, color};
use northroom_core::app_ffi::open_details_file;
use northroom_core::preview::details::{Layout, Media};

pub struct Details {
    focus: FocusHandle,
    frame: Bounds<Pixels>,
    /// The file shown (`nr_details_load`), where it is now, its glyph, and what the pane shows of
    /// it.
    id: String,
    path: String,
    /// The file's size and when it was last written, as last loaded.
    written: Option<(u64, Option<std::time::SystemTime>)>,
    glyph: Option<Glyph>,
    shows: NrDetailsShows,
    /// The file plays in the core's preview, with the player at the media's place.
    pub plays: bool,
    picture_pixels: u32,
    /// Opened to fill the tab.
    fills: bool,
    /// The playing video or sound, at the media's place.
    player: Option<Entity<Player>>,
    /// Opens the file elsewhere, or puts on the theme it is, and what it says; empty for none.
    button: Option<Entity<Button>>,
    button_says: String,
}

impl Details {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            frame: Bounds::default(),
            id: String::new(),
            path: String::new(),
            written: None,
            glyph: None,
            shows: NrDetailsShows::Glyph,
            plays: false,
            picture_pixels: 0,
            fills: false,
            player: None,
            button: None,
            button_says: String::new(),
        }
    }

    /// The decoded picture, once ready.
    fn picture(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        match self.shows {
            NrDetailsShows::Picture => thumbs::picture(&self.id, self.picture_pixels, false),
            NrDetailsShows::SystemPicture => thumbs::system_picture(&self.id, self.picture_pixels),
            NrDetailsShows::Glyph | NrDetailsShows::Video | NrDetailsShows::Sound => None,
        }
    }

    /// The pane laid out for its size, with the picture or video at its known size.
    fn laid(
        &self,
        picture: Option<&std::sync::Arc<gpui::RenderImage>>,
        cx: &App,
    ) -> Option<Layout> {
        let video = self
            .player
            .as_ref()
            .and_then(|player| player.read(cx).video_size());
        let media = match (self.shows, picture) {
            (NrDetailsShows::Video, _) => video.map_or(Media::Unknown, |(w, h)| Media::Sized(w, h)),
            (_, Some(image)) => {
                let size = image.size(0);
                Media::Sized(f64::from(size.width.0), f64::from(size.height.0))
            }
            (NrDetailsShows::Picture, None)
                if thumbs::picture_unreadable(&self.id, self.picture_pixels) =>
            {
                Media::Unreadable
            }
            _ => Media::Unknown,
        };
        details_layout(
            f64::from(self.frame.size.width),
            f64::from(self.frame.size.height),
            media,
            self.fills,
        )
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let picture = self.picture();
        let Some(laid) = self.laid(picture.as_ref(), cx) else {
            return;
        };
        let origin = self.frame.origin;
        if laid.fills {
            // Paint around the video so it shows through the hole the player cut.
            kit::hosted::paint_around(window, self.frame, gpui::black());
        }
        if !self.plays
            && let (Some(image), Some(media)) = (picture, laid.media)
        {
            let at = media.at(origin);
            let _ = window.paint_image(at, at, Default::default(), image, 0, false);
        }
        if let (Some(place), Some(glyph)) = (laid.glyph, self.glyph) {
            icons::draw(
                window,
                cx,
                glyph,
                place.at(origin),
                color(Token::Foreground),
            );
        }
        for line in &laid.words {
            line.draw(window, cx, point(origin.x, origin.y), None);
        }
    }
}

impl Details {
    /// Stops what plays and, when `loaded` is a file that plays, opens its player. `another`
    /// says the file is not the one shown before.
    fn open_player(
        &mut self,
        loaded: &NrDetails,
        another: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Stop the current one before the next opens.
        self.player = None;
        if loaded.plays {
            let (path, video, bytes) = (
                text(&loaded.path),
                loaded.shows == NrDetailsShows::Video,
                loaded.file_bytes,
            );
            self.player = Some(cx.new(|cx| Player::open(&path, video, bytes, window, cx)));
            // Opened from its card's play button, so it plays at once.
            if another && nr_opened_takes_play() {
                nr_preview_play();
            }
        }
    }
}

/// Between the words under the file and its button.
const BUTTON_GAP: f32 = 16.0;

impl Details {
    /// Gives the file shown the button that says `title`, or none when that is empty.
    fn offer_button(&mut self, title: String, cx: &mut Context<Self>) {
        if self.button_says == title {
            return;
        }
        self.button_says.clone_from(&title);
        self.button = (!title.is_empty()).then(|| {
            let words = Words::Title {
                title,
                icon: None,
                inset: 10.0,
            };
            let button = cx.new(|_| Button::new(Look::Primary, words));
            cx.subscribe(&button, |_, _, _: &Pressed, cx| {
                open_details_file();
                // The window takes the file to open as it catches up.
                cx.emit(Ask::Changed);
            })
            .detach();
            button
        });
    }

    /// Places the button in the middle, under the last of the words.
    fn place_button(&self, laid: Option<&Layout>, cx: &mut Context<Self>) {
        let Some((button, line)) = self
            .button
            .as_ref()
            .zip(laid.and_then(|laid| laid.words.last()))
        else {
            return;
        };
        let under = line.frame.at(self.frame.origin).bottom() + px(BUTTON_GAP);
        let middle = self.frame.center().x;
        button.update(cx, |button, cx| {
            let (width, height) = button.size();
            let frame = Bounds::new(
                point(middle - px(width / 2.0), under),
                size(px(width), px(height)),
            );
            if button.frame != frame {
                button.place(frame, cx);
            }
        });
    }
}

impl EventEmitter<Ask> for Details {}

impl Screen for Details {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut loaded: NrDetails = zeroed();
        // SAFETY: storage for one `NrDetails`.
        if !unsafe { nr_details_load(&mut loaded) } {
            return;
        }
        let (id, path) = (text(&loaded.id), text(&loaded.path));
        // The same file written since it was last read (turned, or changed by an agent) is
        // read again, as a different file is.
        let written = std::fs::metadata(&path)
            .ok()
            .map(|stat| (stat.len(), stat.modified().ok()));
        let rewritten = id == self.id && written != self.written;
        if rewritten {
            thumbs::forget(&id);
        }
        // A film that has come from another computer is the same file, and plays from now on.
        if id != self.id || rewritten || loaded.shows != self.shows {
            self.open_player(&loaded, id != self.id, window, cx);
        }
        self.path = path;
        self.offer_button(text(&loaded.button), cx);
        self.written = written;
        self.id = id;
        self.glyph = icons::named(&text(&loaded.glyph));
        self.shows = loaded.shows;
        self.plays = loaded.plays;
        self.picture_pixels = loaded.picture_pixels;
        cx.notify();
    }

    fn place(&mut self, frame: Bounds<Pixels>, laid: &NrWindowLayout, cx: &mut Context<Self>) {
        let fills = !laid.beside;
        if self.frame != frame || self.fills != fills {
            self.frame = frame;
            self.fills = fills;
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, _: &App) {
        if self.focus.is_focused(window) {
            probe.keys = "DetailsView".to_owned();
        }
    }
}

/// A picture is copied.
impl Details {
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        copy_picture(&self.path, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.platform && event.keystroke.key == "c" {
            self.copy(&Copy, window, cx);
            cx.stop_propagation();
        }
    }

    /// A right click on the picture opens its menu.
    fn right_click(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let laid = self.laid(self.picture().as_ref(), cx);
        let shown = laid
            .and_then(|laid| laid.media)
            .map(|media| media.at(self.frame.origin));
        if shown.is_some_and(|shown| kit::core::contains(&shown, event.position)) {
            kit::text_menu::open_picture(self.path.clone(), event.position, window, cx);
        }
    }
}

impl Render for Details {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let details = cx.entity();
        let picture = self.picture();
        let copies = COPIES_PICTURES && self.shows == NrDetailsShows::Picture && picture.is_some();
        let laid = self.laid(picture.as_ref(), cx);
        self.place_button(laid.as_ref(), cx);
        let media = laid
            .and_then(|laid| laid.media)
            .map(|media| media.at(self.frame.origin));
        if let (Some(player), Some(media)) = (&self.player, media) {
            player.update(cx, |player, cx| player.place(media, cx));
        }
        // The player and the button draw in window points.
        let player = self.player.clone();
        let player = player.map(|player| at_window_frames(self.frame).child(player));
        let button = self.button.clone();
        let button = button.map(|button| at_window_frames(self.frame).child(button));
        placed("details", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .when(copies, |pane| {
                pane.on_action(cx.listener(Self::copy))
                    .on_key_down(cx.listener(Self::key_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::right_click))
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        details.update(cx, |details, cx| details.paint(window, cx))
                    },
                )
                .size_full(),
            )
            .children(player)
            .children(button)
    }
}

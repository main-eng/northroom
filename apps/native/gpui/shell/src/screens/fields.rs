//! What a file says about itself, as a form: a sound's tags, a font's names, a film's title.
//! The core reads the file's labelled lines and says where each label and value sit
//! (`source::fields`); each value is a text field. Return, Tab or leaving a field keeps what
//! it says, which the core writes to the file at once (ADR-0015). A value the file cannot
//! hold stays in its field, marked, until it is changed or Escape puts the old one back. ⌘Z
//! takes back the last change kept and ⇧⌘Z makes it again.

use super::{Ask, Screen};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, Styled, Subscription, Window,
    canvas, point, px,
};
use kit::controls::input::{Command as FieldKey, Committed, Field, Ground, Keys, Redo, Undo};
use kit::controls::{Frame, at_window_frames, placed};
use kit::draw::fill;
use kit::nr::*;
use kit::text::{draw_line, width};
use kit::theme::{Face, Token, color};
use northroom_core::source::ffi::{
    source_field_refusal, source_field_set, source_fields, source_redo, source_undo,
};
use northroom_core::source::fields::rows;

/// A label's and a value's text.
const SIZE: f32 = 13.0;
const LABEL_WEIGHT: f32 = 500.0;
const VALUE_WEIGHT: f32 = 400.0;
/// The reason under the form when the file refused a value: its size, line and gap.
const NOTE_SIZE: f32 = 12.0;
const NOTE_LINE: f32 = 18.0;
const NOTE_GAP: f32 = 8.0;
/// The space between a value field's edge and its text.
const VALUE_INSET: f32 = 9.0;

/// One field of the form: its label, what the file says, and the text field typed in.
struct Row {
    label: String,
    kept: String,
    /// Whether the file refused what the field says.
    refused: bool,
    field: Entity<Field>,
    _heard: [Subscription; 2],
}

pub struct Fields {
    focus: FocusHandle,
    frame: Bounds<Pixels>,
    rows: Vec<Row>,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut fields = Self {
            focus: cx.focus_handle(),
            frame: Bounds::default(),
            rows: Vec::new(),
        };
        fields.reload(window, cx);
        fields
    }

    fn row(
        index: usize,
        label: String,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Row {
        let field = cx.new(|cx| {
            let mut field = Field::new(&label, &value, window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Dialog { wrong: false };
            field.face = Face::sans(SIZE, VALUE_WEIGHT);
            field
        });
        let keys = cx.subscribe_in(
            &field,
            window,
            move |form: &mut Self, field, key: &FieldKey, window, cx| match key {
                FieldKey::Return => form.keep(index, cx),
                FieldKey::Tab => {
                    form.keep(index, cx);
                    form.focus_row(index + 1, window, cx);
                }
                FieldKey::BackTab => {
                    form.keep(index, cx);
                    form.focus_row(index + form.rows.len() - 1, window, cx);
                }
                FieldKey::Escape => {
                    let kept = form.rows[index].kept.clone();
                    form.rows[index].refused = false;
                    field.update(cx, |field, cx| {
                        field.set_content(&kept, cx);
                        field.ground = Ground::Dialog { wrong: false };
                    });
                    cx.notify();
                }
            },
        );
        let left = cx.subscribe_in(
            &field,
            window,
            move |form: &mut Self, _, _: &Committed, _, cx| form.keep(index, cx),
        );
        Row {
            label,
            kept: value,
            refused: false,
            field,
            _heard: [keys, left],
        }
    }

    /// Moves the keys to field `index`, counted round: past the last is the first.
    fn focus_row(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(index % self.rows.len().max(1)) {
            row.field.update(cx, |field, cx| field.focus(window, cx));
        }
    }

    /// Writes what field `index` says to the file when it changed. A value the file cannot
    /// hold stays in the field, marked.
    fn keep(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get_mut(index) else {
            return;
        };
        let said = row.field.read(cx).editing.content.clone();
        let wrong = said != row.kept && !source_field_set(index, &said);
        if !wrong {
            row.kept = said;
        }
        row.refused = wrong;
        row.field.update(cx, |field, cx| {
            field.ground = Ground::Dialog { wrong };
            cx.notify();
        });
    }

    /// Reads the file's fields again after a change was taken back or made again.
    fn stepped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rows.clear();
        self.reload(window, cx);
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if source_undo().is_some() {
            self.stepped(window, cx);
        }
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if source_redo().is_some() {
            self.stepped(window, cx);
        }
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        fill(window, self.frame, color(Token::PanelSheet));
        let face = Face::sans(SIZE, LABEL_WEIGHT);
        let view_width = f64::from(self.frame.size.width);
        let placed = rows(view_width, self.rows.len());
        for (row, place) in self.rows.iter().zip(placed) {
            let label = place.label.at(self.frame.origin);
            let right = f32::from(label.origin.x + label.size.width);
            draw_line(
                window,
                cx,
                &row.label,
                face,
                color(Token::MutedForeground),
                right - width(&row.label, face),
                f32::from(label.origin.y),
                f32::from(label.size.height),
                f32::MAX,
                None,
            );
        }
        // The reason sits under the form, where no row's field covers it.
        let refused = self.rows.iter().any(|row| row.refused);
        if let (true, Some(last)) = (refused, rows(view_width, self.rows.len()).last()) {
            let under = last.value.at(self.frame.origin);
            draw_line(
                window,
                cx,
                source_field_refusal(),
                Face::sans(NOTE_SIZE, VALUE_WEIGHT),
                color(Token::Destructive),
                f32::from(under.origin.x),
                f32::from(under.origin.y + under.size.height) + NOTE_GAP,
                NOTE_LINE,
                f32::MAX,
                None,
            );
        }
    }
}

impl EventEmitter<Ask> for Fields {}

impl Screen for Fields {
    /// Reads the file's fields from the core. A file something else rewrote shows what it
    /// says now; a field being typed in keeps what is typed.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = source_fields().unwrap_or_default();
        let same = read.len() == self.rows.len()
            && read
                .iter()
                .zip(&self.rows)
                .all(|(field, row)| field.label == row.label && field.value == row.kept);
        if same {
            return;
        }
        self.rows = read
            .into_iter()
            .enumerate()
            .map(|(index, field)| Self::row(index, field.label, field.value, window, cx))
            .collect();
        cx.notify();
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    fn keys(&self, cx: &App) -> Option<FocusHandle> {
        Some(
            self.rows
                .first()
                .map_or_else(|| self.focus.clone(), |row| row.field.focus_handle(cx)),
        )
    }

    fn probe(&self, probe: &mut Probe, window: &Window, cx: &App) {
        let within = self.focus.is_focused(window)
            || self
                .rows
                .iter()
                .any(|row| row.field.read(cx).is_focused(window));
        if within {
            probe.keys = "FieldsFileView".to_owned();
        }
    }
}

impl Render for Fields {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = cx.entity();
        let placed_rows = rows(f64::from(self.frame.size.width), self.rows.len());
        for (row, place) in self.rows.iter().zip(placed_rows) {
            let frame = place.value.at(self.frame.origin);
            let words = Bounds {
                origin: point(frame.origin.x + px(VALUE_INSET), frame.origin.y),
                size: gpui::size(
                    (frame.size.width - px(2.0 * VALUE_INSET)).max(px(0.0)),
                    frame.size.height,
                ),
            };
            row.field
                .update(cx, |field, cx| field.place(frame, words, cx));
        }
        let fields: Vec<Entity<Field>> = self.rows.iter().map(|row| row.field.clone()).collect();
        placed("fields", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, cx| form.update(cx, |form, cx| form.paint(window, cx)),
                )
                .size_full(),
            )
            .child(at_window_frames(self.frame).children(fields))
    }
}

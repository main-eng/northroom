//! The system's window, that much smaller or larger to GPUI than it is, as its text is drawn
//! larger or smaller (`super`). What is measured in the window goes through `inside` on its way
//! in and is multiplied on its way out. The window's own place on the screen stays in the
//! system's points, and everything else is passed on as it is.

use super::{fit, inside, inside_size, now, outside, outside_point};
use futures::channel::oneshot;
use gpui::{
    A11yCallbacks, Bounds, Capslock, Corners, Decorations, DispatchEventResult,
    ExternalDragPayload, FileDropEvent, GpuSpecs, Modifiers, MouseButton, MouseMoveEvent, Pixels,
    PlatformAtlas, PlatformDisplay, PlatformInput, PlatformInputHandler, PlatformWindow, Point,
    PromptButton, PromptLevel, RequestFrameOptions, ResizeEdge, Result, Scene, ScrollDelta, Size,
    SystemWindowTab, TextInputConfiguration, TextInputStateChange, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowControls, WindowDecorations,
    WindowInsets, WindowVisibility,
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

pub(super) struct Zoomed(Box<dyn PlatformWindow>);

impl Zoomed {
    pub(super) fn new(window: Box<dyn PlatformWindow>) -> Self {
        fit(window.content_size());
        Self(window)
    }
}

/// `input` where it is in the app's points. A trackpad's travel shrinks with them, so what is
/// under the fingers keeps up with them; a wheel's clicks are counted, not measured.
fn taken_in(mut input: PlatformInput) -> PlatformInput {
    let place = |at: &mut Point<Pixels>| *at = inside(*at);
    match &mut input {
        PlatformInput::MouseDown(event) => place(&mut event.position),
        PlatformInput::MouseUp(event) => place(&mut event.position),
        PlatformInput::MousePressure(event) => place(&mut event.position),
        PlatformInput::MouseMove(event) => place(&mut event.position),
        PlatformInput::MouseExited(event) => place(&mut event.position),
        PlatformInput::Pinch(event) => place(&mut event.position),
        PlatformInput::Scroll(event) => {
            place(&mut event.position);
            if let ScrollDelta::Pixels(travel) = &mut event.delta {
                place(travel);
            }
        }
        PlatformInput::FileDrop(
            FileDropEvent::Entered { position, .. }
            | FileDropEvent::Pending { position }
            | FileDropEvent::Submit { position },
        ) => place(position),
        PlatformInput::Touch(event) => {
            place(&mut event.position);
            event.predicted_position.as_mut().map(place);
        }
        PlatformInput::LongPress(event) => {
            place(&mut event.start_position);
            place(&mut event.position);
        }
        PlatformInput::TouchDrag(event) => {
            place(&mut event.start_position);
            place(&mut event.position);
        }
        PlatformInput::BackGesture(event) => place(&mut event.start_position),
        PlatformInput::KeyDown(_)
        | PlatformInput::KeyUp(_)
        | PlatformInput::ModifiersChanged(_)
        | PlatformInput::FileDrop(FileDropEvent::Exited | FileDropEvent::Ended) => {}
    }
    input
}

impl HasWindowHandle for Zoomed {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for Zoomed {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.0.display_handle()
    }
}

/// `platform::passed_on`, for the window's functions.
macro_rules! passed_on {
    ($($(#[$on:meta])* fn $name:ident(&self $(, $value:ident: $kind:ty)*) $(-> $gives:ty)?;)*) => {
        $($(#[$on])* fn $name(&self $(, $value: $kind)*) $(-> $gives)? {
            self.0.$name($($value),*)
        })*
    };
}

macro_rules! passed_on_to_change {
    ($(fn $name:ident(&mut self $(, $value:ident: $kind:ty)*) $(-> $gives:ty)?;)*) => {
        $(fn $name(&mut self $(, $value: $kind)*) $(-> $gives)? {
            self.0.$name($($value),*)
        })*
    };
}

impl PlatformWindow for Zoomed {
    fn content_size(&self) -> Size<Pixels> {
        inside_size(self.0.content_size())
    }

    fn visual_viewport_bounds(&self) -> Bounds<Pixels> {
        let shown = self.0.visual_viewport_bounds();
        Bounds::new(inside(shown.origin), inside_size(shown.size))
    }

    fn scale_factor(&self) -> f32 {
        self.0.scale_factor() * now()
    }

    fn mouse_position(&self) -> Point<Pixels> {
        inside(self.0.mouse_position())
    }

    fn modifiers(&self) -> Modifiers {
        crate::keys::as_is(&self.0.modifiers())
    }

    fn resize(&mut self, size: Size<Pixels>) {
        self.0.resize(size.map(|side| side * now()));
    }

    fn on_input(&self, mut callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.0.on_input(Box::new(move |input| {
            let input = crate::keys::taken_in(taken_in(input));
            if let Some(moved) = moved_in(&input) {
                callback(moved);
            }
            callback(input)
        }));
    }

    /// The text size is fitted to the window again before GPUI reads how large it is.
    fn on_resize(&self, mut callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.on_resize(Box::new(move |size, scale| {
            fit(size);
            callback(inside_size(size), scale * now());
        }));
    }

    fn show_window_menu(&self, position: Point<Pixels>) {
        self.0.show_window_menu(outside_point(position));
    }

    fn set_exclusive_zone(&self, zone: Pixels) {
        self.0.set_exclusive_zone(zone * now());
    }

    fn set_input_region(&self, region: Option<&[Bounds<Pixels>]>) {
        let region: Option<Vec<_>> =
            region.map(|region| region.iter().map(|each| outside(*each)).collect());
        self.0.set_input_region(region.as_deref());
    }

    fn set_client_inset(&self, inset: Pixels) {
        self.0.set_client_inset(inset * now());
    }

    fn set_client_corner_radii(&self, radii: Corners<Pixels>) {
        self.0
            .set_client_corner_radii(radii.map(|radius| *radius * now()));
    }

    /// Fills the screen with the window, or gives it back the size it had. On Windows GPUI's own
    /// only fills it.
    fn zoom(&self) {
        #[cfg(target_os = "windows")]
        if self.0.is_maximized() {
            return crate::platform::give_back_size(self.0.get_raw_handle());
        }
        self.0.zoom();
    }

    /// Does what the system's setting says on a Mac. GPUI does nothing elsewhere, where a title
    /// bar pressed twice zooms the window.
    fn titlebar_double_click(&self, is_resizable: bool, is_minimizable: bool) {
        if cfg!(target_os = "macos") {
            self.0.titlebar_double_click(is_resizable, is_minimizable);
        } else {
            self.zoom();
        }
    }

    /// Has the window follow the pointer until it is let go. GPUI does nothing on Windows.
    fn start_window_move(&self) {
        #[cfg(target_os = "windows")]
        crate::platform::move_with_pointer(self.0.get_raw_handle());
        #[cfg(not(target_os = "windows"))]
        self.0.start_window_move();
    }

    passed_on! {
        fn bounds(&self) -> Bounds<Pixels>;
        fn is_maximized(&self) -> bool;
        fn window_bounds(&self) -> WindowBounds;
        fn inner_window_bounds(&self) -> WindowBounds;
        fn on_visual_viewport_changed(&self, callback: Box<dyn FnMut()>);
        fn prepare_frame(&self) -> bool;
        fn appearance(&self) -> WindowAppearance;
        fn display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn capslock(&self) -> Capslock;
        fn prompt(
            &self,
            level: PromptLevel,
            message: &str,
            detail: Option<&str>,
            answers: &[PromptButton]
        ) -> Option<oneshot::Receiver<usize>>;
        fn activate(&self);
        fn request_attention(&self);
        fn is_active(&self) -> bool;
        fn visibility(&self) -> WindowVisibility;
        fn is_hovered(&self) -> bool;
        fn background_appearance(&self) -> WindowBackgroundAppearance;
        fn set_background_appearance(&self, background: WindowBackgroundAppearance);
        fn minimize(&self);
        fn toggle_fullscreen(&self);
        fn is_fullscreen(&self) -> bool;
        fn debug_state(&self) -> serde_json::Value;
        fn frame_waker(&self) -> Option<Rc<dyn Fn()>>;
        fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>);
        fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>);
        fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_moved(&self, callback: Box<dyn FnMut()>);
        fn on_display_changed(&self, callback: Box<dyn FnMut()>);
        fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_hit_test_window_control(
            &self,
            callback: Box<dyn FnMut() -> Option<WindowControlArea>>
        );
        fn on_close(&self, callback: Box<dyn FnOnce()>);
        fn on_appearance_changed(&self, callback: Box<dyn FnMut()>);
        fn on_button_layout_changed(&self, callback: Box<dyn FnMut()>);
        fn draw(&self, scene: &Scene);
        fn schedule_frame(&self);
        fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas>;
        fn is_subpixel_rendering_supported(&self) -> bool;
        fn get_title(&self) -> String;
        fn tabbed_windows(&self) -> Option<Vec<SystemWindowTab>>;
        fn tab_bar_visible(&self) -> bool;
        fn set_document_path(&self, path: Option<&Path>);
        fn toggle_simple_fullscreen(&self);
        fn is_simple_fullscreen(&self) -> bool;
        // The system draws its buttons, so their place is in its points.
        #[cfg(target_os = "macos")]
        fn set_traffic_light_position(&self, position: Point<Pixels>);
        #[cfg(target_os = "macos")]
        fn set_native_titlebar_visibility(&self, visible: bool);
        fn show_character_palette(&self);
        fn on_move_tab_to_new_window(&self, callback: Box<dyn FnMut()>);
        fn on_merge_all_windows(&self, callback: Box<dyn FnMut()>);
        fn on_select_previous_tab(&self, callback: Box<dyn FnMut()>);
        fn on_select_next_tab(&self, callback: Box<dyn FnMut()>);
        fn on_toggle_tab_bar(&self, callback: Box<dyn FnMut()>);
        fn merge_all_windows(&self);
        fn move_tab_to_new_window(&self);
        fn toggle_window_tab_overview(&self);
        fn set_tabbing_identifier(&self, identifier: Option<String>);
        fn native_window_state(&self) -> Option<Vec<u8>>;
        fn restore_native_window_state(&self, state: &[u8]);
        #[cfg(target_os = "windows")]
        fn get_raw_handle(&self) -> windows::Win32::Foundation::HWND;
        fn request_decorations(&self, decorations: WindowDecorations);
        fn can_start_external_drag(&self) -> bool;
        fn start_external_drag(&self, payload: &ExternalDragPayload) -> bool;
        fn start_window_resize(&self, edge: ResizeEdge);
        fn window_decorations(&self) -> Decorations;
        fn window_controls(&self) -> WindowControls;
        fn gpu_specs(&self) -> Option<GpuSpecs>;
        // From a field's `bounds_for_range`, which already gives the system's points.
        fn update_ime_position(&self, bounds: Bounds<Pixels>);
        // A computer's window has none.
        fn insets(&self) -> WindowInsets;
        fn on_insets_changed(&self, callback: Box<dyn FnMut(WindowInsets)>);
        fn set_back_handler(&self, callback: Box<dyn FnMut()>);
        fn set_back_enabled(&self, enabled: bool);
        fn show_soft_keyboard(&self);
        fn hide_soft_keyboard(&self);
        fn text_input_state_changed(&self, change: TextInputStateChange);
        fn play_system_bell(&self);
        fn a11y_init(&self, callbacks: A11yCallbacks);
        // Its places are in pixels, by `scale_factor`.
        fn a11y_tree_update(&self, update: accesskit::TreeUpdate);
        fn a11y_update_window_bounds(&self);
        fn render_to_image(&self, scene: &Scene) -> Result<image::RgbaImage>;
    }

    passed_on_to_change! {
        fn set_input_handler(&mut self, handler: PlatformInputHandler);
        fn take_input_handler(&mut self) -> Option<PlatformInputHandler>;
        fn set_text_input_configuration(&mut self, configuration: TextInputConfiguration);
        fn set_title(&mut self, title: &str);
        fn set_edited(&mut self, edited: bool);
        fn set_app_id(&mut self, id: &str);
        fn map_window(&mut self) -> Result<()>;
    }
}

/// The pointer's move that goes before `input`, when it is files dragged in from another
/// application. After a key is typed GPUI finds nothing under the pointer until it moves, and
/// does not count such a drag as a move: files dropped on a message just typed went nowhere.
pub fn moved_in(input: &PlatformInput) -> Option<PlatformInput> {
    let PlatformInput::FileDrop(FileDropEvent::Entered { position, .. }) = input else {
        return None;
    };
    Some(PlatformInput::MouseMove(MouseMoveEvent {
        position: *position,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    }))
}

#[cfg(test)]
mod tests {
    use super::super::drawn_at;
    use super::*;
    use gpui::{ExternalPaths, ScrollEvent, point, px};

    #[test]
    fn the_pointer_and_a_trackpad_s_travel_shrink_with_the_app_s_points_and_clicks_do_not() {
        let scrolled = |delta| {
            let input = PlatformInput::Scroll(ScrollEvent {
                position: point(px(125.0), px(50.0)),
                delta,
                ..ScrollEvent::default()
            });
            match taken_in(input) {
                PlatformInput::Scroll(event) => (event.position, event.delta),
                _ => panic!("still a scroll"),
            }
        };
        drawn_at(1.25, || {
            let at = point(px(100.0), px(40.0));
            let moved = PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(125.0), px(50.0)),
                ..MouseMoveEvent::default()
            });
            let PlatformInput::MouseMove(moved) = taken_in(moved) else {
                panic!("still a move");
            };
            assert_eq!(moved.position, at);
            let (place, travel) = scrolled(ScrollDelta::Pixels(point(px(0.0), px(-25.0))));
            assert_eq!(place, at);
            assert!(matches!(travel, ScrollDelta::Pixels(by) if by == point(px(0.0), px(-20.0))));
            let (_, clicks) = scrolled(ScrollDelta::Lines(point(0.0, -3.0)));
            assert!(matches!(clicks, ScrollDelta::Lines(by) if by == point(0.0, -3.0)));
        });
    }

    #[test]
    fn files_dragged_in_move_the_pointer_there_first_and_only_as_they_enter() {
        let position = point(px(40.0), px(30.0));
        let paths = ExternalPaths(vec![std::path::PathBuf::from("/tmp/shot.png")].into());
        let entered = PlatformInput::FileDrop(FileDropEvent::Entered { position, paths });
        let Some(PlatformInput::MouseMove(moved)) = moved_in(&entered) else {
            panic!("the pointer moves");
        };
        assert_eq!(moved.position, position);
        assert_eq!(moved.pressed_button, Some(MouseButton::Left));
        for later in [
            FileDropEvent::Pending { position },
            FileDropEvent::Submit { position },
            FileDropEvent::Exited,
        ] {
            assert!(moved_in(&PlatformInput::FileDrop(later)).is_none());
        }
        assert!(moved_in(&PlatformInput::MouseMove(moved)).is_none());
    }
}

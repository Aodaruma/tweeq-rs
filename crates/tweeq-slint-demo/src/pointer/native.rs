use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use slint::{
    ComponentHandle, Window,
    winit_030::{
        CustomApplicationHandler, EventResult, WinitWindowAccessor,
        winit::{
            dpi::LogicalPosition,
            event::{DeviceEvent, DeviceId, ElementState, MouseButton, TouchPhase, WindowEvent},
            event_loop::ActiveEventLoop,
            window::{CursorGrabMode, Window as NativeWindow, WindowId},
        },
    },
};

use super::super::{Controller, Gallery};
use crate::shell_camera::touch::ShellTouch;

pub(super) fn grab(window: &Gallery) -> bool {
    window
        .window()
        .with_winit_window(|native| {
            if native.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                return false;
            }
            native.set_cursor_visible(false);
            true
        })
        .unwrap_or(false)
}

pub(super) fn release(window: &Gallery) {
    window.window().with_winit_window(|native| {
        let _ = native.set_cursor_grab(CursorGrabMode::None);
        native.set_cursor_visible(true);
    });
}

#[derive(Default, Clone)]
pub(crate) struct NativeHandler {
    controller: Rc<RefCell<Weak<Controller>>>,
    cursor: Cell<Option<LogicalPosition<f32>>>,
    touch: ShellTouch,
}

impl NativeHandler {
    pub(crate) fn connect(&self, controller: &Rc<Controller>) {
        self.controller.replace(Rc::downgrade(controller));
        if let Some(window) = controller.window.upgrade() {
            self.touch.connect(
                &window,
                Gallery::invoke_shell_accepts_touch_at,
                Gallery::set_shell_touch_blocked,
            );
        }
    }
}

impl CustomApplicationHandler for NativeHandler {
    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        _native: Option<&NativeWindow>,
        slint_window: Option<&Window>,
        event: &WindowEvent,
    ) -> EventResult {
        let Some(controller) = self.controller.borrow().upgrade() else {
            return EventResult::Propagate;
        };
        let Some(window) = controller.window.upgrade() else {
            return EventResult::Propagate;
        };
        if !slint_window.is_some_and(|event_window| std::ptr::eq(event_window, window.window())) {
            return EventResult::Propagate;
        }
        self.touch.handle(window.window(), event);
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let position = position.to_logical(f64::from(window.window().scale_factor()));
                self.cursor.set(Some(position));
                window.invoke_route_shell_pan(1, position.x, position.y);
            }
            WindowEvent::CursorLeft { .. } => self.cursor.set(None),
            WindowEvent::MouseInput {
                button: MouseButton::Middle,
                state,
                ..
            } => {
                let position = self
                    .cursor
                    .get()
                    .unwrap_or(LogicalPosition::new(-1.0, -1.0));
                let kind = if *state == ElementState::Pressed {
                    0
                } else {
                    2
                };
                if window.invoke_route_shell_pan(kind, position.x, position.y) && kind == 0 {
                    window.window().request_redraw();
                    return EventResult::PreventDefault;
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } => {
                if let Some(position) = self.cursor.get() {
                    window.invoke_panels_outside_press(position.x, position.y);
                }
            }
            WindowEvent::Touch(touch) if touch.phase == TouchPhase::Started => {
                let position = touch
                    .location
                    .to_logical(f64::from(window.window().scale_factor()));
                window.invoke_panels_outside_press(position.x, position.y);
            }
            WindowEvent::Touch(touch) if touch.phase == TouchPhase::Cancelled => {
                window.invoke_cancel_floating_capture();
            }
            WindowEvent::Focused(false) => {
                window.invoke_route_shell_pan(3, 0.0, 0.0);
                controller.blur();
            }
            WindowEvent::CloseRequested => controller.cancel(),
            WindowEvent::ModifiersChanged(modifiers) => {
                let keys = modifiers.state();
                controller
                    .pointer
                    .set_keys(keys.alt_key(), keys.shift_key());
            }
            _ => {}
        }
        EventResult::Propagate
    }

    #[allow(clippy::cast_possible_truncation)]
    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) -> EventResult {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
            && let Some(controller) = self.controller.borrow().upgrade()
            && controller.pointer.active().is_some()
            && let Some(window) = controller.window.upgrade()
        {
            let scale = f64::from(window.window().scale_factor());
            controller.relative_motion([(dx / scale) as f32, (dy / scale) as f32]);
        }
        EventResult::Propagate
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, time::Duration};

    use slint::winit_030::winit::{
        event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows,
    };
    use tweeq_slint_editor::ParamId;

    use crate::{TweeqAction, TweeqColorMode, TweeqInput, connect};

    use super::*;

    #[test]
    #[ignore = "requires a Windows desktop for real cursor capture"]
    fn windows_capture_accepts_motion_beyond_the_control_and_releases() {
        let mut builder = EventLoop::with_user_event();
        builder.with_any_thread(true);
        let handler = NativeHandler::default();
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .with_winit_event_loop_builder(builder)
            .with_winit_custom_application_handler(handler.clone())
            .select()
            .expect("Winit backend");
        let window = Gallery::new().expect("gallery");
        let controller = connect(&window);
        handler.connect(&controller);
        window.set_unbounded(true);
        window.show().expect("visible gallery");

        let result = Rc::new(Cell::new(None));
        let outcome = result.clone();
        slint::Timer::single_shot(Duration::from_millis(250), move || {
            let input = |action| TweeqInput {
                key: "2".into(),
                action,
                capture: true,
                width: 200.0,
                ..TweeqInput::default()
            };
            let source = ParamId::from_u64(2);
            let start = controller.input(&input(TweeqAction::BeginNumber));
            let grabbed = controller.pointer.active() == Some(source);
            controller.relative_motion([4500.0, 0.0]);
            let value = controller.state.borrow().editor.number(source);
            let finished = controller.input(&input(TweeqAction::Finish));
            let released = controller.pointer.active().is_none();

            controller.input(&input(TweeqAction::BeginNumber));
            controller.relative_motion([100.0, 0.0]);
            controller.cancel();
            let restored = controller.state.borrow().editor.number(source);

            let color_input = |key: &str, action| TweeqInput {
                key: key.into(),
                action,
                control: true,
                capture: true,
                color_mode: TweeqColorMode::Red,
                ..TweeqInput::default()
            };
            controller.input(&color_input("5", TweeqAction::Select));
            controller.input(&color_input("6", TweeqAction::Select));
            let colors = || {
                let state = controller.state.borrow();
                [5, 6].map(|id| state.editor.color_view(ParamId::from_u64(id)).unwrap().hex)
            };
            let before = colors();
            let color_started =
                controller.input(&color_input("5", TweeqAction::BeginRelativeColor));
            let color_grabbed = controller.pointer.active() == Some(ParamId::from_u64(5));
            controller.relative_motion([60.0, 0.0]);
            let after = colors();
            let color_finished = controller.input(&color_input("5", TweeqAction::Finish));
            let color_released = controller.pointer.active().is_none();
            controller.history(false);
            let undone = colors();
            controller.history(true);
            let redone = colors();
            let color_ok = color_started
                && color_grabbed
                && color_finished
                && color_released
                && after == ["#696BFF", "#FF5E52CC"]
                && before == undone
                && after == redone;

            outcome.set(Some((
                start, grabbed, value, finished, released, restored, color_ok,
            )));
            slint::quit_event_loop().expect("active loop");
        });
        slint::run_event_loop().expect("native event loop");
        assert_eq!(
            result.get(),
            Some((true, true, Some(32.5), true, true, Some(32.5), true))
        );
    }
}

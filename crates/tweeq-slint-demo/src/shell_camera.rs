use tweeq_slint_editor::{ViewTransform, zui_motion};

use super::{TweeqZuiMotion, TweeqZuiTransform};

#[allow(clippy::cast_possible_truncation)]
pub fn apply_camera_motion(base: &TweeqZuiTransform, motion: &TweeqZuiMotion) -> TweeqZuiTransform {
    let next = zui_motion(
        ViewTransform {
            offset: [f64::from(base.x), f64::from(base.y)],
            scale: f64::from(base.scale),
        },
        [f64::from(motion.anchor.x), f64::from(motion.anchor.y)],
        [f64::from(motion.dx), f64::from(motion.dy)],
        f64::from(motion.factor),
    );
    TweeqZuiTransform {
        x: next.offset[0] as f32,
        y: next.offset[1] as f32,
        scale: next.scale as f32,
    }
}

#[cfg(any(windows, target_arch = "wasm32"))]
pub mod touch {
    use std::{
        cell::{OnceCell, RefCell},
        rc::Rc,
        time::Duration,
    };

    #[cfg(target_arch = "wasm32")]
    use i_slint_backend_winit as backend;
    #[cfg(windows)]
    use slint::winit_030 as backend;
    use slint::{ComponentHandle, Timer, TimerMode, Window, platform};
    use tweeq_slint_editor::{ZuiTouchEffect, ZuiTouchGate};

    use backend::{
        CustomApplicationHandler, EventResult,
        winit::{
            event::{TouchPhase, WindowEvent},
            event_loop::ActiveEventLoop,
            window::{Window as NativeWindow, WindowId},
        },
    };

    type Hook = dyn Fn(&Window, &WindowEvent);

    #[derive(Clone, Default)]
    pub struct ShellTouch(Rc<OnceCell<Box<Hook>>>);

    impl ShellTouch {
        pub fn connect<T: ComponentHandle + 'static>(
            &self,
            window: &T,
            contains: fn(&T, f32, f32) -> bool,
            block: fn(&T, bool),
        ) {
            let weak = window.as_weak();
            let gate = RefCell::new(ZuiTouchGate::default());
            let clear = Timer::default();
            let _ = self.0.set(Box::new(move |slint_window, event| {
                let WindowEvent::Touch(touch) = event else {
                    return;
                };
                let Some(window) = weak.upgrade() else { return };
                if !std::ptr::eq(slint_window, window.window()) {
                    return;
                }
                let effect = match touch.phase {
                    TouchPhase::Started => {
                        if clear.running() {
                            clear.stop();
                            block(&window, false);
                        }
                        let pos = touch
                            .location
                            .to_logical(f64::from(slint_window.scale_factor()));
                        gate.borrow_mut()
                            .start(touch.id, contains(&window, pos.x, pos.y))
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => gate
                        .borrow_mut()
                        .end(touch.id, touch.phase == TouchPhase::Cancelled),
                    TouchPhase::Moved => return,
                };
                match effect {
                    ZuiTouchEffect::Ignore => {}
                    ZuiTouchEffect::BlockChildren | ZuiTouchEffect::CancelPointer => {
                        if effect == ZuiTouchEffect::BlockChildren {
                            block(&window, true);
                        }
                        slint_window.dispatch_event(platform::WindowEvent::PointerExited);
                    }
                    ZuiTouchEffect::ClearChildren => {
                        // Slint still has to deliver the last release to the shield.
                        let weak = weak.clone();
                        clear.start(TimerMode::SingleShot, Duration::ZERO, move || {
                            if let Some(window) = weak.upgrade() {
                                block(&window, false);
                            }
                        });
                    }
                }
            }));
        }

        pub fn handle(&self, window: &Window, event: &WindowEvent) {
            if let Some(hook) = self.0.get() {
                hook(window, event);
            }
        }
    }

    impl CustomApplicationHandler for ShellTouch {
        fn window_event(
            &mut self,
            _event_loop: &ActiveEventLoop,
            _window_id: WindowId,
            _native: Option<&NativeWindow>,
            window: Option<&Window>,
            event: &WindowEvent,
        ) -> EventResult {
            if let Some(window) = window {
                self.handle(window, event);
            }
            EventResult::Propagate
        }
    }
}

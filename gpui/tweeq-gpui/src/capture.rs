use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::Duration,
};

use gpui::{
    Context, HitboxId, Modifiers, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Subscription, Task, Window,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            WM_CANCELMODE, WM_CAPTURECHANGED, WM_LBUTTONUP, WM_MBUTTONUP, WM_NCDESTROY,
        },
    },
};

use crate::relative_motion::{DragSample, MotionDriver, RelativeMotionProvider};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Held,
    HandlingButtonUp,
    ReleasedByButtonUp,
    Lost,
}

impl State {
    fn button_up(self, owns_capture: bool) -> Self {
        if self == Self::Held && owns_capture {
            Self::HandlingButtonUp
        } else {
            Self::Lost
        }
    }

    fn capture_changed(self, released_to_none: bool) -> Self {
        if self == Self::HandlingButtonUp && released_to_none {
            Self::ReleasedByButtonUp
        } else {
            Self::Lost
        }
    }
}

thread_local! {
    // The Win32 callback gets an opaque ID, so reentrant removal never leaves
    // it with a dangling userdata pointer.
    static WATCHES: RefCell<BTreeMap<usize, Rc<Cell<State>>>> = const { RefCell::new(BTreeMap::new()) };
}

struct Capture {
    hwnd: HWND,
    state: Rc<Cell<State>>,
}

pub(crate) struct DragCapture {
    hitbox: HitboxId,
    button: MouseButton,
    native: Capture,
    motion: Option<Rc<RefCell<MotionDriver>>>,
    _watch: Task<()>,
    _closed: Option<Subscription>,
}

type SampleCallback<T> = fn(&mut T, DragSample, &mut Context<T>);
type CloseCallback<T> = fn(&mut T, &mut Context<T>);

struct RelativeDrag<T> {
    origin: Point<Pixels>,
    sample: SampleCallback<T>,
    closed: CloseCallback<T>,
}

impl DragCapture {
    #[cfg(test)]
    pub(crate) fn simulated_release(
        hitbox: HitboxId,
        driver: Option<MotionDriver>,
        owned_release: bool,
        window: &mut Window,
    ) -> Self {
        Self::simulated_button_release(hitbox, driver, owned_release, MouseButton::Left, window)
    }

    #[cfg(test)]
    pub(crate) fn simulated_button_release(
        hitbox: HitboxId,
        driver: Option<MotionDriver>,
        owned_release: bool,
        button: MouseButton,
        window: &mut Window,
    ) -> Self {
        window.capture_pointer(hitbox);
        Self {
            hitbox,
            button,
            native: Capture {
                hwnd: HWND::default(),
                state: Rc::new(Cell::new(if owned_release {
                    State::ReleasedByButtonUp
                } else {
                    State::Lost
                })),
            },
            motion: driver.map(|driver| Rc::new(RefCell::new(driver))),
            _watch: Task::ready(()),
            _closed: None,
        }
    }

    pub(crate) fn begin<T: 'static>(
        hitbox: HitboxId,
        window: &mut Window,
        cx: &Context<T>,
        cancel: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Option<Self> {
        Self::start(hitbox, MouseButton::Left, window, cx, cancel, None)
    }

    pub(crate) fn begin_middle<T: 'static>(
        hitbox: HitboxId,
        window: &mut Window,
        cx: &Context<T>,
        cancel: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Option<Self> {
        Self::start(hitbox, MouseButton::Middle, window, cx, cancel, None)
    }

    pub(crate) fn begin_relative<T: 'static>(
        hitbox: HitboxId,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &Context<T>,
        cancel: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
        callbacks: (SampleCallback<T>, CloseCallback<T>),
    ) -> Option<Self> {
        let (sample, closed) = callbacks;
        Self::start(
            hitbox,
            MouseButton::Left,
            window,
            cx,
            cancel,
            Some(RelativeDrag {
                origin,
                sample,
                closed,
            }),
        )
    }

    fn start<T: 'static>(
        hitbox: HitboxId,
        button: MouseButton,
        window: &mut Window,
        cx: &Context<T>,
        cancel: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
        relative: Option<RelativeDrag<T>>,
    ) -> Option<Self> {
        let native = Capture::watch(window, button)?;
        window.capture_pointer(hitbox);
        let motion = relative.as_ref().and_then(|relative| {
            if !window.is_window_active() {
                return None;
            }
            let session = cx.try_global::<RelativeMotionProvider>()?.start(window)?;
            Some(Rc::new(RefCell::new(MotionDriver::new(
                session,
                relative.origin,
            ))))
        });
        let closed = motion
            .as_ref()
            .zip(relative.as_ref())
            .map(|(_, relative)| on_gesture_window_closed(window, cx, relative.closed));
        let drain = motion.clone().zip(relative.map(|relative| relative.sample));
        let state = native.state.clone();
        let hwnd = native.hwnd.0 as usize;
        let timer = cx.background_executor().clone();
        let watch = cx.spawn_in(window, async move |view, cx| {
            // Cancel even when the OS stops delivering input after capture loss.
            loop {
                timer.timer(Duration::from_millis(16)).await;
                let held = cx
                    .update(|window, cx| {
                        let held = window.is_window_active()
                            && window.captured_hitbox() == Some(hitbox)
                            && state.get() == State::Held
                            && owns_capture(HWND(hwnd as _));
                        let pending = drain.as_ref().filter(|_| held).map(|(driver, sample)| {
                            let mut driver = driver.borrow_mut();
                            let pending = driver.sample(None, false);
                            (driver.cancelled(), pending, sample)
                        });
                        if !held || pending.as_ref().is_some_and(|(cancelled, _, _)| *cancelled) {
                            let _ = view.update(cx, |this, cx| cancel(this, window, cx));
                            return false;
                        }
                        if let Some((_, pending, sample)) =
                            pending.filter(|(_, pending, _)| !pending.is_empty())
                        {
                            let _ = view.update(cx, |this, cx| {
                                for motion in pending {
                                    sample(this, motion, cx);
                                }
                            });
                        }
                        true
                    })
                    .unwrap_or(false);
                if !held {
                    break;
                }
            }
        });
        Some(Self {
            hitbox,
            button,
            native,
            motion,
            _watch: watch,
            _closed: closed,
        })
    }

    pub(crate) fn accepts_move(&self, event: &MouseMoveEvent, window: &Window) -> bool {
        event.pressed_button == Some(self.button) && self.is_held(window)
    }

    pub(crate) fn is_held(&self, window: &Window) -> bool {
        window.is_window_active()
            && window.captured_hitbox() == Some(self.hitbox)
            && self.native.is_held()
    }

    pub(crate) fn accepts_up(&self, event: &MouseUpEvent, window: &Window) -> bool {
        event.button == self.button
            && window.captured_hitbox() == Some(self.hitbox)
            && window.is_window_active()
            && self.native.released_by_button_up()
    }

    pub(crate) fn release_motion(
        &self,
        event: &MouseUpEvent,
        window: &Window,
    ) -> Option<impl Iterator<Item = DragSample> + use<>> {
        if !self.accepts_up(event, window) {
            return None;
        }
        let samples = self.motion(event.position, event.modifiers, true);
        (!self
            .motion
            .as_ref()
            .is_some_and(|motion| motion.borrow().cancelled()))
        .then_some(samples)
    }

    pub(crate) fn release(self, window: &mut Window) {
        if let Some(motion) = &self.motion {
            motion.borrow_mut().stop();
        }
        if window.captured_hitbox() == Some(self.hitbox) {
            window.release_pointer();
            self.native.release();
        }
    }

    pub(crate) fn motion(
        &self,
        position: Point<Pixels>,
        modifiers: Modifiers,
        final_sample: bool,
    ) -> impl Iterator<Item = DragSample> + use<> {
        let pointer = DragSample::pointer(position, modifiers);
        let (pointer, samples) = if let Some(motion) = &self.motion {
            (
                None,
                motion.borrow_mut().sample(Some(pointer), final_sample),
            )
        } else {
            (Some(pointer), Vec::new())
        };
        pointer.into_iter().chain(samples)
    }

    pub(crate) fn pending_motion(&self) -> Vec<DragSample> {
        self.motion
            .as_ref()
            .filter(|_| self.native.is_held())
            .map_or_else(Vec::new, |motion| motion.borrow_mut().sample(None, false))
    }
}

pub(crate) fn on_gesture_window_closed<T: 'static>(
    window: &Window,
    cx: &Context<T>,
    cancel: CloseCallback<T>,
) -> Subscription {
    let window = window.window_handle().window_id();
    let view = cx.weak_entity();
    cx.on_window_closed(move |cx, closed| {
        if closed == window {
            let _ = view.update(cx, cancel);
        }
    })
}

impl Drop for DragCapture {
    fn drop(&mut self) {
        if let Some(motion) = &self.motion {
            motion.borrow_mut().stop();
        }
    }
}

impl Capture {
    fn watch(window: &Window, button: MouseButton) -> Option<Self> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        if !owns_capture(hwnd) {
            return None;
        }
        let state = Rc::new(Cell::new(State::Held));
        let id = Rc::as_ptr(&state) as usize;
        WATCHES.with(|watches| watches.borrow_mut().insert(id, state.clone()));
        // SAFETY: GPUI owns this live HWND on the calling UI thread.
        let button_up = if button == MouseButton::Middle {
            WM_MBUTTONUP
        } else {
            WM_LBUTTONUP
        };
        if !unsafe { SetWindowSubclass(hwnd, Some(watch_proc), id, button_up as usize) }.as_bool() {
            WATCHES.with(|watches| watches.borrow_mut().remove(&id));
            return None;
        }
        Some(Self { hwnd, state })
    }

    pub(crate) fn is_held(&self) -> bool {
        self.state.get() == State::Held && owns_capture(self.hwnd)
    }

    fn released_by_button_up(&self) -> bool {
        self.state.get() == State::ReleasedByButtonUp
    }

    pub(crate) fn release(&self) {
        if self.is_held() {
            // SAFETY: The calling UI thread still owns this window's capture.
            let _ = unsafe { ReleaseCapture() };
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        detach(self.hwnd, Rc::as_ptr(&self.state) as usize);
    }
}

fn owns_capture(hwnd: HWND) -> bool {
    // SAFETY: GetCapture has no arguments and queries the calling UI thread.
    unsafe { GetCapture() == hwnd }
}

fn detach(hwnd: HWND, id: usize) {
    if WATCHES
        .try_with(|watches| watches.borrow_mut().remove(&id))
        .ok()
        .flatten()
        .is_some()
    {
        // SAFETY: The ID was registered on this HWND and this UI thread.
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(watch_proc), id) };
    }
}

unsafe extern "system" fn watch_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    button_up: usize,
) -> LRESULT {
    let state = WATCHES
        .try_with(|watches| watches.borrow().get(&id).cloned())
        .ok()
        .flatten();
    if let Some(state) = &state {
        match message {
            message if message as usize == button_up => {
                state.set(state.get().button_up(owns_capture(hwnd)))
            }
            WM_CAPTURECHANGED => state.set(state.get().capture_changed(lparam.0 == 0)),
            WM_CANCELMODE => state.set(State::Lost),
            WM_NCDESTROY => {
                state.set(State::Lost);
                detach(hwnd, id);
            }
            _ => {}
        }
    }

    // SAFETY: Forward the unchanged arguments within this subclass callback.
    // GPUI synchronously releases capture here, before dispatching MouseUp.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message as usize == button_up
        && let Some(state) = state
    {
        state.set(State::Lost);
    }
    result
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, IntoElement, Render, TestAppContext, WindowOptions, div};

    use super::*;
    use crate::{EditEvent, ParamId, value_edit::ValueEdit};

    #[test]
    fn only_release_nested_in_owned_left_up_can_commit() {
        assert_eq!(
            State::Held.button_up(true).capture_changed(true),
            State::ReleasedByButtonUp
        );
        assert_eq!(
            State::Held.capture_changed(true).button_up(false),
            State::Lost
        );
        assert_eq!(
            State::Held.capture_changed(false).button_up(true),
            State::Lost
        );
        assert_eq!(
            State::Held.button_up(true).capture_changed(false),
            State::Lost
        );
    }

    #[test]
    fn a_retained_editor_cancels_once_after_its_window_is_gone() {
        struct Editor {
            edit: ValueEdit<String>,
            _closed: Subscription,
        }
        impl Render for Editor {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
            }
        }
        impl gpui::EventEmitter<EditEvent> for Editor {}

        let cx = &mut TestAppContext::single();
        let (window, _view, host, _subscription) = cx.update(|cx| {
            let window = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    cx.new(|cx| Editor {
                        edit: ValueEdit::new(ParamId::from_static("retained")),
                        _closed: on_gesture_window_closed(window, cx, |this: &mut Editor, cx| {
                            this.edit.finish(false);
                            for event in this.edit.drain() {
                                cx.emit(event);
                            }
                        }),
                    })
                })
                .unwrap();
            let view = window.entity(cx).unwrap();
            let host = cx.new(|_| Vec::new());
            let subscription = host.update(cx, |_, cx| {
                cx.subscribe(&view, |host, _, event, _| host.push(event.clone()))
            });
            view.update(cx, |view, cx| {
                view.edit.begin("before".into());
                view.edit.preview("after".into());
                for event in view.edit.drain() {
                    cx.emit(event);
                }
            });
            (window, view, host, subscription)
        });
        cx.update(|cx| {
            window
                .update(cx, |_, window, _| window.remove_window())
                .unwrap()
        });
        cx.read(|cx| {
            assert!(matches!(
                host.read(cx).as_slice(),
                [
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Cancel { .. },
                ]
            ))
        });
    }
}

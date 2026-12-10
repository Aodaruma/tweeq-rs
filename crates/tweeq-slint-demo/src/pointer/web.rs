use std::rc::Rc;

use js_sys::{Function, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Document, Element, Event, EventTarget, FocusEvent, HtmlCanvasElement, MouseEvent, Node,
};

use super::{
    super::{Controller, TweeqBridge},
    Phase,
};
use slint::ComponentHandle;

struct Listener {
    target: EventTarget,
    name: &'static str,
    capture: bool,
    callback: Closure<dyn FnMut(Event)>,
}

impl Listener {
    fn new(
        target: EventTarget,
        name: &'static str,
        handler: impl FnMut(Event) + 'static,
    ) -> Result<Self, JsValue> {
        Self::with_capture(target, name, false, handler)
    }

    fn with_capture(
        target: EventTarget,
        name: &'static str,
        capture: bool,
        handler: impl FnMut(Event) + 'static,
    ) -> Result<Self, JsValue> {
        let callback = Closure::<dyn FnMut(Event)>::new(handler);
        target.add_event_listener_with_callback_and_bool(
            name,
            callback.as_ref().unchecked_ref(),
            capture,
        )?;
        Ok(Self {
            target,
            name,
            capture,
            callback,
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback_and_bool(
            self.name,
            self.callback.as_ref().unchecked_ref(),
            self.capture,
        );
    }
}

pub(super) struct Hooks {
    document: Document,
    canvas: Element,
    _listeners: Vec<Listener>,
}

impl Hooks {
    pub(super) fn install(controller: &Rc<Controller>) -> Option<Self> {
        let window = web_sys::window()?;
        let document = window.document()?;
        let canvas = document.get_element_by_id("canvas")?;
        install_picker_viewport_check(controller, &canvas, window.clone())?;
        let weak = Rc::downgrade(controller);
        let changed = Listener::new(document.clone().into(), "pointerlockchange", move |_| {
            if let Some(controller) = weak.upgrade() {
                controller.pointer_changed();
            }
        })
        .ok()?;
        let weak = Rc::downgrade(controller);
        let error = Listener::new(document.clone().into(), "pointerlockerror", move |_| {
            if let Some(controller) = weak.upgrade()
                && matches!(controller.pointer.phase.get(), Phase::Pending(_))
            {
                controller.pointer.phase.set(Phase::Idle);
                controller.pointer.unavailable.set(true);
                controller.refresh();
            }
        })
        .ok()?;
        let weak = Rc::downgrade(controller);
        #[allow(clippy::cast_precision_loss)]
        let moved = Listener::new(canvas.clone().into(), "mousemove", move |event| {
            if let Some(controller) = weak.upgrade()
                && controller.pointer.active().is_some()
                && let Ok(event) = event.dyn_into::<MouseEvent>()
            {
                controller
                    .pointer
                    .set_keys(event.alt_key(), event.shift_key());
                controller.relative_motion([event.movement_x() as f32, event.movement_y() as f32]);
            }
        })
        .ok()?;
        let mut listeners = vec![changed, error, moved];
        listeners.extend(floating_capture_listeners(controller, &canvas)?);
        listeners.extend(shell_pan_listeners(controller, &window, &canvas)?);
        let weak = controller.window.clone();
        let element = canvas.clone();
        listeners.push(
            Listener::new(window.clone().into(), "pointerdown", move |event| {
                let Ok(event) = event.dyn_into::<MouseEvent>() else {
                    return;
                };
                if let Some(window) = weak.upgrade() {
                    let bounds = element.get_bounding_client_rect();
                    #[allow(clippy::cast_possible_truncation)]
                    let (x, y) = (
                        (f64::from(event.client_x()) - bounds.left()) as f32,
                        (f64::from(event.client_y()) - bounds.top()) as f32,
                    );
                    window.invoke_panels_outside_press(x, y);
                }
            })
            .ok()?,
        );
        if let Some(gallery) = canvas.parent_element() {
            let weak = Rc::downgrade(controller);
            listeners.push(
                Listener::new(gallery.clone().into(), "focusout", move |event| {
                    // Slint's IME input is a sibling of the canvas inside this element.
                    let stays_in_gallery = event
                        .dyn_into::<FocusEvent>()
                        .ok()
                        .and_then(|event| event.related_target())
                        .and_then(|target| target.dyn_into::<Node>().ok())
                        .is_some_and(|target| gallery.contains(Some(&target)));
                    if !stays_in_gallery && let Some(controller) = weak.upgrade() {
                        controller.blur();
                    }
                })
                .ok()?,
            );
        }
        for name in ["blur", "pagehide"] {
            let weak = Rc::downgrade(controller);
            listeners.push(
                Listener::new(window.clone().into(), name, move |_| {
                    if let Some(controller) = weak.upgrade() {
                        controller.blur();
                    }
                })
                .ok()?,
            );
        }
        Some(Self {
            document,
            canvas,
            _listeners: listeners,
        })
    }

    pub(super) fn request(&self) -> bool {
        let Ok(request) = Reflect::get(&self.canvas, &JsValue::from_str("requestPointerLock"))
        else {
            return false;
        };
        let Ok(request) = request.dyn_into::<Function>() else {
            return false;
        };
        let Ok(result) = request.call0(&self.canvas) else {
            return false;
        };
        if let Ok(promise) = result.dyn_into::<Promise>() {
            // Browser events own the state transitions. Consume a rejected
            // promise as well so the fallback does not create a JS error.
            spawn_local(async move {
                let _ = JsFuture::from(promise).await;
            });
        }
        true
    }

    pub(super) fn release(&self) {
        if self.owns_lock() {
            self.document.exit_pointer_lock();
        }
    }

    fn owns_lock(&self) -> bool {
        self.document.pointer_lock_element().as_ref() == Some(&self.canvas)
    }
}

fn install_picker_viewport_check(
    controller: &Controller,
    canvas: &Element,
    browser: web_sys::Window,
) -> Option<()> {
    let surface = canvas.clone().dyn_into::<HtmlCanvasElement>().ok()?;
    controller
        .window
        .upgrade()?
        .global::<TweeqBridge>()
        .on_picker_viewport_ready(move || {
            // Winit synchronizes layout and the canvas buffer after CSS layout.
            // Offset coordinates can arrive before that synchronization.
            let displayed = surface.get_bounding_client_rect();
            let scale = browser.device_pixel_ratio();
            (displayed.width() * scale - f64::from(surface.width())).abs() <= 1.0
                && (displayed.height() * scale - f64::from(surface.height())).abs() <= 1.0
        });
    Some(())
}

fn floating_capture_listeners(controller: &Controller, canvas: &Element) -> Option<[Listener; 2]> {
    // Slint 1.18 translates a cancelled single touch to a pointer release.
    // Cancel before that release reaches the floating resize handle.
    let listen = |name| {
        let weak = controller.window.clone();
        Listener::with_capture(canvas.clone().into(), name, true, move |_| {
            if let Some(window) = weak.upgrade() {
                window.invoke_cancel_floating_capture();
            }
        })
        .ok()
    };
    Some([listen("pointercancel")?, listen("lostpointercapture")?])
}

fn shell_pan_listeners(
    controller: &Controller,
    browser: &web_sys::Window,
    canvas: &Element,
) -> Option<Vec<Listener>> {
    // Capture the middle button before transformed child controls can grab it.
    [
        ("pointerdown", 0),
        ("pointermove", 1),
        ("pointerup", 2),
        ("pointercancel", 3),
        ("lostpointercapture", 3),
        ("blur", 3),
    ]
    .into_iter()
    .map(|(name, kind)| {
        let weak = controller.window.clone();
        let canvas = canvas.clone();
        Listener::with_capture(browser.clone().into(), name, true, move |event| {
            let Some(window) = weak.upgrade() else { return };
            if kind == 3 {
                if name == "blur"
                    && event
                        .target()
                        .is_some_and(|target| !target.is_instance_of::<web_sys::Window>())
                {
                    return;
                }
                if window.invoke_route_shell_pan(kind, 0.0, 0.0) {
                    window.window().request_redraw();
                }
                return;
            }
            let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
                return;
            };
            if kind != 1 && mouse.button() != 1 {
                return;
            }
            let bounds = canvas.get_bounding_client_rect();
            #[allow(clippy::cast_possible_truncation)]
            let (x, y) = (
                (f64::from(mouse.client_x()) - bounds.left()) as f32,
                (f64::from(mouse.client_y()) - bounds.top()) as f32,
            );
            if window.invoke_route_shell_pan(kind, x, y) {
                event.prevent_default();
                if kind == 0 {
                    if let Some(pointer) = event.dyn_ref::<web_sys::PointerEvent>() {
                        let _ = canvas.set_pointer_capture(pointer.pointer_id());
                    }
                    // Suppress the grab, but let movement and release drive Winit's frame.
                    event.stop_immediate_propagation();
                }
            }
        })
        .ok()
    })
    .collect()
}

impl Controller {
    fn pointer_changed(&self) {
        let Some(web) = self.pointer.web.get() else {
            return;
        };
        match (self.pointer.phase.get(), web.owns_lock()) {
            (Phase::Pending(Some(id)), true) => self.pointer.phase.set(Phase::Locked(id)),
            (Phase::Pending(None) | Phase::Idle, true) => {
                self.pointer.phase.set(Phase::Releasing);
                web.release();
            }
            (Phase::Locked(id), false) => {
                self.pointer.phase.set(Phase::Idle);
                let rotary = self
                    .state
                    .borrow()
                    .editor
                    .rotary_pointer_offset(id)
                    .is_some();
                self.cancel();
                // An external DOM event must wake Winit even if a redraw is already pending.
                if rotary {
                    let _ = self
                        .window
                        .upgrade_in_event_loop(|window| window.window().request_redraw());
                }
                return;
            }
            (Phase::Pending(_) | Phase::Releasing, false) => self.pointer.phase.set(Phase::Idle),
            _ => {}
        }
        self.refresh();
    }
}

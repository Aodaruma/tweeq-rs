use std::{rc::Rc, time::Duration};

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Div, EventEmitter, FocusHandle,
    HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PinchEvent, Pixels, Point, ScrollEvent, Subscription, Task, TouchPhase, Window, canvas, div,
    fill, point, prelude::*, px, size,
};
use tweeq_core::ViewTransform;

use crate::{
    NumberPalette, StyleProfile,
    capture::{DragCapture, on_gesture_window_closed},
    reserve_keys,
    viewport_content::prepaint_content,
};

const MIN_SCALE: f64 = 0.05;
const MAX_SCALE: f64 = 64.;
const WHEEL_IDLE: Duration = Duration::from_millis(200);
type Content = dyn Fn(ZuiLayout, &mut Window, &mut App) -> AnyElement;

/// The measured viewport and the exact transform used by its current frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZuiLayout {
    pub viewport: Bounds<Pixels>,
    pub transform: ViewTransform,
}

impl ZuiLayout {
    /// Absolute window coordinates. `place` uses this same projection.
    pub fn world_to_screen(self, world: [f64; 2]) -> Point<Pixels> {
        let [x, y] = self.transform.world_to_screen(world);
        self.viewport.origin + point(px(x as f32), px(y as f32))
    }

    pub fn screen_to_world(self, screen: Point<Pixels>) -> [f64; 2] {
        let local = screen - self.viewport.origin;
        self.transform
            .screen_to_world([f64::from(local.x), f64::from(local.y)])
    }

    /// Top-left and bottom-right world coordinates, without rounding to grid cells.
    pub fn visible_rect(self) -> [[f64; 2]; 2] {
        [
            self.screen_to_world(self.viewport.origin),
            self.screen_to_world(self.viewport.bottom_right()),
        ]
    }

    /// Lay out an actual child at a world point. Child sizes are logical pixels;
    /// the host chooses which dimensions to multiply by `transform.scale`.
    pub fn place(self, world: [f64; 2], child: impl IntoElement) -> Div {
        let [x, y] = self.transform.world_to_screen(world);
        div()
            .absolute()
            .left(px(x as f32))
            .top(px(y as f32))
            .child(child)
    }
}

/// Hosts can persist `Commit::after`. Cancel discards the preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZuiEvent {
    Begin(ViewTransform),
    Preview(ViewTransform),
    Commit {
        before: ViewTransform,
        after: ViewTransform,
    },
    Cancel(ViewTransform),
}

enum Input {
    Middle {
        capture: DragCapture,
        origin: Point<Pixels>,
    },
    Wheel,
    Pinch,
}

struct Navigation {
    input: Input,
    preview: ViewTransform,
}

/// A clipped world viewport with a host-owned content slot and optional dots.
pub struct PaneZui {
    transform: ViewTransform,
    viewport: Bounds<Pixels>,
    focus: FocusHandle,
    navigation: Option<Navigation>,
    settle: Option<Task<()>>,
    content: Option<Rc<Content>>,
    dots: bool,
    palette: NumberPalette,
    _window: [Subscription; 2],
}

impl EventEmitter<ZuiEvent> for PaneZui {}

fn valid(view: ViewTransform) -> bool {
    (MIN_SCALE..=MAX_SCALE).contains(&view.scale) && view.offset.iter().all(|v| v.is_finite())
}

fn pan(view: ViewTransform, motion: Point<Pixels>) -> ViewTransform {
    ViewTransform {
        offset: [
            view.offset[0] - f64::from(motion.x) / view.scale,
            view.offset[1] - f64::from(motion.y) / view.scale,
        ],
        ..view
    }
}

fn zoom(view: ViewTransform, local: Point<Pixels>, factor: f64) -> ViewTransform {
    let scale = (view.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
    if !factor.is_finite() || factor <= 0. || scale == view.scale {
        return view;
    }
    let [x, y] = [f64::from(local.x), f64::from(local.y)];
    let [wx, wy] = view.screen_to_world([x, y]);
    ViewTransform {
        offset: [wx - x / scale, wy - y / scale],
        scale,
    }
}

impl PaneZui {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let closed = on_gesture_window_closed(window, cx, |this: &mut Self, cx| {
            this.finish(false, None, cx);
        });
        let inactive = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_navigation(window, cx);
            }
        });
        Self {
            transform: ViewTransform {
                offset: [0.; 2],
                scale: 1.,
            },
            viewport: Bounds::default(),
            focus: cx.focus_handle(),
            navigation: None,
            settle: None,
            content: None,
            dots: false,
            palette: NumberPalette::default(),
            _window: [closed, inactive],
        }
    }

    pub fn with_content<E: IntoElement>(
        mut self,
        content: impl Fn(ZuiLayout, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |layout, window, cx| {
            content(layout, window, cx).into_any_element()
        }));
        self
    }

    pub fn with_dots(mut self, dots: bool) -> Self {
        self.dots = dots;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    /// Persisted transform. During navigation `layout` uses the live preview instead.
    pub fn transform(&self) -> ViewTransform {
        self.transform
    }

    pub fn layout(&self) -> ZuiLayout {
        ZuiLayout {
            viewport: self.viewport,
            transform: self
                .navigation
                .as_ref()
                .map_or(self.transform, |gesture| gesture.preview),
        }
    }

    /// Supersede the current gesture. Rejects non-finite transforms and scales
    /// outside the supported 0.05–64 pixels per world unit.
    pub fn set_transform(
        &mut self,
        transform: ViewTransform,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !valid(transform) {
            return false;
        }
        self.cancel_navigation(window, cx);
        self.transform = transform;
        cx.notify();
        true
    }

    pub fn cancel_navigation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(false, Some(window), cx);
    }

    fn begin(&mut self, input: Input, cx: &mut Context<Self>) {
        self.navigation = Some(Navigation {
            input,
            preview: self.transform,
        });
        cx.emit(ZuiEvent::Begin(self.transform));
    }

    fn preview(&mut self, next: ViewTransform, cx: &mut Context<Self>) {
        if let Some(gesture) = &mut self.navigation
            && gesture.preview != next
            && valid(next)
        {
            gesture.preview = next;
            cx.emit(ZuiEvent::Preview(next));
            cx.notify();
        }
    }

    fn finish(&mut self, commit: bool, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.settle = None;
        let Some(gesture) = self.navigation.take() else {
            return;
        };
        if let Input::Middle { capture, .. } = gesture.input
            && let Some(window) = window
        {
            capture.release(window);
        }
        let before = self.transform;
        if commit {
            self.transform = gesture.preview;
            cx.emit(ZuiEvent::Commit {
                before,
                after: self.transform,
            });
        } else {
            cx.emit(ZuiEvent::Cancel(before));
        }
        cx.notify();
    }

    fn track_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let active = self
            .navigation
            .as_ref()
            .is_some_and(|gesture| matches!(gesture.input, Input::Wheel));
        if self.navigation.is_some() && !active {
            return;
        }
        if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            if active {
                self.finish(event.touch_phase == TouchPhase::Ended, Some(window), cx);
                cx.stop_propagation();
            }
            return;
        }
        let view = self.layout();
        let delta = event.delta.pixel_delta(px(24.));
        let next = if event.modifiers.alt {
            zoom(
                view.transform,
                event.position - view.viewport.origin,
                1.003_f64.powf(f64::from(delta.y).clamp(-4096., 4096.)),
            )
        } else {
            pan(view.transform, delta)
        };
        if !active && (next == view.transform || !valid(next)) {
            return;
        }
        if !active {
            reserve_keys(cx, &["escape"], "!(!TweeqZuiNavigation)");
            self.begin(Input::Wheel, cx);
        }
        self.preview(next, cx);
        let delay = cx.background_executor().timer(WHEEL_IDLE);
        self.settle = Some(cx.spawn_in(window, async move |view, cx| {
            delay.await;
            let _ = cx.update(|window, cx| {
                let _ = view.update(cx, |this, cx| this.finish(true, Some(window), cx));
            });
        }));
        cx.stop_propagation();
    }

    fn pinch(&mut self, event: &PinchEvent, window: &mut Window, cx: &mut Context<Self>) {
        let active = self
            .navigation
            .as_ref()
            .is_some_and(|gesture| matches!(gesture.input, Input::Pinch));
        if matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            if active {
                self.finish(event.phase == TouchPhase::Ended, Some(window), cx);
                cx.stop_propagation();
            }
            return;
        }
        if self
            .navigation
            .as_ref()
            .is_some_and(|gesture| matches!(gesture.input, Input::Middle { .. }))
        {
            return;
        }
        let view = self.layout();
        let next = zoom(
            view.transform,
            event.position - view.viewport.origin,
            1. + f64::from(event.delta),
        );
        if !active && (next == view.transform || !valid(next)) {
            return;
        }
        if !active {
            self.finish(true, Some(window), cx);
            reserve_keys(cx, &["escape"], "!(!TweeqZuiNavigation)");
            self.begin(Input::Pinch, cx);
        }
        self.preview(next, cx);
        cx.stop_propagation();
    }
}

impl Render for PaneZui {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = StyleProfile::resolve(window, cx, self.palette);
        let dots = self.dots;
        let color = style.colors.muted;
        let content = self.content.clone();
        let weak = cx.weak_entity();
        let measured = weak.clone();
        style.text(
            div()
                .id("pane-zui")
                .size_full()
                .min_w_0()
                .min_h_0()
                .bg(style.colors.input)
                .track_focus(&self.focus)
                .when(self.navigation.is_some(), |el| {
                    el.key_context("TweeqZuiNavigation")
                })
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if this.navigation.is_some() && event.keystroke.key == "escape" {
                        this.cancel_navigation(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }))
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                            let layout = measured
                                .update(cx, |this, _| {
                                    this.viewport = bounds;
                                    this.layout()
                                })
                                .ok()?;
                            let child = content.as_ref().map(|content| {
                                let child = content(layout, window, cx);
                                prepaint_content(child, bounds, window, cx)
                            });
                            Some((hitbox, layout, child))
                        },
                        move |_, prepared, window, cx| {
                            let Some((hit, layout, child)) = prepared else {
                                return;
                            };
                            if dots {
                                paint_grid(layout, color, window);
                            }
                            let id = hit.id;
                            let scroll_hit = hit.clone();
                            let view = weak.clone();
                            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                                if phase == DispatchPhase::Bubble
                                    && window.captured_hitbox().is_none()
                                    && !window.default_prevented()
                                {
                                    let _ = view.update(cx, |this, cx| {
                                        let ending = matches!(
                                            event.touch_phase,
                                            TouchPhase::Ended | TouchPhase::Cancelled
                                        );
                                        if scroll_hit.should_handle_scroll(window)
                                            || ending
                                                && this.navigation.as_ref().is_some_and(|gesture| {
                                                    matches!(gesture.input, Input::Wheel)
                                                })
                                        {
                                            this.track_scroll(event, window, cx);
                                        }
                                    });
                                }
                            });
                            let view = weak.clone();
                            window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                                if phase == DispatchPhase::Bubble
                                    && window.captured_hitbox().is_none()
                                    && !window.default_prevented()
                                {
                                    let _ = view.update(cx, |this, cx| {
                                        let ending = matches!(
                                            event.phase,
                                            TouchPhase::Ended | TouchPhase::Cancelled
                                        );
                                        if hit.should_handle_scroll(window)
                                            || ending
                                                && this.navigation.as_ref().is_some_and(|gesture| {
                                                    matches!(gesture.input, Input::Pinch)
                                                })
                                        {
                                            this.pinch(event, window, cx);
                                        }
                                    });
                                }
                            });
                            let view = weak.clone();
                            window.on_mouse_event(
                                move |event: &MouseDownEvent, phase, window, cx| {
                                    if phase != DispatchPhase::Bubble
                                        || event.button != MouseButton::Middle
                                        || !id.is_hovered(window)
                                        || window.default_prevented()
                                        || window.captured_hitbox().is_some()
                                    {
                                        return;
                                    }
                                    let _ = view.update(cx, |this, cx| {
                                        if let Some(capture) = DragCapture::begin_middle(
                                            id,
                                            window,
                                            cx,
                                            Self::cancel_navigation,
                                        ) {
                                            this.finish(true, Some(window), cx);
                                            reserve_keys(cx, &["escape"], "!(!TweeqZuiNavigation)");
                                            window.focus(&this.focus, cx);
                                            this.begin(
                                                Input::Middle {
                                                    capture,
                                                    origin: event.position,
                                                },
                                                cx,
                                            );
                                            cx.notify();
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        }
                                    });
                                },
                            );
                            let view = weak.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ = view.update(cx, |this, cx| {
                                            if let Some(Navigation {
                                                input: Input::Middle { capture, origin },
                                                ..
                                            }) = &this.navigation
                                            {
                                                if capture.accepts_move(event, window) {
                                                    this.preview(
                                                        pan(
                                                            this.transform,
                                                            event.position - *origin,
                                                        ),
                                                        cx,
                                                    );
                                                } else {
                                                    this.cancel_navigation(window, cx);
                                                }
                                                cx.stop_propagation();
                                            }
                                        });
                                    }
                                },
                            );
                            let view = weak.clone();
                            window.on_mouse_event(
                                move |event: &MouseUpEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture
                                        && event.button == MouseButton::Middle
                                    {
                                        let _ = view.update(cx, |this, cx| {
                                            if let Some(Navigation {
                                                input: Input::Middle { capture, origin },
                                                ..
                                            }) = &this.navigation
                                            {
                                                let owned = capture.accepts_up(event, window);
                                                if owned {
                                                    this.preview(
                                                        pan(
                                                            this.transform,
                                                            event.position - *origin,
                                                        ),
                                                        cx,
                                                    );
                                                }
                                                this.finish(owned, Some(window), cx);
                                                cx.stop_propagation();
                                            }
                                        });
                                    }
                                },
                            );
                            if let Some(mut child) = child {
                                child.paint(window, cx);
                            }
                        },
                    )
                    .size_full(),
                ),
        )
    }
}

fn paint_grid(layout: ZuiLayout, color: gpui::Hsla, window: &mut Window) {
    let scale = layout.transform.scale;
    let opacity = ((scale - 0.1) / 0.3).clamp(0., 1.) as f32;
    if opacity == 0. {
        return;
    }
    let bounds = layout.viewport;
    let mut step = 20. * scale;
    let minimum_step =
        (f64::from(bounds.size.width) * f64::from(bounds.size.height) / 16_384.).sqrt();
    while step < minimum_step {
        step *= 2.;
    }
    let [ox, oy] = layout.transform.world_to_screen([0.; 2]);
    let mut y = px(oy.rem_euclid(step) as f32);
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        while y < bounds.size.height {
            let mut x = px(ox.rem_euclid(step) as f32);
            while x < bounds.size.width {
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + point(x, y), size(px(1.), px(1.))),
                    color.opacity(opacity),
                ));
                x += px(step as f32);
            }
            y += px(step as f32);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{HitboxId, Modifiers, TestAppContext, VisualTestContext, WindowOptions};

    #[test]
    fn middle_release_commits_and_capture_loss_escape_and_external_edits_cancel() {
        let cx = &mut TestAppContext::single();
        let (handle, pane, events, _subscription) = cx.update(|cx| {
            let handle = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    cx.new(|cx| PaneZui::new(window, cx))
                })
                .unwrap();
            let pane = handle.entity(cx).unwrap();
            let events = cx.new(|_| Vec::new());
            let sub = events.update(cx, |_, cx| {
                cx.subscribe(&pane, |events, _, event, _| events.push(*event))
            });
            (handle, pane, events, sub)
        });
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        let origin = point(px(28.), px(30.));
        let end = point(px(56.), px(36.));
        for action in ["commit", "loss", "escape", "external"] {
            visual.update(|window, cx| {
                pane.update(cx, |pane, cx| {
                    window.activate_window();
                    window.focus(&pane.focus, cx);
                    let capture = DragCapture::simulated_button_release(
                        HitboxId::placeholder(),
                        None,
                        action != "loss",
                        MouseButton::Middle,
                        window,
                    );
                    pane.begin(Input::Middle { capture, origin }, cx);
                    pane.preview(pan(pane.transform, end - origin), cx);
                    cx.notify();
                })
            });
            visual.run_until_parked();
            if action == "escape" {
                visual.simulate_keystrokes("escape");
            } else if action == "external" {
                visual.update(|window, cx| {
                    pane.update(cx, |pane, cx| {
                        assert!(pane.set_transform(
                            ViewTransform {
                                offset: [94., 15.],
                                scale: 2.
                            },
                            window,
                            cx
                        ));
                    })
                });
            }
            visual.simulate_mouse_up(end, MouseButton::Middle, Modifiers::none());
            visual.simulate_mouse_up(end, MouseButton::Middle, Modifiers::none());
            cx.read(|cx| {
                let expected = if action == "external" {
                    ViewTransform {
                        offset: [94., 15.],
                        scale: 2.,
                    }
                } else {
                    ViewTransform {
                        offset: [-28., -6.],
                        scale: 1.,
                    }
                };
                assert_eq!(pane.read(cx).transform(), expected);
            });
        }
        cx.read(|cx| {
            let events = events.read(cx);
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(event, ZuiEvent::Commit { .. }))
                    .count(),
                1
            );
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(event, ZuiEvent::Cancel(_)))
                    .count(),
                3
            );
        });
    }
}

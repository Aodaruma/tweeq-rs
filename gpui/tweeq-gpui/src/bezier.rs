use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, EventEmitter, FocusHandle, Focusable,
    HitboxBehavior, HitboxId, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathBuilder, Pixels, Point, Role, Subscription, Window, canvas, div, point,
    prelude::*, px, quad, size,
};
use tweeq_core::ParamId;

use crate::{
    ExactEditEvent, NumberPalette, Popover, PopoverDismiss, PopoverPlacement, StyleProfile,
    capture::DragCapture,
    exact_edit::ExactEdit,
    motion::Tween,
    popover::{at_visible_anchor, entrance},
    style::POPUP,
};

pub type CubicBezierEditEvent = ExactEditEvent<[f64; 4]>;
type ReadCurve = dyn Fn(&App) -> [f64; 4];

const HANDLE: Pixels = px(7.5);
const PAD_INSET: Pixels = px(10.);

fn working_pad(panel: Bounds<Pixels>) -> Bounds<Pixels> {
    panel.inset(PAD_INSET)
}

fn normalized(value: [f64; 4]) -> [f64; 4] {
    value.map(|coordinate| {
        if coordinate.is_finite() {
            coordinate.clamp(0., 1.)
        } else {
            0.
        }
    })
}

fn point_on_pad(bounds: Bounds<Pixels>, [x, y]: [f64; 2]) -> Point<Pixels> {
    point(
        bounds.left() + bounds.size.width * x as f32,
        bounds.bottom() - bounds.size.height * y as f32,
    )
}

fn control_point(bounds: Bounds<Pixels>, value: [f64; 4], handle: usize) -> Point<Pixels> {
    point_on_pad(bounds, [value[handle * 2], value[handle * 2 + 1]])
}

fn target_at(
    bounds: Bounds<Pixels>,
    value: [f64; 4],
    position: Point<Pixels>,
    preferred: Option<usize>,
) -> Option<usize> {
    let distance = |index| {
        let offset = position - control_point(bounds, value, index);
        f32::from(offset.x).hypot(offset.y.into())
    };
    let [a, b] = [distance(0), distance(1)];
    let handle = if a == b {
        preferred.unwrap_or(1)
    } else {
        usize::from(b < a)
    };
    (a.min(b) <= f32::from(HANDLE + px(3.))).then_some(handle)
}

fn move_handle(
    mut value: [f64; 4],
    handle: usize,
    bounds: Bounds<Pixels>,
    position: Point<Pixels>,
) -> [f64; 4] {
    if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
        value[handle * 2] = (f64::from(f32::from(position.x - bounds.left()))
            / f64::from(f32::from(bounds.size.width)))
        .clamp(0., 1.);
        value[handle * 2 + 1] = (f64::from(f32::from(bounds.bottom() - position.y))
            / f64::from(f32::from(bounds.size.height)))
        .clamp(0., 1.);
    }
    value
}

struct Drag {
    capture: DragCapture,
    origin: Point<Pixels>,
    bounds: Bounds<Pixels>,
    handle: usize,
}

/// A thumbnail and a square editor for the four normalized Bézier control coordinates.
pub struct CubicBezier {
    read: Box<ReadCurve>,
    edit: ExactEdit<[f64; 4]>,
    palette: NumberPalette,
    scope: FocusHandle,
    button: FocusHandle,
    handles: [FocusHandle; 2],
    anchor: Bounds<Pixels>,
    open: bool,
    entrance: Tween<f32>,
    hover: Option<usize>,
    drag: Option<Drag>,
    _subscriptions: [Subscription; 2],
}

impl Focusable for CubicBezier {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.scope.clone()
    }
}

impl EventEmitter<CubicBezierEditEvent> for CubicBezier {}

impl CubicBezier {
    pub fn new(
        id: ParamId,
        read: impl Fn(&App) -> [f64; 4] + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let scope = cx.focus_handle();
        let blur = cx.on_focus_out(&scope, window, |this, _, window, cx| {
            this.dismiss(window, cx)
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.dismiss(window, cx);
            }
        });
        Self {
            read: Box::new(read),
            edit: ExactEdit::new(id),
            palette: NumberPalette::default(),
            scope,
            button: cx.focus_handle().tab_stop(true),
            handles: std::array::from_fn(|_| cx.focus_handle().tab_stop(false)),
            anchor: Bounds::default(),
            open: false,
            entrance: Tween::default(),
            hover: None,
            drag: None,
            _subscriptions: [blur, activation],
        }
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    /// Rolls back the active handle gesture before a host-side value replacement.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            drag.capture.release(window);
        }
        self.finish(false, cx);
    }

    fn value(&self, cx: &App) -> [f64; 4] {
        normalized(self.edit.current().unwrap_or_else(|| (self.read)(cx)))
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.button, cx);
        self.open = true;
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.cancel(window, cx);
        self.open = false;
        self.entrance = Tween::default();
        self.hover = None;
        cx.notify();
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            self.cancel(window, cx);
        } else {
            window.focus(&self.button, cx);
            self.dismiss(window, cx);
        }
    }

    fn begin(&mut self, cx: &mut Context<Self>) -> bool {
        let before = (self.read)(cx);
        if before.into_iter().all(f64::is_finite)
            && let Some(event) = self.edit.begin(before)
        {
            cx.emit(event);
            true
        } else {
            false
        }
    }

    fn preview(&mut self, next: [f64; 4], cx: &mut Context<Self>) {
        if let Some(event) = self.edit.preview(next) {
            cx.emit(event);
        }
        cx.notify();
    }

    fn finish(&mut self, commit: bool, cx: &mut Context<Self>) {
        if let Some(event) = self.edit.finish(commit) {
            cx.emit(event);
        }
        cx.notify();
    }

    fn focused_handle(&self, window: &Window) -> Option<usize> {
        self.handles
            .iter()
            .position(|focus| focus.is_focused(window))
    }

    fn down(
        &mut self,
        event: &MouseDownEvent,
        bounds: Bounds<Pixels>,
        hitbox: HitboxId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open || self.drag.is_some() {
            return;
        }
        if let Some(handle) = target_at(
            bounds,
            self.value(cx),
            event.position,
            self.focused_handle(window),
        ) && let Some(capture) = DragCapture::begin(hitbox, window, cx, Self::cancel)
        {
            window.focus(&self.handles[handle], cx);
            self.drag = Some(Drag {
                capture,
                origin: event.position,
                bounds,
                handle,
            });
            cx.notify();
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn sample(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        let (handle, bounds, origin) = (drag.handle, drag.bounds, drag.origin);
        if self.edit.current().is_none() && (position == origin || !self.begin(cx)) {
            return;
        }
        let next = move_handle(self.value(cx), handle, bounds, position);
        self.preview(next, cx);
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        bounds: Bounds<Pixels>,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(drag) = &self.drag {
            if drag.capture.accepts_move(event, window) {
                self.sample(event.position, cx);
            } else {
                self.cancel(window, cx);
            }
            cx.stop_propagation();
        }
        let hover = if hovered && self.open {
            target_at(
                bounds,
                self.value(cx),
                event.position,
                self.focused_handle(window),
            )
        } else {
            None
        };
        if self.hover != hover {
            self.hover = hover;
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        let Some(drag) = &self.drag else {
            return;
        };
        if drag.capture.accepts_up(event, window) {
            self.sample(event.position, cx);
            self.drag.take().unwrap().capture.release(window);
            self.finish(true, cx);
        } else {
            self.cancel(window, cx);
        }
        cx.stop_propagation();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.key == "escape" && self.open {
            self.escape(window, cx);
        } else if matches!(key.key.as_str(), "enter" | "space") && self.button.is_focused(window) {
            if !event.is_held {
                self.open(window, cx);
                window.focus(&self.handles[0], cx);
            }
        } else if key.key == "tab" && self.open {
            if self.drag.is_some() {
                self.cancel(window, cx);
            }
            match (key.modifiers.shift, self.focused_handle(window)) {
                (false, None) => window.focus(&self.handles[0], cx),
                (false, Some(0)) => window.focus(&self.handles[1], cx),
                (true, Some(1)) => window.focus(&self.handles[0], cx),
                (true, Some(0)) => window.focus(&self.button, cx),
                (backwards, _) => {
                    // Deferred popup elements are painted after the rest of the gallery.
                    // Leave from the trigger's tab position instead of from the popup.
                    self.dismiss(window, cx);
                    window.focus(&self.button, cx);
                    if backwards {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
            }
        } else if self.drag.is_none()
            && !key.modifiers.control
            && !key.modifiers.platform
            && let Some(handle) = self.focused_handle(window)
        {
            let (axis, direction) = match key.key.as_str() {
                "left" => (0, -1.),
                "right" => (0, 1.),
                "down" => (1, -1.),
                "up" => (1, 1.),
                _ => return,
            };
            let mut value = self.value(cx);
            let index = handle * 2 + axis;
            let step = if key.modifiers.shift { 0.1 } else { 0.01 };
            value[index] = (value[index] + step * direction).clamp(0., 1.);
            if self.begin(cx) {
                self.preview(value, cx);
                self.finish(true, cx);
            }
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn picker(
        &self,
        value: [f64; 4],
        style: &StyleProfile,
        themed: bool,
        opacity: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let palette = self.palette;
        let picker = cx.weak_entity();
        let close = picker.clone();
        let hovered = self.hover;
        let active = self.drag.as_ref().map(|drag| drag.handle);
        let handles = self.handles.clone();
        let readouts = (0..2).map(|index| {
            let x = value[index * 2];
            let y = value[index * 2 + 1];
            div()
                .id(("bezier-handle", index))
                .role(Role::Slider)
                .aria_label(if index == 0 {
                    "First control point"
                } else {
                    "Second control point"
                })
                .aria_value(format!("X {x:.3}, Y {y:.3}"))
                .aria_description("Arrow keys adjust X or Y; Shift uses a larger step")
                .track_focus(&self.handles[index])
                .absolute()
                .left(gpui::relative(x as f32))
                .top(gpui::relative((1. - y) as f32))
                .ml(-HANDLE)
                .mt(-HANDLE)
                .size(HANDLE * 2.)
        });
        let radius = if themed {
            style.metrics.popover_radius
        } else {
            px(13.)
        };
        let border = if themed {
            style.colors.border
        } else {
            palette.border.opacity(0.75)
        };
        let panel = div()
            .relative()
            .size(POPUP)
            .rounded(radius)
            .bg(if themed {
                style.colors.popover
            } else {
                palette.surface().opacity(0.78).into()
            })
            .when_else(
                style.surface_shadow.is_some(),
                |el| el.shadow(style.surface_shadow.clone().unwrap()),
                |el| el.shadow_md(),
            )
            .cursor(if active.is_some() {
                CursorStyle::ClosedHand
            } else if hovered.is_some() {
                CursorStyle::OpenHand
            } else {
                CursorStyle::Arrow
            })
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |panel_bounds, hitbox, window, _| {
                        let bounds = working_pad(panel_bounds);
                        let down = picker.clone();
                        let hitbox_id = hitbox.id;
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && hitbox_id.is_hovered(window)
                            {
                                let _ = down.update(cx, |this, cx| {
                                    this.down(event, bounds, hitbox_id, window, cx)
                                });
                            }
                        });
                        let motion = picker.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = motion.update(cx, |this, cx| {
                                    this.mouse_move(
                                        event,
                                        bounds,
                                        hitbox_id.is_hovered(window),
                                        window,
                                        cx,
                                    )
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ =
                                    picker.update(cx, |this, cx| this.mouse_up(event, window, cx));
                            }
                        });
                        window.paint_quad(quad(
                            panel_bounds,
                            radius,
                            palette.surface().opacity(0.),
                            px(1.),
                            border,
                            gpui::BorderStyle::Solid,
                        ));
                        paint_curve(bounds, value, px(2.), palette, window);
                        for (index, focus) in handles.iter().enumerate() {
                            let start = if index == 0 {
                                point_on_pad(bounds, [0., 0.])
                            } else {
                                point_on_pad(bounds, [1., 1.])
                            };
                            let center = control_point(bounds, value, index);
                            let mut line = PathBuilder::stroke(px(1.));
                            line.move_to(start);
                            line.line_to(center);
                            if let Ok(line) = line.build() {
                                window.paint_path(line, palette.focus.opacity(0.62));
                            }
                            let focused = focus.is_focused(window);
                            let radius = HANDLE + if focused { px(2.) } else { px(0.) };
                            let fill = if hovered == Some(index) || active == Some(index) {
                                palette.focus
                            } else {
                                palette.surface()
                            };
                            window.paint_quad(quad(
                                Bounds::new(
                                    center - point(radius, radius),
                                    size(radius * 2., radius * 2.),
                                ),
                                radius,
                                fill,
                                px(2.),
                                palette.focus,
                                gpui::BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(PAD_INSET)
                    .left(PAD_INSET)
                    .size(POPUP - PAD_INSET * 2.)
                    .children(readouts),
            );
        Popover::new(self.anchor, PopoverPlacement::BottomStart)
            .with_gap(px(4.))
            .with_opacity(opacity)
            .light("bezier-picker", panel, move |reason, window, cx| {
                let _ = close.update(cx, |this, cx| match reason {
                    PopoverDismiss::Outside => this.dismiss(window, cx),
                    PopoverDismiss::Escape => this.escape(window, cx),
                });
            })
    }
}

impl Render for CubicBezier {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.value(cx);
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let themed = StyleProfile::active(window, cx).is_some();
        let ring = style.colors.ring;
        let width = style.metrics.button_height;
        let hover = if themed {
            style.colors.input_hover
        } else {
            palette.selection.into()
        };
        let opacity = self.open.then(|| entrance(&mut self.entrance, window, cx));
        let view = cx.weak_entity();
        let on_clipped = view.clone();
        div()
            .id("bezier")
            .track_focus(&self.scope)
            .relative()
            .size(width)
            .flex_none()
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .id("bezier-thumbnail")
                    .role(Role::Button)
                    .track_focus(&self.button)
                    .aria_label("Cubic Bézier")
                    .aria_expanded(self.open)
                    .aria_value(format!(
                        "{:.3}, {:.3}, {:.3}, {:.3}",
                        value[0], value[1], value[2], value[3]
                    ))
                    .size(width)
                    .rounded(style.metrics.radius)
                    .cursor_pointer()
                    .bg(if self.open {
                        hover
                    } else if themed {
                        style.colors.input
                    } else {
                        palette.focus.opacity(0.12).into()
                    })
                    .border_1()
                    .border_color(style.colors.input_border)
                    .focus(move |style| style.border_color(ring))
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds: Bounds<Pixels>, (), window, cx| {
                                paint_curve(bounds.inset(px(2.)), value, px(1.5), palette, window);
                                let _ = view.update(cx, |this, cx| {
                                    if this.anchor != bounds {
                                        this.anchor = bounds;
                                        if this.open {
                                            let view = cx.weak_entity();
                                            window.defer(cx, move |_, cx| {
                                                let _ = view.update(cx, |_, cx| cx.notify());
                                            });
                                        }
                                    }
                                });
                            },
                        )
                        .size_full(),
                    ),
            )
            .children(opacity.map(|opacity| {
                at_visible_anchor(
                    self.picker(value, &style, themed, opacity, cx)
                        .into_any_element(),
                    move |window, cx| {
                        let _ = on_clipped.update(cx, |this, cx| this.dismiss(window, cx));
                    },
                )
            }))
    }
}

fn paint_curve(
    bounds: Bounds<Pixels>,
    value: [f64; 4],
    width: Pixels,
    palette: NumberPalette,
    window: &mut Window,
) {
    let mut curve = PathBuilder::stroke(width);
    curve.move_to(point_on_pad(bounds, [0., 0.]));
    curve.cubic_bezier_to(
        point_on_pad(bounds, [1., 1.]),
        control_point(bounds, value, 0),
        control_point(bounds, value, 1),
    );
    if let Ok(curve) = curve.build() {
        window.paint_path(curve, palette.focus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowOptions, rgb};
    use tweeq_core::EditSessionId;

    const START: [f64; 4] = [0.25, 0.1, 0.25, 1.];

    #[test]
    fn bezier_fades_without_moving_the_picker_or_its_handle_hits_and_restarts_on_open() {
        for hosted in [false, true] {
            let cx = &TestAppContext::single();
            let palette = NumberPalette {
                border: rgb(0xc02384).into(),
                ..NumberPalette::default()
            };
            let window = cx.update(|cx| {
                cx.open_window(WindowOptions::default(), |window, cx| {
                    window.activate_window();
                    if hosted {
                        let mut style = StyleProfile::tweeq(palette);
                        style.metrics.button_height = px(32.);
                        StyleProfile::apply(window, cx, Some(style));
                    }
                    cx.new(|cx| {
                        let mut curve = CubicBezier::new(
                            ParamId::from_static("bezier-motion"),
                            |_| START,
                            window,
                            cx,
                        );
                        curve.palette = palette;
                        curve
                    })
                })
                .unwrap()
            });
            let curve = cx.update(|cx| window.entity(cx).unwrap());
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_resize(size(px(320.), px(360.)));
            let body = |visual: &mut VisualTestContext| {
                visual.update(|window, cx| {
                    window.draw(cx).clear(cx);
                    let scale = window.scale_factor();
                    window
                        .painted_quads()
                        .iter()
                        .find(|quad| {
                            quad.border_color.h == palette.border.h
                                && quad.bounds.size.width.as_f32() / scale == POPUP.as_f32()
                        })
                        .map(|quad| {
                            let bounds = quad.bounds.map(|p| px(p.as_f32() / scale));
                            (bounds, quad.border_color.a)
                        })
                })
            };
            assert!(body(&mut visual).is_none());
            let trigger = cx.read(|cx| curve.read(cx).anchor.center());
            visual.simulate_click(trigger, Modifiers::none());
            body(&mut visual);
            cx.read(|cx| {
                let curve = curve.read(cx);
                assert!(curve.open, "trigger {trigger:?}, anchor {:?}", curve.anchor);
            });
            frame(&mut visual, 32);
            let (during, alpha) = body(&mut visual).unwrap();
            let final_alpha = if hosted { 1. } else { 0.75 };
            assert!((alpha - final_alpha * 0.6846).abs() < 0.002, "{alpha}");
            visual.simulate_mouse_move(
                control_point(working_pad(during), START, 0),
                None,
                Modifiers::none(),
            );
            cx.read(|cx| assert_eq!(curve.read(cx).hover, Some(0)));
            frame(&mut visual, 32);
            assert_eq!(body(&mut visual), Some((during, final_alpha)));
            visual.simulate_keystrokes("tab");
            visual.update(|window, cx| assert!(curve.read(cx).handles[0].is_focused(window)));
            visual.simulate_keystrokes("escape");
            assert!(body(&mut visual).is_none());
            visual.simulate_click(trigger, Modifiers::none());
            body(&mut visual);
            frame(&mut visual, 32);
            assert!(body(&mut visual).unwrap().1 < final_alpha);
            visual.simulate_click(point(px(300.), px(320.)), Modifiers::none());
            assert!(body(&mut visual).is_none());
        }
    }

    fn pad() -> Bounds<Pixels> {
        working_pad(Bounds::new(point(px(20.), px(40.)), size(POPUP, POPUP)))
    }

    #[test]
    fn pad_uses_bottom_left_origin_and_clamps_only_the_active_point() {
        let bounds = pad();
        assert_eq!(bounds.size, size(px(220.), px(220.)));
        assert_eq!(point_on_pad(bounds, [0., 0.]), point(px(30.), px(270.)));
        assert_eq!(point_on_pad(bounds, [1., 1.]), point(px(250.), px(50.)));
        assert_eq!(
            target_at(bounds, START, control_point(bounds, START, 0), None),
            Some(0)
        );
        assert_eq!(
            target_at(bounds, START, control_point(bounds, START, 1), None),
            Some(1)
        );
        assert_eq!(target_at(bounds, START, bounds.center(), None), None);
        assert_eq!(
            move_handle(START, 0, bounds, point(px(140.), px(105.))),
            [0.5, 0.75, 0.25, 1.]
        );
        assert_eq!(
            move_handle(START, 0, bounds, point(px(-10.), px(-1.))),
            [0., 1., 0.25, 1.]
        );
        assert_eq!(
            move_handle(START, 1, bounds, point(px(300.), px(400.))),
            [0.25, 0.1, 1., 0.]
        );
    }

    #[test]
    fn curve_samples_share_one_edit_and_capture_loss_cannot_commit_it_twice() {
        let source = ParamId::from_static("curve");
        let session = EditSessionId::from_u64(1);
        let mut edit = ExactEdit::new(source);
        let next = move_handle(START, 0, pad(), point(px(140.), px(105.)));
        assert_eq!(
            edit.begin(START),
            Some(ExactEditEvent::Begin {
                session,
                source,
                before: START
            })
        );
        assert_eq!(
            edit.preview(next),
            Some(ExactEditEvent::Preview {
                session,
                value: next
            })
        );
        assert!(edit.preview(next).is_none());
        assert_eq!(edit.before(), Some(START));
        assert_eq!(edit.finish(false), Some(ExactEditEvent::Cancel { session }));
        assert!(edit.finish(true).is_none());
    }
}

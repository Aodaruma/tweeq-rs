use std::{rc::Rc, time::Duration};

use gpui::{
    App, Bounds, Context, DispatchPhase, EventEmitter, FocusHandle, Focusable, HitboxBehavior,
    HitboxId, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, Pixels, Point, Role, SharedString, Subscription, Task, Toggled, Window, canvas,
    div, point, prelude::*, px,
};
use tweeq_core::{EditEvent, ParamId};

use crate::{
    GroupPosition, NumberPalette, SelectionContext, StyleProfile,
    button::{button_face, icon_glyph},
    capture::DragCapture,
    motion::{Curve, Tween, mix_color, mix_fill},
    selection::{Intent, SelectionKind, SelectionLink, route},
    value_edit::ValueEdit,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BooleanKind {
    ButtonToggle,
    Checkbox,
    Switch,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BooleanAction {
    Toggle,
    Set(bool),
}

impl BooleanAction {
    fn apply(self, current: bool) -> bool {
        match self {
            Self::Toggle => !current,
            Self::Set(value) => value,
        }
    }

    fn intent(self) -> Intent<'static> {
        Intent::Boolean(match self {
            Self::Toggle => None,
            Self::Set(value) => Some(value),
        })
    }
}

const HOLD: Duration = Duration::from_millis(200);

fn drag_action(dx: Pixels) -> BooleanAction {
    if dx.abs() <= px(3.) {
        BooleanAction::Toggle
    } else {
        BooleanAction::Set(dx > px(0.))
    }
}

fn key_action(key: &str, kind: BooleanKind) -> Option<BooleanAction> {
    match key {
        // ButtonToggle uses GPUI's button click activation for Enter and Space.
        _ if kind == BooleanKind::ButtonToggle => None,
        "space" => Some(BooleanAction::Toggle),
        "t" | "y" | "1" | "p" => Some(BooleanAction::Set(true)),
        "f" | "n" | "0" | "m" => Some(BooleanAction::Set(false)),
        _ => None,
    }
}

struct Press {
    start: Point<Pixels>,
    initial: bool,
    preview: Option<bool>,
    action: Option<BooleanAction>,
    capture: DragCapture,
    _hold: Task<()>,
}

/// A host-owned boolean styled as a button toggle, checkbox, or switch.
/// Each activation or drag emits one edit transaction; the host applies previews and Undo.
pub struct Boolean {
    label: SharedString,
    label_visible: bool,
    icon: Option<SharedString>,
    kind: BooleanKind,
    read: Rc<dyn Fn(&App) -> bool>,
    selection: Option<SelectionLink>,
    palette: NumberPalette,
    position: GroupPosition,
    focus: FocusHandle,
    disabled: bool,
    press: Option<Press>,
    edit: ValueEdit<bool>,
    track_hovered: bool,
    hover_fill: Tween<f32>,
    track_fill: Tween<f32>,
    feedback: Tween<f32>,
    choice_fill: Tween<f32>,
    thumb_left: Tween<Pixels>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<EditEvent> for Boolean {}

impl Focusable for Boolean {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Boolean {
    pub fn new(
        id: ParamId,
        label: impl Into<SharedString>,
        kind: BooleanKind,
        read: impl Fn(&App) -> bool + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let blur = cx.on_blur(&focus, window, Self::cancel);
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
        });
        Self {
            label: label.into(),
            label_visible: true,
            icon: None,
            kind,
            read: Rc::new(read),
            selection: None,
            palette: NumberPalette::default(),
            position: GroupPosition::Only,
            focus,
            disabled: false,
            press: None,
            edit: ValueEdit::new(id),
            track_hovered: false,
            hover_fill: Tween::default(),
            track_fill: Tween::default(),
            feedback: Tween::default(),
            choice_fill: Tween::default(),
            thumb_left: Tween::default(),
            _subscriptions: [blur, activation],
        }
    }

    /// Opt into window-local selection and batch edits. Configure disabled state first.
    pub fn with_selection(
        mut self,
        selection: gpui::Entity<SelectionContext>,
        cx: &mut Context<Self>,
    ) -> Self {
        if !self.disabled {
            let read = self.read.clone();
            let link = SelectionLink::register(
                selection,
                self.edit.id,
                SelectionKind::Boolean,
                move |cx| tweeq_core::ParamValue::Boolean(read(cx)),
                Self::cancel,
                cx,
            );
            self.read = link.reader(self.read, |value| match value {
                tweeq_core::ParamValue::Boolean(value) => Some(*value),
                _ => None,
            });
            self.selection = Some(link);
        }
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.focus = self.focus.tab_stop(!disabled);
        self
    }

    /// Use an external row label while retaining the control's accessible name.
    pub fn with_hidden_label(mut self) -> Self {
        self.label_visible = false;
        self
    }

    pub fn with_icon(mut self, glyph: impl Into<SharedString>) -> Self {
        self.icon = Some(glyph.into());
        self
    }

    pub fn with_position(mut self, position: GroupPosition) -> Self {
        self.position = position;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    /// Cancel an in-progress edit before a host-side value replacement.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(press) = self.press.take() {
            press.capture.release(window);
            self.edit.finish(false);
            self.emit(cx);
            cx.notify();
        }
    }

    fn emit(&mut self, cx: &mut Context<Self>) {
        route(self.selection.as_ref(), self.edit.drain(), None, cx);
    }

    fn apply(&mut self, before: bool, action: BooleanAction, cx: &mut Context<Self>) {
        let after = action.apply(before);
        if (before != after
            || self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.can_batch(cx)))
            && self.edit.begin(before)
        {
            self.edit.preview(after);
            self.edit.finish(true);
            route(
                self.selection.as_ref(),
                self.edit.drain(),
                Some(action.intent()),
                cx,
            );
        }
    }

    fn activate(&mut self, action: BooleanAction, cx: &mut Context<Self>) {
        if !self.disabled && self.press.is_none() {
            let value = (self.read)(cx);
            self.apply(value, action, cx);
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.disabled || key.modifiers.control || key.modifiers.platform || key.modifiers.alt {
            return;
        }
        if key.key == "escape" && self.press.is_some() {
            self.cancel(window, cx);
        } else if let Some(action) = key_action(&key.key, self.kind) {
            if !event.is_held {
                self.activate(action, cx);
            }
        } else if key.key == "tab" {
            self.cancel(window, cx);
            if key.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn down(
        &mut self,
        event: &MouseDownEvent,
        hitbox: HitboxId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.press.is_some() {
            return;
        }
        let Some(capture) = DragCapture::begin(hitbox, window, cx, Self::cancel) else {
            return;
        };
        window.focus(&self.focus, cx);
        let timer = cx.background_executor().clone();
        let hold = cx.spawn_in(window, async move |view, cx| {
            timer.timer(HOLD).await;
            let _ = cx.update(|window, cx| {
                let _ = view.update(cx, |this, cx| {
                    if let Some(press) = &this.press
                        && press.preview.is_none()
                        && press.capture.is_held(window)
                    {
                        let start = press.start;
                        this.sample(start, true, cx);
                    }
                });
            });
        });
        self.press = Some(Press {
            start: event.position,
            initial: (self.read)(cx),
            preview: None,
            action: None,
            capture,
            _hold: hold,
        });
        cx.stop_propagation();
    }

    fn sample(&mut self, position: Point<Pixels>, held: bool, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        let offset = position - press.start;
        if press.preview.is_none() {
            // shortcut: GPUI's mouse dispatch does not identify the pointer device.
            if !held && f32::from(offset.x).hypot(offset.y.into()) < 3. {
                return;
            }
            self.edit.begin(press.initial);
        }
        let action = drag_action(offset.x);
        let value = action.apply(press.initial);
        if press.action != Some(action) {
            press.action = Some(action);
            press.preview = Some(value);
            self.edit.preview(value);
            route(
                self.selection.as_ref(),
                self.edit.drain(),
                Some(action.intent()),
                cx,
            );
            cx.notify();
        }
    }

    fn up(
        &mut self,
        event: &MouseUpEvent,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(press) = &self.press else { return };
        if event.button != MouseButton::Left {
            return;
        }
        if !press.capture.accepts_up(event, window) {
            self.cancel(window, cx);
        } else {
            self.sample(event.position, false, cx);
            let press = self.press.take().unwrap();
            press.capture.release(window);
            if press.preview.is_some() {
                self.edit.finish(true);
            } else if bounds.contains(&event.position) {
                self.apply(press.initial, BooleanAction::Toggle, cx);
            }
            self.emit(cx);
            cx.notify();
        }
        cx.stop_propagation();
    }
}

fn check_mark(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let center = bounds.center();
            let unit = bounds.size.width / 12.;
            let at = |x, y| center + point(unit * x, unit * y);
            let mut mark = PathBuilder::stroke(unit * 1.8);
            mark.move_to(at(-4., 0.));
            mark.line_to(at(-1.2, 2.8));
            mark.line_to(at(4., -2.8));
            if let Ok(path) = mark.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size_full()
}

impl Render for Boolean {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let colors = &style.colors;
        let themed = StyleProfile::active(window, cx).is_some();
        let ring = colors.ring;
        let primary_hover = colors.primary_hover;
        let hover = colors.input_hover;
        let active = self.press.as_ref().and_then(|press| press.preview);
        let value = active.unwrap_or_else(|| (self.read)(cx));
        let toggled = if value { Toggled::True } else { Toggled::False };
        let disabled = self.disabled;
        let focused = !disabled && self.focus.is_focused(window);
        let button_toggle = self.kind == BooleanKind::ButtonToggle;
        let is_switch = self.kind == BooleanKind::Switch;
        let curve = if button_toggle {
            Curve::Hover
        } else {
            Curve::Active
        };
        let value_progress = self
            .track_fill
            .scalar(u8::from(value) as f32, curve, window, cx);
        let hover_progress = self.hover_fill.scalar(
            u8::from(!disabled && self.track_hovered) as f32,
            curve,
            window,
            cx,
        );
        let on_hover = cx.listener(|this, hovered: &bool, _, cx| {
            this.track_hovered = *hovered;
            cx.notify();
        });
        let resting = if is_switch {
            colors.switch_track
        } else {
            colors.input
        };
        let (fill, normal_layer) = if disabled && !button_toggle {
            mix_fill(resting.opacity(0.), colors.muted.into(), value_progress)
        } else {
            mix_fill(resting, colors.primary, value_progress)
        };
        let (fill, layers) = if hover_progress == 0. {
            (fill, [normal_layer, None, None])
        } else {
            let (hover_fill, hover_layer) = mix_fill(hover, primary_hover, value_progress);
            let (fill, crossfade_layer) = mix_fill(fill, hover_fill, hover_progress);
            (
                fill,
                [
                    normal_layer.map(|fill| fill.opacity(1. - hover_progress)),
                    crossfade_layer,
                    hover_layer.map(|fill| fill.opacity(hover_progress)),
                ],
            )
        };
        let root = div()
            .id("boolean")
            .when(!disabled, |el| el.track_focus(&self.focus))
            .on_key_down(cx.listener(Self::key))
            .aria_label(self.label.clone())
            .aria_toggled(toggled);
        if button_toggle {
            let radius = style.metrics.radius;
            return self
                .position
                .style_at(
                    style
                        .input(button_face(
                            root.role(Role::Button)
                                .debug_selector(|| "boolean-toggle".into())
                                .relative()
                                .children(layers.into_iter().flatten().map(|fill| {
                                    self.position
                                        .style_at(div().absolute().inset_0().bg(fill), radius)
                                })),
                            if self.label_visible {
                                self.label.clone()
                            } else {
                                "".into()
                            },
                            self.icon.clone(),
                            style.metrics.button_height,
                            style.metrics.button_padding,
                        ))
                        .h(style.metrics.button_height)
                        .min_w(style.metrics.button_height),
                    style.metrics.radius,
                )
                .bg(fill)
                .text_color(mix_color(
                    colors.foreground,
                    colors.on_primary,
                    value_progress,
                ))
                .border_1()
                .border_color(colors.input_border)
                .when_else(
                    disabled,
                    |el| el.opacity(0.45),
                    |el| {
                        el.cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .focus(move |s| s.border_color(ring))
                            .on_hover(on_hover)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.activate(BooleanAction::Toggle, cx)
                            }))
                    },
                )
                .into_any_element();
        }

        let (width, height) = if is_switch {
            (style.metrics.switch_width, style.metrics.switch_height)
        } else {
            (style.metrics.checkbox, style.metrics.checkbox)
        };
        let feedback =
            self.feedback
                .scalar(u8::from(active.is_some()) as f32, Curve::Active, window, cx);
        let position = self.position;
        let corners = |el: gpui::Div| {
            if is_switch {
                if themed && style.metrics.radius == px(0.) {
                    el
                } else {
                    el.rounded_full()
                }
            } else {
                position.style_at(el, style.metrics.radius.min(height / 4.))
            }
        };
        let track = corners(div())
            .id("boolean-track")
            .debug_selector(|| "boolean-track".into())
            .relative()
            .flex_none()
            .w(width)
            .h(height)
            .bg(fill)
            .border_1()
            .border_color(if disabled {
                colors.border
            } else if focused {
                if value {
                    if themed { ring } else { colors.on_primary }
                } else {
                    ring
                }
            } else {
                colors.input_border
            })
            .when(!disabled, |el| el.on_hover(on_hover))
            .children(
                layers
                    .into_iter()
                    .flatten()
                    .map(|fill| corners(div().absolute().inset_0().bg(fill))),
            );
        let track = if is_switch {
            let thumb_height = if themed { height - px(4.) } else { px(16.) };
            let thumb_width = thumb_height + px(4.) * feedback;
            let inset = if themed { px(1.) } else { px(3.) };
            let target_left = if value {
                width
                    - inset
                    - px(2.)
                    - thumb_height
                    - if active.is_some() { px(4.) } else { px(0.) }
            } else {
                inset
            };
            let left = self.thumb_left.sample(
                target_left,
                Curve::Active,
                |from, to, t| from + (to - from) * t,
                window,
                cx,
            );
            let thumb = colors.switch_thumb;
            let (thumb_fill, thumb_overlay) = mix_fill(
                thumb,
                if themed {
                    thumb
                } else {
                    colors.on_primary.into()
                },
                value_progress,
            );
            track.child(
                div()
                    .absolute()
                    .top(inset)
                    .left(left)
                    .w(thumb_width)
                    .h(thumb_height)
                    .rounded_full()
                    .debug_selector(|| "boolean-thumb".into())
                    .bg(thumb_fill)
                    .children(
                        thumb_overlay
                            .map(|fill| div().absolute().inset_0().rounded_full().bg(fill)),
                    ),
            )
        } else {
            let mark_size = if themed { height * 0.75 } else { px(18.) };
            let mark_color = if value {
                colors.on_primary
            } else {
                colors.muted.opacity(if themed { 0. } else { 0.35 })
            };
            track.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex_none()
                            .size(mark_size)
                            .debug_selector(|| "checkbox-mark".into())
                            .child(if let Some(icon) = &self.icon {
                                icon_glyph(icon.clone())
                                    .size_full()
                                    .text_size(if themed { mark_size } else { px(17.) })
                                    .line_height(mark_size)
                                    .text_color(mark_color)
                                    .into_any_element()
                            } else {
                                check_mark(mark_color).into_any_element()
                            }),
                    ),
            )
        };
        let badges = if !is_switch && (active.is_some() || feedback > 0.) {
            let target = active.map_or_else(
                || self.choice_fill.target().unwrap_or(0.),
                |value| u8::from(value) as f32,
            );
            let on = self.choice_fill.scalar(target, Curve::Active, window, cx);
            let badge = px(18.);
            let spread = height * (1. + 0.2 * feedback);
            Some([false, true].map(|state| {
                let selected = if state { on } else { 1. - on };
                let accent = mix_color(colors.border, ring, selected);
                let (fill, layer) = if state {
                    mix_fill(colors.window, colors.primary, selected)
                } else {
                    (colors.window, None)
                };
                div()
                    .absolute()
                    .top((style.metrics.input_height - badge) / 2.)
                    .left(if state {
                        width + spread - badge
                    } else {
                        -spread
                    })
                    .size(badge)
                    .rounded_full()
                    .border_1()
                    .border_color(accent)
                    .bg(fill)
                    .children(layer.map(|fill| div().absolute().inset_0().rounded_full().bg(fill)))
                    .debug_selector(move || {
                        if state { "checkbox-on" } else { "checkbox-off" }.into()
                    })
                    .children(
                        state.then(|| {
                            check_mark(mix_color(colors.border, colors.on_primary, selected))
                        }),
                    )
            }))
        } else {
            self.choice_fill = Tween::default();
            None
        };
        let view = cx.weak_entity();
        let row = root
            .role(if is_switch {
                Role::Switch
            } else {
                Role::CheckBox
            })
            .relative()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(12.))
            .h(style.metrics.input_height)
            .debug_selector(|| "boolean-row".into())
            .when(!disabled, |el| el.cursor_pointer())
            .child(track)
            .children((self.label_visible && !self.label.is_empty()).then(|| {
                style
                    .text(div())
                    .min_w_0()
                    .truncate()
                    .text_color(if disabled {
                        colors.muted
                    } else {
                        colors.foreground
                    })
                    .child(self.label.clone())
            }))
            .children(badges.into_iter().flatten())
            .children((!disabled).then(|| {
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, _| {
                        let down = view.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && hitbox.id.is_hovered(window)
                            {
                                let _ = down
                                    .update(cx, |this, cx| this.down(event, hitbox.id, window, cx));
                            }
                        });
                        let motion = view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = motion.update(cx, |this, cx| {
                                    let Some(press) = &this.press else { return };
                                    if press.capture.accepts_move(event, window) {
                                        this.sample(event.position, false, cx);
                                    } else {
                                        this.cancel(window, cx);
                                    }
                                    cx.stop_propagation();
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ =
                                    view.update(cx, |this, cx| this.up(event, bounds, window, cx));
                            }
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            }));
        div().flex().min_w_0().child(row).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, WindowOptions};
    use tweeq_core::EditOperation;

    use super::*;
    use crate::motion::frame;

    struct Harness {
        control: Entity<Boolean>,
        width: Pixels,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .p(px(48.))
                .child(div().w(self.width).child(self.control.clone()))
        }
    }

    type BooleanFixture = (
        VisualTestContext,
        Entity<Boolean>,
        Rc<Cell<bool>>,
        Entity<Vec<EditEvent>>,
        Subscription,
    );

    fn open(
        cx: &TestAppContext,
        kind: BooleanKind,
        kit: bool,
        label: bool,
        width: Pixels,
    ) -> BooleanFixture {
        let value = Rc::new(Cell::new(false));
        let (handle, control, events, subscription) = cx.update(|cx| {
            let handle = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    if kit {
                        let mut style = StyleProfile::tweeq(NumberPalette::default());
                        style.metrics.input_height = px(32.);
                        style.metrics.checkbox = px(16.);
                        style.metrics.switch_width = px(36.);
                        style.metrics.switch_height = px(20.);
                        StyleProfile::apply(window, cx, Some(style));
                    }
                    let control = cx.new(|cx| {
                        let value = value.clone();
                        let control = Boolean::new(
                            ParamId::from_static("boolean-test"),
                            "A long caption",
                            kind,
                            move |_| value.get(),
                            window,
                            cx,
                        );
                        if label {
                            control
                        } else {
                            control.with_hidden_label()
                        }
                    });
                    cx.new(|_| Harness { control, width })
                })
                .unwrap();
            let control = handle.entity(cx).unwrap().read(cx).control.clone();
            let events = cx.new(|_| Vec::new());
            let subscription = events.update(cx, |_, cx| {
                let value = value.clone();
                let mut before = false;
                cx.subscribe(&control, move |events, _, event, _| {
                    match event {
                        EditEvent::Begin { .. } => before = value.get(),
                        EditEvent::Update {
                            operation: EditOperation::SetBoolean(next),
                            ..
                        } => {
                            value.set(*next);
                        }
                        EditEvent::Cancel { .. } => value.set(before),
                        _ => {}
                    }
                    events.push(event.clone());
                })
            });
            (handle, control, events, subscription)
        });
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        visual.update(|window, cx| {
            window.activate_window();
            window.draw(cx).clear(cx);
        });
        visual.run_until_parked();
        (visual, control, value, events, subscription)
    }

    fn press(visual: &mut VisualTestContext, control: &Entity<Boolean>, start: Point<Pixels>) {
        visual.update(|window, cx| {
            control.update(cx, |control, cx| {
                window.focus(&control.focus, cx);
                control.press = Some(Press {
                    start,
                    initial: (control.read)(cx),
                    preview: None,
                    action: None,
                    capture: DragCapture::simulated_release(
                        HitboxId::placeholder(),
                        None,
                        true,
                        window,
                    ),
                    _hold: Task::ready(()),
                });
                cx.notify();
            });
        });
        visual.run_until_parked();
    }

    #[test]
    fn checkbox_click_hold_and_shortcuts_keep_toggle_separate_from_forced_values() {
        let mut value = BooleanAction::Toggle.apply(false);
        assert!(value);
        assert!(!drag_action(px(0.)).apply(value));
        assert!(drag_action(px(12.)).apply(value));
        value = drag_action(px(-12.)).apply(value);
        assert!(!value);
        for (key, expected) in [("p", true), ("f", false), ("space", true)] {
            value = key_action(key, BooleanKind::Checkbox).unwrap().apply(value);
            assert_eq!(value, expected);
        }
        assert!(key_action("p", BooleanKind::ButtonToggle).is_none());
    }

    #[test]
    fn checkbox_centers_painted_track_and_mark_in_labeled_and_label_free_rows() {
        for kit in [false, true] {
            for label in [false, true] {
                let cx = &TestAppContext::single();
                let width = px(if label { 37. } else { 80. });
                let (mut visual, control, value, events, _sub) =
                    open(cx, BooleanKind::Checkbox, kit, label, width);
                let row = visual.debug_bounds("boolean-row").unwrap();
                let track = visual.debug_bounds("boolean-track").unwrap();
                let mark = visual.debug_bounds("checkbox-mark").unwrap();
                assert_eq!(track.size.height, px(if kit { 16. } else { 24. }));
                assert_eq!(row.size.height, px(if kit { 32. } else { 24. }));
                assert_eq!(row.size.width, if label { width } else { track.size.width });
                assert_eq!(row.center().y, track.center().y);
                assert_eq!(mark.center(), track.center());
                visual.update(|window, _| {
                    assert!(
                        window
                            .painted_quads()
                            .iter()
                            .any(|quad| { quad.bounds == track.scale(window.scale_factor()) })
                    );
                });

                let at = if label {
                    row.right() - px(1.)
                } else {
                    track.center().x
                };
                let start = point(at, row.center().y);
                press(&mut visual, &control, start);
                visual.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
                assert!(value.get());
                press(
                    &mut visual,
                    &control,
                    point(row.right() + px(1.), row.center().y),
                );
                visual.simulate_mouse_up(
                    point(row.right() + px(1.), row.center().y),
                    MouseButton::Left,
                    Modifiers::none(),
                );
                assert!(value.get());
                assert_eq!(cx.read(|cx| events.read(cx).len()), 3);
            }
        }
    }

    #[test]
    fn checkbox_badges_move_and_highlight_in_flight_then_retract_after_commit() {
        for kit in [false, true] {
            let cx = &TestAppContext::single();
            let (mut visual, control, value, events, _sub) =
                open(cx, BooleanKind::Checkbox, kit, true, px(130.));
            let track = visual.debug_bounds("boolean-track").unwrap();
            let start = track.center();
            press(&mut visual, &control, start);
            assert!(visual.debug_bounds("checkbox-on").is_none());
            visual
                .update(|_, cx| control.update(cx, |control, cx| control.sample(start, true, cx)));
            visual.run_until_parked();
            assert!(value.get());
            frame(&mut visual, 32);
            let midway = visual.debug_bounds("checkbox-off").unwrap();
            assert_eq!(midway.center().y, track.center().y);
            assert!(midway.left() < track.left() - track.size.width);
            frame(&mut visual, 40);
            let open = visual.debug_bounds("checkbox-off").unwrap();
            assert!(open.left() < midway.left());

            let left = start - point(px(12.), px(0.));
            visual
                .update(|_, cx| control.update(cx, |control, cx| control.sample(left, false, cx)));
            visual.run_until_parked();
            frame(&mut visual, 20);
            let color = visual.update(|window, _| {
                window
                    .painted_quads()
                    .into_iter()
                    .find(|quad| quad.bounds == open.scale(window.scale_factor()))
                    .unwrap()
                    .border_color
            });
            let palette = NumberPalette::default();
            assert_ne!(color, palette.focus);
            assert_ne!(color, palette.border);
            visual.simulate_mouse_up(left, MouseButton::Left, Modifiers::none());
            assert!(!value.get());
            frame(&mut visual, 32);
            assert!(visual.debug_bounds("checkbox-off").unwrap().left() > open.left());
            frame(&mut visual, 40);
            assert!(visual.debug_bounds("checkbox-off").is_none());
            assert!(matches!(
                cx.read(|cx| events.read(cx).clone()).as_slice(),
                [
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Update { .. },
                    EditEvent::Commit { .. }
                ]
            ));
        }
    }

    #[test]
    fn checkbox_and_toggle_backgrounds_reach_their_profile_hover_roles_on_time() {
        for (kind, name, duration) in [
            (BooleanKind::Checkbox, "boolean-track", 64),
            (BooleanKind::ButtonToggle, "boolean-toggle", 150),
        ] {
            let cx = &TestAppContext::single();
            let (mut visual, control, value, _events, _sub) = open(cx, kind, false, true, px(120.));
            let bounds = visual.debug_bounds(name).unwrap();
            let fill = |visual: &mut VisualTestContext| {
                visual.update(|window, _| {
                    window
                        .painted_quads()
                        .into_iter()
                        .find(|quad| quad.bounds == bounds.scale(window.scale_factor()))
                        .unwrap()
                        .background
                })
            };
            let colors = StyleProfile::tweeq(NumberPalette::default()).colors;
            assert_eq!(fill(&mut visual), colors.input);
            visual.simulate_mouse_move(bounds.center(), None, Modifiers::none());
            visual.update(|window, cx| window.draw(cx).clear(cx));
            visual.run_until_parked();
            assert!(
                cx.read(|cx| control.read(cx).track_hovered),
                "{name} at {bounds:?}"
            );
            visual.update(|window, cx| window.draw(cx).clear(cx));
            frame(&mut visual, duration / 2);
            let halfway = fill(&mut visual);
            assert_ne!(halfway, colors.input);
            assert_ne!(halfway, colors.input_hover);
            frame(&mut visual, duration / 2 + 1);
            assert_eq!(fill(&mut visual), colors.input_hover);
            if kind == BooleanKind::ButtonToggle {
                visual.simulate_click(bounds.center(), Modifiers::none());
                assert!(value.get());
                frame(&mut visual, duration + 1);
                assert_eq!(fill(&mut visual), colors.primary_hover);
            }
        }
    }

    #[test]
    fn switch_stretch_and_release_retarget_from_the_painted_thumb_and_cancel_once() {
        for kit in [false, true] {
            let cx = &TestAppContext::single();
            let (mut visual, control, value, events, _sub) =
                open(cx, BooleanKind::Switch, kit, false, px(110.));
            let off = visual.debug_bounds("boolean-thumb").unwrap();
            let start = off.center();
            press(&mut visual, &control, start);
            visual
                .update(|_, cx| control.update(cx, |control, cx| control.sample(start, true, cx)));
            visual.run_until_parked();
            frame(&mut visual, 32);
            let stretching = visual.debug_bounds("boolean-thumb").unwrap();
            assert!(stretching.left() > off.left());
            assert!(
                off.size.width < stretching.size.width
                    && stretching.size.width < off.size.width + px(4.)
            );
            frame(&mut visual, 40);
            let held = visual.debug_bounds("boolean-thumb").unwrap();
            assert_eq!(held.size.width, off.size.width + px(4.));
            visual.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
            frame(&mut visual, 24);
            let releasing = visual.debug_bounds("boolean-thumb").unwrap();
            assert!(
                releasing.size.width < held.size.width && releasing.size.width > off.size.width
            );

            press(&mut visual, &control, start);
            visual
                .update(|_, cx| control.update(cx, |control, cx| control.sample(start, true, cx)));
            visual.run_until_parked();
            let retarget = visual.debug_bounds("boolean-thumb").unwrap();
            assert!((retarget.left() - releasing.left()).abs() <= px(1.));
            assert!((retarget.size.width - releasing.size.width).abs() <= px(1.));
            frame(&mut visual, 24);
            assert!(visual.debug_bounds("boolean-thumb").unwrap().left() < retarget.left());
            visual.simulate_keystrokes("escape");
            assert!(value.get());
            frame(&mut visual, 70);
            let settled = visual.debug_bounds("boolean-thumb").unwrap();
            assert_eq!(settled.size.width, off.size.width);
            assert!(settled.left() > held.left());
            assert_eq!(frame(&mut visual, 16), 0);
            assert!(matches!(
                cx.read(|cx| events.read(cx).clone()).as_slice(),
                [
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Commit { .. },
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Cancel { .. }
                ]
            ));
        }
    }
}

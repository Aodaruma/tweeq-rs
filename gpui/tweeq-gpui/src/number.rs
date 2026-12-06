use std::rc::Rc;

use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, ElementInputHandler, EventEmitter,
    FocusHandle, Focusable, HitboxBehavior, HitboxId, KeyDownEvent, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder,
    Pixels, Point, Role, SharedString, Subscription, Window, anchored, canvas, deferred, div, fill,
    point, prelude::*, px, quad, size,
};
use tweeq_core::{EditEvent, GestureModifiers, NumberConstraints, ParamId, TweakGesture};

use crate::{
    GroupPosition, NumberPalette, SelectionContext, StyleProfile,
    angle::{
        DialSweep, Rotation, SNAP_INNER, SNAP_OUTER, dial_label, distance, key_held, needle_side,
        radial,
    },
    capture::DragCapture,
    edit::{NumberEdit, NumberMotion, NumberSnap, parse_number_expression_index},
    motion::{Curve, Tween},
    relative_motion::DragSample,
    selection::{Intent, SelectionKind, SelectionLink, route},
    style::{RADIUS, RELATED, digits, field},
    text::{Draft, TextLayout, TextPaint},
};

struct Pointer {
    last: Point<Pixels>,
    started: bool,
    resume_text: bool,
    started_focused: bool,
    motion: Motion,
    capture: DragCapture,
}

enum Motion {
    Scrub {
        gesture: TweakGesture,
        speed: f64,
        base: Option<f64>,
        delta: f64,
    },
    Dial {
        rotation: Rotation,
        initial: f64,
        pointer_absolute: bool,
        snap: bool,
    },
}

/// Single-value Windows number field emitting core edit events.
///
/// The host owns the value and undo history. `read_value` should read the
/// currently displayed value, including host-applied previews.
pub struct Number {
    edit: NumberEdit,
    label: SharedString,
    read_value: Rc<dyn Fn(&App) -> f64>,
    selection: Option<SelectionLink>,
    text_index: usize,
    palette: NumberPalette,
    focus: FocusHandle,
    pointer: Option<Pointer>,
    dial_snap: Option<f64>,
    angle_offset: f64,
    dial_hovered: bool,
    dial_scale: Tween<f32>,
    field_hovered: bool,
    field_hover: Tween<f32>,
    field_ring: Tween<f32>,
    wide: bool,
    rotary_focus: bool,
    scrub_finished: bool,
    bar_origin: Option<f64>,
    suffix: SharedString,
    position: GroupPosition,
    leading_icon: Option<SharedString>,
    inner_padding: [Pixels; 2],
    reset: Option<f64>,
    reset_menu: Option<Point<Pixels>>,
    disabled: bool,
    invalid: bool,
    pub(crate) draft: Option<Draft>,
    pub(crate) text_layout: Option<TextLayout>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<EditEvent> for Number {}

impl Focusable for Number {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Number {
    pub fn new(
        id: ParamId,
        label: impl Into<SharedString>,
        constraints: NumberConstraints,
        read_value: impl Fn(&App) -> f64 + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let blur = cx.on_blur(&focus, window, |this, window, cx| {
            this.scrub_finished = false;
            this.rotary_focus = false;
            if window.is_window_active() && this.draft.is_some() {
                this.finish_text(window, cx);
            } else {
                this.cancel(window, cx);
            }
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
            cx.notify();
        });
        Self {
            edit: NumberEdit::new(id, constraints),
            label: label.into(),
            read_value: Rc::new(read_value),
            selection: None,
            text_index: 0,
            palette: NumberPalette::default(),
            focus,
            pointer: None,
            dial_snap: None,
            angle_offset: -90.,
            dial_hovered: false,
            dial_scale: Tween::default(),
            field_hovered: false,
            field_hover: Tween::default(),
            field_ring: Tween::default(),
            wide: true,
            rotary_focus: false,
            scrub_finished: false,
            bar_origin: Some(0.),
            suffix: "".into(),
            position: GroupPosition::Only,
            leading_icon: None,
            inner_padding: [px(0.); 2],
            reset: None,
            reset_menu: None,
            disabled: false,
            invalid: false,
            draft: None,
            text_layout: None,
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
            let read = self.read_value.clone();
            let link = SelectionLink::register(
                selection,
                self.edit.id,
                SelectionKind::Number(self.edit.constraints),
                move |cx| tweeq_core::ParamValue::Number(read(cx)),
                |this, window, cx| {
                    if this.draft.is_some() {
                        this.finish_text(window, cx);
                    } else {
                        this.cancel(window, cx);
                    }
                },
                cx,
            );
            self.read_value = link.reader(self.read_value, |value| match value {
                tweeq_core::ParamValue::Number(value) => Some(*value),
                _ => None,
            });
            self.selection = Some(link);
        }
        self
    }

    /// Add a rotary dial for this value in degrees. Hold Q during a dial drag
    /// to snap before applying the number's step and bounds.
    pub fn with_angle_dial(mut self, snap_degrees: f64) -> Self {
        self.dial_snap = Some(snap_degrees);
        self.bar_origin = None;
        self.suffix = "°".into();
        self
    }

    pub fn with_angle_offset(mut self, degrees: f64) -> Self {
        self.angle_offset = degrees;
        self
    }

    pub fn with_bar(mut self, origin: Option<f64>) -> Self {
        self.bar_origin = origin;
        self
    }

    pub fn with_suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = suffix.into();
        self
    }

    pub fn with_position(mut self, position: GroupPosition) -> Self {
        self.position = position;
        self
    }

    /// A decorative glyph at the start of the number field.
    pub fn with_leading_icon(mut self, glyph: impl Into<SharedString>) -> Self {
        self.leading_icon = Some(glyph.into());
        self
    }

    pub(crate) fn with_inner_padding(mut self, left: Pixels, right: Pixels) -> Self {
        self.inner_padding = [left, right];
        self
    }

    pub fn with_reset(mut self, value: f64) -> Self {
        self.reset = Some(value);
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.focus = self.focus.tab_stop(!disabled);
        self
    }

    pub fn with_invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    /// Cancel before a host-side replacement of the value. Apply the
    /// replacement after the queued `Cancel` event (e.g. with `Window::defer`)
    /// and notify this view after updating the host value.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_pointer = self.release_pointer(window);
        let had_draft = self.draft.take().is_some();
        let had_menu = self.reset_menu.take().is_some();
        self.edit.finish(false);
        self.emit_events(cx);
        if had_draft {
            self.input_changed(window, cx);
        } else if had_pointer || had_menu {
            cx.notify();
        }
    }

    fn emit_events(&mut self, cx: &mut Context<Self>) {
        route(
            self.selection.as_ref(),
            self.edit.sessions.drain(),
            None,
            cx,
        );
    }

    fn window_closed(&mut self, cx: &mut Context<Self>) {
        if self.pointer.take().is_some() {
            self.edit.finish(false);
            self.emit_events(cx);
            cx.notify();
        }
    }

    fn preview_motion(
        &mut self,
        motion: NumberMotion,
        absolute: Option<f64>,
        cx: &mut Context<Self>,
    ) {
        self.edit.motion(motion);
        route(
            self.selection.as_ref(),
            self.edit.sessions.drain(),
            Some(Intent::Motion(NumberMotion {
                absolute: absolute.or(motion.absolute),
                ..motion
            })),
            cx,
        );
    }

    fn preview_expression(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let valid = self.edit.preview_text_index(text, self.text_index);
        route(
            self.selection.as_ref(),
            self.edit.sessions.drain(),
            Some(Intent::Expression(text)),
            cx,
        );
        valid
    }

    fn start_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_text_at((self.read_value)(cx), window, cx);
    }

    fn start_text_at(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.begin(value) {
            self.text_index = self
                .selection
                .as_ref()
                .map_or(0, |selection| selection.index(cx));
            self.rotary_focus = false;
            self.scrub_finished = false;
            self.draft = Some(Draft::new(value.to_string()));
            self.emit_events(cx);
            self.input_changed(window, cx);
        }
    }

    pub(crate) fn finish_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = self.draft.take() {
            let valid = draft.marked.is_none()
                && (!draft.modified || self.preview_expression(&draft.text, cx));
            self.edit.finish(valid);
            self.emit_events(cx);
            self.input_changed(window, cx);
        }
    }

    pub(crate) fn input_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(draft) = &self.draft
            && draft.modified
            && draft.marked.is_none()
        {
            let text = draft.text.clone();
            self.preview_expression(&text, cx);
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(crate) fn selection_changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.disabled
            || self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.marked.is_some())
        {
            if key.key == "escape" && crate::pane_modal::in_modal(window) {
                window.prevent_default();
            }
            return;
        }
        match key.key.as_str() {
            "q" if self.refresh_snap(key.modifiers, true, cx) => {}
            "a" | "r" if self.rotating() => cx.notify(),
            "enter" if event.is_held => {}
            "escape"
                if self.pointer.is_some() || self.draft.is_some() || self.reset_menu.is_some() =>
            {
                self.cancel(window, cx)
            }
            "enter" if self.draft.is_some() => self.finish_text(window, cx),
            "enter" if self.pointer.is_none() && (self.dial_snap.is_none() || self.wide) => {
                self.start_text(window, cx)
            }
            "up" | "down" if self.pointer.is_none() => {
                let direction = if key.key == "up" { 1. } else { -1. };
                let step = self.step();
                let speed = (if key.modifiers.alt { 0.1 } else { 1. })
                    * if key.modifiers.shift { 10. } else { 1. };
                let delta = direction
                    * step.unwrap_or(
                        if self.range().is_some_and(|(min, max, _)| max - min <= 1.) {
                            0.1
                        } else {
                            1.
                        },
                    )
                    * if step.is_some() {
                        f64::max(speed, 1.)
                    } else {
                        speed
                    };
                let value = (self.read_value)(cx);
                if let Some(draft) = &mut self.draft {
                    let base = parse_number_expression_index(
                        &draft.text,
                        self.edit.initial_value().unwrap_or(value),
                        self.text_index,
                    )
                    .unwrap_or(value);
                    *draft = Draft::new((base + delta).to_string());
                    draft.modified = true;
                    self.input_changed(window, cx);
                } else if self.edit.begin(value) {
                    self.preview_motion(
                        NumberMotion {
                            absolute: None,
                            delta,
                            snap: NumberSnap::None,
                        },
                        None,
                        cx,
                    );
                    self.edit.finish(true);
                    self.emit_events(cx);
                    cx.notify();
                }
            }
            "tab" => {
                if self.pointer.is_some() {
                    self.cancel(window, cx);
                }
                self.finish_text(window, cx);
                if key.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            _ => {
                if !self.draft.as_mut().is_some_and(|draft| draft.key(key, cx)) {
                    return;
                }
                self.input_changed(window, cx);
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn refresh_snap(&mut self, modifiers: Modifiers, q: bool, cx: &mut Context<Self>) -> bool {
        let Some(pointer) = &self.pointer else {
            return false;
        };
        for motion in pointer.capture.pending_motion() {
            self.drag_to(motion, cx);
        }
        let pointer = self.pointer.as_mut().unwrap();
        if pointer.started {
            let (motion, absolute) = pointer_motion(pointer, self.dial_snap, modifiers, q);
            self.preview_motion(motion, absolute, cx);
            cx.notify();
        }
        true
    }

    fn step(&self) -> Option<f64> {
        self.edit
            .constraints
            .step
            .filter(|step| step.is_finite() && *step > 0.)
    }

    fn rotating(&self) -> bool {
        self.pointer
            .as_ref()
            .is_some_and(|p| matches!(p.motion, Motion::Dial { .. }))
    }

    fn field_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window) && !self.rotary_focus && !self.scrub_finished
    }

    fn range(&self) -> Option<(f64, f64, f64)> {
        let (min, max, origin) = (
            self.edit.constraints.min?,
            self.edit.constraints.max?,
            self.bar_origin?,
        );
        let span = max - min;
        (span.is_finite() && span > 0. && origin.is_finite()).then_some((min, max, origin))
    }

    fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        bounds: Bounds<Pixels>,
        hitbox: HitboxId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        if self.pointer.is_some() {
            self.cancel(window, cx);
            return;
        }
        let value = (self.read_value)(cx);
        let range = self.range();
        let focused = self.field_focused(window);
        let grabbed = scrub_zone(bounds, event.position, value, range, focused);
        self.rotary_focus = false;
        self.scrub_finished = false;
        window.focus(&self.focus, cx);
        if !grabbed && (focused || self.draft.is_some()) {
            if let Some(draft) = &mut self.draft {
                if draft.marked.is_none()
                    && let Some(layout) = &self.text_layout
                    && layout.line.text.as_ref() == draft.text
                {
                    let byte = layout
                        .line
                        .closest_index_for_x(event.position.x - layout.bounds.left());
                    draft.move_to(byte, event.modifiers.shift);
                    self.selection_changed(window, cx);
                }
            } else {
                self.start_text(window, cx);
            }
        } else {
            let resume = self.draft.is_some();
            if self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.marked.is_some())
            {
                return;
            }
            if resume {
                self.finish_text(window, cx);
            }
            let width = f64::from(f32::from(bounds.size.width)).max(1.);
            let base = range
                .filter(|(min, max, _)| !focused && !grabbed && (*min..=*max).contains(&value))
                .map(|(min, max, _)| {
                    min + (max - min) * f64::from(f32::from(event.position.x - bounds.left()))
                        / width
                });
            self.begin_pointer(
                event.position,
                hitbox,
                Motion::Scrub {
                    gesture: TweakGesture::default(),
                    speed: range.map_or_else(
                        || unranged_speed(self.step()),
                        |(min, max, _)| (max - min) / width,
                    ),
                    base,
                    delta: 0.,
                },
                window,
                cx,
            );
            if let Some(pointer) = &mut self.pointer {
                pointer.resume_text = resume;
                pointer.started_focused = focused;
            }
        }
        cx.stop_propagation();
    }

    fn begin_pointer(
        &mut self,
        position: Point<Pixels>,
        hitbox: HitboxId,
        motion: Motion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let capture =
            if matches!(motion, Motion::Scrub { base: None, .. }) && self.range().is_none() {
                DragCapture::begin_relative(
                    hitbox,
                    position,
                    window,
                    cx,
                    Self::cancel,
                    (Self::drag_to, Self::window_closed),
                )
            } else {
                DragCapture::begin(hitbox, window, cx, Self::cancel)
            };
        self.pointer = capture.map(|capture| Pointer {
            last: position,
            started: false,
            resume_text: false,
            started_focused: false,
            motion,
            capture,
        });
    }

    fn release_pointer(&mut self, window: &mut Window) -> bool {
        if let Some(pointer) = self.pointer.take() {
            pointer.capture.release(window);
            true
        } else {
            false
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pointer) = &self.pointer else { return };
        if !pointer.capture.accepts_move(event, window) {
            self.cancel(window, cx);
        } else {
            for motion in pointer
                .capture
                .motion(event.position, event.modifiers, false)
            {
                self.drag_to(motion, cx);
            }
        }
        cx.stop_propagation();
    }

    fn drag_to(&mut self, sample: DragSample, cx: &mut Context<Self>) {
        let DragSample {
            position,
            modifiers,
            keys,
        } = sample;
        let Some(pointer) = &mut self.pointer else {
            return;
        };
        let motion = position - pointer.last;
        if !pointer.started {
            if motion.x.abs().max(motion.y.abs()) < px(4.)
                || !self.edit.begin((self.read_value)(cx))
            {
                return;
            }
            pointer.started = true;
        }
        pointer.last = position;
        match &mut pointer.motion {
            Motion::Scrub {
                gesture,
                speed,
                delta,
                ..
            } => {
                let update = gesture.update(
                    [f32::from(motion.x), f32::from(motion.y)],
                    *speed,
                    GestureModifiers {
                        fine: modifiers.alt,
                        fast: modifiers.shift,
                        snap: keys.held(b'Q'),
                    },
                    10.,
                    0.01..=100.,
                );
                *delta = update.accumulated_delta;
            }
            Motion::Dial { rotation, .. } => {
                rotation.sample(position, modifiers.alt);
            }
        }
        let (motion, absolute) =
            pointer_motion(pointer, self.dial_snap, modifiers, keys.held(b'Q'));
        self.preview_motion(motion, absolute, cx);
        cx.notify();
    }

    fn mouse_up(
        &mut self,
        event: &MouseUpEvent,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pointer) = &self.pointer else { return };
        if event.button != MouseButton::Left {
            return;
        }
        let Some(samples) = pointer.capture.release_motion(event, window) else {
            self.cancel(window, cx);
            cx.stop_propagation();
            return;
        };
        for motion in samples {
            self.drag_to(motion, cx);
        }
        let pointer = self.pointer.as_ref().unwrap();
        let resume = pointer.resume_text;
        let blur_after_drag = pointer.started
            && !pointer.started_focused
            && matches!(pointer.motion, Motion::Scrub { .. });
        let click_field = !pointer.started && matches!(pointer.motion, Motion::Scrub { .. });
        let shown = self.edit.preview_value();
        self.release_pointer(window);
        self.edit.finish(true);
        self.emit_events(cx);
        if resume {
            self.start_text_at(shown.unwrap_or_else(|| (self.read_value)(cx)), window, cx);
        } else if click_field && hovered {
            self.start_text(window, cx);
        } else if blur_after_drag {
            // Keep keyboard routing for the host's Undo without retaining text focus.
            self.scrub_finished = true;
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn dial(
        &self,
        degrees: f64,
        scale: f32,
        style: &StyleProfile,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = cx.weak_entity();
        let offset = self.angle_offset;
        let disabled = self.disabled;
        let invalid = self.invalid;
        let focus = self.focus.clone();
        let rotary_focus = self.rotary_focus || !self.wide;
        let face = style.metrics.input_height;
        let colors = &style.colors;
        let border = colors.border;
        let ring = colors.ring;
        let needle_color = if disabled {
            colors.muted
        } else {
            colors.on_primary
        };
        let color = if disabled {
            border.opacity(0.).into()
        } else if invalid {
            colors.invalid.into()
        } else if self.dial_hovered {
            colors.primary_hover
        } else {
            colors.primary
        };
        div()
            .id("angle-dial")
            .role(Role::Slider)
            .aria_label("Angle dial")
            .aria_value(format!("{degrees}°"))
            .size(face)
            .flex_none()
            .cursor_pointer()
            .on_hover(cx.listener(|this, hovered, _, cx| {
                this.dial_hovered = *hovered;
                cx.notify();
            }))
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, _| {
                        let center = bounds.center();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if !disabled
                                && phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && hitbox.id.is_hovered(window)
                            {
                                let _ = view.update(cx, |this, cx| {
                                    this.cancel(window, cx);
                                    this.rotary_focus = true;
                                    window.focus(&this.focus, cx);
                                    let degrees = (this.read_value)(cx);
                                    let pointer_absolute =
                                        needle_side(event.position - center, degrees, offset);
                                    let mut rotation = Rotation::new(center, event.position);
                                    if dial_absolute(pointer_absolute) {
                                        rotation.align(degrees, offset);
                                    }
                                    let motion = Motion::Dial {
                                        rotation,
                                        initial: degrees,
                                        pointer_absolute,
                                        snap: false,
                                    };
                                    this.begin_pointer(
                                        event.position,
                                        hitbox.id,
                                        motion,
                                        window,
                                        cx,
                                    );
                                    if let Some(pointer) = &mut this.pointer
                                        && this.edit.begin(degrees)
                                    {
                                        pointer.started = true;
                                        let (motion, absolute) = pointer_motion(
                                            pointer,
                                            this.dial_snap,
                                            event.modifiers,
                                            key_held(b'Q'),
                                        );
                                        this.preview_motion(motion, absolute, cx);
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                });
                            }
                        });
                        let radius = face * scale * 0.5;
                        let circle = Bounds::new(
                            center - point(radius, radius),
                            size(radius * 2., radius * 2.),
                        );
                        let focused = rotary_focus && focus.is_focused(window);
                        window.paint_quad(quad(
                            circle,
                            radius,
                            color,
                            px(if disabled { 1. } else { 0. }),
                            border,
                            gpui::BorderStyle::Solid,
                        ));
                        if focused && !disabled {
                            window.paint_quad(quad(
                                circle.inset(px(-3.)),
                                radius + px(3.),
                                ring.opacity(0.),
                                px(1.),
                                ring,
                                gpui::BorderStyle::Solid,
                            ));
                        }
                        if degrees.is_finite() && offset.is_finite() {
                            let angle = degrees % 360. + offset % 360.;
                            let mut needle = PathBuilder::stroke(px(2.3 * scale));
                            needle.move_to(radial(center, angle, f32::from(radius * 0.25)));
                            needle.line_to(radial(center, angle, f32::from(radius * 0.83)));
                            if let Ok(path) = needle.build() {
                                window.paint_path(path, needle_color);
                            }
                        }
                    },
                )
                .size_full(),
            )
    }

    fn draw_overlay(
        &self,
        degrees: f64,
        window: &Window,
        style: &StyleProfile,
    ) -> Option<impl IntoElement> {
        let pointer = self.pointer.as_ref().filter(|p| p.started)?;
        let Motion::Dial {
            rotation,
            initial,
            pointer_absolute,
            snap,
        } = &pointer.motion
        else {
            return None;
        };
        let center = rotation.center;
        let cursor = pointer.last;
        let snap = *snap;
        let absolute = dial_absolute(*pointer_absolute);
        let initial = *initial;
        let offset = self.angle_offset % 360.;
        let shown = degrees % 360. + offset;
        if !shown.is_finite() {
            return None;
        }
        let step = self
            .dial_snap
            .filter(|s| s.is_finite() && *s > 0.)
            .unwrap_or(45.);
        let ink = style.colors.ring;
        let text_color = style.colors.popover_text;
        let label_face = style.colors.popover;
        let dial_size = style.metrics.input_height;
        let viewport = window.viewport_size();
        Some(
            div().absolute().children([
                deferred(
                    anchored().position(point(px(0.), px(0.))).child(
                        div().w(viewport.width).h(viewport.height).child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, (), window, _| {
                                    let mut marks =
                                        PathBuilder::stroke(px(if snap { 2. } else { 1. }));
                                    for index in 0..((360. / step).ceil() as usize).min(360) {
                                        let angle = offset + index as f64 * step;
                                        marks.move_to(radial(center, angle, SNAP_INNER));
                                        marks.line_to(radial(center, angle, SNAP_OUTER));
                                    }
                                    if let Ok(path) = marks.build() {
                                        window.paint_path(
                                            path,
                                            ink.opacity(if snap { 0.55 } else { 0.28 }),
                                        );
                                    }
                                    let mut active = PathBuilder::stroke(px(2.));
                                    let arrow = if absolute {
                                        active.move_to(radial(center, shown, f32::from(dial_size)));
                                        active.line_to(radial(
                                            center,
                                            shown,
                                            distance(cursor - center) as f32,
                                        ));
                                        None
                                    } else {
                                        DialSweep::new(initial, degrees, offset).and_then(|sweep| {
                                            sweep.draw(&mut active, center, bounds, dial_size)
                                        })
                                    };
                                    if snap && degrees % step == 0. {
                                        active.move_to(radial(center, shown, SNAP_INNER));
                                        active.line_to(radial(center, shown, SNAP_OUTER));
                                    }
                                    if let Ok(path) = active.build() {
                                        window.paint_path(path, ink);
                                    }
                                    if let Some([tip, left, right]) = arrow {
                                        let mut head = PathBuilder::fill();
                                        head.move_to(tip);
                                        head.line_to(left);
                                        head.line_to(right);
                                        head.close();
                                        if let Ok(path) = head.build() {
                                            window.paint_path(path, ink);
                                        }
                                    }
                                },
                            )
                            .size_full(),
                        ),
                    ),
                )
                .with_priority(2),
                deferred(
                    anchored()
                        .position(cursor + point(px(10.), px(-12.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(
                            div()
                                .bg(label_face)
                                .rounded(RADIUS)
                                .max_w((viewport.width - px(16.)).max(px(1.)))
                                .truncate()
                                .px_2()
                                .text_size(px(12.))
                                .text_color(text_color)
                                .child(dial_label(degrees)),
                        ),
                )
                .with_priority(3),
            ]),
        )
    }
}

impl Render for Number {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let main_view = view.clone();
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let tweeq = StyleProfile::active(window, cx).is_none();
        let colors = &style.colors;
        let height = style.metrics.input_height;
        let radius = style.metrics.radius;
        let hover = colors.input_hover;
        let editing = self.draft.is_some();
        let value = (self.read_value)(cx);
        let disabled = self.disabled;
        let invalid = self.invalid
            || !value.is_finite()
            || self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.invalid(cx))
            || self.draft.as_ref().is_some_and(|draft| {
                draft.marked.is_none()
                    && parse_number_expression_index(
                        &draft.text,
                        self.edit.initial_value().unwrap_or(value),
                        self.text_index,
                    )
                    .is_none()
            });
        let text: SharedString = match &self.draft {
            Some(draft) => draft.text.clone().into(),
            None => display_number(value, self.edit.constraints.precision).into(),
        };
        let suffix = self.suffix.clone();
        let position = self.position;
        let [icon_offset, right_padding] = self.inner_padding;
        let has_icon = self.leading_icon.is_some();
        let left_padding = icon_offset + if has_icon { px(17.) } else { px(0.) };
        let focused = self.field_focused(window);
        let hover_strength = (tweeq && !disabled).then(|| {
            self.field_hover.scalar(
                if self.field_hovered { 1. } else { 0. },
                Curve::Hover,
                window,
                cx,
            )
        });
        let ring_strength = if tweeq && !disabled {
            self.field_ring
                .scalar(if focused { 1. } else { 0. }, Curve::Hover, window, cx)
        } else {
            self.field_hover = Tween::default();
            self.field_ring = Tween::default();
            if focused { 1. } else { 0. }
        };
        let background = hover_strength.map_or(colors.input, |strength| {
            palette
                .background
                .blend(palette.hover().opacity(strength))
                .into()
        });
        let field_border = if invalid {
            colors.invalid
        } else if ring_strength > 0. {
            colors.ring.opacity(ring_strength)
        } else if disabled {
            colors.border
        } else {
            colors.input_border
        };
        let text_palette = NumberPalette {
            foreground: if invalid {
                colors.invalid
            } else if disabled {
                colors.muted
            } else {
                colors.foreground
            },
            ..style.text_palette(palette)
        };
        let field = style.input(
            div()
                .id("tweeq-number")
                .role(Role::TextInput)
                .aria_label(self.label.clone())
                .aria_value(text.clone())
                .aria_description("Enter to edit, Escape to cancel")
                .flex_1()
                .bg(background.opacity(if disabled { 0. } else { 1. }))
                .when(!disabled, |el| {
                    el.when(!tweeq, |el| el.hover(move |style| style.bg(hover)))
                        .on_hover(cx.listener(|this, hovered, _, cx| {
                            this.field_hovered = *hovered;
                            cx.notify();
                        }))
                })
                .when_some(self.reset.filter(|_| !disabled), |el, _| {
                    el.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            this.cancel(window, cx);
                            window.focus(&this.focus, cx);
                            this.reset_menu = Some(event.position);
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    )
                })
                .font_features(digits())
                .cursor(if disabled {
                    CursorStyle::Arrow
                } else if editing {
                    CursorStyle::IBeam
                } else {
                    CursorStyle::ResizeLeftRight
                })
                .child(
                    canvas(
                        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                        move |bounds, hitbox, window, cx| {
                            let Some(view) = view.upgrade() else { return };
                            let hitbox_id = hitbox.id;
                            let down = view.downgrade();
                            window.on_mouse_event(
                                move |event: &MouseDownEvent, phase, window, cx| {
                                    if phase != DispatchPhase::Bubble
                                        || event.button != MouseButton::Left
                                    {
                                        return;
                                    }
                                    let _ = down.update(cx, |this, cx| {
                                        if hitbox_id.is_hovered(window) {
                                            this.mouse_down(event, bounds, hitbox_id, window, cx);
                                        }
                                    });
                                },
                            );
                            view.update(cx, |this, cx| {
                                let active = this.pointer.as_ref().is_some_and(|p| p.started);
                                let hovered = !disabled && hitbox_id.is_hovered(window);
                                let range = this.range();
                                let grab_hovered = hovered
                                    && scrub_zone(
                                        bounds,
                                        window.mouse_position(),
                                        value,
                                        range,
                                        focused,
                                    );
                                if grab_hovered || active {
                                    window.set_cursor_style(CursorStyle::ResizeLeftRight, &hitbox);
                                }
                                paint_number(
                                    window,
                                    NumberPaint {
                                        bounds,
                                        value,
                                        range,
                                        step: this.step(),
                                        palette,
                                        hovered,
                                        hover_strength: hover_strength.unwrap_or(if hovered {
                                            1.
                                        } else {
                                            0.
                                        }),
                                        grab_hovered,
                                        focused,
                                        active,
                                        disabled,
                                        position,
                                        radius,
                                        has_icon,
                                    },
                                );
                                let constraints = this.edit.constraints;
                                let stepped_and_clamped = this.step().is_some()
                                    && constraints.clamp_min
                                    && constraints.clamp_max
                                    && constraints.min.is_some_and(f64::is_finite)
                                    && constraints.max.is_some_and(f64::is_finite);
                                if !stepped_and_clamped
                                    && let Some(Pointer {
                                        motion: Motion::Scrub { gesture, .. },
                                        started: true,
                                        ..
                                    }) = &this.pointer
                                {
                                    paint_sensitivity(
                                        window, bounds, value, range, gesture, palette,
                                    );
                                }
                                this.text_layout = Some(TextLayout::paint(
                                    TextPaint {
                                        text,
                                        suffix,
                                        palette: text_palette,
                                        focused,
                                        left_aligned: false,
                                    },
                                    this.draft.as_ref(),
                                    Bounds::new(
                                        bounds.origin + point(left_padding, px(0.)),
                                        size(
                                            (bounds.size.width - left_padding - right_padding)
                                                .max(px(0.)),
                                            bounds.size.height,
                                        ),
                                    ),
                                    window,
                                    cx,
                                ));
                                if field_border.a > 0. {
                                    let outset = if tweeq && !invalid && ring_strength > 0. {
                                        px(1.)
                                    } else {
                                        px(0.)
                                    };
                                    window.paint_quad(quad(
                                        bounds.inset(-outset),
                                        position.corners_at(radius + outset),
                                        field_border.opacity(0.),
                                        px(1.),
                                        field_border,
                                        gpui::BorderStyle::Solid,
                                    ));
                                }
                            });
                            if editing {
                                let focus = view.read(cx).focus.clone();
                                window.handle_input(
                                    &focus,
                                    ElementInputHandler::new(bounds, view),
                                    cx,
                                );
                            }
                        },
                    )
                    .size_full(),
                )
                .children(self.leading_icon.clone().map(|icon| {
                    div()
                        .absolute()
                        .left(px(3.) + icon_offset)
                        .top_0()
                        .w(px(12.))
                        .h(height)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(palette.muted())
                        .child(icon)
                })),
        );
        let field = position.style_at(field.relative(), radius);
        let dial = self.dial_snap.is_some();
        let expanded = !disabled && (self.rotating() || self.dial_hovered);
        let dial_scale = dial.then(|| {
            self.dial_scale
                .scalar(if expanded { 1.8 } else { 1. }, Curve::Hover, window, cx)
        });
        div()
            .id("number-control")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| {
                if event.keystroke.key == "q"
                    && this.refresh_snap(event.keystroke.modifiers, false, cx)
                {
                    cx.stop_propagation();
                } else if matches!(event.keystroke.key.as_str(), "a" | "r") && this.rotating() {
                    cx.notify();
                }
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.refresh_snap(event.modifiers, key_held(b'Q'), cx);
            }))
            .relative()
            .flex()
            .items_center()
            .gap(style.metrics.gap)
            .w_full()
            .min_w_0()
            .h(height)
            .children(dial_scale.map(|scale| self.dial(value, scale, &style, cx)))
            .children((!dial || self.wide).then_some(field))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        if dial {
                            let wide = bounds.size.width > height * 4.;
                            if main_view.upgrade().is_some_and(|view| {
                                let number = view.read(cx);
                                number.wide != wide
                                    && number.pointer.is_none()
                                    && number.draft.is_none()
                            }) {
                                let view = main_view.clone();
                                window.defer(cx, move |_, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        if this.pointer.is_none() && this.draft.is_none() {
                                            this.wide = wide;
                                            cx.notify();
                                        }
                                    });
                                });
                            }
                        }
                        let outside = main_view.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && !bounds.contains(&event.position)
                            {
                                let _ = outside.update(cx, |this, cx| this.finish_text(window, cx));
                            }
                        });
                        let motion = main_view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = motion
                                    .update(cx, |this, cx| this.mouse_move(event, window, cx));
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = main_view.update(cx, |this, cx| {
                                    this.mouse_up(
                                        event,
                                        bounds.contains(&event.position),
                                        window,
                                        cx,
                                    )
                                });
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(self.draw_overlay(value, window, &style))
            .children(self.reset_menu.zip(self.reset).map(|(position, value)| {
                deferred(
                    anchored().position(position).snap_to_window().child(
                        div()
                            .id("number-reset-menu")
                            .occlude()
                            .rounded(px(13.))
                            .bg(palette.surface())
                            .border_1()
                            .border_color(palette.border)
                            .shadow_md()
                            .p(RELATED)
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.reset_menu = None;
                                cx.notify();
                            }))
                            .child(reset_button(palette, value, cx)),
                    ),
                )
                .with_priority(1)
            }))
    }
}

fn reset_button(palette: NumberPalette, value: f64, cx: &Context<Number>) -> impl IntoElement {
    field(
        div()
            .id("number-reset")
            .role(Role::Button)
            .tab_index(0)
            .cursor_pointer()
            .rounded(RADIUS)
            .px_2()
            .flex()
            .items_center()
            .hover(move |s| s.bg(palette.hover()))
            .child("Reset")
            .on_click(cx.listener(move |this: &mut Number, _, _, cx| {
                this.reset_menu = None;
                if this.edit.begin((this.read_value)(cx)) {
                    this.preview_motion(
                        NumberMotion {
                            absolute: Some(value),
                            delta: 0.,
                            snap: NumberSnap::None,
                        },
                        None,
                        cx,
                    );
                    this.edit.finish(true);
                    this.emit_events(cx);
                }
                cx.notify();
            })),
        palette,
    )
}

fn dial_absolute(pointer_absolute: bool) -> bool {
    !key_held(b'R') && (key_held(b'A') || pointer_absolute)
}

fn pointer_motion(
    pointer: &mut Pointer,
    dial_snap: Option<f64>,
    modifiers: Modifiers,
    q: bool,
) -> (NumberMotion, Option<f64>) {
    match &mut pointer.motion {
        Motion::Scrub { base, delta, .. } => (
            NumberMotion {
                absolute: *base,
                delta: *delta,
                snap: if q {
                    NumberSnap::Scrub
                } else {
                    NumberSnap::None
                },
            },
            None,
        ),
        Motion::Dial {
            rotation,
            initial,
            pointer_absolute,
            snap,
        } => {
            *snap = q
                || modifiers.shift
                || (f64::from(SNAP_INNER)..=f64::from(SNAP_OUTER))
                    .contains(&distance(pointer.last - rotation.center));
            let absolute = dial_absolute(*pointer_absolute).then_some(*initial);
            (
                NumberMotion {
                    absolute: None,
                    delta: rotation.delta,
                    snap: dial_snap
                        .filter(|_| *snap)
                        .map_or(NumberSnap::None, NumberSnap::Angle),
                },
                absolute,
            )
        }
    }
}

fn display_number(value: f64, precision: u8) -> String {
    let text = format!("{value:.precision$}", precision = usize::from(precision));
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        text
    }
}

fn unranged_speed(step: Option<f64>) -> f64 {
    step.map_or(1., |step| step / 20.)
}

fn ratio(value: f64, min: f64, max: f64) -> f32 {
    ((value - min) / (max - min)).clamp(0., 1.) as f32
}

fn scrub_zone(
    bounds: Bounds<Pixels>,
    pointer: Point<Pixels>,
    value: f64,
    range: Option<(f64, f64, f64)>,
    focused: bool,
) -> bool {
    let grip = bounds.size.height;
    let Some((min, max, _)) = range else {
        return pointer.x <= bounds.left() + grip;
    };
    let top_or_bottom = (pointer.y - bounds.center().y).abs() >= grip / 4.;
    if value < min || value > max {
        return !focused || top_or_bottom;
    }
    let x = bounds.left() + bounds.size.width * ratio(value, min, max);
    let zone = (x - grip / 2.).clamp(bounds.left(), (bounds.right() - grip).max(bounds.left()));
    (zone..=zone + grip).contains(&pointer.x)
        && (!focused || value == min || value == max || top_or_bottom)
}

struct NumberPaint {
    bounds: Bounds<Pixels>,
    value: f64,
    range: Option<(f64, f64, f64)>,
    step: Option<f64>,
    palette: NumberPalette,
    hovered: bool,
    hover_strength: f32,
    grab_hovered: bool,
    focused: bool,
    active: bool,
    disabled: bool,
    position: GroupPosition,
    radius: Pixels,
    has_icon: bool,
}

fn paint_number(window: &mut Window, spec: NumberPaint) {
    let NumberPaint {
        bounds,
        value,
        range,
        step,
        palette,
        hovered,
        hover_strength,
        grab_hovered,
        focused,
        active,
        disabled,
        position,
        radius,
        has_icon,
    } = spec;
    let Some((min, max, origin)) = range.filter(|_| value.is_finite()) else {
        if focused && !disabled && !has_icon {
            let mut grip = PathBuilder::stroke(px(1.));
            let p = bounds.origin + point(px(10.), bounds.size.height / 2.);
            grip.move_to(p - point(px(4.), px(0.)));
            grip.line_to(p + point(px(4.), px(0.)));
            for side in [-1., 1.] {
                grip.move_to(p + point(px(2. * side), px(-2.)));
                grip.line_to(p + point(px(4. * side), px(0.)));
                grip.line_to(p + point(px(2. * side), px(2.)));
            }
            if let Ok(path) = grip.build() {
                window.paint_path(path, palette.muted().opacity(0.5));
            }
        }
        return;
    };
    let x = |v| bounds.left() + bounds.size.width * ratio(v, min, max);
    let to = x(value);
    let from = x(origin);
    let width = (to - from).abs();
    if width > px(0.) {
        let bar = Bounds::new(
            point(to.min(from), bounds.top()),
            size(width, bounds.size.height),
        );
        let color = if disabled {
            palette.background
        } else {
            palette.focus.opacity(0.12 + (0.19 - 0.12) * hover_strength)
        };
        let mut corners = position.corners_at(radius);
        if bar.left() != bounds.left() {
            corners.top_left = px(0.);
            corners.bottom_left = px(0.);
        }
        if bar.right() != bounds.right() {
            corners.top_right = px(0.);
            corners.bottom_right = px(0.);
        }
        window.paint_quad(quad(
            bar,
            corners,
            color,
            px(0.),
            color,
            gpui::BorderStyle::Solid,
        ));
    }
    if let Some(step) = step {
        let n = ((max - min) / step).floor();
        let gap = f64::from(f32::from(bounds.size.width)) * step / (max - min);
        if gap >= 10. && n >= 1. {
            for i in 1..=n as usize {
                let tick = x(min + step * i as f64) - px(0.5);
                if tick < bounds.right() - px(1.) {
                    window.paint_quad(fill(
                        Bounds::new(point(tick, bounds.top()), size(px(1.), bounds.size.height)),
                        palette.muted().opacity(0.18),
                    ));
                }
            }
        }
    }
    let color = if disabled {
        palette.muted()
    } else {
        palette.focus
    };
    let color = color.opacity(if hovered || active { 1. } else { 0.36 });
    if value >= min && value <= max {
        let thickness = if grab_hovered || active {
            px(3.)
        } else {
            px(1.)
        };
        let left = (to - thickness / 2.).clamp(
            bounds.left(),
            (bounds.right() - thickness).max(bounds.left()),
        );
        window.paint_quad(fill(
            Bounds::new(
                point(left, bounds.top()),
                size(thickness, bounds.size.height),
            ),
            color,
        ));
    } else {
        let direction = if value < min { 1. } else { -1. };
        let y = bounds.center().y;
        let mut arrow = PathBuilder::fill();
        arrow.move_to(point(to + px(direction * 4.), y));
        arrow.line_to(point(to, y - px(4.)));
        arrow.line_to(point(to, y + px(4.)));
        arrow.close();
        if let Ok(path) = arrow.build() {
            window.paint_path(path, color);
        }
    }
}

fn sensitivity_levels(speed: f64) -> impl Iterator<Item = (f64, f32)> {
    (0..3).filter_map(move |offset| {
        let precision = (-speed.log10() + f64::from(offset)).rem_euclid(3.);
        let level = (precision - 1.).clamp(0., 1.);
        (level > 0.).then(|| {
            (
                10_f64.powf(precision),
                (level * level * (3. - 2. * level)).sqrt() as f32,
            )
        })
    })
}

fn paint_sensitivity(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    value: f64,
    range: Option<(f64, f64, f64)>,
    gesture: &TweakGesture,
    palette: NumberPalette,
) {
    let width = f64::from(f32::from(bounds.size.width));
    let speed = gesture.speed();
    let phase = range.map_or(width / 2. - value / speed, |(min, max, _)| {
        width * (value - min) / (max - min)
    });
    let weight = gesture.horizontal_weight() as f32;
    let radius = px(1.8 - weight * 0.4);
    let color = if weight > 0.6 {
        palette.muted()
    } else {
        palette.focus
    };
    for (spacing, opacity) in sensitivity_levels(speed) {
        let mut x = if phase.is_finite() {
            phase.rem_euclid(spacing)
        } else {
            width / 2.
        };
        while x < width {
            let dot = Bounds::new(
                point(
                    bounds.left() + px(x as f32) - radius,
                    bounds.center().y - radius,
                ),
                size(radius * 2., radius * 2.),
            );
            window.paint_quad(quad(
                dot,
                radius,
                color.opacity(opacity * 0.56),
                px(0.),
                color,
                gpui::BorderStyle::Solid,
            ));
            x += spacing;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext, WindowOptions, point};

    use crate::{
        EditOperation, RelativeMotion, RelativeMotionBatch, RelativeMotionSession,
        RelativeMotionStatus, motion::frame, relative_motion::MotionDriver,
    };

    #[test]
    fn dial_hover_scales_only_the_paint_and_leaves_focus_and_value_unchanged() {
        let cx = &mut TestAppContext::single();
        let handle = cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                cx.new(|cx| {
                    Number::new(
                        ParamId::from_static("angle-hover"),
                        "Angle",
                        NumberConstraints::default(),
                        |_| -720.,
                        window,
                        cx,
                    )
                    .with_angle_dial(45.)
                })
            })
            .unwrap()
        });
        let number = cx.read(|cx| handle.entity(cx).unwrap());
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        let mut profile = StyleProfile::tweeq(NumberPalette::default());
        profile.metrics.input_height = px(32.);
        let dial_color = gpui::rgb(0x504ab3).into();
        profile.colors.primary = dial_color;
        profile.colors.primary_hover = dial_color;
        visual.update(|window, cx| {
            window.activate_window();
            StyleProfile::apply(window, cx, Some(profile));
        });
        let diameter = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                assert!(!number.read(cx).focus.is_focused(window));
                assert!(number.read(cx).pointer.is_none());
                assert_eq!((number.read(cx).read_value)(cx), -720.);
                window
                    .painted_quads()
                    .into_iter()
                    .find(|quad| quad.background == dial_color)
                    .unwrap()
                    .bounds
                    .size
                    .width
                    .as_f32()
                    / window.scale_factor()
            })
        };
        let rest = diameter(&mut visual);
        visual.simulate_mouse_move(point(px(16.), px(16.)), None, Modifiers::none());
        let start = diameter(&mut visual);
        frame(&mut visual, 55);
        let moving = diameter(&mut visual);
        frame(&mut visual, 95);
        let full = diameter(&mut visual);
        assert_eq!(rest, 32.);
        assert!((start - rest).abs() <= 1.);
        assert!(rest < moving && moving < full);
        assert!((full - 57.6).abs() <= 1.);
        // Outside the layout hitbox but inside the enlarged painted dial.
        visual.simulate_mouse_move(point(px(37.), px(16.)), None, Modifiers::none());
        diameter(&mut visual);
        frame(&mut visual, 150);
        assert_eq!(diameter(&mut visual), rest);
    }

    #[test]
    fn number_field_tweens_tweeq_focus_and_hover_but_keeps_host_focus_immediate() {
        let cx = &mut TestAppContext::single();
        let palette = NumberPalette::default();
        let handle = cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                cx.new(|cx| {
                    Number::new(
                        ParamId::from_static("number-hover"),
                        "Number",
                        NumberConstraints::default(),
                        |_| 10.,
                        window,
                        cx,
                    )
                })
            })
            .unwrap()
        });
        let number = cx.read(|cx| handle.entity(cx).unwrap());
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        let at = point(px(180.), px(11.));
        visual.update(|window, _| window.activate_window());
        visual.simulate_mouse_move(point(px(180.), px(70.)), None, Modifiers::none());
        let colors = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                let quads = window.painted_quads();
                let background = quads
                    .iter()
                    .find_map(|quad| {
                        (quad.bounds.size.width.as_f32() > 100.
                            && quad.border_widths.top == px(0.).scale(window.scale_factor()))
                        .then(|| quad.background.as_solid())
                        .flatten()
                    })
                    .unwrap();
                let ring = quads
                    .iter()
                    .find(|quad| quad.border_color.alpha(1.) == palette.focus)
                    .map_or(0., |quad| quad.border_color.a);
                (background, ring)
            })
        };
        assert_eq!(colors(&mut visual), (palette.background, 0.));
        visual.simulate_mouse_move(at, None, Modifiers::none());
        visual.update(|window, cx| {
            let focus = number.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        colors(&mut visual);
        frame(&mut visual, 75);
        let (background, ring) = colors(&mut visual);
        assert_ne!(background, palette.background);
        assert_ne!(background, palette.hover());
        assert!(ring > 0. && ring < 1.);
        frame(&mut visual, 75);
        assert_eq!(colors(&mut visual), (palette.hover(), 1.));
        visual.update(|window, cx| {
            let mut host = StyleProfile::tweeq(palette);
            host.colors.input_hover = palette.background.into();
            StyleProfile::apply(window, cx, Some(host));
        });
        assert_eq!(colors(&mut visual), (palette.background, 1.));
    }

    #[test]
    fn raw_provider_failure_before_mouse_up_rolls_back_the_host_without_undo() {
        #[derive(Default)]
        struct Host {
            value: f64,
            undos: usize,
            cancels: usize,
        }
        struct Stream(bool);
        impl RelativeMotionSession for Stream {
            fn drain(&mut self) -> RelativeMotionBatch {
                if std::mem::replace(&mut self.0, true) {
                    RelativeMotionBatch {
                        status: RelativeMotionStatus::Unavailable,
                        ..Default::default()
                    }
                } else {
                    RelativeMotionBatch {
                        samples: vec![RelativeMotion {
                            delta: point(px(20.), px(0.)),
                            modifiers: Modifiers::none(),
                            keys: Default::default(),
                        }],
                        ..Default::default()
                    }
                }
            }
        }
        let cx = &mut TestAppContext::single();
        let (window, number, host, _subscription) = cx.update(|cx| {
            let host = cx.new(|_| Host {
                value: 10.,
                ..Default::default()
            });
            let window = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    let host = host.clone();
                    cx.new(|cx| {
                        Number::new(
                            ParamId::from_static("raw-failure"),
                            "Raw failure",
                            NumberConstraints {
                                step: Some(1.),
                                ..Default::default()
                            },
                            move |cx| host.read(cx).value,
                            window,
                            cx,
                        )
                    })
                })
                .unwrap();
            let number = window.entity(cx).unwrap();
            let subscription = host.update(cx, |_, cx| {
                cx.subscribe(&number, |host, _, event, _| match event {
                    EditEvent::Update {
                        operation: EditOperation::SetNumber(value),
                        ..
                    } => host.value = *value,
                    EditEvent::Commit { .. } => host.undos += usize::from(host.value != 10.),
                    EditEvent::Cancel { .. } => {
                        host.value = 10.;
                        host.cancels += 1;
                    }
                    _ => {}
                })
            });
            gpui::AnyWindowHandle::from(window)
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    window.draw(cx).clear(cx);
                    let position = point(px(20.), px(12.));
                    number.update(cx, |number, cx| {
                        let driver = MotionDriver::new(Box::new(Stream(false)), position);
                        let capture = DragCapture::simulated_release(
                            HitboxId::placeholder(),
                            Some(driver),
                            true,
                            window,
                        );
                        let samples = capture.motion(position, Modifiers::none(), false);
                        number.pointer = Some(Pointer {
                            last: position,
                            started: false,
                            resume_text: false,
                            started_focused: false,
                            motion: Motion::Scrub {
                                gesture: TweakGesture::default(),
                                speed: 0.05,
                                base: None,
                                delta: 0.,
                            },
                            capture,
                        });
                        for sample in samples {
                            number.drag_to(sample, cx);
                        }
                    });
                })
                .unwrap();
            (window, number, host, subscription)
        });
        cx.read(|cx| assert_ne!(host.read(cx).value, 10.));
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.run_until_parked();
        visual.update(|window, cx| {
            let event = MouseUpEvent {
                position: point(px(80.), px(12.)),
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count: 1,
            };
            assert!(
                number
                    .read(cx)
                    .pointer
                    .as_ref()
                    .unwrap()
                    .capture
                    .accepts_up(&event, window)
            );
        });
        visual.simulate_mouse_up(
            point(px(80.), px(12.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.read(|cx| {
            let host = host.read(cx);
            assert_eq!((host.value, host.undos, host.cancels), (10., 0, 1));
        });
    }

    #[test]
    fn number_uses_twenty_pixels_per_step_and_preserves_f64_display() {
        assert_eq!(unranged_speed(Some(0.1)) * 20., 0.1);
        assert_eq!(display_number(16_777_217., 4), "16777217");
        assert_eq!(ratio(25., 0., 100.), 0.25);
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(200.), crate::style::CONTROL));
        let range = Some((0., 100., 0.));
        assert!(!scrub_zone(
            bounds,
            point(px(50.), px(12.)),
            25.,
            range,
            true
        ));
        assert!(scrub_zone(bounds, point(px(50.), px(2.)), 25., range, true));
    }

    #[test]
    fn sensitivity_marks_shift_with_the_gesture_speed() {
        let neutral = sensitivity_levels(1.).collect::<Vec<_>>();
        let faster = sensitivity_levels(1.5).collect::<Vec<_>>();
        assert_eq!(neutral, [(100., 1.)]);
        assert!(
            faster
                .iter()
                .any(|(spacing, _)| (*spacing - 100. / 1.5).abs() < 1e-8)
        );
    }
}

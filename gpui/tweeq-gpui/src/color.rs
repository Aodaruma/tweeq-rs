use std::{rc::Rc, time::Duration};

use gpui::{
    Anchor, AnimationExt, App, AvailableSpace, Bounds, Context, CursorStyle, DispatchPhase, Div,
    ElementInputHandler, EventEmitter, FocusHandle, Focusable, HitboxBehavior, HitboxId, Hsla,
    KeyDownEvent, KeyUpEvent, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Rgba, Role, ScrollEvent,
    SharedString, SpringAnimation, SpringConfig, Subscription, Task, Window, anchored, black,
    canvas, checkerboard, deferred, div, fill, linear_color_stop, linear_gradient, point,
    prelude::*, px, quad, rgb, size, white,
};
use tweeq_core::{
    EditEvent, EditOperation, EditSessionId, EditSessions, ParamId, ParamSnapshot, ParamValue,
    hsva_to_rgba, rgba_to_hsva,
};

use crate::{
    NumberPalette, SelectionContext, StyleProfile,
    capture::DragCapture,
    edit::parse_number,
    motion::{Curve, Tween},
    popover::entrance,
    relative_motion::{DragKeys, DragSample},
    selection::{Intent, SelectionKind, SelectionLink, route},
    style::{CONNECTED, CONTROL, POPUP, RADIUS, RELATED, digits, field},
    text::{Draft, TextLayout, TextPaint},
};

type ReadColor = dyn Fn(&App) -> [f32; 4];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    H,
    S,
    V,
    A,
    R,
    G,
    B,
}

impl Channel {
    fn label(self) -> &'static str {
        match self {
            Self::H => "Hue",
            Self::S => "Saturation",
            Self::V => "Value",
            Self::A => "Alpha",
            Self::R => "Red",
            Self::G => "Green",
            Self::B => "Blue",
        }
    }

    fn units(self) -> (f32, &'static str) {
        match self {
            Self::H => (360., "°"),
            Self::S | Self::V | Self::A => (100., "%"),
            Self::R | Self::G | Self::B => (255., ""),
        }
    }

    fn rgb(self) -> bool {
        matches!(self, Self::R | Self::G | Self::B)
    }

    fn index(self) -> usize {
        match self {
            Self::H | Self::R => 0,
            Self::S | Self::G => 1,
            Self::V | Self::B => 2,
            Self::A => 3,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub(crate) rgba: [f32; 4],
    pub(crate) hsva: [f32; 4],
}

impl Sample {
    pub(crate) fn new(rgba: [f32; 4], last_hue: f32) -> Self {
        let mut hsva = rgba_to_hsva(rgba);
        if hsva[1] * hsva[2] <= f32::EPSILON {
            hsva[0] = last_hue;
        }
        Self { rgba, hsva }
    }

    pub(crate) fn value(self, channel: Channel) -> f32 {
        let values = if channel.rgb() { self.rgba } else { self.hsva };
        values[channel.index()]
    }

    pub(crate) fn change(&mut self, channel: Channel, value: f32) {
        let value = value.clamp(0., 1.);
        if self.value(channel) == value {
            return;
        }
        let index = channel.index();
        if channel.rgb() {
            self.rgba[index] = value;
            *self = Self::new(self.rgba, self.hsva[0]);
        } else {
            self.hsva[index] = value;
            if channel == Channel::A {
                self.rgba[3] = value;
            } else if channel != Channel::H || self.hsva[1] * self.hsva[2] > f32::EPSILON {
                self.rgba = hsva_to_rgba(self.hsva);
            }
        }
    }

    pub(crate) fn position(&mut self, x: f32, y: f32) {
        if self.hsva[1] == x && self.hsva[2] == y {
            return;
        }
        let [hue, _, _, alpha] = self.hsva;
        self.hsva = [hue, x.clamp(0., 1.), y.clamp(0., 1.), alpha];
        self.rgba = hsva_to_rgba(self.hsva);
    }

    fn relative(&mut self, channel: Option<Channel>, dx: f32, dy: f32) {
        let dx = dx / f32::from(POPUP);
        let dy = -dy / f32::from(POPUP);
        if let Some(channel) = channel {
            let current = self.value(channel);
            let value = match channel {
                Channel::V => current + dy,
                Channel::H => (current + dx).rem_euclid(1.),
                _ => current + dx,
            };
            self.change(channel, value);
        } else if dx != 0. || dy != 0. {
            self.position(self.hsva[1] + dx, self.hsva[2] + dy);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Space {
    Hsv,
    Rgb,
    Hex,
}

impl Space {
    fn label(self) -> &'static str {
        match self {
            Self::Hsv => "HSV",
            Self::Rgb => "RGB",
            Self::Hex => "HEX",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    InlineHex,
    InlineAlpha,
    PopupHex,
    Component(Channel),
}

impl Field {
    fn intent(self, text: &str, source: Sample) -> Intent<'static> {
        if let Some(channel) = self.channel() {
            Intent::ColorChannel { channel, source }
        } else {
            Intent::ColorHex {
                source,
                keep_alpha: text.trim().trim_start_matches('#').len() == 6,
            }
        }
    }

    fn index(self) -> usize {
        match self {
            Self::InlineHex => 0,
            Self::InlineAlpha => 1,
            Self::PopupHex => 2,
            Self::Component(channel) => 3 + channel.index(),
        }
    }

    fn channel(self) -> Option<Channel> {
        match self {
            Self::InlineAlpha => Some(Channel::A),
            Self::Component(channel) => Some(channel),
            _ => None,
        }
    }

    fn text(self, sample: Sample) -> (String, &'static str) {
        if let Some(channel) = self.channel() {
            let (scale, unit) = channel.units();
            (format!("{:.0}", sample.value(channel) * scale), unit)
        } else {
            let mut rgba = sample.rgba;
            if self == Self::InlineHex {
                rgba[3] = 1.;
            }
            (format_hex(rgba).to_ascii_lowercase(), "")
        }
    }

    fn parse(self, text: &str, sample: Sample) -> Option<Sample> {
        let mut next = sample;
        if let Some(channel) = self.channel() {
            let (scale, unit) = channel.units();
            let text = text.trim();
            let value = parse_number(text.strip_suffix(unit).unwrap_or(text))?;
            next.change(channel, (value / f64::from(scale)).clamp(0., 1.) as f32);
        } else {
            next = Sample::new(parse_hex(text, sample.rgba[3])?, sample.hsva[0]);
        }
        Some(next)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Swatch,
    Pad,
    Hue,
    Alpha,
}

impl Surface {
    fn label(self) -> &'static str {
        match self {
            Self::Swatch => "Edit color",
            Self::Pad => "Saturation and value",
            Self::Hue => "Hue",
            Self::Alpha => "Alpha",
        }
    }

    fn marker(self, sample: Sample, bounds: Bounds<Pixels>) -> Point<Pixels> {
        let (x, y) = match self {
            Self::Pad => (sample.hsva[1], 1. - sample.hsva[2]),
            Self::Hue => (sample.hsva[0], 0.5),
            Self::Alpha => (sample.rgba[3], 0.5),
            Self::Swatch => (0.5, 0.5),
        };
        bounds.origin + point(bounds.size.width * x, bounds.size.height * y)
    }
}

struct ColorEdit {
    session: EditSessionId,
    initial: Sample,
    initial_rgba: [f32; 4],
    sample: Sample,
    working: [f32; 4],
}

struct Drag {
    surface: Surface,
    bounds: Bounds<Pixels>,
    origin: Point<Pixels>,
    last: Point<Pixels>,
    mode: Option<Channel>,
    grabbed: Option<Sample>,
    capture: DragCapture,
    wheel_highlight: Option<Task<()>>,
}

/// A single-color control. The host owns normalized sRGB RGBA and undo history.
/// Each gesture, channel edit, or preset emits an independent edit session.
pub struct Color {
    id: ParamId,
    read_value: Rc<ReadColor>,
    selection: Option<SelectionLink>,
    palette: NumberPalette,
    focus: FocusHandle,
    swatch_focus: FocusHandle,
    mode_focus: FocusHandle,
    surface_focus: [FocusHandle; 3],
    field_focus: [FocusHandle; 7],
    last_hue: f32,
    active: Option<ColorEdit>,
    drag: Option<Drag>,
    guide_opacity: Tween<[f32; 2]>,
    preview_scale: Tween<f32>,
    popup_fade: Tween<f32>,
    sessions: EditSessions,
    open: bool,
    wide: bool,
    alpha: bool,
    presets: Vec<[f32; 4]>,
    space: Space,
    space_menu: bool,
    row: Bounds<Pixels>,
    mono_font: &'static str,
    text_field: Option<Field>,
    pub(crate) draft: Option<Draft>,
    pub(crate) text_layout: Option<TextLayout>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<EditEvent> for Color {}

impl Focusable for Color {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Color {
    pub fn new(
        id: ParamId,
        read_value: impl Fn(&App) -> [f32; 4] + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let blur = cx.on_focus_out(&focus, window, |this, _, window, cx| {
            if window.is_window_active() && this.drag.is_none() {
                this.finish_text(window, cx);
                this.close(cx);
            } else {
                this.cancel(window, cx);
            }
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
        });
        let mono_font = if cx
            .text_system()
            .all_font_names()
            .iter()
            .any(|font| font == "Geist Mono")
        {
            "Geist Mono"
        } else {
            "Consolas"
        };
        Self {
            id,
            read_value: Rc::new(read_value),
            selection: None,
            palette: NumberPalette::default(),
            focus,
            swatch_focus: cx.focus_handle().tab_stop(true),
            mode_focus: cx.focus_handle().tab_stop(true),
            surface_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            field_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            last_hue: 0.,
            active: None,
            drag: None,
            guide_opacity: Tween::default(),
            preview_scale: Tween::default(),
            popup_fade: Tween::default(),
            sessions: EditSessions::default(),
            open: false,
            wide: true,
            alpha: true,
            presets: Vec::new(),
            space: Space::Hsv,
            space_menu: false,
            row: Bounds::default(),
            mono_font,
            text_field: None,
            draft: None,
            text_layout: None,
            _subscriptions: [blur, activation],
        }
    }

    /// Opt into window-local selection and batch edits. Configure alpha first.
    pub fn with_selection(
        mut self,
        selection: gpui::Entity<SelectionContext>,
        cx: &mut Context<Self>,
    ) -> Self {
        let read = self.read_value.clone();
        let link = SelectionLink::register(
            selection,
            self.id,
            SelectionKind::Color { alpha: self.alpha },
            move |cx| ParamValue::Color(read(cx)),
            |this, window, cx| {
                if this.draft.is_some() {
                    this.finish_text(window, cx);
                } else {
                    this.cancel_edit(window, cx);
                }
            },
            cx,
        );
        self.read_value = link.reader(self.read_value, |value| match value {
            ParamValue::Color(value) => Some(*value),
            _ => None,
        });
        self.selection = Some(link);
        self
    }

    pub fn with_alpha(mut self, alpha: bool) -> Self {
        self.alpha = alpha;
        self
    }

    pub fn with_presets(mut self, presets: Vec<[f32; 4]>) -> Self {
        self.presets = presets
            .into_iter()
            .filter(|rgba| rgba.iter().all(|value| value.is_finite()))
            .map(|rgba| rgba.map(|value| value.clamp(0., 1.)))
            .collect();
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    /// Cancel before replacing the host value, then apply the replacement
    /// after the queued event and notify this view.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_edit(window, cx);
        self.close(cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            self.space_menu = false;
            cx.notify();
        }
    }

    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            drag.capture.release(window);
        }
        if self.draft.take().is_some() {
            self.input_changed(window, cx);
            self.text_field = None;
        }
        self.finish(false, cx);
        cx.notify();
    }

    fn window_closed(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.finish(false, cx);
            self.close(cx);
        }
    }

    fn begin(&mut self, from: Option<Sample>, cx: &mut Context<Self>) -> bool {
        let rgba = from.map_or_else(|| (self.read_value)(cx), |sample| sample.rgba);
        if self.active.is_some() || !rgba.into_iter().all(f32::is_finite) {
            return false;
        }
        let sample = from
            .unwrap_or_else(|| Sample::new(rgba.map(|value| value.clamp(0., 1.)), self.hue(cx)));
        self.active = Some(ColorEdit {
            session: self.sessions.begin(
                self.id,
                vec![ParamSnapshot {
                    id: self.id,
                    value: ParamValue::Color(rgba),
                }],
            ),
            initial: sample,
            initial_rgba: rgba,
            sample,
            working: rgba,
        });
        self.emit(cx);
        true
    }

    fn finish(&mut self, commit: bool, cx: &mut Context<Self>) {
        if let Some(edit) = self.active.take() {
            if commit
                && !self
                    .selection
                    .as_ref()
                    .is_some_and(|selection| selection.invalid(cx))
            {
                self.remember_hue(edit.sample.hsva[0], cx);
            }
            self.sessions.finish(edit.session, commit);
            self.emit(cx);
        }
    }

    fn preview(&mut self, sample: Sample, intent: Intent<'_>, cx: &mut Context<Self>) {
        if let Some(edit) = &mut self.active {
            let before = edit.sample.rgba;
            edit.sample = sample;
            if edit.sample.rgba != before {
                edit.working = edit.sample.rgba;
                self.sessions
                    .update(edit.session, EditOperation::SetColor(edit.working));
            }
            route(
                self.selection.as_ref(),
                self.sessions.drain(),
                Some(intent),
                cx,
            );
            cx.notify();
        }
    }

    fn emit(&mut self, cx: &mut Context<Self>) {
        route(self.selection.as_ref(), self.sessions.drain(), None, cx);
        cx.notify();
    }

    fn hue(&self, cx: &App) -> f32 {
        self.selection
            .as_ref()
            .and_then(|selection| selection.hue(cx))
            .unwrap_or(self.last_hue)
    }

    fn remember_hue(&mut self, hue: f32, cx: &mut App) {
        self.last_hue = hue;
        if let Some(selection) = &self.selection {
            selection.remember_hue(hue, cx);
        }
    }

    fn focus_for(&self, field: Field) -> &FocusHandle {
        &self.field_focus[field.index()]
    }

    pub(crate) fn input_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(field) = self.text_field {
            if let (Some(draft), Some(edit)) = (&self.draft, &self.active)
                && draft.modified
                && draft.marked.is_none()
                && let Some(next) = field.parse(&draft.text, edit.initial)
            {
                self.preview(next, field.intent(&draft.text, next), cx);
            }
            window.notify_text_input_changed(self.focus_for(field));
        }
        cx.notify();
    }

    pub(crate) fn selection_changed(&self, window: &Window, cx: &mut Context<Self>) {
        if let Some(field) = self.text_field {
            window.notify_text_selection_changed(self.focus_for(field));
        }
        cx.notify();
    }

    fn start_text(
        &mut self,
        field: Field,
        from: Option<Sample>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag.is_none() && self.begin(from, cx) {
            self.text_field = Some(field);
            self.draft = Some(Draft::new(
                field.text(self.active.as_ref().unwrap().sample).0,
            ));
            window.focus(self.focus_for(field), cx);
            self.input_changed(window, cx);
        }
    }

    fn finish_text(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Sample> {
        let draft = self.draft.take()?;
        let field = self.text_field.unwrap();
        self.input_changed(window, cx);
        self.text_field = None;
        let sample = self.active.as_ref().unwrap().initial;
        let next = if draft.marked.is_some() {
            None
        } else if draft.modified {
            field.parse(&draft.text, sample)
        } else {
            Some(sample)
        };
        if let Some(next) = next
            && draft.modified
        {
            self.preview(next, field.intent(&draft.text, next), cx);
        }
        let edit = self.active.as_ref().unwrap();
        let mut result = next.unwrap_or(sample);
        // A following control may start before the host receives this Cancel.
        result.rgba = if next.is_some() {
            edit.working
        } else {
            edit.initial_rgba
        };
        self.finish(next.is_some(), cx);
        Some(result)
    }

    pub(crate) fn accept_text(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.finish_text(window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self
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
            "escape" if self.space_menu => {
                self.space_menu = false;
                window.focus(&self.mode_focus, cx);
                cx.notify();
            }
            "escape" if self.drag.is_some() || self.draft.is_some() => self.cancel_edit(window, cx),
            "escape" if self.open => {
                window.focus(&self.swatch_focus, cx);
                self.close(cx);
            }
            "enter" | "space" if self.swatch_focus.is_focused(window) => {
                if !event.is_held {
                    self.open = !self.open;
                    self.space_menu = false;
                    cx.notify();
                }
            }
            "tab" if self.drag.is_none() => {
                self.finish_text(window, cx);
                if key.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "enter" if self.draft.is_some() => {
                if !event.is_held {
                    self.finish_text(window, cx);
                }
            }
            "h" | "f" | "s" | "v" | "r" | "g" | "b" | "a"
                if self.refresh_mode(key.modifiers, cx) => {}
            _ if self.draft.as_mut().is_some_and(|draft| draft.key(key, cx)) => {
                self.input_changed(window, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn refresh_mode(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) -> bool {
        let Some(drag) = &self.drag else {
            return false;
        };
        if drag.surface != Surface::Swatch {
            return false;
        }
        for motion in drag.capture.pending_motion() {
            self.sample_at(motion, cx);
        }
        let drag = self.drag.as_mut().unwrap();
        let mode = swatch_mode(modifiers, self.alpha, DragKeys::default());
        if drag.mode != mode {
            drag.mode = mode;
            if let Some(edit) = &self.active {
                let sample = edit.sample;
                self.preview(
                    sample,
                    Intent::ColorDrag {
                        mode,
                        before: sample,
                        after: sample,
                    },
                    cx,
                );
            }
        }
        cx.notify();
        true
    }

    fn surface_focus(&self, surface: Surface) -> &FocusHandle {
        match surface {
            Surface::Swatch => &self.swatch_focus,
            Surface::Pad => &self.surface_focus[0],
            Surface::Hue => &self.surface_focus[1],
            Surface::Alpha => &self.surface_focus[2],
        }
    }

    fn down(
        &mut self,
        event: &MouseDownEvent,
        surface: Surface,
        bounds: Bounds<Pixels>,
        hitbox: HitboxId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag.is_some() {
            return;
        }
        let from = self.finish_text(window, cx);
        self.space_menu = false;
        let capture = if surface == Surface::Swatch {
            DragCapture::begin_relative(
                hitbox,
                event.position,
                window,
                cx,
                Self::cancel_edit,
                (Self::sample_at, Self::window_closed),
            )
        } else {
            DragCapture::begin(hitbox, window, cx, Self::cancel_edit)
        };
        if let Some(capture) = capture {
            window.focus(self.surface_focus(surface), cx);
            let grabbed = if surface != Surface::Swatch && self.begin(from, cx) {
                let sample = self.active.as_ref().unwrap().sample;
                let delta = event.position - surface.marker(sample, bounds);
                (f32::from(delta.x).hypot(delta.y.into()) <= 9.).then_some(sample)
            } else {
                None
            };
            self.drag = Some(Drag {
                surface,
                bounds,
                origin: event.position,
                last: event.position,
                mode: None,
                grabbed,
                capture,
                wheel_highlight: None,
            });
            if surface != Surface::Swatch {
                self.sample_at(DragSample::pointer(event.position, event.modifiers), cx);
            }
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn sample_at(&mut self, motion: DragSample, cx: &mut Context<Self>) {
        let DragSample {
            position: point,
            modifiers,
            keys,
        } = motion;
        let Some(drag) = &self.drag else { return };
        let surface = drag.surface;
        if surface == Surface::Swatch && self.active.is_none() {
            let offset = point - drag.origin;
            if offset.x.abs().max(offset.y.abs()) < px(4.) || !self.begin(None, cx) {
                return;
            }
            self.close(cx);
        }
        let drag = self.drag.as_mut().unwrap();
        let delta = point - drag.last;
        drag.last = point;
        let from = drag.grabbed;
        let reference = from.map_or(drag.bounds.origin, |_| drag.origin);
        let x = f32::from(point.x - reference.x) / f32::from(drag.bounds.size.width);
        let y = f32::from(point.y - reference.y) / f32::from(drag.bounds.size.height);
        let mode = swatch_mode(modifiers, self.alpha, keys);
        drag.mode = mode;
        let Some(edit) = &self.active else { return };
        let before = edit.sample;
        let mut sample = before;
        let mode = match surface {
            Surface::Swatch => {
                sample.relative(mode, delta.x.into(), delta.y.into());
                mode
            }
            Surface::Pad => {
                if let Some(from) = from {
                    if x == 0. && y == 0. {
                        sample = from;
                    } else {
                        sample.position(from.hsva[1] + x, from.hsva[2] - y);
                    }
                } else {
                    sample.position(x, 1. - y);
                }
                None
            }
            Surface::Hue => {
                sample.change(
                    Channel::H,
                    from.map_or(x, |from| {
                        if x == 0. {
                            from.hsva[0]
                        } else {
                            (from.hsva[0] + x).rem_euclid(1.)
                        }
                    }),
                );
                Some(Channel::H)
            }
            Surface::Alpha => {
                sample.change(Channel::A, from.map_or(x, |from| from.rgba[3] + x));
                Some(Channel::A)
            }
        };
        self.preview(
            sample,
            Intent::ColorDrag {
                mode,
                before,
                after: sample,
            },
            cx,
        );
    }

    fn scroll_during_swatch_drag(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(drag) = self
            .drag
            .as_ref()
            .filter(|drag| drag.surface == Surface::Swatch)
        else {
            return;
        };
        if self.active.is_none() {
            return;
        }
        let dy = -f32::from(event.delta.pixel_delta(CONTROL).y);
        if !dy.is_finite() || dy == 0. {
            return;
        }
        for motion in drag.capture.pending_motion() {
            self.sample_at(motion, cx);
        }
        let before = self.active.as_ref().unwrap().sample;
        let mut sample = before;
        sample.change(Channel::H, (before.hsva[0] + dy / 720.).rem_euclid(1.));
        self.preview(
            sample,
            Intent::ColorDrag {
                mode: Some(Channel::H),
                before,
                after: sample,
            },
            cx,
        );
        let timer = cx.background_executor().timer(Duration::from_millis(500));
        self.drag.as_mut().unwrap().wheel_highlight = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |this, cx| {
                if let Some(drag) = &mut this.drag {
                    drag.wheel_highlight = None;
                    cx.notify();
                }
            });
        }));
        cx.stop_propagation();
    }

    fn surface(
        &self,
        surface: Surface,
        sample: Sample,
        style: Div,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = cx.weak_entity();
        let palette = self.palette;
        let tweaking = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.surface == surface);
        let mut field = style
            .id(("color-surface", surface as usize))
            .role(if surface == Surface::Swatch {
                Role::Button
            } else {
                Role::Slider
            })
            .aria_label(surface.label())
            .track_focus(self.surface_focus(surface))
            .border_1()
            .border_color(
                palette
                    .border
                    .opacity(if surface == Surface::Swatch { 1. } else { 0. }),
            )
            .focus(move |style| style.border_color(palette.focus))
            .cursor(if surface == Surface::Pad {
                CursorStyle::Crosshair
            } else {
                CursorStyle::PointingHand
            });
        if surface == Surface::Swatch {
            field = field.aria_value(format_hex(sample.rgba));
        } else {
            field =
                field.on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    let (channel, value) = match (surface, event.keystroke.key.as_str()) {
                        (Surface::Pad, "left") => (Channel::S, -0.01),
                        (Surface::Pad, "right") => (Channel::S, 0.01),
                        (Surface::Pad, "down") => (Channel::V, -0.01),
                        (Surface::Pad, "up") => (Channel::V, 0.01),
                        (Surface::Hue | Surface::Alpha, "left" | "down") => (
                            if surface == Surface::Hue {
                                Channel::H
                            } else {
                                Channel::A
                            },
                            -0.01,
                        ),
                        (Surface::Hue | Surface::Alpha, "right" | "up") => (
                            if surface == Surface::Hue {
                                Channel::H
                            } else {
                                Channel::A
                            },
                            0.01,
                        ),
                        _ => return,
                    };
                    let from = this.finish_text(window, cx);
                    if this.drag.is_none() && this.begin(from, cx) {
                        let before = this.active.as_ref().unwrap().sample;
                        let mut sample = before;
                        sample.change(channel, sample.value(channel) + value);
                        this.preview(
                            sample,
                            Intent::ColorDrag {
                                mode: Some(channel),
                                before,
                                after: sample,
                            },
                            cx,
                        );
                        this.finish(true, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }));
        }
        let face = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.id.is_hovered(window)
                    {
                        let _ = view.update(cx, |this, cx| {
                            this.down(event, surface, bounds, hitbox.id, window, cx)
                        });
                    }
                });
                paint_surface(surface, sample, bounds, window);
            },
        )
        .size_full();
        field.child(div().relative().size_full().child(face).children(
            (surface != Surface::Swatch).then(|| {
                div().absolute().top_0().left_0().size_full().with_spring(
                    "picker-marker",
                    SpringAnimation::new(SpringConfig::new(12_100., 220., 1.)).to(if tweaking {
                        2.
                    } else {
                        1.
                    }),
                    move |el, scale| {
                        el.child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, (), window, _| {
                                    let marker = surface.marker(sample, bounds);
                                    let rest = px(8.);
                                    let limits = bounds.inset(rest);
                                    let center = point(
                                        marker.x.clamp(
                                            limits.left(),
                                            limits.right().max(limits.left()),
                                        ),
                                        marker
                                            .y
                                            .clamp(limits.top(), limits.bottom().max(limits.top())),
                                    );
                                    paint_marker(window, center, rest * scale, sample, false);
                                },
                            )
                            .size_full(),
                        )
                    },
                )
            }),
        ))
    }

    fn text_box(
        &self,
        field_id: Field,
        sample: Sample,
        style: Div,
        profile: &StyleProfile,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let palette = profile.text_palette(self.palette);
        let colors = &profile.colors;
        let ring = colors.ring;
        let danger = colors.invalid;
        let hover = colors.input_hover;
        let view = cx.weak_entity();
        let (shown, suffix) = field_id.text(sample);
        let editing = self.text_field == Some(field_id);
        let draft = self.draft.as_ref().filter(|_| editing);
        let text: SharedString = draft.map_or(shown, |draft| draft.text.clone()).into();
        let invalid = draft.is_some_and(|draft| {
            draft.marked.is_none() && field_id.parse(&draft.text, sample).is_none()
        });
        let label = field_id.channel().map_or("HEX", Channel::label);
        let accessible = if editing || suffix.is_empty() {
            text.clone()
        } else {
            format!("{text}{suffix}").into()
        };
        profile
            .input(style)
            .id(("color-text", field_id.index()))
            .role(Role::TextInput)
            .aria_label(label)
            .aria_value(accessible)
            .track_focus(self.focus_for(field_id))
            .border_1()
            .border_color(if invalid { danger } else { colors.input_border })
            .focus(move |el| el.border_color(if invalid { danger } else { ring }))
            .bg(colors.input)
            .hover(move |el| el.bg(hover))
            .font_features(digits())
            .when(field_id.channel().is_none(), |el| {
                el.font_family(
                    profile
                        .mono_font
                        .clone()
                        .unwrap_or_else(|| self.mono_font.into()),
                )
            })
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if this.text_field == Some(field_id) {
                        if let (Some(draft), Some(layout)) = (&mut this.draft, &this.text_layout)
                            && draft.marked.is_none()
                            && layout.line.text.as_ref() == draft.text
                        {
                            let byte = layout
                                .line
                                .closest_index_for_x(event.position.x - layout.bounds.left());
                            draft.move_to(byte, event.modifiers.shift);
                            this.selection_changed(window, cx);
                        }
                    } else {
                        this.space_menu = false;
                        let from = this.finish_text(window, cx);
                        this.start_text(field_id, from, window, cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && !event.is_held && this.draft.is_none() {
                    this.start_text(field_id, None, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                } else if let Some(channel) = field_id.channel()
                    && matches!(event.keystroke.key.as_str(), "up" | "down")
                    && this
                        .draft
                        .as_ref()
                        .is_none_or(|draft| draft.marked.is_none())
                {
                    let delta = if event.keystroke.key == "up" { 1. } else { -1. };
                    if this.draft.is_none() {
                        this.start_text(field_id, None, window, cx);
                    }
                    if let Some(draft) = &mut this.draft {
                        let base = parse_number(&draft.text)
                            .unwrap_or(f64::from(sample.value(channel) * channel.units().0));
                        *draft = Draft::new(
                            (base + delta)
                                .clamp(0., f64::from(channel.units().0))
                                .to_string(),
                        );
                        draft.modified = true;
                        this.input_changed(window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let Some(view) = view.upgrade() else { return };
                        let focus = view.read(cx).focus_for(field_id).clone();
                        if editing {
                            view.update(cx, |this, cx| {
                                this.text_layout = Some(TextLayout::paint(
                                    TextPaint {
                                        text,
                                        suffix: suffix.into(),
                                        palette,
                                        focused: focus.is_focused(window),
                                        left_aligned: field_id.channel().is_none(),
                                    },
                                    this.draft.as_ref(),
                                    bounds,
                                    window,
                                    cx,
                                ));
                            });
                            window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
                        } else {
                            TextLayout::paint(
                                TextPaint {
                                    text,
                                    suffix: suffix.into(),
                                    palette,
                                    focused: false,
                                    left_aligned: field_id.channel().is_none(),
                                },
                                None,
                                bounds,
                                window,
                                cx,
                            );
                        }
                    },
                )
                .size_full(),
            )
    }

    fn text_width(&self, field: Field, profile: &StyleProfile, window: &Window) -> Pixels {
        let mut font = profile.text_font(window);
        font.features = digits();
        let width = if let Some(channel) = field.channel() {
            let (_, suffix) = channel.units();
            // The suffix is a separate text run in TextLayout, with no cross-run kerning.
            profile.measure_with_font("000", font.clone(), window)
                + profile.measure_with_font(suffix, font, window)
        } else {
            font.family = profile
                .mono_font
                .clone()
                .unwrap_or_else(|| self.mono_font.into());
            let text = if field == Field::InlineHex {
                "#000000"
            } else {
                "#00000000"
            };
            profile.measure_with_font(text, font, window)
        };
        (width + profile.metrics.input_padding * 2. + px(4.)).ceil()
    }

    fn popup(
        &self,
        sample: Sample,
        profile: &StyleProfile,
        opacity: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let palette = self.palette;
        let pad_size = POPUP - RELATED * 2. - px(2.);
        let themed = StyleProfile::active(window, cx).is_some();
        let padding = if themed {
            profile.metrics.popover_padding
        } else {
            RELATED
        };
        let height = profile.metrics.input_height;
        let fields = if self.space == Space::Hex {
            vec![Field::PopupHex]
        } else {
            let channels = if self.space == Space::Rgb {
                [Channel::R, Channel::G, Channel::B, Channel::A]
            } else {
                [Channel::H, Channel::S, Channel::V, Channel::A]
            };
            channels
                .into_iter()
                .take(if self.alpha { 4 } else { 3 })
                .map(Field::Component)
                .collect()
        };
        let gap = if themed {
            profile.metrics.grouped_gap
        } else {
            CONNECTED
        };
        let mode_width = if themed {
            ["RGB", "HSV", "HEX"]
                .map(|label| profile.measure_text(label, window))
                .into_iter()
                .fold(px(0.), Pixels::max)
                + profile.measure_text("⌄", window)
                + profile.metrics.input_padding * 2.
                + px(4.)
        } else {
            px(51.)
        };
        let widths: Vec<_> = fields
            .iter()
            .map(|&field| {
                if themed {
                    self.text_width(field, profile, window)
                } else {
                    px(0.)
                }
            })
            .collect();
        let preferred =
            mode_width.ceil() + widths.iter().copied().sum::<Pixels>() + gap * fields.len() as f32;
        let width = if themed {
            pad_size.max(preferred).min(
                (window.viewport_size().width - padding * 2. - RELATED * 2. - px(2.)).max(px(1.)),
            )
        } else {
            pad_size
        };
        let mode = field(
            div()
                .id("color-space")
                .debug_selector(|| "color-space".into())
                .role(Role::Button)
                .aria_label("Color space")
                .track_focus(&self.mode_focus)
                .relative()
                .flex_none()
                .w(mode_width.ceil().min(width))
                .rounded(RADIUS)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .hover(move |el| el.bg(palette.hover()))
                .cursor_pointer()
                .child(self.space.label())
                .child(div().text_color(palette.muted()).child("⌄"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.finish_text(window, cx);
                    this.space_menu = !this.space_menu;
                    cx.notify();
                }))
                .children(self.space_menu.then(|| {
                    // Keep the list in the picker's hit and focus tree. Removing
                    // an option must not temporarily move focus out of the picker.
                    div()
                        .absolute()
                        .bottom(height)
                        .left_0()
                        .w(mode_width.max(px(62.)).min(width))
                        .child(
                            div()
                                .w_full()
                                .id("color-space-options")
                                .debug_selector(|| "color-space-options".into())
                                .occlude()
                                .rounded(RADIUS)
                                .shadow_md()
                                .p(CONNECTED)
                                .bg(palette.surface())
                                .border_1()
                                .border_color(palette.border)
                                .children([Space::Rgb, Space::Hsv, Space::Hex].map(|space| {
                                    field(
                                        div()
                                            .id(("color-space-option", space as usize))
                                            .role(Role::Button)
                                            .tab_index(0)
                                            .flex()
                                            .items_center()
                                            .px_2()
                                            .rounded(RADIUS)
                                            .hover(move |el| el.bg(palette.hover()))
                                            .child(space.label())
                                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                                window.prevent_default()
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.finish_text(window, cx);
                                                window.focus(&this.mode_focus, cx);
                                                this.space = space;
                                                this.space_menu = false;
                                                cx.notify();
                                            })),
                                        palette,
                                    )
                                })),
                        )
                })),
            palette,
        )
        .when(themed, |el| profile.input(el));
        let popup = profile
            .surface(
                div()
                    .id("color-popup")
                    .debug_selector(|| "color-popup".into())
                    .occlude()
                    .w(width + padding * 2. + px(2.))
                    .flex()
                    .flex_col()
                    .gap(profile.metrics.gap)
                    .p(padding),
            )
            .when(!themed, |element| element.rounded(px(13.)))
            .on_mouse_down_out(
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let mut swatch = this.row;
                    if this.wide {
                        swatch.size.width = height;
                    }
                    if swatch.contains(&event.position) || this.drag.is_some() {
                        return;
                    }
                    if !this.row.contains(&event.position) {
                        this.finish_text(window, cx);
                        if this.focus.contains_focused(window, cx) {
                            window.focus(&this.swatch_focus, cx);
                        }
                    }
                    this.close(cx);
                }),
            )
            .child(self.surface(
                Surface::Pad,
                sample,
                div().w_full().h(pad_size.min(width)).rounded(RADIUS),
                cx,
            ))
            .child(self.surface(
                Surface::Hue,
                sample,
                div().w_full().h(CONTROL * 0.7).rounded(RADIUS),
                cx,
            ))
            .children(self.alpha.then(|| {
                self.surface(
                    Surface::Alpha,
                    sample,
                    div().w_full().h(CONTROL * 0.7).rounded(RADIUS),
                    cx,
                )
            }))
            .child(
                div()
                    .flex()
                    .when(themed, |el| el.flex_wrap())
                    .items_center()
                    .gap(gap)
                    .child(mode)
                    .children(fields.into_iter().zip(widths).map(|(field, min_width)| {
                        self.text_box(
                            field,
                            sample,
                            div().flex_1().rounded(profile.metrics.radius),
                            profile,
                            cx,
                        )
                        .when(themed, |el| el.min_w(min_width.min(width)))
                    })),
            )
            .children((!self.presets.is_empty()).then(|| {
                div().flex().flex_wrap().gap(CONNECTED).children(
                    self.presets
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(index, rgba)| {
                            div()
                                .id(("color-preset", index))
                                .role(Role::Button)
                                .aria_label(format_hex(rgba))
                                .tab_index(0)
                                .size(CONTROL)
                                .rounded(RADIUS)
                                .cursor_pointer()
                                .bg(checkerboard(palette.muted().opacity(0.45), 4.))
                                .child(div().size_full().rounded(RADIUS).bg(gpui_color(rgba)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let from = this.finish_text(window, cx);
                                    if this.begin(from, cx) {
                                        let sample = Sample::new(
                                            rgba,
                                            this.active.as_ref().unwrap().sample.hsva[0],
                                        );
                                        this.preview(
                                            sample,
                                            Intent::ColorHex {
                                                source: sample,
                                                keep_alpha: false,
                                            },
                                            cx,
                                        );
                                        this.finish(true, cx);
                                    }
                                }))
                        }),
                )
            }))
            .opacity(opacity);
        let view = cx.weak_entity();
        let wide = self.wide;
        canvas(
            move |bounds, window, cx| {
                let target = Bounds::new(
                    bounds.origin,
                    size(if wide { height } else { bounds.size.width }, height),
                );
                // Deferred content escapes the scroll mask, but must not outlive its anchor.
                if !window.content_mask().bounds.intersects(&target) {
                    window.defer(cx, move |window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if this.open {
                                this.finish_text(window, cx);
                                this.close(cx);
                            }
                        });
                    });
                    return;
                }
                let mut layer = deferred(
                    anchored()
                        .attach(target, Anchor::BottomLeft)
                        .offset(point(px(0.), px(4.)))
                        .snap_to_window_with_margin(RELATED)
                        .child(popup),
                )
                .with_priority(2)
                .into_any_element();
                layer.prepaint_as_root(
                    point(px(0.), px(0.)),
                    size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                    window,
                    cx,
                );
            },
            |_, (), _, _| {},
        )
        .size_full()
    }

    fn drag_overlay(
        &mut self,
        sample: Sample,
        profile: &StyleProfile,
        window: &Window,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let Some(drag) = self
            .drag
            .as_ref()
            .filter(|drag| drag.surface == Surface::Swatch && self.active.is_some())
        else {
            self.guide_opacity = Tween::default();
            self.preview_scale = Tween::default();
            self.preview_scale.scalar(1., Curve::Active, window, cx);
            return None;
        };
        let mode = drag.mode;
        let hue_highlight = mode == Some(Channel::H) || drag.wheel_highlight.is_some();
        let label = match mode {
            Some(channel) => {
                let (scale, unit) = channel.units();
                format!(
                    "{} {:.1}{unit}",
                    channel.label(),
                    sample.value(channel) * scale
                )
            }
            None => format!(
                "Sat {:.1}%    Val {:.1}%",
                sample.hsva[1] * 100.,
                sample.hsva[2] * 100.
            ),
        };
        let center = drag.bounds.center();
        let ring = profile.colors.ring;
        let face = profile.metrics.input_height;
        let [frame_opacity, hue_opacity] = self.guide_opacity.sample(
            [
                if mode.is_none() { 1. } else { 0.25 },
                if hue_highlight { 1. } else { 0.36 },
            ],
            Curve::Active,
            |start, end, t| std::array::from_fn(|i| start[i] + (end[i] - start[i]) * t),
            window,
            cx,
        );
        let preview_scale = self.preview_scale.scalar(1.8, Curve::Active, window, cx);
        Some(
            div()
                .absolute()
                .size_full()
                .child(
                    deferred(
                        canvas(
                            |_, _, _| (),
                            move |_, (), window, _| {
                                if matches!(mode, None | Some(Channel::H | Channel::S | Channel::V))
                                {
                                    paint_sv_frame(
                                        sample,
                                        sv_frame(center, sample),
                                        frame_opacity,
                                        window,
                                    );
                                    paint_hue_wheel(center, sample, hue_opacity, window);
                                }
                                if let Some(channel) = mode.filter(|channel| *channel != Channel::H)
                                {
                                    paint_drag_slider(center, channel, sample, ring, window);
                                }
                                paint_marker(
                                    window,
                                    center,
                                    face * (0.5 * preview_scale),
                                    sample,
                                    mode == Some(Channel::A),
                                );
                            },
                        )
                        .size_full(),
                    )
                    .with_priority(3),
                )
                .child(
                    deferred(
                        anchored()
                            .position(center - point(px(10.), px(32.)))
                            .snap_to_window()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .rounded(RADIUS)
                                    .bg(profile.colors.popover)
                                    .text_color(profile.colors.popover_text)
                                    .px_2()
                                    .child(label),
                            ),
                    )
                    .with_priority(4),
                ),
        )
    }
}

impl Render for Color {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let host = (self.read_value)(cx);
        let sample = self.active.as_ref().map_or_else(
            || {
                Sample::new(
                    host.map(|value| {
                        if value.is_finite() {
                            value.clamp(0., 1.)
                        } else {
                            0.
                        }
                    }),
                    self.hue(cx),
                )
            },
            |edit| edit.sample,
        );
        if self.active.is_none()
            && sample.hsva[1] * sample.hsva[2] > f32::EPSILON
            && self
                .selection
                .as_ref()
                .is_none_or(|selection| !selection.in_batch(cx))
        {
            self.remember_hue(sample.hsva[0], cx);
        }
        let wide = self.wide;
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let themed = StyleProfile::active(window, cx).is_some();
        let height = style.metrics.input_height;
        let radius = style.metrics.radius;
        let alpha = self.alpha;
        let alpha_width = if themed && alpha {
            self.text_width(Field::InlineAlpha, &style, window)
        } else {
            px(48.)
        };
        let wide_threshold = if themed {
            let hex_width = self.text_width(Field::InlineHex, &style, window);
            let tail = if alpha {
                alpha_width + style.metrics.grouped_gap
            } else {
                px(0.)
            };
            height + style.metrics.grouped_gap + hex_width + tail
        } else {
            px(84.)
        };
        let swatch_drag = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.surface == Surface::Swatch)
            && self.active.is_some();
        let drag_overlay = self.drag_overlay(sample, &style, window, cx);
        let popup_opacity = if self.open && !swatch_drag {
            Some(entrance(&mut self.popup_fade, window, cx))
        } else {
            self.popup_fade = Tween::default();
            None
        };
        div()
            .id("tweeq-color")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                if matches!(
                    event.keystroke.key.as_str(),
                    "h" | "f" | "s" | "v" | "r" | "g" | "b" | "a"
                ) && this.refresh_mode(event.keystroke.modifiers, cx)
                {
                    cx.stop_propagation();
                }
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.refresh_mode(event.modifiers, cx);
            }))
            .relative()
            .flex()
            .w_full()
            .min_w_0()
            .h(height)
            .gap(style.metrics.grouped_gap)
            .child(
                self.surface(
                    Surface::Swatch,
                    sample,
                    div()
                        .h(height)
                        .when_else(wide, |el| el.w(height).flex_none(), |el| el.w_full())
                        .rounded(radius)
                        .when(wide, |el| el.rounded_r(px(1.)))
                        .overflow_hidden()
                        .border_1()
                        .border_color(style.colors.border),
                    cx,
                ),
            )
            .children(wide.then(|| {
                self.text_box(
                    Field::InlineHex,
                    sample,
                    div()
                        .flex_1()
                        .rounded_r(if alpha { px(1.) } else { radius })
                        .rounded_l(px(1.)),
                    &style,
                    cx,
                )
            }))
            .children((wide && alpha).then(|| {
                self.text_box(
                    Field::InlineAlpha,
                    sample,
                    div()
                        .w(alpha_width)
                        .when(!themed, |el| el.flex_none())
                        .rounded_l(px(1.))
                        .rounded_r(radius),
                    &style,
                    cx,
                )
            }))
            .children(popup_opacity.map(|opacity| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(self.popup(sample, &style, opacity, window, cx))
            }))
            .children(drag_overlay)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let measure = view.clone();
                        let _ = measure.update(cx, |this, _| this.row = bounds);
                        if (bounds.size.width > wide_threshold) != wide {
                            window.defer(cx, move |_, cx| {
                                let _ = measure.update(cx, |this, cx| {
                                    if this.drag.is_none() && this.draft.is_none() {
                                        this.wide = bounds.size.width > wide_threshold;
                                        cx.notify();
                                    }
                                });
                            });
                        }
                        let motion = view.clone();
                        let scroll = view.clone();
                        let outside = view.clone();
                        window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = scroll.update(cx, |this, cx| {
                                    this.scroll_during_swatch_drag(event, cx)
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && !bounds.contains(&event.position)
                            {
                                let _ = outside.update(cx, |this, cx| {
                                    if !this.open {
                                        this.finish_text(window, cx);
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = motion.update(cx, |this, cx| {
                                    let Some(drag) = &this.drag else { return };
                                    if drag.capture.accepts_move(event, window) {
                                        for motion in drag.capture.motion(
                                            event.position,
                                            event.modifiers,
                                            false,
                                        ) {
                                            this.sample_at(motion, cx);
                                        }
                                    } else {
                                        this.cancel_edit(window, cx);
                                    }
                                    cx.stop_propagation();
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture || event.button != MouseButton::Left
                            {
                                return;
                            }
                            let _ = view.update(cx, |this, cx| {
                                let Some(drag) = &this.drag else { return };
                                if let Some(samples) = drag.capture.release_motion(event, window) {
                                    for motion in samples {
                                        this.sample_at(motion, cx);
                                    }
                                    let drag = this.drag.take().unwrap();
                                    drag.capture.release(window);
                                    if drag.surface == Surface::Swatch
                                        && this.active.is_none()
                                        && drag.bounds.contains(&event.position)
                                    {
                                        this.open = !this.open;
                                        this.space_menu = false;
                                    }
                                    this.finish(true, cx);
                                    cx.notify();
                                } else {
                                    this.cancel_edit(window, cx);
                                }
                                cx.stop_propagation();
                            });
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}

fn swatch_mode(modifiers: Modifiers, alpha: bool, keys: DragKeys) -> Option<Channel> {
    if modifiers.shift || keys.held(b'H') || keys.held(b'F') {
        return Some(Channel::H);
    }
    [
        (b'S', Channel::S),
        (b'V', Channel::V),
        (b'R', Channel::R),
        (b'G', Channel::G),
        (b'B', Channel::B),
    ]
    .into_iter()
    .find_map(|(key, channel)| keys.held(key).then_some(channel))
    .or_else(|| (alpha && (modifiers.alt || keys.held(b'A'))).then_some(Channel::A))
}

fn gpui_color([r, g, b, a]: [f32; 4]) -> Hsla {
    Rgba { r, g, b, a }.into()
}

fn gradient(angle: f32, low: Hsla, high: Hsla) -> gpui::Background {
    linear_gradient(
        angle,
        linear_color_stop(low, 0.),
        linear_color_stop(high, 1.),
    )
}

fn sv_frame(center: Point<Pixels>, sample: Sample) -> Bounds<Pixels> {
    // The selected SV point stays at the swatch while the frame slides beneath it.
    Bounds::new(
        center - point(POPUP * sample.hsva[1], POPUP * (1. - sample.hsva[2])),
        size(POPUP, POPUP),
    )
}

fn paint_sv_frame(sample: Sample, bounds: Bounds<Pixels>, opacity: f32, window: &mut Window) {
    let hue = gpui_color(hsva_to_rgba([sample.hsva[0], 1., 1., opacity]));
    let light = white().opacity(opacity);
    let dark = black().opacity(opacity);
    let thin = px(4.);
    let horizontal = size(bounds.size.width, thin);
    let vertical = size(thin, bounds.size.height);
    for (bounds, background) in [
        (
            Bounds::new(bounds.origin, horizontal),
            gradient(90., light, hue),
        ),
        (
            Bounds::new(point(bounds.left(), bounds.bottom() - thin), horizontal),
            dark.into(),
        ),
        (
            Bounds::new(bounds.origin, vertical),
            gradient(180., light, dark),
        ),
        (
            Bounds::new(point(bounds.right() - thin, bounds.top()), vertical),
            gradient(180., hue, dark),
        ),
    ] {
        window.paint_quad(fill(bounds, background));
    }
}

fn paint_hue_wheel(anchor: Point<Pixels>, sample: Sample, opacity: f32, window: &mut Window) {
    let radius = POPUP / 2. - px(2.);
    let center = anchor + point(px(0.), radius - px(2.));
    let at = |turns: f32| {
        let (sin, cos) = (turns * std::f32::consts::TAU).sin_cos();
        center + point(radius * sin, -radius * cos)
    };
    for segment in 0..96 {
        let start = segment as f32 / 96.;
        let end = (segment as f32 + 1.04) / 96.;
        let mut line = PathBuilder::stroke(px(4.));
        line.move_to(at(start));
        line.line_to(at(end));
        if let Ok(path) = line.build() {
            let hue = (start + sample.hsva[0]).rem_euclid(1.);
            window.paint_path(path, gpui_color(hsva_to_rgba([hue, 1., 1., opacity])));
        }
    }
}

fn paint_drag_slider(
    center: Point<Pixels>,
    channel: Channel,
    sample: Sample,
    border: Hsla,
    window: &mut Window,
) {
    let vertical = channel == Channel::V;
    let offset = POPUP * sample.value(channel);
    let thin = CONTROL / 2.;
    let line = if vertical {
        Bounds::new(center - point(thin / 2., POPUP - offset), size(thin, POPUP))
    } else {
        Bounds::new(center - point(offset, thin / 2.), size(POPUP, thin))
    };
    let mut low = sample;
    let mut high = sample;
    if channel != Channel::A {
        low.change(Channel::A, 1.);
        high.change(Channel::A, 1.);
    }
    low.change(channel, 0.);
    high.change(channel, 1.);
    window.paint_quad(fill(line, border));
    window.paint_quad(fill(
        line,
        gradient(
            if vertical { 0. } else { 90. },
            gpui_color(low.rgba),
            gpui_color(high.rgba),
        ),
    ));
}

fn paint_surface(surface: Surface, sample: Sample, bounds: Bounds<Pixels>, window: &mut Window) {
    match surface {
        Surface::Swatch => {
            window.paint_quad(fill(bounds, white()));
            window.paint_quad(fill(bounds, checkerboard(rgb(0xdddddd), 6.)));
            window.paint_quad(fill(bounds, gpui_color(sample.rgba)));
        }
        Surface::Pad => {
            let hue = gpui_color(hsva_to_rgba([sample.hsva[0], 1., 1., 1.]));
            window.paint_quad(fill(bounds, gradient(90., white(), hue)));
            window.paint_quad(fill(bounds, gradient(180., black().opacity(0.), black())));
        }
        Surface::Hue => {
            let width = bounds.size.width / 6.;
            for step in 0..6 {
                let start = step as f32;
                let color = |h| gpui_color(hsva_to_rgba([h / 6., 1., 1., 1.]));
                let segment = Bounds::new(
                    point(bounds.left() + width * start, bounds.top()),
                    size(width, bounds.size.height),
                );
                window.paint_quad(fill(
                    segment,
                    gradient(90., color(start), color(start + 1.)),
                ));
            }
        }
        Surface::Alpha => {
            let mut rgba = sample.rgba;
            rgba[3] = 1.;
            let opaque = gpui_color(rgba);
            window.paint_quad(fill(bounds, white()));
            window.paint_quad(fill(bounds, checkerboard(rgb(0xdddddd), 6.)));
            window.paint_quad(fill(bounds, gradient(90., opaque.opacity(0.), opaque)));
        }
    }
}

fn paint_marker(
    window: &mut Window,
    center: Point<Pixels>,
    radius: Pixels,
    sample: Sample,
    alpha: bool,
) {
    let circle = Bounds::new(
        center - point(radius, radius),
        size(radius * 2., radius * 2.),
    );
    let [r, g, b, a] = sample.rgba;
    if alpha {
        window.paint_quad(quad(
            circle,
            radius,
            white(),
            px(0.),
            black(),
            gpui::BorderStyle::Solid,
        ));
        window.paint_quad(quad(
            circle,
            radius,
            checkerboard(rgb(0xdddddd), 6.),
            px(0.),
            black(),
            gpui::BorderStyle::Solid,
        ));
    }
    window.paint_quad(quad(
        circle,
        radius,
        gpui_color([r, g, b, if alpha { a } else { 1. }]),
        px(1.),
        black().opacity(0.65),
        gpui::BorderStyle::Solid,
    ));
    window.paint_quad(quad(
        circle.inset(px(1.)),
        radius - px(1.),
        black().opacity(0.),
        px(1.),
        white(),
        gpui::BorderStyle::Solid,
    ));
}

pub(crate) fn format_hex(rgba: [f32; 4]) -> String {
    let [r, g, b, a] = rgba.map(|value| (value.clamp(0., 1.) * 255.).round() as u8);
    if rgba[3] == 1.0 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

pub(crate) fn parse_hex(text: &str, alpha: f32) -> Option<[f32; 4]> {
    let text = text.trim();
    let text = text.strip_prefix('#').unwrap_or(text);
    if !matches!(text.len(), 6 | 8) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut rgba = [0., 0., 0., alpha];
    for (index, component) in rgba.iter_mut().enumerate().take(text.len() / 2) {
        *component =
            f32::from(u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?) / 255.;
    }
    Some(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{InputHandler, TestAppContext, VisualTestContext, WindowBounds, WindowOptions};

    #[test]
    fn themed_color_fits_full_alpha_and_picker_fields_and_keeps_the_ime_caret_in_the_hitbox() {
        let cx = &mut TestAppContext::single();
        let handle = cx.update(|cx| {
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(224.), px(480.)),
                    ))),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        Color::new(
                            ParamId::from_static("layout-color"),
                            |_| [0.62, 0.34, 0.25, 1.],
                            window,
                            cx,
                        )
                    })
                },
            )
            .unwrap()
        });
        let color = cx.read(|cx| handle.entity(cx).unwrap());
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        let field_face: Hsla = rgb(0x5b347e).into();
        let popup_face: Hsla = rgb(0x3d4216).into();
        let mut profile = StyleProfile::tweeq(NumberPalette::default());
        profile.font = Some("Segoe UI".into());
        profile.text_size = px(16.);
        profile.line_height = px(20.);
        profile.metrics.input_padding = px(10.);
        profile.metrics.input_height = px(32.);
        profile.colors.input = field_face.into();
        profile.colors.popover = popup_face.into();
        visual.update(|window, cx| {
            window.activate_window();
            StyleProfile::apply(window, cx, Some(profile.clone()));
        });
        visual.run_until_parked();
        let alpha = visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let fields = window.painted_quads();
            let quad = fields
                .iter()
                .filter(|quad| quad.background == field_face.into())
                .max_by(|left, right| {
                    left.bounds
                        .left()
                        .as_f32()
                        .total_cmp(&right.bounds.left().as_f32())
                })
                .expect("the inline alpha face");
            let width = color
                .read(cx)
                .text_width(Field::InlineAlpha, &profile, window);
            assert!(quad.bounds.size.width.as_f32() / scale >= width.as_f32() - 0.5);
            assert_eq!(quad.bounds.size.height, px(32.).scale(scale));
            Bounds::new(
                point(
                    px(quad.bounds.left().as_f32() / scale),
                    px(quad.bounds.top().as_f32() / scale),
                ),
                size(px(quad.bounds.size.width.as_f32() / scale), px(32.)),
            )
        });
        let at = point(alpha.right() - px(2.), alpha.center().y);
        visual.simulate_mouse_move(at, None, Modifiers::none());
        visual.simulate_click(at, Modifiers::none());
        visual.update(|window, cx| {
            assert!(color.read(cx).text_field == Some(Field::InlineAlpha));
            let mut input = ElementInputHandler::new(alpha, color.clone());
            input.replace_and_mark_text_in_range(None, "１００", Some(3..3), window, cx);
            window.draw(cx).clear(cx);
            let caret = input.bounds_for_range(3..3, window, cx).unwrap();
            assert!(alpha.contains(&caret.origin));
            assert_eq!(input.marked_text_range(window, cx), Some(0..3));
            input.replace_text_in_range(None, "100", window, cx);
        });
        visual.simulate_keystrokes("enter");
        visual.update(|window, cx| {
            color.update(cx, |color, cx| {
                color.open = true;
                color.space = Space::Hsv;
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        let popup_bounds = visual.debug_bounds("color-popup").unwrap();
        frame(&mut visual, 32);
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.painted_quads().iter().any(|quad| {
                quad.background.as_solid().is_some_and(|color| {
                    color.alpha(1.) == popup_face && color.a > 0. && color.a < 1.
                })
            }));
        });
        visual.simulate_mouse_move(point(px(10.), px(60.)), None, Modifiers::none());
        frame(&mut visual, 32);
        assert_eq!(visual.debug_bounds("color-popup").unwrap(), popup_bounds);
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let min = color
                .read(cx)
                .text_width(Field::Component(Channel::A), &profile, window);
            let fields: Vec<_> = window
                .painted_quads()
                .into_iter()
                .filter(|quad| {
                    quad.background == field_face.into() && quad.bounds.top().as_f32() > 40.
                })
                .collect();
            assert!(
                fields
                    .iter()
                    .any(|quad| quad.bounds.size.width.as_f32() / scale >= min.as_f32() - 0.5)
            );
            assert!(
                fields
                    .iter()
                    .all(|quad| quad.bounds.right().as_f32() / scale <= 224.)
            );
        });
    }

    #[test]
    fn hex_six_preserves_exact_working_alpha_eight_overrides_it() {
        let rgba = parse_hex("  #ff8000  ", 0.1234).unwrap();
        assert_eq!(rgba, [1., 128. / 255., 0., 0.1234]);
        assert_eq!(parse_hex("ff800000", rgba[3]).unwrap()[3], 0.);
        let explicit = parse_hex("#33669980", 1.).unwrap();
        assert_eq!(explicit[3], 128. / 255.);
        assert_eq!(format_hex(explicit), "#33669980");
        assert_eq!(
            Field::InlineHex.text(Sample::new(explicit, 0.)).0,
            "#336699"
        );
        for invalid in ["#abc", "335588f", "ééé", "12 345", "##123456"] {
            assert!(parse_hex(invalid, 1.).is_none());
        }
    }

    #[test]
    fn achromatic_preview_and_hex_keep_the_last_hue() {
        let mut sample = Sample::new([0., 0., 1., 0.5], 0.);
        let blue_hue = sample.hsva[0];
        sample.change(Channel::S, 0.);
        assert_eq!(sample.rgba, [1., 1., 1., 0.5]);
        let gray = Field::InlineHex.parse("#888888", sample).unwrap();
        assert_eq!(gray.hsva[0], blue_hue);
        sample.change(Channel::V, 0.);
        sample.change(Channel::H, 1. / 3.);
        assert_eq!(sample.rgba, [0., 0., 0., 0.5]);
        sample.change(Channel::S, 1.);
        sample.change(Channel::V, 1.);
        assert_eq!(sample.rgba, [0., 1., 0., 0.5]);
    }

    #[test]
    fn pad_and_relative_modes_share_channels_but_use_the_right_axes_and_units() {
        let mut sample = Sample::new(hsva_to_rgba([0., 0.25, 0.5, 0.42]), 0.);
        sample.relative(None, 60., -60.);
        assert_eq!(sample.hsva, [0., 0.5, 0.75, 0.42]);
        sample.relative(Some(Channel::H), -60., 60.);
        assert_eq!(sample.hsva[0], 0.75);
        sample.relative(Some(Channel::V), 60., 60.);
        assert_eq!(sample.hsva[2], 0.5);
        let sample = Field::Component(Channel::H).parse("180°", sample).unwrap();
        assert_eq!(sample.hsva[0], 0.5);
        let sample = Field::InlineAlpha.parse("96%", sample).unwrap();
        assert_eq!(sample.rgba[3], 0.96);
        let sample = Field::Component(Channel::R).parse("255", sample).unwrap();
        assert_eq!(sample.rgba[0], 1.);
    }

    #[test]
    fn swatch_frame_slides_under_its_anchor_even_when_it_leaves_the_viewport() {
        let anchor = point(px(12.), px(12.));
        let mut sample = Sample::new(hsva_to_rgba([0., 0.25, 0.5, 1.]), 0.);
        let before = sv_frame(anchor, sample);
        assert_eq!(before.origin, point(px(-48.), px(-108.)));
        assert_eq!(Surface::Pad.marker(sample, before), anchor);
        sample.relative(None, 60., -60.);
        let after = sv_frame(anchor, sample);
        assert_eq!(after.origin - before.origin, point(px(-60.), px(60.)));
        assert_eq!(Surface::Pad.marker(sample, after), anchor);
        sample.relative(Some(Channel::H), 60., 60.);
        assert_eq!(sv_frame(anchor, sample), after);
        assert_eq!(sample.hsva, [0.25, 0.5, 0.75, 1.]);
    }

    #[test]
    fn swatch_wheel_temporarily_highlights_hue_without_switching_sv_mode() {
        let cx = &mut TestAppContext::single();
        let rgba = hsva_to_rgba([0., 0.25, 0.5, 1.]);
        let handle = cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                cx.new(|cx| {
                    Color::new(
                        ParamId::from_static("swatch-wheel"),
                        move |_| rgba,
                        window,
                        cx,
                    )
                })
            })
            .unwrap()
        });
        let color = cx.read(|cx| handle.entity(cx).unwrap());
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        let start = point(px(12.), px(12.));
        visual.update(|window, cx| {
            window.activate_window();
            window.draw(cx).clear(cx);
            color.update(cx, |color, cx| {
                window.focus(&color.swatch_focus, cx);
                color.drag = Some(Drag {
                    surface: Surface::Swatch,
                    bounds: Bounds::new(point(px(0.), px(0.)), size(CONTROL, CONTROL)),
                    origin: start,
                    last: start,
                    mode: None,
                    grabbed: None,
                    capture: DragCapture::simulated_release(
                        HitboxId::placeholder(),
                        None,
                        true,
                        window,
                    ),
                    wheel_highlight: None,
                });
                color.sample_at(
                    DragSample::pointer(start + point(px(60.), px(-60.)), Modifiers::none()),
                    cx,
                );
            });
            window.draw(cx).clear(cx);
        });
        visual.simulate_event(ScrollEvent {
            position: start,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-180.))),
            ..Default::default()
        });
        visual.update(|window, cx| {
            let color = color.read(cx);
            assert!(color.swatch_focus.is_focused(window));
            assert_eq!(
                color.active.as_ref().unwrap().sample.hsva,
                [0.25, 0.5, 0.75, 1.]
            );
            let drag = color.drag.as_ref().unwrap();
            assert!(drag.mode.is_none() && drag.wheel_highlight.is_some());
        });
        frame(&mut visual, 501);
        visual.update(|_, cx| {
            assert!(
                color
                    .read(cx)
                    .drag
                    .as_ref()
                    .unwrap()
                    .wheel_highlight
                    .is_none()
            );
        });
        visual.simulate_keystrokes("escape");
        visual.update(|window, cx| {
            let color = color.read(cx);
            assert!(color.drag.is_none() && color.active.is_none());
            assert!(color.swatch_focus.is_focused(window));
            assert_eq!((color.read_value)(cx), rgba);
        });
    }

    #[test]
    fn picker_centers_match_the_red_example() {
        let red = Sample::new([1., 0., 0., 1.], 0.);
        let mut sv = red;
        sv.position(0.5, 0.5);
        assert_eq!(sv.hsva, [0., 0.5, 0.5, 1.]);
        assert_eq!(format_hex(sv.rgba), "#804040");
        let mut hue = red;
        hue.change(Channel::H, 0.5);
        assert_eq!(format_hex(hue.rgba), "#00FFFF");
        let mut alpha = red;
        alpha.change(Channel::A, 0.5);
        assert_eq!(alpha.rgba, [1., 0., 0., 0.5]);
    }
}

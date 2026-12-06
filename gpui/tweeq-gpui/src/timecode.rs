use std::ops::{Range, RangeInclusive};

use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, ElementInputHandler, EventEmitter,
    FocusHandle, Focusable, HitboxBehavior, HitboxId, KeyDownEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Role, SharedString,
    Subscription, Window, anchored, canvas, deferred, div, point, prelude::*, px, quad, size,
};
use tweeq_core::{ParamId, TimecodeUnit, format_timecode, parse_timecode};

use crate::{
    ExactEditEvent, NumberPalette, Popover, PopoverPlacement, StyleProfile,
    capture::DragCapture,
    edit::parse_arithmetic,
    exact_edit::ExactEdit,
    motion::{Curve, Tween},
    relative_motion::{DragKeys, DragSample},
    style::{RADIUS, digits},
    text::{Draft, TextLayout, TextPaint},
};

const UNITS: [TimecodeUnit; 4] = [
    TimecodeUnit::Frame,
    TimecodeUnit::Second,
    TimecodeUnit::Minute,
    TimecodeUnit::Hour,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimecodeFormat {
    #[default]
    Frames,
    Smpte,
}

impl TimecodeFormat {
    fn print(self, frames: i64, fps: u32) -> String {
        match self {
            Self::Frames => format!("{frames}F"),
            Self::Smpte => format_timecode(frames, fps),
        }
    }
}

pub type TimecodeEditEvent = ExactEditEvent<i64>;

fn parse_draft(text: &str, initial: i64, fps: u32) -> Option<i64> {
    const EXACT: u64 = 1 << 53;
    if text.trim() == "x" {
        return Some(initial);
    }
    parse_timecode(text, fps).or_else(|| {
        if initial.unsigned_abs() > EXACT && text.contains('x') {
            return None;
        }
        let rounded = parse_arithmetic(text, initial as f64, 0, Some(fps))?.round();
        (rounded.abs() <= EXACT as f64).then_some(rounded as i64)
    })
}

fn unit_label(unit: TimecodeUnit) -> &'static str {
    ["F", "Secs", "Mins", "Hrs"][unit as usize]
}

fn digit_ranges(text: &str) -> impl Iterator<Item = (TimecodeUnit, Range<usize>)> {
    let mut end = text.len();
    UNITS
        .into_iter()
        .zip(text.rsplit(':'))
        .map(move |(unit, field)| {
            let start = end - field.len();
            let range = start..end;
            end = start.saturating_sub(1);
            (unit, range)
        })
}

fn digit_at(layout: &TextLayout, x: Pixels) -> Option<TimecodeUnit> {
    digit_ranges(layout.line.text.as_ref()).find_map(|(unit, range)| {
        let span = layout.bounds_for(range);
        (span.left()..=span.right()).contains(&x).then_some(unit)
    })
}

fn digit_range(text: &str, unit: TimecodeUnit) -> Option<Range<usize>> {
    digit_ranges(text)
        .find(|(digit, _)| *digit == unit)
        .map(|(_, range)| range)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Mode {
    unit: TimecodeUnit,
    snap: bool,
}

impl Mode {
    fn read(base: TimecodeUnit, modifiers: Modifiers, keys: DragKeys) -> Self {
        let forced = [
            keys.held(b'T') || keys.held(b'F'),
            keys.held(b'S'),
            keys.held(b'M'),
            keys.held(b'H'),
        ];
        Self {
            unit: choose_unit(base, modifiers, forced),
            snap: keys.held(b'Q'),
        }
    }
}

fn choose_unit(base: TimecodeUnit, modifiers: Modifiers, forced: [bool; 4]) -> TimecodeUnit {
    if let Some(index) = forced.iter().position(|held| *held) {
        return UNITS[index];
    }
    let shift = if modifiers.shift {
        1
    } else if modifiers.alt {
        -1
    } else {
        0
    };
    UNITS[(base as isize + shift).clamp(0, 3) as usize]
}

fn arrow_step(modifiers: Modifiers, fps: u32) -> i64 {
    if modifiers.shift {
        i64::from(fps) * 60
    } else if modifiers.alt {
        1
    } else {
        i64::from(fps)
    }
}

struct Scrub {
    mode: Mode,
    reference: i64,
    offset: f64,
    shown: i64,
}

impl Scrub {
    fn new(start: i64, mode: Mode) -> Self {
        Self {
            mode,
            reference: start,
            offset: 0.,
            shown: start,
        }
    }

    fn change_mode(&mut self, mode: Mode) -> bool {
        if self.mode == mode {
            return false;
        }
        // New keys affect future samples only, including when Q is released.
        *self = Self::new(self.shown, mode);
        true
    }

    fn sample(&mut self, dx: f64, fps: u32, bounds: &RangeInclusive<i64>) -> i64 {
        if dx == 0. {
            return self.shown;
        }
        let minimum = i128::from(*bounds.start()) - i128::from(self.reference);
        let maximum = i128::from(*bounds.end()) - i128::from(self.reference);
        self.offset = (self.offset + dx * self.mode.unit.frames_per_pixel(fps))
            .clamp((minimum as f64).min(0.), (maximum as f64).max(0.));
        let raw = (i128::from(self.reference) + (self.offset + 0.5).floor() as i128)
            .clamp(i128::from(*bounds.start()), i128::from(*bounds.end())) as i64;
        let frames = if self.mode.snap {
            self.mode.unit.snap(raw, self.reference, fps)
        } else {
            raw
        };
        self.shown = frames.clamp(*bounds.start(), *bounds.end());
        self.shown
    }
}

struct Pointer {
    capture: DragCapture,
    anchor: Bounds<Pixels>,
    last_x: Pixels,
    base: Option<TimecodeUnit>,
    start: i64,
    scrub: Option<Scrub>,
}

/// An integer frame field with optional SMPTE presentation. The host owns the
/// frame count; presentation changes never emit a value edit.
pub struct Timecode {
    label: SharedString,
    read: Box<dyn Fn(&App) -> i64>,
    fps: u32,
    bounds: RangeInclusive<i64>,
    format: TimecodeFormat,
    palette: NumberPalette,
    focus: FocusHandle,
    edit: ExactEdit<i64>,
    pointer: Option<Pointer>,
    guide: Tween<f32>,
    menu: Option<(Point<Pixels>, TimecodeFormat)>,
    hover: Option<TimecodeUnit>,
    anchor: Bounds<Pixels>,
    pub(crate) draft: Option<Draft>,
    pub(crate) text_layout: Option<TextLayout>,
    _subscriptions: [Subscription; 2],
}

impl Focusable for Timecode {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<TimecodeEditEvent> for Timecode {}

impl Timecode {
    /// `fps` is the integer non-drop frame rate; zero is treated as 1 fps.
    pub fn new(
        id: ParamId,
        label: impl Into<SharedString>,
        fps: u32,
        read: impl Fn(&App) -> i64 + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let blur = cx.on_blur(&focus, window, |this, window, cx| {
            if window.is_window_active() && this.pointer.is_none() {
                this.finish_text(window, cx);
                this.menu = None;
                cx.notify();
            } else {
                this.cancel(window, cx);
            }
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
        });
        Self {
            label: label.into(),
            read: Box::new(read),
            fps: fps.max(1),
            bounds: i64::MIN..=i64::MAX,
            format: TimecodeFormat::Frames,
            palette: NumberPalette::default(),
            focus,
            edit: ExactEdit::new(id),
            pointer: None,
            guide: Tween::default(),
            menu: None,
            hover: None,
            anchor: Bounds::default(),
            draft: None,
            text_layout: None,
            _subscriptions: [blur, activation],
        }
    }

    /// Restricts subsequent edits without changing the current host value.
    ///
    /// Panics if `bounds` is empty.
    pub fn with_bounds(mut self, bounds: RangeInclusive<i64>) -> Self {
        assert!(!bounds.is_empty(), "empty Timecode bounds");
        self.bounds = bounds;
        self
    }

    pub fn with_format(mut self, format: TimecodeFormat) -> Self {
        self.format = format;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    fn frames(&self, cx: &App) -> i64 {
        self.edit.current().unwrap_or_else(|| (self.read)(cx))
    }

    fn preview(&mut self, frames: i64, cx: &mut Context<Self>) {
        if let Some(event) = self.edit.preview(frames) {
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

    /// Roll back a gesture or draft before replacing the host's value.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pointer) = self.pointer.take() {
            pointer.capture.release(window);
        }
        self.menu = None;
        if self.draft.take().is_some() {
            window.notify_text_input_changed(&self.focus);
        }
        self.finish(false, cx);
    }

    fn window_closed(&mut self, cx: &mut Context<Self>) {
        if self.pointer.take().is_some() {
            self.finish(false, cx);
        }
    }

    fn start_text(
        &mut self,
        start: i64,
        unit: Option<TimecodeUnit>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(event) = self.edit.begin(start) {
            let mut draft = Draft::new(self.format.print(start, self.fps));
            if matches!(self.format, TimecodeFormat::Smpte)
                && let Some(unit) = unit
                && let Some(range) = digit_range(&draft.text, unit)
            {
                draft.move_to(range.start, false);
                draft.move_to(range.end, true);
            }
            self.draft = Some(draft);
            cx.emit(event);
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }

    fn draft_value(&self, draft: &Draft) -> Option<i64> {
        let start = self.edit.before()?;
        if draft.marked.is_some() {
            return None;
        }
        if !draft.modified {
            return Some(start);
        }
        let value = parse_draft(&draft.text, start, self.fps)?;
        Some(value.clamp(*self.bounds.start(), *self.bounds.end()))
    }

    pub(crate) fn finish_text(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<i64> {
        let draft = self.draft.take()?;
        let value = self.draft_value(&draft);
        let final_value = value.or(self.edit.before());
        if let Some(value) = value {
            self.preview(value, cx);
        }
        self.finish(value.is_some(), cx);
        window.notify_text_input_changed(&self.focus);
        final_value
    }

    pub(crate) fn input_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(draft) = &self.draft
            && draft.modified
            && let Some(value) = self.draft_value(draft)
        {
            self.preview(value, cx);
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(crate) fn selection_changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn open_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.pointer.is_some() {
            return;
        }
        self.finish_text(window, cx);
        window.focus(&self.focus, cx);
        self.menu = Some((at, self.format));
        cx.notify();
    }

    fn select_format(&mut self, format: TimecodeFormat, cx: &mut Context<Self>) {
        self.format = format;
        self.menu = None;
        cx.notify();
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
        if let Some((_, menu_format)) = &mut self.menu {
            match key.key.as_str() {
                "escape" => self.menu = None,
                "up" | "down" => {
                    *menu_format = if *menu_format == TimecodeFormat::Frames {
                        TimecodeFormat::Smpte
                    } else {
                        TimecodeFormat::Frames
                    }
                }
                "enter" | "space" if !event.is_held => {
                    let next = *menu_format;
                    self.select_format(next, cx);
                }
                "tab" => {
                    self.menu = None;
                    if key.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
                _ => return,
            }
            cx.notify();
        } else if self.pointer.is_some() {
            match key.key.as_str() {
                "escape" => self.cancel(window, cx),
                "q" | "t" | "f" | "s" | "m" | "h" => self.refresh_mode(key.modifiers, cx),
                _ => return,
            }
        } else {
            match key.key.as_str() {
                "escape" if self.draft.is_some() => self.cancel(window, cx),
                "enter" if !event.is_held => {
                    if self.draft.is_some() {
                        self.finish_text(window, cx);
                    } else {
                        self.start_text(self.frames(cx), None, window, cx);
                    }
                }
                "enter" => {}
                "up" | "down" if !key.modifiers.control && !key.modifiers.platform => {
                    let base = self
                        .finish_text(window, cx)
                        .unwrap_or_else(|| self.frames(cx));
                    let delta =
                        arrow_step(key.modifiers, self.fps) * if key.key == "up" { 1 } else { -1 };
                    let next = base
                        .saturating_add(delta)
                        .clamp(*self.bounds.start(), *self.bounds.end());
                    if next != base
                        && let Some(event) = self.edit.begin(base)
                    {
                        cx.emit(event);
                        self.preview(next, cx);
                        self.finish(true, cx);
                    }
                }
                "tab" => {
                    self.finish_text(window, cx);
                    if key.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
                "f10" if key.modifiers.shift => {
                    self.open_menu(self.anchor.bottom_left(), window, cx)
                }
                _ if self.draft.as_mut().is_some_and(|draft| draft.key(key, cx)) => {
                    self.input_changed(window, cx)
                }
                _ => return,
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn down(
        &mut self,
        event: &MouseDownEvent,
        anchor: Bounds<Pixels>,
        hitbox: HitboxId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.menu = None;
        if let Some(draft) = &mut self.draft
            && event.position.x >= anchor.left() + clock_gutter(anchor)
        {
            if draft.marked.is_none()
                && let Some(layout) = &self.text_layout
                && layout.line.text.as_ref() == draft.text
            {
                let caret = layout
                    .line
                    .closest_index_for_x(event.position.x - layout.bounds.left());
                draft.move_to(caret, event.modifiers.shift);
                self.selection_changed(window, cx);
            }
        } else if self.pointer.is_none()
            && let Some(capture) = DragCapture::begin_relative(
                hitbox,
                event.position,
                window,
                cx,
                Self::cancel,
                (Self::sample, Self::window_closed),
            )
        {
            let base = self
                .text_layout
                .as_ref()
                .and_then(|layout| digit_at(layout, event.position.x));
            let start = self
                .finish_text(window, cx)
                .unwrap_or_else(|| self.frames(cx));
            self.pointer = Some(Pointer {
                capture,
                anchor,
                last_x: event.position.x,
                base,
                start,
                scrub: None,
            });
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn sample(&mut self, motion: DragSample, cx: &mut Context<Self>) {
        let Some(pointer) = &mut self.pointer else {
            return;
        };
        let dx = motion.position.x - pointer.last_x;
        let mode = Mode::read(
            pointer.base.unwrap_or(TimecodeUnit::Frame),
            motion.modifiers,
            motion.keys,
        );
        if pointer.scrub.is_none() {
            if dx.abs() < px(3.) {
                return;
            }
            if let Some(event) = self.edit.begin(pointer.start) {
                cx.emit(event);
            }
            pointer.scrub = Some(Scrub::new(pointer.start, mode));
            self.guide = Tween::default();
        }
        let scrub = pointer.scrub.as_mut().unwrap();
        pointer.last_x = motion.position.x;
        scrub.change_mode(mode);
        let value = scrub.sample(f32::from(dx).into(), self.fps, &self.bounds);
        self.preview(value, cx);
    }

    fn refresh_mode(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        if let Some(pointer) = &self.pointer {
            for motion in pointer.capture.pending_motion() {
                self.sample(motion, cx);
            }
        }
        if let Some(pointer) = &mut self.pointer
            && let Some(scrub) = &mut pointer.scrub
        {
            scrub.change_mode(Mode::read(
                pointer.base.unwrap_or(TimecodeUnit::Frame),
                modifiers,
                DragKeys::default(),
            ));
        }
        cx.notify();
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pointer) = &self.pointer {
            if pointer.capture.accepts_move(event, window) {
                for motion in pointer
                    .capture
                    .motion(event.position, event.modifiers, false)
                {
                    self.sample(motion, cx);
                }
            } else {
                self.cancel(window, cx);
            }
            cx.stop_propagation();
        }
        let unit = hovered.then(|| {
            self.text_layout
                .as_ref()
                .and_then(|layout| digit_at(layout, event.position.x))
                .unwrap_or(TimecodeUnit::Frame)
        });
        if self.hover != unit {
            self.hover = unit;
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pointer) = &self.pointer else {
            return;
        };
        if event.button != MouseButton::Left {
            return;
        }
        if let Some(samples) = pointer.capture.release_motion(event, window) {
            for motion in samples {
                self.sample(motion, cx);
            }
            let pointer = self.pointer.take().unwrap();
            pointer.capture.release(window);
            if pointer.scrub.is_some() {
                self.finish(true, cx);
            } else if pointer.anchor.contains(&event.position) {
                self.start_text(pointer.start, pointer.base, window, cx);
            }
        } else {
            self.cancel(window, cx);
        }
        cx.stop_propagation();
    }

    fn format_menu(
        &self,
        at: Point<Pixels>,
        current: TimecodeFormat,
        style: &StyleProfile,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let themed = style.surface_shadow.is_some();
        let hover = if themed {
            style.colors.list_hover
        } else {
            self.palette.hover().into()
        };
        let inset = if themed {
            style.metrics.input_padding
        } else {
            px(7.)
        };
        let padding = if themed {
            style.metrics.grouped_gap * 2.
        } else {
            px(4.)
        };
        let buttons = [
            ("Frames", TimecodeFormat::Frames),
            ("SMPTE Timecode", TimecodeFormat::Smpte),
        ]
        .into_iter()
        .map(|(label, format)| {
            style
                .text(
                    div()
                        .id(label)
                        .role(Role::Button)
                        .w_full()
                        .h(style.metrics.list_row)
                        .rounded(style.metrics.radius)
                        .px(inset)
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .bg(style.colors.list_selected.opacity(if current == format {
                            1.
                        } else {
                            0.
                        }))
                        .hover(move |style| style.bg(hover))
                        .child(div().w(px(12.)).child(if format == self.format {
                            "✓"
                        } else {
                            ""
                        }))
                        .child(label)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.select_format(format, cx)),
                        ),
                )
                .text_color(if themed && current == format {
                    style.colors.list_selected_text
                } else {
                    style.colors.popover_text
                })
        });
        let view = cx.weak_entity();
        Popover::new(self.anchor, PopoverPlacement::At(at))
            .with_priority(3)
            .light(
                "timecode-format",
                style
                    .surface(div().p(padding).when(!themed, |el| el.w(px(158.))))
                    .children(buttons),
                move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.menu = None;
                        cx.notify();
                    });
                },
            )
    }
}

impl Render for Timecode {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let colors = &style.colors;
        let radius = style.metrics.radius;
        let hover = colors.input_hover;
        let icon = colors.muted;
        let focused = self.focus.is_focused(window);
        let editing = self.draft.is_some();
        let frame = self.frames(cx);
        let label: SharedString = self
            .draft
            .as_ref()
            .map_or_else(
                || self.format.print(frame, self.fps),
                |draft| draft.text.clone(),
            )
            .into();
        let invalid = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.marked.is_none() && self.draft_value(draft).is_none());
        let mut text_palette = style.text_palette(palette);
        if invalid {
            text_palette.foreground = colors.invalid;
        }
        let border = if invalid {
            colors.invalid
        } else if focused {
            colors.ring
        } else {
            colors.input_border
        };
        let ring_outset =
            focused && !invalid && style.focus_ring && StyleProfile::active(window, cx).is_some();
        let hover_mode = self
            .hover
            .filter(|_| !editing && self.menu.is_none())
            .map(|unit| Mode::read(unit, window.modifiers(), DragKeys::default()));
        // The original hides its top-layer popover on release; only its entry is visible.
        let overlay = self.pointer.as_ref().and_then(|pointer| {
            pointer.scrub.as_ref().map(|scrub| {
                if self.guide.target().is_none() {
                    self.guide.scalar(0., Curve::Hover, window, cx);
                }
                clock(
                    pointer.anchor,
                    (frame, self.fps),
                    scrub.mode,
                    label.clone(),
                    palette,
                    &style,
                    self.guide.scalar(1., Curve::Hover, window, cx),
                )
            })
        });
        let hover_tip = hover_mode.filter(|_| self.pointer.is_none()).map(|mode| {
            let bounds = self
                .text_layout
                .as_ref()
                .and_then(|layout| {
                    digit_ranges(layout.line.text.as_ref())
                        .find(|(unit, _)| *unit == mode.unit)
                        .map(|(_, range)| layout.bounds_for(range))
                })
                .unwrap_or(self.anchor);
            feedback(bounds, unit_label(mode.unit).into(), &style)
        });
        let view = cx.weak_entity();
        let menu_pos = self.menu;
        style.input(
            div()
                .id("timecode")
                .role(Role::TextInput)
                .aria_label(self.label.clone())
                .aria_value(label.clone())
                .aria_description("Enter to edit, right-click to change format, or drag to scrub")
                .track_focus(&self.focus)
                .font_features(digits())
                .relative()
                .w_full()
                .rounded(radius)
                .bg(colors.input)
                .hover(move |style| style.bg(hover))
                .cursor(if editing {
                    CursorStyle::IBeam
                } else {
                    CursorStyle::ResizeLeftRight
                })
                .on_key_down(cx.listener(Self::key))
                .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| {
                    if matches!(
                        event.keystroke.key.as_str(),
                        "q" | "t" | "f" | "s" | "m" | "h"
                    ) {
                        this.refresh_mode(event.keystroke.modifiers, cx);
                    }
                }))
                .on_modifiers_changed(cx.listener(
                    |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                        this.refresh_mode(event.modifiers, cx);
                    },
                ))
                .child(
                    canvas(
                        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                        move |bounds, hitbox, window, cx| {
                            let Some(view) = view.upgrade() else { return };
                            let hitbox_id = hitbox.id;
                            let down = view.downgrade();
                            window.on_mouse_event(
                                move |event: &MouseDownEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture
                                        && event.button == MouseButton::Left
                                        && !bounds.contains(&event.position)
                                    {
                                        let _ = down.update(cx, |this, cx| {
                                            this.finish_text(window, cx);
                                        });
                                    }
                                    if phase != DispatchPhase::Bubble
                                        || !hitbox_id.is_hovered(window)
                                    {
                                        return;
                                    }
                                    let _ = down.update(cx, |this, cx| match event.button {
                                        MouseButton::Left => {
                                            this.down(event, bounds, hitbox_id, window, cx)
                                        }
                                        MouseButton::Right => {
                                            this.open_menu(event.position, window, cx);
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        }
                                        _ => {}
                                    });
                                },
                            );
                            let motion = view.downgrade();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ = motion.update(cx, |this, cx| {
                                            this.mouse_move(
                                                event,
                                                hitbox_id.is_hovered(window),
                                                window,
                                                cx,
                                            )
                                        });
                                    }
                                },
                            );
                            let up = view.downgrade();
                            window.on_mouse_event(
                                move |event: &MouseUpEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ = up.update(cx, |this, cx| {
                                            this.mouse_up(event, window, cx)
                                        });
                                    }
                                },
                            );
                            view.update(cx, |this, cx| {
                                this.anchor = bounds;
                                let inset = (clock_gutter(bounds) - px(4.)).max(px(0.));
                                let text_bounds = Bounds::new(
                                    bounds.origin + point(inset, px(0.)),
                                    size(
                                        (bounds.size.width - inset).max(px(0.)),
                                        bounds.size.height,
                                    ),
                                );
                                let layout = TextLayout::paint(
                                    TextPaint {
                                        text: label,
                                        suffix: "".into(),
                                        palette: text_palette,
                                        focused,
                                        left_aligned: false,
                                    },
                                    this.draft.as_ref(),
                                    text_bounds,
                                    window,
                                    cx,
                                );
                                if let Some(mode) = hover_mode
                                    && let Some((_, range)) =
                                        digit_ranges(layout.line.text.as_ref())
                                            .find(|(unit, _)| *unit == mode.unit)
                                {
                                    window.paint_quad(quad(
                                        layout.bounds_for(range).inset(px(-1.)),
                                        RADIUS,
                                        palette.focus.opacity(0.),
                                        px(1.),
                                        palette.focus.opacity(0.44),
                                        gpui::BorderStyle::Solid,
                                    ));
                                }
                                this.text_layout = Some(layout);
                            });
                            if border.a > 0. {
                                window.paint_quad(quad(
                                    bounds.inset(if ring_outset { px(-1.) } else { px(0.) }),
                                    radius,
                                    border.opacity(0.),
                                    px(1.),
                                    border,
                                    gpui::BorderStyle::Solid,
                                ));
                            }
                            clock_icon(
                                bounds.origin
                                    + point(clock_gutter(bounds) / 2., bounds.size.height / 2.),
                                icon,
                                window,
                            );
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
                .children(hover_tip)
                .children(overlay)
                .children(menu_pos.map(|(at, current)| self.format_menu(at, current, &style, cx))),
        )
    }
}

fn clock_gutter(bounds: Bounds<Pixels>) -> Pixels {
    bounds.size.height.min(bounds.size.width)
}

fn feedback(anchor: Bounds<Pixels>, text: SharedString, style: &StyleProfile) -> impl IntoElement {
    let themed = style.surface_shadow.is_some();
    Popover::new(anchor, PopoverPlacement::Top)
        .with_gap(px(5.))
        .with_priority(3)
        .layer(
            style
                .text(
                    div()
                        .rounded(style.metrics.popover_radius)
                        .bg(style.colors.popover)
                        .border_1()
                        .border_color(style.colors.border)
                        .px(px(6.))
                        .py(px(2.))
                        .when(!themed, |el| el.text_size(px(11.)).line_height(px(16.))),
                )
                .text_color(style.colors.popover_text)
                .child(text),
        )
}

fn radial(center: Point<Pixels>, turn: f64, radius: f32) -> Point<Pixels> {
    let (sin, cos) = (turn * std::f64::consts::TAU).sin_cos();
    center + point(px(sin as f32 * radius), px(-cos as f32 * radius))
}

fn clock_icon(center: Point<Pixels>, color: gpui::Hsla, window: &mut Window) {
    let at = |x, y| center + point(px(x), px(y));
    let radii = point(px(6.), px(6.));
    let mut clock = PathBuilder::fill();
    clock.move_to(at(0., -6.));
    clock.arc_to(radii, px(0.), false, true, at(0., 6.));
    clock.arc_to(radii, px(0.), false, true, at(0., -6.));
    clock.close();
    // The hands are a cutout, so the field's hover and focus colors show through.
    clock.move_to(at(-0.65, -3.3));
    for [x, y] in [
        [0.45, -3.3],
        [0.45, 0.],
        [3., 1.65],
        [2.4, 2.55],
        [-0.65, 0.65],
    ] {
        clock.line_to(at(x, y));
    }
    clock.close();
    if let Ok(path) = clock.build() {
        window.paint_path(path, color);
    }
}

fn clock(
    anchor: Bounds<Pixels>,
    (frames, fps): (i64, u32),
    mode: Mode,
    label: SharedString,
    palette: NumberPalette,
    style: &StyleProfile,
    opacity: f32,
) -> impl IntoElement {
    let radius = px(180.);
    let scale = 0.5 + 0.5 * opacity;
    let overlay = deferred(
        anchored()
            .position(anchor.center() - point(radius, radius))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, (), window, _| {
                        if opacity == 0. {
                            return;
                        }
                        let center = bounds.center();
                        let at = |turn, radius| radial(center, turn, radius * scale);
                        let count = if mode.unit == TimecodeUnit::Frame {
                            fps.min(120)
                        } else {
                            12
                        };
                        let mut ticks = PathBuilder::stroke(px(1.));
                        for tick in 0..count {
                            let turn = f64::from(tick) / f64::from(count);
                            ticks.move_to(at(turn, if count == 12 { 168. } else { 172. }));
                            ticks.line_to(at(turn, 177.));
                        }
                        if let Ok(path) = ticks.build() {
                            window.paint_path(path, palette.muted().opacity(0.52 * opacity));
                        }
                        let frames = frames.unsigned_abs();
                        let fps = u64::from(fps);
                        let seconds = frames / fps;
                        let turns = [
                            (frames % fps) as f64 / fps as f64,
                            (seconds % 60) as f64 / 60.,
                            (seconds / 60 % 60) as f64 / 60.,
                            (seconds / 3600 % 12) as f64 / 12.,
                        ];
                        for (index, (turn, extent)) in
                            turns.into_iter().zip([175., 163., 143., 72.]).enumerate()
                        {
                            let color = if mode.unit == UNITS[index] {
                                palette.focus
                            } else {
                                palette.muted().opacity(0.52)
                            };
                            let mut needle = PathBuilder::stroke(px([7., 1., 3., 5.][index]));
                            needle.move_to(at(turn, if index == 0 { 171. } else { 15. }));
                            needle.line_to(at(turn, extent));
                            if let Ok(path) = needle.build() {
                                window.paint_path(path, color.opacity(opacity));
                            }
                        }
                    },
                )
                .size(radius * 2.),
            ),
    )
    .with_priority(2);
    div()
        .absolute()
        .top_0()
        .left_0()
        .child(overlay)
        .child(feedback(
            anchor,
            format!("{}  {}", unit_label(mode.unit), label).into(),
            style,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{
        ClipboardItem, InputHandler, TestAppContext, VisualTestContext, WindowOptions, rgb,
    };
    use tweeq_core::EditSessionId;

    #[test]
    fn pasting_seconds_through_the_focused_field_uses_each_rate() {
        let cx = &mut TestAppContext::single();
        for (fps, expected) in [(24, 36), (30, 45)] {
            let (window, events, _subscription) = cx.update(|cx| {
                let window = cx
                    .open_window(WindowOptions::default(), |window, cx| {
                        cx.new(|cx| {
                            Timecode::new(
                                ParamId::from_static("paste"),
                                "Time",
                                fps,
                                |_| 1476,
                                window,
                                cx,
                            )
                        })
                    })
                    .unwrap();
                let field = window.entity(cx).unwrap();
                let events = cx.new(|_| Vec::new());
                let subscription = events.update(cx, |_, cx| {
                    cx.subscribe(&field, |events, _, event, _| events.push(*event))
                });
                window
                    .update(cx, |field, window, cx| window.focus(&field.focus, cx))
                    .unwrap();
                cx.write_to_clipboard(ClipboardItem::new_string("1.5s".into()));
                (window, events, subscription)
            });
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_keystrokes("enter ctrl-v enter");
            cx.read(|cx| {
                assert!(matches!(events.read(cx).as_slice(), [
                    ExactEditEvent::Begin { before: 1476, .. },
                    ExactEditEvent::Preview { value, .. },
                    ExactEditEvent::Commit { .. },
                ] if *value == expected));
            });
        }
    }

    #[test]
    fn live_style_keeps_timecode_menu_and_ime_on_the_same_field() {
        let cx = &mut TestAppContext::single();
        let (handle, field, events, _subscription) = cx.update(|cx| {
            let handle = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    cx.new(|cx| {
                        Timecode::new(
                            ParamId::from_static("styled-time"),
                            "Time",
                            24,
                            |_| 1476,
                            window,
                            cx,
                        )
                    })
                })
                .unwrap();
            let field = handle.entity(cx).unwrap();
            let events = cx.new(|_| Vec::new());
            let subscription = events.update(cx, |_, cx| {
                cx.subscribe(&field, |events, _, event, _| events.push(*event))
            });
            handle
                .update(cx, |field, window, cx| window.focus(&field.focus, cx))
                .unwrap();
            (handle, field, events, subscription)
        });
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        let mut style = StyleProfile::tweeq(NumberPalette::default());
        let selected = rgb(0x993e87);
        style.metrics.input_height = px(32.);
        style.metrics.list_row = px(30.);
        style.colors.list_selected = selected.into();
        visual.simulate_keystrokes("shift-f10");
        visual.update(|window, cx| StyleProfile::apply(window, cx, Some(style)));
        visual.run_until_parked();
        let at = visual.update(|window, cx| {
            assert!(field.read(cx).menu.is_some());
            assert!(events.read(cx).is_empty());
            let scale = window.scale_factor();
            let quad = window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == selected.into())
                .expect("the open format menu repaints its selected row");
            assert_eq!(quad.bounds.size.height, px(30.).scale(scale));
            point(
                px(quad.bounds.center().x.as_f32() / scale),
                px(quad.bounds.center().y.as_f32() / scale) + px(30.),
            )
        });
        visual.simulate_mouse_move(at, None, Modifiers::none());
        visual.simulate_click(at, Modifiers::none());
        cx.read(|cx| {
            assert_eq!(field.read(cx).format, TimecodeFormat::Smpte);
            assert!(events.read(cx).is_empty());
        });

        visual.simulate_keystrokes("enter");
        let caret =
            |window: &mut Window, cx: &mut App, input: &mut ElementInputHandler<Timecode>| {
                let range = input.selected_text_range(false, window, cx).unwrap().range;
                input.bounds_for_range(range, window, cx).unwrap()
            };
        let before = visual.update(|window, cx| {
            let mut input = ElementInputHandler::new(Bounds::default(), field.clone());
            input.replace_and_mark_text_in_range(None, "にほん", Some(3..3), window, cx);
            window.draw(cx).clear(cx);
            caret(window, cx, &mut input)
        });
        visual.update(|window, cx| StyleProfile::apply(window, cx, None));
        visual.run_until_parked();
        visual.update(|window, cx| {
            assert!(field.read(cx).focus.is_focused(window));
            assert_eq!(field.read(cx).anchor.size.height, px(24.));
            let mut input = ElementInputHandler::new(Bounds::default(), field.clone());
            assert_eq!(input.marked_text_range(window, cx), Some(0..3));
            assert_ne!(caret(window, cx, &mut input), before);
            assert!(matches!(
                events.read(cx).as_slice(),
                [ExactEditEvent::Begin { .. }]
            ));
            input.replace_text_in_range(None, "1.5s", window, cx);
        });
        visual.simulate_keystrokes("escape");
        visual.simulate_keystrokes("enter");
        visual.simulate_input("1.5s");
        visual.simulate_keystrokes("enter");
        cx.read(|cx| {
            let trace = events.read(cx);
            assert!(
                trace
                    .iter()
                    .any(|event| matches!(event, ExactEditEvent::Cancel { .. }))
            );
            assert!(matches!(trace.last(), Some(ExactEditEvent::Commit { .. })));
        });
    }

    #[test]
    fn display_and_safe_expressions_use_the_actual_rate() {
        assert_eq!(TimecodeFormat::default().print(1476, 24), "1476F");
        assert_eq!(TimecodeFormat::Smpte.print(1476, 24), "01:01:12");
        assert_eq!(parse_draft("1.5s", 1476, 24), Some(36));
        assert_eq!(parse_draft("1:00", 0, 30), Some(30));
        assert_eq!(
            parse_draft("x + 1:00 + 0.5s + fps * 0.1 + i", 10, 30),
            Some(58)
        );
        assert_eq!(parse_draft("x * 1.5", 8, 24), Some(12));
        assert_eq!(parse_draft("9223372036854775807F", 0, 24), Some(i64::MAX));
        assert_eq!(parse_draft("x", i64::MIN, 24), Some(i64::MIN));
        for text in ["x/0", "1::00", "00:02;00", "eval(2)", "1.5s + nonsense"] {
            assert_eq!(parse_draft(text, 29, 24), None, "{text}");
        }
        for frame in [i64::MIN, i64::MAX, 1476] {
            for format in [TimecodeFormat::Frames, TimecodeFormat::Smpte] {
                assert_eq!(parse_draft(&format.print(frame, 30), 0, 30), Some(frame));
            }
        }
    }

    #[test]
    fn digit_spans_modifiers_and_forced_units_resolve_right_to_left() {
        let text = "-1:01:02:03";
        assert_eq!(&text[digit_range(text, TimecodeUnit::Frame).unwrap()], "03");
        assert_eq!(
            &text[digit_range(text, TimecodeUnit::Second).unwrap()],
            "02"
        );
        assert_eq!(
            &text[digit_range(text, TimecodeUnit::Minute).unwrap()],
            "01"
        );
        assert_eq!(&text[digit_range(text, TimecodeUnit::Hour).unwrap()], "-1");
        assert!(digit_range("1476F", TimecodeUnit::Second).is_none());
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        assert_eq!(
            choose_unit(TimecodeUnit::Second, shift, [false; 4]),
            TimecodeUnit::Minute
        );
        assert_eq!(
            choose_unit(TimecodeUnit::Second, alt, [false; 4]),
            TimecodeUnit::Frame
        );
        for (index, unit) in UNITS.into_iter().enumerate() {
            let mut held = [false; 4];
            held[index] = true;
            assert_eq!(choose_unit(TimecodeUnit::Second, shift, held), unit);
        }
        assert_eq!(arrow_step(Modifiers::default(), 30), 30);
        assert_eq!(arrow_step(alt, 30), 1);
        assert_eq!(arrow_step(shift, 30), 1800);
    }

    #[test]
    fn scrub_keeps_remainder_and_switches_units_without_rescaling_past_motion() {
        let seconds = Mode {
            unit: TimecodeUnit::Second,
            snap: true,
        };
        let frame = Mode {
            unit: TimecodeUnit::Frame,
            snap: false,
        };
        let limits = i64::MIN..=i64::MAX;
        let mut scrub = Scrub::new(29, seconds);
        assert_eq!(scrub.sample(10., 24, &limits), 53);
        assert_eq!(scrub.sample(-2., 24, &limits), 53);
        assert!(scrub.change_mode(Mode {
            snap: false,
            ..seconds
        }));
        assert_eq!(scrub.sample(0., 24, &limits), 53);
        assert_eq!(scrub.sample(5., 24, &limits), 65);
        assert!(scrub.change_mode(frame));
        assert_eq!(scrub.sample(8., 24, &limits), 67);
        assert_eq!(scrub.sample(-80., 24, &(60..=100)), 60);
        assert_eq!(scrub.sample(4., 24, &(60..=100)), 61);
        let mut large = Scrub::new(i64::MAX - 2, frame);
        assert_eq!(large.sample(4., 30, &limits), i64::MAX - 1);
        assert_eq!(large.sample(4., 30, &limits), i64::MAX);
    }

    #[test]
    fn scrub_cancellation_has_one_terminal_event_and_the_start_frame() {
        let id = ParamId::from_static("time");
        let session = EditSessionId::from_u64(1);
        let mut edit = ExactEdit::new(id);
        assert_eq!(
            edit.begin(29),
            Some(ExactEditEvent::Begin {
                session,
                source: id,
                before: 29
            })
        );
        assert_eq!(
            edit.preview(53),
            Some(ExactEditEvent::Preview { session, value: 53 })
        );
        assert_eq!(edit.before(), Some(29));
        assert_eq!(edit.finish(false), Some(ExactEditEvent::Cancel { session }));
        assert!(edit.finish(true).is_none());
    }

    #[test]
    fn drag_guide_animates_then_stops_without_affecting_the_edit() {
        let cx = &mut TestAppContext::single();
        let (window, field, events, _subscription) = cx.update(|cx| {
            let window = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    cx.new(|cx| {
                        Timecode::new(
                            ParamId::from_static("guide"),
                            "Time",
                            24,
                            |_| 1476,
                            window,
                            cx,
                        )
                    })
                })
                .unwrap();
            let field = window.entity(cx).unwrap();
            let events = cx.new(|_| Vec::new());
            let subscription = events.update(cx, |_, cx| {
                cx.subscribe(&field, |events, _, event, _| events.push(*event))
            });
            (window, field, events, subscription)
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, cx| {
            window.activate_window();
            window.draw(cx).clear(cx);
        });
        let (anchor, text_bounds) = cx.read(|cx| {
            let field = field.read(cx);
            (field.anchor, field.text_layout.as_ref().unwrap().bounds)
        });
        let sample_at = anchor.center() + point(px(8.), px(0.));
        let start_drag = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                field.update(cx, |this, cx| {
                    window.focus(&this.focus, cx);
                    this.pointer = Some(Pointer {
                        capture: DragCapture::simulated_release(
                            HitboxId::placeholder(),
                            None,
                            true,
                            window,
                        ),
                        anchor,
                        last_x: anchor.center().x,
                        base: None,
                        start: 1476,
                        scrub: None,
                    });
                    this.sample(DragSample::pointer(sample_at, Modifiers::none()), cx);
                });
            });
            visual.run_until_parked();
        };
        start_drag(&mut visual);
        assert!(frame(&mut visual, 75) > 0);
        assert!(frame(&mut visual, 75) > 0);
        assert_eq!(frame(&mut visual, 16), 0);
        cx.read(|cx| {
            let field = field.read(cx);
            assert_eq!(field.anchor, anchor);
            assert_eq!(field.text_layout.as_ref().unwrap().bounds, text_bounds);
        });
        visual.simulate_mouse_up(sample_at, MouseButton::Left, Modifiers::none());
        assert_eq!(frame(&mut visual, 16), 0);
        cx.read(|cx| {
            assert!(field.read(cx).pointer.is_none());
            assert!(matches!(
                events.read(cx).as_slice(),
                [
                    ExactEditEvent::Begin { before: 1476, .. },
                    ExactEditEvent::Preview { value: 1478, .. },
                    ExactEditEvent::Commit { .. },
                ]
            ));
        });

        start_drag(&mut visual);
        assert!(frame(&mut visual, 35) > 0);
        visual.simulate_keystrokes("escape");
        frame(&mut visual, 16);
        assert_eq!(frame(&mut visual, 16), 0);
        cx.read(|cx| {
            assert!(field.read(cx).pointer.is_none());
            assert!(matches!(
                events.read(cx).last(),
                Some(ExactEditEvent::Cancel { .. })
            ));
            assert_eq!(field.read(cx).frames(cx), 1476);
        });
    }
}

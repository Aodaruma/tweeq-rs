use std::time::{Duration, Instant};

use gpui::{
    AnimationExt, App, Bounds, Context, DispatchPhase, EventEmitter, FocusHandle, Focusable,
    HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Role, ScrollEvent, SharedString, SpringAnimation, SpringConfig, SpringPlayback,
    Subscription, TextRun, Window, canvas, div, fill, linear_color_stop, linear_gradient, point,
    prelude::*, px, quad, size,
};
use tweeq_core::{EditEvent, ParamId};

use crate::{
    GroupPosition, NumberPalette, StyleProfile,
    button::icon_glyph,
    capture::DragCapture,
    motion::{Curve, Tween, mix_color, mix_fill},
    relative_motion::DragSample,
    style::CONTROL,
    value_edit::ValueEdit,
};

const CHOICE_SPRING: SpringConfig = SpringConfig::new(1100., 66., 1.);

#[derive(Clone)]
pub struct ChoiceOption {
    pub value: String,
    pub label: SharedString,
    pub icon: Option<SharedString>,
}

impl ChoiceOption {
    pub fn new(value: impl Into<String>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            icon: None,
        }
    }

    pub fn with_icon(mut self, glyph: impl Into<SharedString>) -> Self {
        self.icon = Some(glyph.into());
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Radio,
    Drum,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RadioMode {
    Row,
    RowIcons,
    Column,
    ColumnIcons,
}

#[derive(Clone, PartialEq)]
struct RadioLayout {
    mode: RadioMode,
    segments: Vec<Bounds<Pixels>>,
    height: Pixels,
    gap: Pixels,
}

impl RadioLayout {
    fn new(width: Pixels, natural: &[Pixels], icons: &[bool], height: Pixels, gap: Pixels) -> Self {
        let total = |items: &[Pixels]| {
            items.iter().copied().sum::<Pixels>() + gap * items.len().saturating_sub(1) as f32
        };
        let compact: Vec<_> = natural
            .iter()
            .zip(icons)
            .map(|(width, icon)| if *icon { height } else { *width })
            .collect();
        let widest = natural
            .iter()
            .copied()
            .reduce(Pixels::max)
            .unwrap_or(px(0.));
        let has_icons = icons.iter().any(|icon| *icon);
        let mode = if width + gap >= total(natural) {
            RadioMode::Row
        } else if has_icons && width + gap >= total(&compact) {
            RadioMode::RowIcons
        } else if !has_icons || width + gap >= widest {
            RadioMode::Column
        } else {
            RadioMode::ColumnIcons
        };
        let vertical = matches!(mode, RadioMode::Column | RadioMode::ColumnIcons);
        let sizes = if mode == RadioMode::RowIcons {
            compact.as_slice()
        } else {
            natural
        };
        let extra = (width - total(sizes)) / sizes.len().max(1) as f32;
        let mut cursor = px(0.);
        let segments = sizes
            .iter()
            .map(|natural| {
                let bounds = if vertical {
                    Bounds::new(point(px(0.), cursor), size(width, height))
                } else {
                    Bounds::new(
                        point(cursor, px(0.)),
                        size((*natural + extra).max(px(0.)), height),
                    )
                };
                cursor += if vertical {
                    height + gap
                } else {
                    bounds.size.width + gap
                };
                bounds
            })
            .collect();
        Self {
            mode,
            segments,
            height,
            gap,
        }
    }

    fn vertical(&self) -> bool {
        matches!(self.mode, RadioMode::Column | RadioMode::ColumnIcons)
    }

    fn at(&self, offset: Point<Pixels>) -> Option<usize> {
        let vertical = self.vertical();
        self.segments
            .iter()
            .position(|slot| {
                if vertical {
                    offset.y < slot.bottom()
                } else {
                    offset.x < slot.right()
                }
            })
            .or_else(|| self.segments.len().checked_sub(1))
    }
}

fn interpolate_slot(a: Bounds<Pixels>, b: Bounds<Pixels>, t: f32) -> Bounds<Pixels> {
    Bounds::new(
        a.origin + (b.origin - a.origin) * t,
        size(
            a.size.width + (b.size.width - a.size.width) * t,
            a.size.height + (b.size.height - a.size.height) * t,
        ),
    )
}

#[derive(Clone, Copy)]
struct DrumMotion {
    fraction: f32,
}

impl DrumMotion {
    fn step(&mut self, dx: Pixels, len: usize) -> usize {
        self.fraction =
            (self.fraction - f32::from(dx) / 40.).clamp(0., len.saturating_sub(1) as f32);
        self.fraction.round() as usize
    }
}

#[derive(Default)]
struct Prefix {
    text: String,
    timestamp: Option<Instant>,
}

impl Prefix {
    fn push(&mut self, text: &str, now: Instant, options: &[ChoiceOption]) -> Option<usize> {
        if self
            .timestamp
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(800))
        {
            self.text.clear();
        }
        self.timestamp = Some(now);
        self.text.push_str(&text.to_lowercase());
        options
            .iter()
            .position(|option| option.label.to_lowercase().starts_with(&self.text))
    }
}

fn wheel_steps(remainder: &mut f32, amount: f32) -> isize {
    *remainder += amount;
    let steps = (*remainder / 24.).trunc() as isize;
    *remainder %= 24.;
    steps
}

#[derive(Clone)]
enum Layout {
    Radio(RadioLayout),
    Drum(Pixels),
}

struct Press {
    origin: Point<Pixels>,
    last: Point<Pixels>,
    bounds: Bounds<Pixels>,
    layout: Layout,
    motion: DrumMotion,
    started: bool,
    capture: DragCapture,
}

type ReadChoice = dyn Fn(&App) -> String;

/// A segmented radio control or a draggable drum with host-owned string option IDs.
/// Labels and glyphs are display data; the host receives `SetString` with the selected ID.
pub struct Choice {
    kind: Kind,
    label: SharedString,
    options: Vec<ChoiceOption>,
    read: Box<ReadChoice>,
    edit: ValueEdit<String>,
    palette: NumberPalette,
    position: GroupPosition,
    focus: FocusHandle,
    disabled: bool,
    width: Pixels,
    cell_width: Option<Pixels>,
    prefix: Prefix,
    wheel_remainder: f32,
    press: Option<Press>,
    radio_layout: Option<RadioLayout>,
    radio_indicator: Tween<Bounds<Pixels>>,
    radio_hovered: Option<usize>,
    radio_text: Vec<Tween<f32>>,
    drum_hovered: bool,
    drum_fill: Tween<f32>,
    drum_ring: Tween<f32>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<EditEvent> for Choice {}

impl Focusable for Choice {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Choice {
    pub fn radio(
        id: ParamId,
        label: impl Into<SharedString>,
        options: Vec<ChoiceOption>,
        read: impl Fn(&App) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(
            id,
            label.into(),
            Kind::Radio,
            options,
            Box::new(read),
            window,
            cx,
        )
    }

    pub fn drum(
        id: ParamId,
        label: impl Into<SharedString>,
        options: Vec<ChoiceOption>,
        read: impl Fn(&App) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(
            id,
            label.into(),
            Kind::Drum,
            options,
            Box::new(read),
            window,
            cx,
        )
    }

    fn new(
        id: ParamId,
        label: SharedString,
        kind: Kind,
        options: Vec<ChoiceOption>,
        read: Box<ReadChoice>,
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
            label,
            kind,
            options,
            read,
            edit: ValueEdit::new(id),
            palette: NumberPalette::default(),
            position: GroupPosition::Only,
            focus,
            disabled: false,
            width: px(224.),
            cell_width: None,
            prefix: Prefix::default(),
            wheel_remainder: 0.,
            press: None,
            radio_layout: None,
            radio_indicator: Tween::default(),
            radio_hovered: None,
            radio_text: Vec::new(),
            drum_hovered: false,
            drum_fill: Tween::default(),
            drum_ring: Tween::default(),
            _subscriptions: [blur, activation],
        }
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.focus = self.focus.tab_stop(!disabled);
        self
    }

    pub fn with_position(mut self, position: GroupPosition) -> Self {
        self.position = position;
        self
    }

    pub fn with_cell_width(mut self, width: Pixels) -> Self {
        self.cell_width = Some(width.max(px(1.)));
        self
    }

    /// Replaces the available options without altering the host's bound value.
    pub fn set_options(
        &mut self,
        options: Vec<ChoiceOption>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel(window, cx);
        self.options = options;
        self.radio_layout = None;
        self.radio_hovered = None;
        self.radio_text.clear();
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prefix = Prefix::default();
        self.wheel_remainder = 0.;
        self.cancel_press(Some(window), cx);
    }

    fn cancel_press(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if let Some(press) = self.press.take() {
            if let Some(window) = window {
                press.capture.release(window);
            }
            self.edit.finish(false);
            self.emit(cx);
        }
    }

    fn emit(&mut self, cx: &mut Context<Self>) {
        for event in self.edit.drain() {
            cx.emit(event);
        }
        cx.notify();
    }

    fn index(&self, value: &str) -> Option<usize> {
        self.options.iter().position(|option| option.value == value)
    }

    fn shifted(&self, value: &str, offset: isize) -> usize {
        self.index(value)
            .unwrap_or(0)
            .saturating_add_signed(offset)
            .min(self.options.len().saturating_sub(1))
    }

    fn select(&mut self, before: String, index: usize, cx: &mut Context<Self>) {
        if let Some(option) = self.options.get(index) {
            self.edit.apply(before, option.value.clone());
            self.emit(cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.disabled {
            return;
        }
        if key.key == "escape" && self.press.is_some() {
            self.cancel(window, cx);
        } else if key.key == "tab" {
            self.cancel(window, cx);
            if key.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
        } else if self.press.is_some()
            || key.modifiers.control
            || key.modifiers.platform
            || key.modifiers.alt
        {
            return;
        } else {
            let before = (self.read)(cx);
            let index = match key.key.as_str() {
                "left" | "up" => self.shifted(&before, -1),
                "right" | "down" => self.shifted(&before, 1),
                "home" => 0,
                "end" => self.options.len().saturating_sub(1),
                _ if self.kind == Kind::Drum => {
                    let text = key.key_char.as_deref().unwrap_or(&key.key);
                    if text.chars().count() != 1 {
                        return;
                    }
                    let Some(index) = self.prefix.push(text, Instant::now(), &self.options) else {
                        return;
                    };
                    index
                }
                _ => return,
            };
            self.select(before, index, cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || self.press.is_some() || self.options.is_empty() {
            return;
        }
        let delta = event.delta.pixel_delta(CONTROL);
        // GPUI exposes the content displacement; scrolling down/right advances the list.
        let amount = -f32::from(if delta.x != px(0.) { delta.x } else { delta.y });
        let steps = wheel_steps(&mut self.wheel_remainder, amount);
        if steps != 0 {
            window.focus(&self.focus, cx);
            let before = (self.read)(cx);
            let index = self.shifted(&before, steps);
            self.select(before, index, cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn down(
        &mut self,
        position: Point<Pixels>,
        layout: Layout,
        hitbox: &gpui::Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.press.is_some() || self.options.is_empty() {
            return;
        }
        let capture = if matches!(layout, Layout::Drum(_)) {
            DragCapture::begin_relative(
                hitbox.id,
                position,
                window,
                cx,
                Self::cancel,
                (
                    |this, motion: DragSample, cx| this.sample(motion.position, cx),
                    |this, cx| this.cancel_press(None, cx),
                ),
            )
        } else {
            DragCapture::begin(hitbox.id, window, cx, Self::cancel)
        };
        let Some(capture) = capture else {
            return;
        };
        window.focus(&self.focus, cx);
        let before = (self.read)(cx);
        let initial = self.index(&before).unwrap_or(0);
        let started = matches!(layout, Layout::Radio(_));
        if started {
            self.edit.begin(before);
        }
        self.press = Some(Press {
            origin: position,
            last: position,
            bounds: hitbox.bounds,
            layout,
            motion: DrumMotion {
                fraction: initial as f32,
            },
            started,
            capture,
        });
        self.sample(position, cx);
        cx.stop_propagation();
    }

    fn sample(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        let index = match &press.layout {
            Layout::Radio(layout) => layout.at(position - press.bounds.origin),
            Layout::Drum(_) => {
                if !press.started {
                    let movement = position - press.origin;
                    if f32::from(movement.x).hypot(movement.y.into()) < 3. {
                        return;
                    }
                    self.edit.begin((self.read)(cx));
                    press.started = true;
                }
                Some(
                    press
                        .motion
                        .step(position.x - press.last.x, self.options.len()),
                )
            }
        };
        press.last = position;
        if let Some(option) = index.and_then(|index| self.options.get(index)) {
            self.edit.preview(option.value.clone());
            self.emit(cx);
        }
    }

    fn up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = &self.press else { return };
        if event.button != MouseButton::Left {
            return;
        }
        let Some(samples) = press.capture.release_motion(event, window) else {
            self.cancel(window, cx);
            cx.stop_propagation();
            return;
        };
        for motion in samples {
            self.sample(motion.position, cx);
        }
        let press = self.press.take().unwrap();
        press.capture.release(window);
        if press.started {
            self.edit.finish(true);
        } else if let Layout::Drum(cell) = press.layout
            && press.bounds.contains(&event.position)
        {
            let offset = (f32::from(event.position.x - press.bounds.center().x) / f32::from(cell))
                .round() as isize;
            if offset != 0 {
                let before = (self.read)(cx);
                let index = self.shifted(&before, offset);
                self.select(before, index, cx);
            }
        }
        self.emit(cx);
        cx.stop_propagation();
    }

    fn radio_elements(
        &mut self,
        layout: &RadioLayout,
        selected: Option<usize>,
        indicator: Option<Bounds<Pixels>>,
        style: &StyleProfile,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = &style.colors;
        let hover = if StyleProfile::active(window, cx).is_some() {
            colors.button_hover
        } else {
            colors.input_hover
        };
        let show_label = !matches!(layout.mode, RadioMode::RowIcons | RadioMode::ColumnIcons);
        let dragging = self.press.is_some();
        let selected_hover = selected.is_some() && selected == self.radio_hovered;
        let disabled = self.disabled;
        self.radio_text
            .resize_with(self.options.len(), Tween::default);
        let text = &mut self.radio_text;
        div()
            .relative()
            .flex()
            .gap(layout.gap)
            .w_full()
            .min_h(layout.height)
            .when(layout.vertical(), |el| el.flex_col())
            .children(indicator.map(|slot| {
                div()
                    .absolute()
                    .debug_selector(|| "radio-indicator".into())
                    .left(slot.left())
                    .top(slot.top())
                    .w(slot.size.width)
                    .h(slot.size.height)
                    .rounded(style.metrics.radius)
                    .bg(if dragging || selected_hover {
                        colors.primary_hover
                    } else {
                        colors.primary
                    })
            }))
            .children(self.options.iter().zip(&layout.segments).enumerate().map(
                |(index, (option, slot))| {
                    let active = selected == Some(index);
                    let tone =
                        text[index].scalar(u8::from(active) as f32, Curve::Hover, window, cx);
                    style
                        .text(
                            div()
                                .id(("radio-option", index))
                                .debug_selector(move || format!("radio-option-{index}"))
                                .role(Role::RadioButton)
                                .aria_label(option.label.clone())
                                .aria_selected(active)
                                .flex_none()
                                .w(slot.size.width)
                                .h(slot.size.height)
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(5.))
                                .rounded(style.metrics.radius)
                                .when(!active && !disabled, |el| el.hover(move |s| s.bg(hover)))
                                .when(!disabled, |el| {
                                    el.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                        if *hovered {
                                            this.radio_hovered = Some(index);
                                        } else if this.radio_hovered == Some(index) {
                                            this.radio_hovered = None;
                                        }
                                        cx.notify();
                                    }))
                                })
                                .children(option.icon.clone().map(icon_glyph))
                                .children((show_label || option.icon.is_none()).then(|| {
                                    div().min_w_0().truncate().child(option.label.clone())
                                })),
                        )
                        .text_color(mix_color(colors.foreground, colors.on_primary, tone))
                },
            ))
    }

    fn drum_elements(
        &self,
        cell: Pixels,
        selected: Option<usize>,
        style: &StyleProfile,
        background: Option<gpui::Hsla>,
    ) -> impl IntoElement {
        let height = style.metrics.input_height;
        let foreground = style.colors.foreground;
        let muted = style.colors.muted;
        let guide = self.palette.focus;
        let dragging = self.press.as_ref().filter(|press| press.started);
        let index = dragging.map_or(selected.unwrap_or(0) as f32, |press| press.motion.fraction);
        let width = self.width;
        let center = width / 2.;
        let fade = (cell * 0.6).min(center);
        let labels: Vec<_> = self
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect();
        div()
            .relative()
            .w_full()
            .h(height)
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(center - px(0.5))
                    .h_full()
                    .w(px(1.))
                    .bg(guide.opacity(0.24)),
            )
            .child(
                div().absolute().size_full().with_spring(
                    "drum-track",
                    SpringAnimation::new(CHOICE_SPRING)
                        .to(index)
                        .playback(if dragging.is_some() {
                            SpringPlayback::Completed
                        } else {
                            SpringPlayback::Running
                        }),
                    move |track, index| {
                        let span = f32::from(center) / f32::from(cell) + 0.5;
                        let visible = ((index - span).floor() as usize)
                            ..((index + span).ceil() as usize).min(labels.len());
                        track.children(visible.map(|i| {
                            let x = center + cell * (i as f32 - index);
                            let color = if selected == Some(i) {
                                foreground
                            } else {
                                muted
                            };
                            div()
                                .absolute()
                                .left(x - cell / 2.)
                                .top_0()
                                .h(height)
                                .w(cell)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(color)
                                .child(div().min_w_0().truncate().child(labels[i].clone()))
                                .child(
                                    div()
                                        .absolute()
                                        .left(cell / 2. - px(0.5))
                                        .bottom(px(2.))
                                        .w(px(1.))
                                        .h(px(3.))
                                        .bg(color.opacity(0.48)),
                                )
                        }))
                    },
                ),
            )
            // A solid edge overlay would cover a host gradient rather than fade it.
            .children(background.map(|background| {
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let left = Bounds::new(bounds.origin, size(fade, bounds.size.height));
                        let right = Bounds::new(
                            point(bounds.right() - fade, bounds.top()),
                            size(fade, bounds.size.height),
                        );
                        let gradient = |start, end| {
                            linear_gradient(
                                90.,
                                linear_color_stop(start, 0.),
                                linear_color_stop(end, 1.),
                            )
                        };
                        window.paint_quad(fill(left, gradient(background, background.opacity(0.))));
                        window
                            .paint_quad(fill(right, gradient(background.opacity(0.), background)));
                    },
                )
                .absolute()
                .size_full()
            }))
    }
}

impl Render for Choice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let profile = StyleProfile::resolve(window, cx, palette);
        let themed = StyleProfile::active(window, cx).is_some();
        let disabled = self.disabled;
        let position = self.position;
        let value = (self.read)(cx);
        let selected = self.index(&value);
        let mut font = window.text_style().font();
        if let Some(family) = &profile.font {
            font.family = family.clone();
        }
        let natural: Vec<_> = self
            .options
            .iter()
            .map(|option| {
                let label = option.label.clone();
                let run = TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color: profile.colors.foreground,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(label, profile.text_size, &[run], None)
                    .width
            })
            .collect();
        let view = cx.weak_entity();
        let width = self.width;
        let (layout, children, background, fill_overlay, height) = if self.kind == Kind::Radio {
            let icons: Vec<_> = self
                .options
                .iter()
                .map(|option| option.icon.is_some())
                .collect();
            let natural: Vec<_> = natural
                .iter()
                .zip(&icons)
                .map(|(width, icon)| {
                    (*width
                        + profile.metrics.button_padding * 2.
                        + if *icon { px(23.) } else { px(0.) })
                    .max(profile.metrics.button_height)
                })
                .collect();
            let gap = if themed {
                profile.metrics.grouped_gap
            } else {
                px(1.)
            };
            let layout =
                RadioLayout::new(width, &natural, &icons, profile.metrics.button_height, gap);
            if self.radio_layout.as_ref() != Some(&layout) || selected.is_none() {
                self.radio_indicator = Tween::default();
                self.radio_layout = Some(layout.clone());
            }
            let indicator = selected.map(|index| {
                self.radio_indicator.sample(
                    layout.segments[index],
                    Curve::Ease,
                    interpolate_slot,
                    window,
                    cx,
                )
            });
            let body = self
                .radio_elements(&layout, selected, indicator, &profile, window, cx)
                .into_any_element();
            let height = layout.segments.last().map_or(layout.height, Bounds::bottom);
            (
                Layout::Radio(layout),
                body,
                profile.colors.segmented,
                None,
                height,
            )
        } else {
            let padding = if themed {
                profile.metrics.input_padding * 2.
            } else {
                px(14.4)
            };
            let natural = natural.into_iter().reduce(Pixels::max).unwrap_or(px(0.)) + padding;
            let cells = ((f32::from(width) / f32::from(natural)).floor() as usize / 2 * 2).max(2);
            let cell = self.cell_width.unwrap_or(
                (width / cells as f32).clamp(natural, natural + profile.metrics.input_height),
            );
            let hover = self.drum_fill.scalar(
                u8::from(!disabled && self.drum_hovered) as f32,
                Curve::Hover,
                window,
                cx,
            );
            let (fill, layer) = mix_fill(profile.colors.input, profile.colors.input_hover, hover);
            let edge = if layer.is_some() {
                None
            } else {
                fill.as_solid()
            };
            (
                Layout::Drum(cell),
                self.drum_elements(cell, selected, &profile, edge)
                    .into_any_element(),
                fill,
                layer,
                profile.metrics.input_height,
            )
        };
        let focused = !disabled && self.focus.is_focused(window);
        let focus_amount = u8::from(focused) as f32;
        let focus_amount = if !themed && self.kind == Kind::Drum {
            self.drum_ring
                .scalar(focus_amount, Curve::Hover, window, cx)
        } else {
            focus_amount
        };
        let role = if self.kind == Kind::Radio {
            Role::RadioGroup
        } else {
            Role::Slider
        };
        let radius = profile.metrics.radius;
        let ring = profile.colors.ring;
        let border = profile.colors.input_border;
        let outer_ring = profile.focus_ring;
        self.position.style_at(
            profile
                .text(
                    div()
                        .id("choice")
                        .relative()
                        .min_w_0()
                        .w_full()
                        .h(height)
                        .role(role)
                        .aria_label(self.label.clone())
                        .aria_value(
                            selected
                                .map_or(value.into(), |index| self.options[index].label.clone()),
                        )
                        .when(!disabled, |el| el.track_focus(&self.focus))
                        .on_key_down(cx.listener(Self::key))
                        .bg(background),
                )
                .when(disabled, |el| el.opacity(0.5))
                .when(!disabled && self.kind == Kind::Radio, |el| {
                    el.cursor_pointer()
                })
                .when(!disabled && self.kind == Kind::Drum, |el| {
                    el.cursor(gpui::CursorStyle::ResizeLeftRight)
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            this.drum_hovered = *hovered;
                            cx.notify();
                        }))
                        .on_scroll(cx.listener(Self::wheel))
                })
                .children(
                    fill_overlay
                        .map(|fill| position.style_at(div().absolute().inset_0().bg(fill), radius)),
                )
                .child(children)
                .child(
                    canvas(
                        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                        move |bounds, hitbox, window, cx| {
                            if focus_amount > 0. || border.a > 0. {
                                let showing_focus = focus_amount > 0.;
                                let stroke = if showing_focus {
                                    ring.opacity(focus_amount)
                                } else {
                                    border
                                };
                                window.paint_quad(quad(
                                    bounds.inset(if showing_focus && outer_ring {
                                        px(-1.)
                                    } else {
                                        px(0.)
                                    }),
                                    position.corners_at(radius),
                                    stroke.opacity(0.),
                                    px(1.),
                                    stroke,
                                    gpui::BorderStyle::Solid,
                                ));
                            }
                            if bounds.size.width != width {
                                let view = view.clone();
                                window.defer(cx, move |_, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        if this.width != bounds.size.width && this.press.is_none() {
                                            this.width = bounds.size.width;
                                            cx.notify();
                                        }
                                    });
                                });
                            }
                            if disabled {
                                return;
                            }
                            let down = view.clone();
                            window.on_mouse_event(
                                move |event: &MouseDownEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Bubble
                                        && event.button == MouseButton::Left
                                        && hitbox.id.is_hovered(window)
                                    {
                                        let _ = down.update(cx, |this, cx| {
                                            this.down(
                                                event.position,
                                                layout.clone(),
                                                &hitbox,
                                                window,
                                                cx,
                                            )
                                        });
                                    }
                                },
                            );
                            let motion = view.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ = motion.update(cx, |this, cx| {
                                            let Some(press) = &this.press else { return };
                                            if press.capture.accepts_move(event, window) {
                                                for motion in press.capture.motion(
                                                    event.position,
                                                    event.modifiers,
                                                    false,
                                                ) {
                                                    this.sample(motion.position, cx);
                                                }
                                            } else {
                                                this.cancel(window, cx);
                                            }
                                            cx.stop_propagation();
                                        });
                                    }
                                },
                            );
                            window.on_mouse_event(
                                move |event: &MouseUpEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ =
                                            view.update(cx, |this, cx| this.up(event, window, cx));
                                    }
                                },
                            );
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
            radius,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{
        Entity, HitboxId, Modifiers, ScrollDelta, ScrollSource, TestAppContext, TouchPhase,
        VisualTestContext, WindowOptions, rgb,
    };
    use std::{cell::Cell, rc::Rc};
    use tweeq_core::EditOperation;

    #[test]
    fn radio_hits_variable_width_segments_and_clamps_drags_past_their_edges() {
        let sizes = [px(40.), px(68.), px(42.)];
        let wide = RadioLayout::new(px(200.), &sizes, &[false; 3], CONTROL, px(1.));
        assert_eq!(wide.mode, RadioMode::Row);
        assert_eq!(wide.at(point(px(90.), px(10.))), Some(1));
        assert_eq!(wide.at(point(px(240.), px(10.))), Some(2));
        assert!(wide.segments[1].size.width > wide.segments[0].size.width);
        let midpoint = interpolate_slot(wide.segments[0], wide.segments[1], 0.5);
        assert!(midpoint.size.width > wide.segments[0].size.width);
        assert!(midpoint.left() < wide.segments[1].left());
        assert_eq!(
            RadioLayout::new(px(74.), &sizes, &[true; 3], CONTROL, px(1.)).mode,
            RadioMode::RowIcons
        );
        let narrow = RadioLayout::new(px(62.), &sizes, &[false; 3], CONTROL, px(1.));
        assert_eq!(narrow.mode, RadioMode::Column);
        assert_eq!(narrow.at(point(px(20.), px(42.))), Some(1));
        let kit = RadioLayout::new(px(62.), &sizes, &[false; 3], px(32.), px(2.));
        let midpoint = interpolate_slot(kit.segments[0], kit.segments[2], 0.5);
        assert_eq!(kit.segments[1], midpoint);
        assert_eq!(kit.at(midpoint.center()), Some(1));
    }

    #[test]
    fn radio_slides_and_resizes_while_pressed_retargets_and_restores_on_escape() {
        let options = ["A", "Medium", "The longest"];
        for kit in [false, true] {
            let cx = &TestAppContext::single();
            let selected = Rc::new(Cell::new(0));
            let (handle, control, events, _sub) = cx.update(|cx| {
                let handle = cx
                    .open_window(WindowOptions::default(), |window, cx| {
                        if kit {
                            let mut style = StyleProfile::tweeq(NumberPalette::default());
                            style.metrics.button_height = px(32.);
                            StyleProfile::apply(window, cx, Some(style));
                        }
                        cx.new(|cx| {
                            let selected = selected.clone();
                            Choice::radio(
                                ParamId::from_static("radio-motion"),
                                "Three choices",
                                options
                                    .map(|option| ChoiceOption::new(option, option))
                                    .to_vec(),
                                move |_| options[selected.get()].into(),
                                window,
                                cx,
                            )
                        })
                    })
                    .unwrap();
                let control = handle.entity(cx).unwrap();
                let events = cx.new(|_| Vec::new());
                let subscription = events.update(cx, |_, cx| {
                    let selected = selected.clone();
                    let mut before = 0;
                    cx.subscribe(&control, move |events, _, event, _| {
                        match event {
                            EditEvent::Begin { .. } => before = selected.get(),
                            EditEvent::Update {
                                operation: EditOperation::SetString(value),
                                ..
                            } => {
                                selected.set(
                                    options.iter().position(|option| *option == value).unwrap(),
                                );
                            }
                            EditEvent::Cancel { .. } => selected.set(before),
                            _ => {}
                        }
                        events.push(event.clone());
                    })
                });
                (handle, control, events, subscription)
            });
            let mut visual = VisualTestContext::from_window(handle.into(), cx);
            visual.simulate_resize(size(px(240.), px(200.)));
            visual.run_until_parked();
            let bounds = |visual: &mut VisualTestContext, name| visual.debug_bounds(name).unwrap();
            let indicator = |visual: &mut VisualTestContext| bounds(visual, "radio-indicator");
            let first = bounds(&mut visual, "radio-option-0");
            let second = bounds(&mut visual, "radio-option-1");
            let last = bounds(&mut visual, "radio-option-2");
            let start_press = |visual: &mut VisualTestContext,
                               control: &Entity<Choice>,
                               at: Point<Pixels>| {
                visual.update(|window, cx| {
                    control.update(cx, |control, cx| {
                        window.activate_window();
                        window.focus(&control.focus, cx);
                        control.edit.begin((control.read)(cx));
                        let layout = control.radio_layout.clone().unwrap();
                        let full = Bounds::new(first.origin, size(control.width, layout.height));
                        control.press = Some(Press {
                            origin: at,
                            last: at,
                            bounds: full,
                            layout: Layout::Radio(layout),
                            motion: DrumMotion { fraction: 0. },
                            started: true,
                            capture: DragCapture::simulated_release(
                                HitboxId::placeholder(),
                                None,
                                true,
                                window,
                            ),
                        });
                        control.sample(at, cx);
                    })
                });
                visual.run_until_parked();
            };

            assert_eq!(indicator(&mut visual), first);
            start_press(&mut visual, &control, last.center());
            assert_eq!(selected.get(), 2);
            frame(&mut visual, 36);
            let sliding = indicator(&mut visual);
            assert!(first.left() < sliding.left() && sliding.left() < last.left());
            assert!(first.size.width < sliding.size.width && sliding.size.width < last.size.width);
            visual.update(|_, cx| {
                control.update(cx, |control, cx| control.sample(second.center(), cx))
            });
            visual.run_until_parked();
            assert_eq!(selected.get(), 1);
            let retarget = indicator(&mut visual);
            assert!((retarget.left() - sliding.left()).abs() <= px(1.));
            assert!((retarget.size.width - sliding.size.width).abs() <= px(1.));
            frame(&mut visual, 151);
            assert_eq!(indicator(&mut visual), second);
            visual.simulate_mouse_up(second.center(), MouseButton::Left, Modifiers::none());
            assert_eq!(selected.get(), 1);

            start_press(&mut visual, &control, last.center());
            frame(&mut visual, 40);
            let before_cancel = indicator(&mut visual);
            visual.simulate_keystrokes("escape");
            assert_eq!(selected.get(), 1);
            assert!((indicator(&mut visual).left() - before_cancel.left()).abs() <= px(1.));
            frame(&mut visual, 151);
            assert_eq!(indicator(&mut visual), second);
            visual.simulate_resize(size(px(52.), px(200.)));
            visual.run_until_parked();
            let stacked = bounds(&mut visual, "radio-option-1");
            assert!(stacked.top() > second.top());
            assert_eq!(indicator(&mut visual), stacked);
            assert_eq!(frame(&mut visual, 16), 0);
            assert!(matches!(
                cx.read(|cx| events.read(cx).clone()).as_slice(),
                [
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Update { .. },
                    EditEvent::Commit { .. },
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Cancel { .. }
                ]
            ));
        }
    }

    #[test]
    fn drum_moves_40_pixels_per_step_and_does_not_accrue_edge_overshoot() {
        let mut motion = DrumMotion { fraction: 1. };
        assert_eq!(motion.step(px(40.), 3), 0);
        assert_eq!(motion.step(px(120.), 3), 0);
        assert_eq!(motion.step(px(-10.), 3), 0);
        assert_eq!(motion.fraction, 0.25);
        assert_eq!(motion.step(px(-10.), 3), 1);
    }

    #[test]
    fn drum_repaints_but_keeps_the_partial_wheel_step_across_profiles() {
        let cx = &mut TestAppContext::single();
        let (handle, events, _subscription) = cx.update(|cx| {
            let handle = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    cx.new(|cx| {
                        Choice::drum(
                            ParamId::from_static("styled-drum"),
                            "Drum",
                            ["A", "B", "C"]
                                .map(|label| ChoiceOption::new(label, label))
                                .to_vec(),
                            |_| "A".into(),
                            window,
                            cx,
                        )
                    })
                })
                .unwrap();
            let view = handle.entity(cx).unwrap();
            let events = cx.new(|_| Vec::new());
            let subscription = events.update(cx, |_, cx| {
                cx.subscribe(&view, |events, _, event, _| events.push(event.clone()))
            });
            (handle, events, subscription)
        });
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        window.run_until_parked();
        let wheel = |window: &mut VisualTestContext, y, delta: f32| {
            let position = point(px(60.), px(y));
            window.simulate_mouse_move(position, None, Modifiers::none());
            window.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(-delta), px(0.))),
                modifiers: Modifiers::none(),
                touch_phase: TouchPhase::Moved,
                source: ScrollSource::Pointer,
            });
        };
        wheel(&mut window, 12., 20.);
        let mut style = StyleProfile::tweeq(NumberPalette::default());
        let gradient = linear_gradient(
            90.,
            linear_color_stop(rgb(0x412259), 0.),
            linear_color_stop(rgb(0x295262), 1.),
        );
        style.colors.input = gradient;
        style.metrics.input_height = px(32.);
        window.update(|window, cx| StyleProfile::apply(window, cx, Some(style)));
        window.run_until_parked();
        window.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(events.read(cx).is_empty());
            assert!(window.painted_quads().iter().any(|quad| {
                quad.background == gradient
                    && quad.bounds.size.height == px(32.).scale(window.scale_factor())
            }));
        });
        wheel(&mut window, 28., 4.);
        cx.read(|cx| {
            assert!(matches!(
                events.read(cx).as_slice(),
                [
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Commit { .. }
                ]
            ));
        });
    }

    #[test]
    fn drum_animates_hover_and_tweeq_focus_without_delaying_the_kit_ring() {
        for kit in [false, true] {
            let cx = &TestAppContext::single();
            let palette = NumberPalette::default();
            let mut profile = StyleProfile::tweeq(palette);
            if kit {
                profile.metrics.input_height = px(32.);
                profile.colors.ring = rgb(0x179379).into();
            }
            let handle = cx.update(|cx| {
                cx.open_window(WindowOptions::default(), |window, cx| {
                    if kit {
                        StyleProfile::apply(window, cx, Some(profile.clone()));
                    }
                    cx.new(|cx| {
                        Choice::drum(
                            ParamId::from_static("drum-motion"),
                            "Drum",
                            ["A", "B"]
                                .map(|name| ChoiceOption::new(name, name))
                                .to_vec(),
                            |_| "A".into(),
                            window,
                            cx,
                        )
                    })
                })
                .unwrap()
            });
            let mut visual = VisualTestContext::from_window(handle.into(), cx);
            let control = cx.read(|cx| handle.entity(cx).unwrap());
            visual.simulate_mouse_move(point(px(50.), px(80.)), None, Modifiers::none());
            let fill = |visual: &mut VisualTestContext| {
                visual.update(|window, _| {
                    window
                        .painted_quads()
                        .into_iter()
                        .find(|quad| {
                            quad.bounds.size.width.as_f32() > 100.
                                && quad.bounds.size.height
                                    == profile.metrics.input_height.scale(window.scale_factor())
                        })
                        .unwrap()
                        .background
                })
            };
            let ring = |visual: &mut VisualTestContext| {
                visual.update(|window, _| {
                    window
                        .painted_quads()
                        .into_iter()
                        .filter(|quad| quad.bounds.size.width.as_f32() > 100.)
                        .map(|quad| quad.border_color.a)
                        .fold(0., f32::max)
                })
            };
            assert_eq!(fill(&mut visual), profile.colors.input);
            visual.simulate_mouse_move(point(px(50.), px(12.)), None, Modifiers::none());
            visual.update(|window, cx| window.draw(cx).clear(cx));
            visual.run_until_parked();
            assert!(cx.read(|cx| control.read(cx).drum_hovered));
            visual.update(|window, cx| window.draw(cx).clear(cx));
            frame(&mut visual, 60);
            let midway = fill(&mut visual);
            assert_ne!(midway, profile.colors.input);
            assert_ne!(midway, profile.colors.input_hover);
            frame(&mut visual, 91);
            assert_eq!(fill(&mut visual), profile.colors.input_hover);
            visual.update(|window, cx| {
                window.focus(&control.read(cx).focus.clone(), cx);
            });
            visual.run_until_parked();
            if kit {
                assert_eq!(ring(&mut visual), 1.);
            } else {
                frame(&mut visual, 60);
                assert!(0. < ring(&mut visual) && ring(&mut visual) < 1.);
                frame(&mut visual, 91);
                assert_eq!(ring(&mut visual), 1.);
            }
        }
    }

    #[test]
    fn wheel_accumulates_24_pixels_and_prefix_resets_at_800_ms() {
        let mut remainder = 0.;
        assert_eq!(wheel_steps(&mut remainder, 20.), 0);
        assert_eq!(wheel_steps(&mut remainder, 28.), 2);
        assert_eq!(remainder, 0.);
        let options = [
            ChoiceOption::new("apple", "Apple"),
            ChoiceOption::new("banana", "Banana"),
            ChoiceOption::new("cherry", "Cherry"),
        ];
        let now = Instant::now();
        let mut prefix = Prefix::default();
        assert_eq!(prefix.push("C", now, &options), Some(2));
        assert_eq!(
            prefix.push("h", now + Duration::from_millis(100), &options),
            Some(2)
        );
        assert_eq!(
            prefix.push("a", now + Duration::from_millis(900), &options),
            Some(0)
        );
    }
}

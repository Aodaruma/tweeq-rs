use std::{fmt, ops::RangeInclusive, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, EventEmitter, FocusHandle, Focusable,
    HitboxBehavior, HitboxId, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, SharedString, Subscription, TextAlign, Window, canvas, div, fill, point,
    prelude::*, px, size,
};
use tweeq_core::{ViewTransform, nice_tick_step, ruler_transform};

use crate::{
    NumberPalette, StyleProfile,
    capture::{DragCapture, on_gesture_window_closed},
    style::CONTROL,
    text::shape_line,
    viewport_content::prepaint_content,
};

/// The ruler requires increasing finite endpoints with a representable span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulerRangeError {
    Empty,
    Reversed,
    NonFinite,
}

impl fmt::Display for RulerRangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "ruler endpoints are equal",
            Self::Reversed => "ruler endpoints are reversed",
            Self::NonFinite => "ruler endpoints and span must be finite",
        })
    }
}

impl std::error::Error for RulerRangeError {}

/// A host tick. A missing label displays the value, an empty string just draws the mark.
#[derive(Clone, Debug, PartialEq)]
pub struct RulerTick {
    pub value: f64,
    pub label: Option<SharedString>,
    pub opacity: f32,
}

impl RulerTick {
    pub fn new(value: f64) -> Self {
        Self {
            value,
            label: None,
            opacity: 1.,
        }
    }
}

/// One pointer gesture. Values are continuous and clamped to the host range.
/// The host decides whether and how to round or record an edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RulerDrag {
    Begin(f64),
    Update(f64),
    End(f64),
    Cancel,
}

/// Measured coordinates for host overlays. All x positions are local to the ruler.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RulerLayout {
    start: f64,
    end: f64,
    width: Pixels,
}

impl RulerLayout {
    pub fn width(self) -> Pixels {
        self.width
    }

    pub fn range(self) -> RangeInclusive<f64> {
        self.start..=self.end
    }

    /// `None` for a zero/invalid width or a value outside the ruler.
    pub fn position(self, value: f64) -> Option<Pixels> {
        let transform = self.transform()?;
        self.range().contains(&value).then(|| {
            if value == self.end {
                self.width
            } else {
                px(transform.world_to_screen([value, 0.])[0] as f32)
            }
        })
    }

    /// Clamp positions outside the viewport to its endpoints.
    pub fn value_at(self, x: Pixels) -> Option<f64> {
        let transform = self.transform()?;
        f32::from(x).is_finite().then(|| {
            if x >= self.width {
                self.end
            } else {
                transform.screen_to_world([f64::from(f32::from(x.max(px(0.)))), 0.])[0]
                    .clamp(self.start, self.end)
            }
        })
    }

    fn transform(self) -> Option<ViewTransform> {
        ruler_transform(self.start..self.end, f64::from(f32::from(self.width)))
    }

    fn default_ticks(self) -> impl Iterator<Item = RulerTick> {
        const MIN_SPACING: f64 = 10.;
        let width = f64::from(f32::from(self.width));
        let precision = self.start.abs().max(self.end.abs()) * f64::EPSILON;
        let step = self.transform().map_or(f64::INFINITY, |transform| {
            nice_tick_step(
                transform.scale.recip().max(precision / MIN_SPACING),
                MIN_SPACING,
            )
            .max(1.)
        });
        let first = (self.start / step).ceil();
        let count = if step.is_finite() {
            (width / MIN_SPACING).ceil().min(4096.) as usize + 1
        } else {
            0
        };
        (0..count)
            .map(move |index| (first + index as f64) * step)
            .take_while(move |value| *value <= self.end)
            .filter(move |value| self.range().contains(value))
            .map(RulerTick::new)
    }
}

type Content = dyn Fn(RulerLayout, &mut Window, &mut App) -> AnyElement;

struct ActiveDrag {
    capture: DragCapture,
    last: f64,
}

/// A horizontal scale with a measured slot for host content and overlays.
pub struct Ruler {
    range: RangeInclusive<f64>,
    ticks: Option<Rc<[RulerTick]>>,
    content: Option<Rc<Content>>,
    palette: NumberPalette,
    height: Pixels,
    focus: FocusHandle,
    drag: Option<ActiveDrag>,
    _closed: Subscription,
}

impl EventEmitter<RulerDrag> for Ruler {}

impl Focusable for Ruler {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Ruler {
    pub fn new(
        range: RangeInclusive<f64>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<Self, RulerRangeError> {
        validate_range(&range)?;
        Ok(Self {
            range,
            ticks: None,
            content: None,
            palette: NumberPalette::default(),
            height: CONTROL,
            focus: cx.focus_handle(),
            drag: None,
            _closed: on_gesture_window_closed(window, cx, Self::window_closed),
        })
    }

    pub fn with_height(mut self, height: Pixels) -> Self {
        if f32::from(height).is_finite() && height >= px(0.) {
            self.height = height;
        }
        self
    }

    pub fn with_ticks(mut self, ticks: impl IntoIterator<Item = RulerTick>) -> Self {
        self.ticks = Some(ticks.into_iter().collect());
        self
    }

    /// Place any GPUI content above the ticks. A child that owns pointer down
    /// can prevent its default or occlude the ruler to keep the ruler from dragging.
    pub fn with_content<E: IntoElement>(
        mut self,
        content: impl Fn(RulerLayout, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |layout, window, cx| {
            content(layout, window, cx).into_any_element()
        }));
        self
    }

    pub fn layout_for_width(&self, width: Pixels) -> RulerLayout {
        RulerLayout {
            start: *self.range.start(),
            end: *self.range.end(),
            width,
        }
    }

    /// An invalid update leaves the current range and gesture intact.
    pub fn set_range(
        &mut self,
        range: RangeInclusive<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), RulerRangeError> {
        validate_range(&range)?;
        if range != self.range {
            self.cancel(window, cx);
            self.range = range;
            cx.notify();
        }
        Ok(())
    }

    /// `None` restores adaptive integer ticks; an empty list draws no ticks.
    pub fn set_ticks(&mut self, ticks: Option<Vec<RulerTick>>, cx: &mut Context<Self>) {
        self.ticks = ticks.map(Vec::into);
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            drag.capture.release(window);
            cx.emit(RulerDrag::Cancel);
        }
    }

    fn window_closed(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.emit(RulerDrag::Cancel);
        }
    }

    fn begin(&mut self, hitbox: HitboxId, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_none()
            && let Some(capture) = DragCapture::begin(hitbox, window, cx, Self::cancel)
        {
            self.drag = Some(ActiveDrag {
                capture,
                last: value,
            });
            window.focus(&self.focus, cx);
            window.prevent_default();
            cx.emit(RulerDrag::Begin(value));
            cx.stop_propagation();
        }
    }

    fn moved(
        &mut self,
        event: &MouseMoveEvent,
        value: Option<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &mut self.drag else { return };
        if let Some(value) = value.filter(|_| drag.capture.accepts_move(event, window)) {
            if value != drag.last {
                drag.last = value;
                cx.emit(RulerDrag::Update(value));
            }
        } else {
            self.cancel(window, cx);
        }
        cx.stop_propagation();
    }

    fn released(
        &mut self,
        event: &MouseUpEvent,
        value: Option<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag.take() else { return };
        let end = value.filter(|_| drag.capture.accepts_up(event, window));
        drag.capture.release(window);
        cx.emit(end.map_or(RulerDrag::Cancel, RulerDrag::End));
        cx.stop_propagation();
    }
}

impl Render for Ruler {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = self.layout_for_width(px(0.));
        let content = self.content.clone();
        let ticks = self.ticks.clone();
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let muted = style.colors.muted;
        let font_size = StyleProfile::active(window, cx)
            .map_or(px(9.), |style| (style.text_size - px(2.)).max(px(1.)));
        let line_height = font_size + px(4.);
        let view = cx.weak_entity();
        style
            .text(
                div()
                    .id("ruler")
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if this.drag.is_some() && event.keystroke.key == "escape" {
                            this.cancel(window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .w_full()
                    .h(self.height)
                    .bg(style.colors.input),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                        let layout = RulerLayout {
                            width: bounds.size.width,
                            ..layout
                        };
                        let child = content.map(|render| {
                            let content = render(layout, window, cx);
                            prepaint_content(content, bounds, window, cx)
                        });
                        (hitbox, layout, child)
                    },
                    move |bounds, (hitbox, layout, child), window, cx| {
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                            window.with_text_style(
                                Some(gpui::TextStyleRefinement {
                                    font_size: Some(font_size.into()),
                                    ..Default::default()
                                }),
                                |window| {
                                    if let Some(ticks) = &ticks {
                                        for tick in ticks.iter() {
                                            paint_tick(
                                                tick,
                                                layout,
                                                (muted, line_height),
                                                bounds,
                                                window,
                                                cx,
                                            );
                                        }
                                    } else {
                                        for tick in layout.default_ticks() {
                                            paint_tick(
                                                &tick,
                                                layout,
                                                (muted, line_height),
                                                bounds,
                                                window,
                                                cx,
                                            );
                                        }
                                    }
                                },
                            );
                        });
                        let value_at = move |x| layout.value_at(x - bounds.left());
                        let down = view.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && hitbox.id.is_hovered(window)
                                && !window.default_prevented()
                                && let Some(value) = value_at(event.position.x)
                            {
                                let _ = down.update(cx, |this, cx| {
                                    this.begin(hitbox.id, value, window, cx)
                                });
                            }
                        });
                        let motion = view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = motion.update(cx, |this, cx| {
                                    this.moved(event, value_at(event.position.x), window, cx)
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture && event.button == MouseButton::Left
                            {
                                let _ = view.update(cx, |this, cx| {
                                    this.released(event, value_at(event.position.x), window, cx)
                                });
                            }
                        });
                        if let Some(mut child) = child {
                            child.paint(window, cx);
                        }
                    },
                )
                .size_full(),
            )
    }
}

fn validate_range(range: &RangeInclusive<f64>) -> Result<(), RulerRangeError> {
    let (start, end) = (*range.start(), *range.end());
    if !start.is_finite() || !end.is_finite() || !(end - start).is_finite() {
        Err(RulerRangeError::NonFinite)
    } else if start > end {
        Err(RulerRangeError::Reversed)
    } else if range.is_empty() || start == end {
        Err(RulerRangeError::Empty)
    } else {
        Ok(())
    }
}

fn paint_tick(
    tick: &RulerTick,
    layout: RulerLayout,
    (muted, line_height): (gpui::Hsla, Pixels),
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(x) = layout.position(tick.value) else {
        return;
    };
    if !tick.opacity.is_finite() || tick.opacity <= 0. {
        return;
    }
    let color = muted.opacity(tick.opacity.min(1.));
    let x = (bounds.left() + x).min(bounds.right() - px(1.));
    let origin = point(x.max(bounds.left()), bounds.top());
    window.paint_quad(fill(
        Bounds::new(origin, size(px(1.), bounds.size.height)),
        color,
    ));
    let text = tick
        .label
        .clone()
        .unwrap_or_else(|| tick.value.to_string().into());
    if !text.is_empty() {
        let line = shape_line(
            text,
            None,
            NumberPalette {
                foreground: color,
                ..NumberPalette::default()
            },
            window,
        );
        let _ = line.paint(
            origin + point(px(4.), px(1.)),
            line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_keeps_endpoints_and_rejects_invalid_ranges_or_widths() {
        let layout = RulerLayout {
            start: 10.,
            end: 30.,
            width: px(200.),
        };
        assert_eq!(layout.value_at(px(100.)), Some(20.));
        assert_eq!(layout.value_at(px(-5.)), Some(10.));
        assert_eq!(layout.position(30.), Some(px(200.)));
        assert_eq!(layout.position(31.), None);
        let hidden = RulerLayout {
            width: px(0.),
            ..layout
        };
        assert_eq!(hidden.value_at(px(0.)), None);
        assert_eq!(hidden.default_ticks().count(), 0);
        assert_eq!(validate_range(&(10. ..=10.)), Err(RulerRangeError::Empty));
        assert_eq!(
            validate_range(&RangeInclusive::new(30., 10.)),
            Err(RulerRangeError::Reversed)
        );
        assert_eq!(
            validate_range(&(0. ..=f64::INFINITY)),
            Err(RulerRangeError::NonFinite)
        );
        assert_eq!(
            layout
                .default_ticks()
                .map(|tick| tick.value)
                .collect::<Vec<_>>(),
            (10..=30).map(f64::from).collect::<Vec<_>>()
        );
        let dense = RulerLayout {
            width: px(40.),
            ..layout
        };
        assert_eq!(
            dense
                .default_ticks()
                .map(|tick| tick.value)
                .collect::<Vec<_>>(),
            [10., 15., 20., 25., 30.]
        );
    }
}

use std::{fmt, ops::Range, rc::Rc, time::Duration};

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Div, EventEmitter, HitboxBehavior, Pixels,
    ScrollEvent, Size, Task, Window, canvas, div, point, prelude::*, px, quad, size,
};
use tweeq_core::TimelineView;

use crate::{
    NumberPalette, StyleProfile, capture::on_gesture_window_closed, style::CONTROL,
    viewport_content::prepaint_content,
};

const ZOOM_PAUSE: Duration = Duration::from_millis(300);
const SCROLL_MARK: Pixels = px(6.);
const SCROLL_MARGIN: Pixels = px(2.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineBoundsError;

impl fmt::Display for TimelineBoundsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("timeline bounds must be finite and ordered")
    }
}

impl std::error::Error for TimelineBoundsError {}

/// Wheel-zoom lifecycle. A zoom gesture begins with the first change and has
/// at most one terminal event. Panning and host commands don't begin one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimelineEvent {
    ZoomChanged { pixels_per_frame: f64 },
    ZoomFinished { pixels_per_frame: f64 },
    ZoomCancelled,
}

/// A snapshot of the measured viewport passed to a timeline slot.
#[derive(Clone, Debug)]
pub struct TimelineLayout {
    view: TimelineView,
    size: Size<Pixels>,
}

impl TimelineLayout {
    pub fn view(&self) -> &TimelineView {
        &self.view
    }

    pub fn size(&self) -> Size<Pixels> {
        self.size
    }

    /// Place an element at a fractional frame. Style the returned div to set
    /// its vertical position. Offscreen content is clipped by the slot.
    pub fn place_at(&self, frame: f64, child: impl IntoElement) -> Option<Div> {
        let x = pixels(self.view.frame_to_x(frame))?;
        Some(div().absolute().left(x).top(px(0.)).child(child))
    }

    /// The returned div keeps the exact half-open interval width, even when
    /// part of it falls outside the viewport. Empty/reversed intervals have no slot.
    pub fn place_interval(&self, frames: Range<f64>, child: impl IntoElement) -> Option<Div> {
        let start = frames.start;
        let width = pixels(self.view.interval_width(frames)?)?;
        (width > px(0.)).then_some(self.place_at(start, child)?.w(width))
    }
}

type Content = dyn Fn(&TimelineLayout, &mut Window, &mut App) -> AnyElement;

/// Horizontal viewport for host-owned tracks, click targets and playheads.
/// Frame math is supplied by `TimelineView`; the host owns all editing state.
pub struct Timeline {
    content_range: Range<f64>,
    width: Pixels,
    view: TimelineView,
    height: Pixels,
    palette: NumberPalette,
    content: Option<Rc<Content>>,
    settle: Option<Task<()>>,
    _closed: gpui::Subscription,
}

impl EventEmitter<TimelineEvent> for Timeline {}

impl Timeline {
    pub fn new(
        content: Range<f64>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<Self, TimelineBoundsError> {
        let view = TimelineView::new(content.clone(), 0.).ok_or(TimelineBoundsError)?;
        Ok(Self {
            content_range: content,
            width: px(0.),
            view,
            height: px(72.),
            palette: NumberPalette::default(),
            content: None,
            settle: None,
            _closed: on_gesture_window_closed(window, cx, Self::cancel_zoom),
        })
    }

    /// Total height, including the 6px indicator and 2px bottom margin.
    pub fn with_height(mut self, height: Pixels) -> Self {
        if f32::from(height).is_finite() && height >= px(0.) {
            self.height = height;
        }
        self
    }

    pub fn with_content<E: IntoElement>(
        mut self,
        content: impl Fn(&TimelineLayout, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |layout, window, cx| {
            content(layout, window, cx).into_any_element()
        }));
        self
    }

    /// Access Core coordinates in logical pixels. Before the first layout the width is zero.
    pub fn view(&self) -> &TimelineView {
        &self.view
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_frame_range(
        &mut self,
        content: Range<f64>,
        cx: &mut Context<Self>,
    ) -> Result<(), TimelineBoundsError> {
        if content != self.content_range {
            if !self.view.set_bounds(content.clone(), logical(self.width)) {
                return Err(TimelineBoundsError);
            }
            self.content_range = content;
            self.cancel_zoom(cx);
            cx.notify();
        }
        Ok(())
    }

    pub fn pan(&mut self, pixels: Pixels, cx: &mut Context<Self>) {
        self.command(|view| view.pan(logical(pixels)), cx);
    }

    pub fn zoom_at(&mut self, x: Pixels, pixels_per_frame: f64, cx: &mut Context<Self>) {
        self.command(|view| view.zoom_at(logical(x), pixels_per_frame), cx);
    }

    pub fn center_frame(&mut self, frame: f64, cx: &mut Context<Self>) {
        self.command(|view| view.center_frame(frame), cx);
    }

    pub fn show_range(&mut self, frames: Range<f64>, cx: &mut Context<Self>) {
        self.command(|view| view.show_range(frames), cx);
    }

    fn command(&mut self, change: impl FnOnce(&mut TimelineView), cx: &mut Context<Self>) {
        let before = self.view.clone();
        change(&mut self.view);
        if self.view != before {
            self.cancel_zoom(cx);
            cx.notify();
        }
    }

    fn resize(&mut self, width: Pixels, cx: &mut Context<Self>) {
        if width != self.width
            && self
                .view
                .set_bounds(self.content_range.clone(), logical(width))
        {
            self.width = width;
            self.cancel_zoom(cx);
        }
    }

    fn cancel_zoom(&mut self, cx: &mut Context<Self>) {
        if self.settle.take().is_some() {
            cx.emit(TimelineEvent::ZoomCancelled);
        }
    }

    fn wheel(
        &mut self,
        event: &ScrollEvent,
        local_x: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.width <= px(0.) {
            return;
        }
        let delta = event.delta.pixel_delta(CONTROL);
        if event.modifiers.alt {
            let y = logical(delta.y);
            if !y.is_finite() || y == 0. {
                return;
            }
            let previous = self.view.pixels_per_frame();
            self.view.zoom_at(
                logical(local_x),
                previous * 1.003_f64.powf(y.clamp(-4096., 4096.)),
            );
            let pixels_per_frame = self.view.pixels_per_frame();
            if pixels_per_frame != previous {
                cx.emit(TimelineEvent::ZoomChanged { pixels_per_frame });
                let timer = cx.background_executor().clone();
                self.settle = Some(cx.spawn_in(window, async move |view, cx| {
                    timer.timer(ZOOM_PAUSE).await;
                    let _ = cx.update(|_, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.settle = None;
                            cx.emit(TimelineEvent::ZoomFinished { pixels_per_frame });
                        });
                    });
                }));
                cx.notify();
            }
            cx.stop_propagation();
        } else if delta.x != px(0.) {
            let before = self.view.view_range().start;
            // GPUI scroll offsets move the surface; Core pan moves the viewport.
            self.view.pan(-logical(delta.x));
            if before != self.view.view_range().start {
                cx.notify();
                if delta.y == px(0.) {
                    cx.stop_propagation();
                }
            }
        }
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let measured = weak.clone();
        let content = self.content.clone();
        let range = self.content_range.clone();
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let thumb = StyleProfile::active(window, cx)
            .map_or(palette.foreground.opacity(0.2), |style| {
                style.colors.scrollbar_thumb
            });
        let border = style.colors.border;
        style
            .text(
                div()
                    .id("timeline")
                    .w_full()
                    .h(self.height)
                    .bg(style.colors.input),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let viewport = Bounds::new(
                            bounds.origin,
                            size(
                                bounds.size.width,
                                (bounds.size.height - SCROLL_MARK - SCROLL_MARGIN).max(px(0.)),
                            ),
                        );
                        let hitbox = window.insert_hitbox(viewport, HitboxBehavior::Normal);
                        let Ok(layout) = measured.update(cx, |this, cx| {
                            this.resize(viewport.size.width, cx);
                            TimelineLayout {
                                view: this.view.clone(),
                                size: viewport.size,
                            }
                        }) else {
                            return (hitbox, None, None);
                        };
                        let child = content.map(|render| {
                            let content = render(&layout, window, cx);
                            prepaint_content(content, viewport, window, cx)
                        });
                        let track = Bounds::new(
                            point(viewport.left(), viewport.bottom()),
                            size(viewport.size.width, SCROLL_MARK),
                        );
                        let mark =
                            scroll_mark(&layout.view, range, track).map(|mark| (track, mark));
                        (hitbox, child, mark)
                    },
                    move |bounds, (hitbox, child, mark), window, cx| {
                        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window)
                            {
                                let _ = weak.update(cx, |this, cx| {
                                    this.wheel(event, event.position.x - bounds.left(), window, cx);
                                });
                            }
                        });
                        if let Some(mut child) = child {
                            child.paint(window, cx);
                        }
                        if let Some((track, mark)) = mark {
                            window.with_content_mask(
                                Some(gpui::ContentMask { bounds: track }),
                                |window| {
                                    window.paint_quad(quad(
                                        mark,
                                        SCROLL_MARK / 2.,
                                        thumb,
                                        px(0.),
                                        border,
                                        gpui::BorderStyle::Solid,
                                    ));
                                },
                            );
                        }
                    },
                )
                .size_full(),
            )
    }
}

fn scroll_mark(
    view: &TimelineView,
    content: Range<f64>,
    track: Bounds<Pixels>,
) -> Option<Bounds<Pixels>> {
    let span = content.end - content.start;
    let visible = view.view_range();
    let duration = visible.end - visible.start;
    if span <= 0. || duration <= 0. || track.size.width <= px(0.) {
        return None;
    }
    let fraction = (duration / span).min(1.);
    let center = ((f64::midpoint(visible.start, visible.end) - content.start) / span).clamp(0., 1.);
    let width = track.size.width * fraction as f32;
    let x = track.left() + track.size.width * center as f32 - width / 2.;
    Some(Bounds::new(
        point(x, track.top()),
        size(width, track.size.height),
    ))
}

fn logical(value: Pixels) -> f64 {
    f64::from(f32::from(value))
}

fn pixels(value: f64) -> Option<Pixels> {
    let value = value as f32;
    value.is_finite().then_some(px(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_mark_reads_the_core_viewport_without_changing_it() {
        let content = 0. ..120.;
        let mut view = TimelineView::new(content.clone(), 480.).unwrap();
        let track = Bounds::new(point(px(0.), px(88.)), size(px(480.), SCROLL_MARK));
        let mark = scroll_mark(&view, content.clone(), track).unwrap();
        assert_eq!(
            (mark.left(), mark.top(), mark.size),
            (px(0.), px(88.), size(px(32.), px(6.)))
        );
        view.pan(120.);
        assert_eq!(scroll_mark(&view, content, track).unwrap().left(), px(8.));
        assert_eq!(view.view_range(), 2. ..10.);
        assert!(scroll_mark(&view, 0. ..0., track).is_none());
    }
}

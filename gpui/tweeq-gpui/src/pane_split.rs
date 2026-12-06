use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DispatchPhase, EventEmitter, FocusHandle,
    HitboxBehavior, HitboxId, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollEvent, ScrollHandle, Subscription, Task, Window, canvas,
    div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use crate::{
    GroupAxis, NumberPalette, ScrollbarVisibility, StyleProfile,
    capture::{DragCapture, on_gesture_window_closed},
    motion::{Curve, Tween},
    viewport_content::prepaint_content,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitPane {
    First,
    Second,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitSize {
    /// First pane's share of the available space, where 50 means half.
    Percent(f64),
    Fixed {
        pane: SplitPane,
        px: Pixels,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitEvent {
    Begin(SplitSize),
    Preview(SplitSize),
    Commit(SplitSize),
    Cancel(SplitSize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitLayout {
    pub first: Pixels,
    pub divider: Pixels,
    pub second: Pixels,
}

struct Limits {
    available: Pixels,
    divider: Pixels,
    first_min: Pixels,
    first_max: Pixels,
}

fn nonnegative(value: Pixels) -> Pixels {
    if f32::from(value).is_finite() {
        value.max(px(0.))
    } else {
        px(0.)
    }
}

impl Limits {
    fn new(extent: Pixels, minimums: [Pixels; 2], stored: SplitSize) -> Self {
        let extent = nonnegative(extent);
        let divider = extent.min(px(1.));
        let available = extent - divider;
        let [first_min, second_min] = minimums.map(nonnegative);
        let min = first_min.min(available);
        let max = (available - second_min).max(px(0.));
        let (first_min, first_max) = if min <= max {
            (min, max)
        } else {
            // In a narrow fixed split, preserve the flexible pane before the
            // stored pane. A proportional split shares the shortage.
            let first = match stored {
                SplitSize::Fixed {
                    pane: SplitPane::First,
                    ..
                } => max,
                SplitSize::Fixed {
                    pane: SplitPane::Second,
                    ..
                } => min,
                SplitSize::Percent(_) => available * (min / (min + second_min.min(available))),
            };
            (first, first)
        };
        Self {
            available,
            divider,
            first_min,
            first_max,
        }
    }

    fn layout(&self, stored: SplitSize) -> SplitLayout {
        let desired = match stored {
            SplitSize::Percent(value) => {
                let value = if value.is_finite() {
                    value.clamp(0., 100.)
                } else {
                    50.
                };
                (self.available + self.divider) * (value / 100.) as f32
            }
            SplitSize::Fixed {
                pane: SplitPane::First,
                px,
            } => nonnegative(px),
            SplitSize::Fixed {
                pane: SplitPane::Second,
                px,
            } => self.available - nonnegative(px),
        };
        let first = desired.clamp(self.first_min, self.first_max);
        SplitLayout {
            first,
            divider: self.divider,
            second: self.available - first,
        }
    }

    fn dragged(&self, before: SplitSize, delta: Pixels) -> SplitSize {
        let initial = self.layout(before).first;
        if delta == px(0.) || !f32::from(delta).is_finite() || self.first_min == self.first_max {
            return before;
        }
        let mut requested = initial + delta;
        if matches!(before, SplitSize::Percent(_)) {
            // If the host supplied a percentage outside the drag limits, a
            // tiny drag must not jump the pane back through its starting point.
            let extent = self.available + self.divider;
            requested = requested.clamp((extent * 0.1).min(initial), (extent * 0.9).max(initial));
        }
        let first = requested.clamp(self.first_min, self.first_max);
        if first == initial {
            return before;
        }
        match before {
            SplitSize::Percent(_) => {
                SplitSize::Percent(f64::from(first / (self.available + self.divider)) * 100.)
            }
            SplitSize::Fixed { pane, .. } => SplitSize::Fixed {
                pane,
                px: if pane == SplitPane::First {
                    first
                } else {
                    self.available - first
                },
            },
        }
    }
}

type Content = dyn Fn(&mut Window, &mut App) -> AnyElement;
type ReadSize = dyn Fn(&App) -> SplitSize;
type Scrollbar = dyn Fn(SplitPane, &ScrollHandle, &Window, &App) -> Option<AnyElement>;

struct Resize {
    capture: DragCapture,
    origin: Pixels,
    before: SplitSize,
    current: SplitSize,
}

const SCROLL_IDLE: Duration = Duration::from_secs(2);

#[derive(Default)]
struct ScrollIndicator {
    offset: Pixels,
    last_scroll: Option<Instant>,
    idle: Option<Task<()>>,
}

impl ScrollIndicator {
    fn visible(&self, mode: ScrollbarVisibility, hovering: bool, now: Instant) -> bool {
        mode == ScrollbarVisibility::Always
            || (mode == ScrollbarVisibility::Hover && hovering)
            || self
                .last_scroll
                .is_some_and(|at| now.duration_since(at) < SCROLL_IDLE)
    }

    fn update(
        &mut self,
        offset: Pixels,
        mode: ScrollbarVisibility,
        now: Instant,
        window: &mut Window,
        cx: &mut App,
    ) {
        let moved = self.offset != offset;
        self.offset = offset;
        if mode == ScrollbarVisibility::Always {
            self.last_scroll = None;
            self.idle = None;
        } else if moved {
            self.last_scroll = Some(now);
            let delay = cx.background_executor().timer(SCROLL_IDLE);
            self.idle = Some(window.spawn(cx, async move |cx| {
                delay.await;
                let _ = cx.update(|window, _| window.refresh());
            }));
        }
    }
}

/// A two-pane layout. The host supplies the stored size and owns persistence
/// and undo. Resize the containing element to change the layout without
/// writing to the stored size or emitting an edit.
pub struct PaneSplit {
    axis: GroupAxis,
    read: Box<ReadSize>,
    content: [Option<Rc<Content>>; 2],
    minimums: [Pixels; 2],
    scrolls: [bool; 2],
    handles: [ScrollHandle; 2],
    scrollbar: Option<Rc<Scrollbar>>,
    indicators: [Rc<RefCell<ScrollIndicator>>; 2],
    focus: FocusHandle,
    palette: NumberPalette,
    hovered: bool,
    handle_opacity: Rc<RefCell<Tween<f32>>>,
    resize: Option<Resize>,
    _closed: Subscription,
}

impl EventEmitter<SplitEvent> for PaneSplit {}

impl PaneSplit {
    pub fn new(
        axis: GroupAxis,
        read: impl Fn(&App) -> SplitSize + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            axis,
            read: Box::new(read),
            content: [None, None],
            minimums: [px(40.); 2],
            scrolls: [true; 2],
            handles: std::array::from_fn(|_| ScrollHandle::new()),
            scrollbar: None,
            indicators: std::array::from_fn(|_| Rc::default()),
            focus: cx.focus_handle(),
            palette: NumberPalette::default(),
            hovered: false,
            handle_opacity: Rc::default(),
            resize: None,
            _closed: on_gesture_window_closed(window, cx, Self::window_closed),
        }
    }

    pub fn with_panes<F: IntoElement, S: IntoElement>(
        mut self,
        first: impl Fn(&mut Window, &mut App) -> F + 'static,
        second: impl Fn(&mut Window, &mut App) -> S + 'static,
    ) -> Self {
        self.content = [
            Some(Rc::new(move |window, cx| {
                first(window, cx).into_any_element()
            })),
            Some(Rc::new(move |window, cx| {
                second(window, cx).into_any_element()
            })),
        ];
        self
    }

    pub fn with_minimums(mut self, first: Pixels, second: Pixels) -> Self {
        self.minimums = [first, second];
        self
    }

    pub fn with_scroll(mut self, first: bool, second: bool) -> Self {
        self.scrolls = [first, second];
        self
    }

    pub fn scroll_handle(&self, pane: SplitPane) -> ScrollHandle {
        self.handles[usize::from(pane == SplitPane::Second)].clone()
    }

    /// Overlay a host scrollbar on each scrolling pane, using the existing
    /// handle. Return `None` to keep Tweeq's position indicator on that pane.
    pub fn with_scrollbar<E: IntoElement>(
        mut self,
        render: impl Fn(SplitPane, &ScrollHandle, &Window, &App) -> Option<E> + 'static,
    ) -> Self {
        self.scrollbar = Some(Rc::new(move |pane, handle, window, cx| {
            render(pane, handle, window, cx).map(IntoElement::into_any_element)
        }));
        self
    }

    pub fn layout_for_extent(&self, extent: Pixels, cx: &App) -> SplitLayout {
        let stored = self
            .resize
            .as_ref()
            .map_or_else(|| (self.read)(cx), |resize| resize.current);
        Limits::new(extent, self.minimums, stored).layout(stored)
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    /// Cancel an in-progress resize before externally replacing the host's size.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(false, Some(window), cx);
    }

    fn window_closed(&mut self, cx: &mut Context<Self>) {
        self.finish(false, None, cx);
    }

    fn finish(&mut self, commit: bool, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if let Some(resize) = self.resize.take() {
            if let Some(window) = window {
                resize.capture.release(window);
            }
            cx.emit(if commit {
                SplitEvent::Commit(resize.current)
            } else {
                SplitEvent::Cancel(resize.before)
            });
            cx.notify();
        }
    }

    fn down(&mut self, at: Pixels, hitbox: HitboxId, window: &mut Window, cx: &mut Context<Self>) {
        if self.resize.is_none()
            && let Some(capture) = DragCapture::begin(hitbox, window, cx, Self::cancel)
        {
            let before = (self.read)(cx);
            self.resize = Some(Resize {
                capture,
                origin: at,
                before,
                current: before,
            });
            window.focus(&self.focus, cx);
            cx.emit(SplitEvent::Begin(before));
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn preview(&mut self, at: Pixels, extent: Pixels, cx: &mut Context<Self>) {
        let Some(resize) = &mut self.resize else {
            return;
        };
        let next = Limits::new(extent, self.minimums, resize.before)
            .dragged(resize.before, at - resize.origin);
        if next != resize.current {
            resize.current = next;
            cx.emit(SplitEvent::Preview(next));
            cx.notify();
        }
    }
}

impl Render for PaneSplit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let horizontal = matches!(self.axis, GroupAxis::Horizontal);
        let coordinate =
            move |position: Point<Pixels>| if horizontal { position.x } else { position.y };
        let content = self.content.clone();
        let handles = self.handles.clone();
        let scroll_handles = handles.clone();
        let scrollbar = self.scrollbar.clone();
        let indicators = self.indicators.clone();
        let scrolls = self.scrolls;
        let palette = self.palette;
        let kit = StyleProfile::active(window, cx).is_some();
        let style = StyleProfile::resolve(window, cx, palette);
        let mode = style.scrollbar;
        let resizing = self.resize.is_some();
        let handle_opacity = self.handle_opacity.clone();
        let view = cx.weak_entity();
        let measured = view.clone();
        div()
            .id("pane-split")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.resize.is_some() && event.keystroke.key == "escape" {
                    this.cancel(window, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .min_w_0()
            .min_h_0()
            .when(kit, |el| style.text(el.bg(style.colors.window)))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let extent = if horizontal {
                            bounds.size.width
                        } else {
                            bounds.size.height
                        };
                        let this = measured.upgrade()?;
                        let layout = this.read(cx).layout_for_extent(extent, cx);
                        let before = Rc::new(Cell::new([px(0.); 2]));
                        let mut native = [false; 2];
                        let mut panes = div()
                            .size_full()
                            .flex()
                            .when(!horizontal, |el| el.flex_col());
                        for (index, length) in [layout.first, layout.second].into_iter().enumerate()
                        {
                            let viewport = div()
                                .id(("split-pane", index))
                                .size_full()
                                .overflow_hidden()
                                .when(scrolls[index], |el| {
                                    let handle = handles[index].clone();
                                    let before = before.clone();
                                    el.overflow_y_scroll()
                                        .track_scroll(&handle)
                                        .on_scroll(move |_, _, cx| {
                                            // GPUI updates its offset before this bubble listener
                                            // and clamps it on the next layout. Clamp now so only
                                            // real movement consumes the event.
                                            let offset = handle.offset();
                                            let y = offset.y.clamp(-handle.max_offset().y, px(0.));
                                            if offset.y != y {
                                                handle.set_offset(point(offset.x, y));
                                            }
                                            if before.get()[index] != y {
                                                cx.stop_propagation();
                                            }
                                        })
                                        .when(mode == ScrollbarVisibility::Hover, |el| {
                                            el.on_hover(|_, window, _| window.refresh())
                                        })
                                });
                            let contents = content[index].as_ref().map(|render| render(window, cx));
                            let bar =
                                scrollbar
                                    .as_ref()
                                    .filter(|_| scrolls[index])
                                    .and_then(|render| {
                                        render(
                                            [SplitPane::First, SplitPane::Second][index],
                                            &handles[index],
                                            window,
                                            cx,
                                        )
                                    });
                            native[index] = bar.is_some();
                            panes = panes.child(
                                div()
                                    .relative()
                                    .flex_none()
                                    .when(horizontal, |el| el.w(length).h_full())
                                    .when(!horizontal, |el| el.w_full().h(length))
                                    .child(viewport.children(contents))
                                    .children(bar),
                            );
                            if index == 0 {
                                panes = panes.child(
                                    div()
                                        .flex_none()
                                        .when(horizontal, |el| el.w(layout.divider).h_full())
                                        .when(!horizontal, |el| el.w_full().h(layout.divider)),
                                );
                            }
                        }
                        let panes = prepaint_content(panes.into_any_element(), bounds, window, cx);
                        let line = if horizontal {
                            Bounds::new(
                                bounds.origin + point(layout.first, px(0.)),
                                size(layout.divider, bounds.size.height),
                            )
                        } else {
                            Bounds::new(
                                bounds.origin + point(px(0.), layout.first),
                                size(bounds.size.width, layout.divider),
                            )
                        };
                        let hit = line.inset(px(-6.)).intersect(&bounds);
                        let hitbox =
                            window.insert_hitbox(hit, HitboxBehavior::BlockMouseExceptScroll);
                        Some((panes, line, hitbox, extent, before, native))
                    },
                    move |bounds, prepared, window, cx| {
                        let Some((mut panes, line, hitbox, extent, before, native)) = prepared
                        else {
                            return;
                        };
                        let handles = scroll_handles.clone();
                        window.on_mouse_event(move |_: &ScrollEvent, phase, _, _| {
                            if phase == DispatchPhase::Capture {
                                before.set(handles.each_ref().map(|handle| handle.offset().y));
                            }
                        });
                        panes.paint(window, cx);
                        let now = cx.background_executor().now();
                        for (index, (handle, indicator)) in
                            scroll_handles.iter().zip(indicators.iter()).enumerate()
                        {
                            if scrolls[index] {
                                let mut indicator = indicator.borrow_mut();
                                if native[index] {
                                    indicator.update(
                                        handle.offset().y,
                                        ScrollbarVisibility::Always,
                                        now,
                                        window,
                                        cx,
                                    );
                                    continue;
                                }
                                indicator.update(handle.offset().y, mode, now, window, cx);
                                let hovering = window.is_window_hovered()
                                    && handle.bounds().contains(&window.mouse_position());
                                if indicator.visible(mode, hovering, now) {
                                    paint_scroll_indicator(
                                        handle,
                                        &style,
                                        (!kit).then(|| palette.surface()),
                                        window,
                                    );
                                }
                            }
                        }
                        let hovered = hitbox.is_hovered(window);
                        window.set_cursor_style(
                            if horizontal {
                                CursorStyle::ResizeLeftRight
                            } else {
                                CursorStyle::ResizeUpDown
                            },
                            &hitbox,
                        );
                        let opacity = handle_opacity.borrow_mut().scalar(
                            f32::from(hovered || resizing),
                            Curve::Hover,
                            window,
                            cx,
                        );
                        window.paint_quad(fill(line, style.colors.border));
                        if opacity > 0. {
                            let stripe = if horizontal {
                                Bounds::new(
                                    point(line.center().x - px(2.5), line.top()),
                                    size(px(5.), line.size.height),
                                )
                            } else {
                                Bounds::new(
                                    point(line.left(), line.center().y - px(2.5)),
                                    size(line.size.width, px(5.)),
                                )
                            };
                            window.paint_quad(fill(
                                stripe.intersect(&bounds),
                                style.colors.ring.opacity(opacity),
                            ));
                        }
                        let down = view.clone();
                        let id = hitbox.id;
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && id.is_hovered(window)
                            {
                                let _ = down.update(cx, |this, cx| {
                                    this.down(coordinate(event.position), id, window, cx)
                                });
                            }
                        });
                        let moved = view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = moved.update(cx, |this, cx| {
                                    let hovered = id.is_hovered(window);
                                    if this.hovered != hovered {
                                        this.hovered = hovered;
                                        cx.notify();
                                    }
                                    if let Some(resize) = this.resize.as_ref() {
                                        if resize.capture.accepts_move(event, window) {
                                            this.preview(coordinate(event.position), extent, cx);
                                        } else {
                                            this.cancel(window, cx);
                                        }
                                        cx.stop_propagation();
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture && event.button == MouseButton::Left
                            {
                                let _ = view.update(cx, |this, cx| {
                                    if let Some(resize) = this.resize.as_ref() {
                                        let commit = resize.capture.accepts_up(event, window);
                                        if commit {
                                            this.preview(coordinate(event.position), extent, cx);
                                        }
                                        this.finish(commit, Some(window), cx);
                                        cx.stop_propagation();
                                    }
                                });
                            }
                        });
                    },
                )
                .size_full(),
            )
    }
}

fn paint_scroll_indicator(
    handle: &ScrollHandle,
    style: &StyleProfile,
    fade: Option<Hsla>,
    window: &mut Window,
) {
    let bounds = handle.bounds();
    let overflow = handle.max_offset().y;
    if overflow <= px(0.) || bounds.size.height <= px(0.) || bounds.size.width <= px(6.) {
        return;
    }
    let offset = (-handle.offset().y).clamp(px(0.), overflow);
    if let Some(color) = fade {
        let height = px(8.).min(bounds.size.height / 3.);
        for (remaining, y, angle) in [
            (offset, bounds.top(), 180.),
            (overflow - offset, bounds.bottom() - height, 0.),
        ] {
            if remaining > px(0.) {
                let color = color.opacity((remaining / height).min(1.));
                window.paint_quad(fill(
                    Bounds::new(point(bounds.left(), y), size(bounds.size.width, height)),
                    linear_gradient(
                        angle,
                        linear_color_stop(color, 0.),
                        linear_color_stop(color.opacity(0.), 1.),
                    ),
                ));
            }
        }
    }
    let track_height = (bounds.size.height - px(4.)).max(px(0.));
    let thumb = (track_height * (bounds.size.height / (bounds.size.height + overflow)))
        .max(px(10.))
        .min(track_height);
    let width = style.metrics.scrollbar_width;
    let y = bounds.top() + px(2.) + (track_height - thumb) * (offset / overflow);
    window.paint_quad(gpui::quad(
        Bounds::new(
            point(bounds.right() - px(2.) - width, y),
            size(width, thumb),
        ),
        width / 2.,
        style.colors.scrollbar_thumb,
        px(0.),
        style.colors.border,
        gpui::BorderStyle::Solid,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowBounds, WindowOptions};

    #[test]
    fn divider_crossfades_without_changing_its_hit_width_or_split() {
        let cx = &mut TestAppContext::single();
        let window = cx.update(|cx| {
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(400.), px(300.)),
                    ))),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        PaneSplit::new(
                            GroupAxis::Horizontal,
                            |_| SplitSize::Percent(50.),
                            window,
                            cx,
                        )
                    })
                },
            )
            .unwrap()
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, _| window.activate_window());
        let opacity = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                let ring = StyleProfile::tweeq(NumberPalette::default()).colors.ring;
                window
                    .painted_quads()
                    .into_iter()
                    .filter_map(|quad| quad.background.as_solid())
                    .find(|color| color.h == ring.h && color.s == ring.s && color.l == ring.l)
                    .map_or(0., |color| color.a)
            })
        };
        let move_to = |visual: &mut VisualTestContext, x| {
            visual.simulate_mouse_move(point(px(x), px(150.)), None, Modifiers::none());
            opacity(visual)
        };
        assert_eq!(move_to(&mut visual, 190.), 0.);
        // The pointer is within the old 13px hit target, outside the painted 5px stripe.
        assert_eq!(move_to(&mut visual, 195.), 0.);
        crate::motion::frame(&mut visual, 75);
        let in_progress = opacity(&mut visual);
        assert!(in_progress > 0. && in_progress < 1.);
        assert_eq!(move_to(&mut visual, 190.), in_progress);
        crate::motion::frame(&mut visual, 150);
        assert_eq!(opacity(&mut visual), 0.);
        move_to(&mut visual, 195.);
        crate::motion::frame(&mut visual, 150);
        assert_eq!(opacity(&mut visual), 1.);
        cx.read(|cx| {
            assert_eq!(
                window
                    .entity(cx)
                    .unwrap()
                    .read(cx)
                    .layout_for_extent(px(400.), cx)
                    .first,
                px(200.)
            );
        });
    }

    #[test]
    fn vertical_divider_closes_once_on_release_capture_loss_or_escape() {
        let cx = &mut TestAppContext::single();
        for (normal_release, escape) in [(true, false), (false, false), (true, true)] {
            let (window, events, _subscription) = cx.update(|cx| {
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(400.), px(400.)),
                    ))),
                    ..Default::default()
                };
                let window = cx
                    .open_window(options, |window, cx| {
                        cx.new(|cx| {
                            PaneSplit::new(
                                GroupAxis::Vertical,
                                |_| SplitSize::Percent(50.),
                                window,
                                cx,
                            )
                        })
                    })
                    .unwrap();
                let pane = window.entity(cx).unwrap();
                let events = cx.new(|_| Vec::new());
                let subscription = events.update(cx, |_, cx| {
                    cx.subscribe(&pane, |events, _, event, _| events.push(*event))
                });
                window
                    .update(cx, |pane, window, cx| {
                        let before = SplitSize::Percent(50.);
                        window.activate_window();
                        window.focus(&pane.focus, cx);
                        // The test platform supplies the Windows terminal state;
                        // the division and event delivery still use the widget.
                        pane.resize = Some(Resize {
                            capture: DragCapture::simulated_release(
                                HitboxId::placeholder(),
                                None,
                                normal_release,
                                window,
                            ),
                            origin: px(60.),
                            before,
                            current: before,
                        });
                        cx.emit(SplitEvent::Begin(before));
                        pane.preview(px(100.), px(400.), cx);
                    })
                    .unwrap();
                (window, events, subscription)
            });
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.run_until_parked();
            if escape {
                visual.simulate_keystrokes("escape");
            }
            for _ in 0..2 {
                visual.simulate_mouse_up(
                    point(px(20.), px(100.)),
                    MouseButton::Left,
                    Modifiers::none(),
                );
            }
            cx.read(|cx| {
                let [
                    SplitEvent::Begin(SplitSize::Percent(50.)),
                    SplitEvent::Preview(SplitSize::Percent(preview)),
                    end,
                ] = events.read(cx).as_slice()
                else {
                    panic!("wrong resize lifecycle: {:?}", events.read(cx))
                };
                assert!((*preview - 60.).abs() < 0.04);
                if normal_release && !escape {
                    assert!(
                        matches!(end, SplitEvent::Commit(SplitSize::Percent(value)) if *value > 50.),
                        "owned release ended with {end:?}"
                    );
                } else {
                    assert_eq!(*end, SplitEvent::Cancel(SplitSize::Percent(50.)));
                }
            });
        }
    }

    #[test]
    fn movement_and_narrow_layout_do_not_mix_percent_or_fixed_units() {
        let percent = SplitSize::Percent(50.);
        let minimums = [px(40.); 2];
        let limits = Limits::new(px(400.), minimums, percent);
        assert_eq!(
            limits.layout(percent),
            SplitLayout {
                first: px(200.),
                divider: px(1.),
                second: px(199.)
            }
        );
        assert!(
            matches!(limits.dragged(percent, px(40.)), SplitSize::Percent(value) if (value - 60.).abs() < 0.04)
        );
        let fixed = SplitSize::Fixed {
            pane: SplitPane::Second,
            px: px(220.),
        };
        assert_eq!(
            limits.dragged(fixed, px(40.)),
            SplitSize::Fixed {
                pane: SplitPane::Second,
                px: px(180.)
            }
        );
        let layout = |width| Limits::new(px(width), minimums, fixed).layout(fixed);
        assert_eq!(
            (layout(300.).second, layout(62.).second, layout(300.).second),
            (px(220.), px(21.), px(220.))
        );
        assert_eq!(
            limits.dragged(fixed, px(50_000.)),
            SplitSize::Fixed {
                pane: SplitPane::Second,
                px: px(40.)
            }
        );
        assert_eq!(layout(0.).first, px(0.));
    }
}

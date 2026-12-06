use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DispatchPhase, EventEmitter, FocusHandle,
    HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, SharedString, Size, Subscription, Window, anchored, canvas, deferred, div, fill,
    point, prelude::*, px, size,
};

use crate::{
    Button, NumberPalette, StyleProfile,
    capture::{DragCapture, on_gesture_window_closed},
    motion::{Curve, Tween},
    reserve_keys,
};

const SNAP: Pixels = px(12.);
const MINIMIZE: Pixels = px(90.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatingDimension {
    Pixels(Pixels),
    Minimized,
}

/// A viewport anchor with dimensions only on axes that do not span it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatingPosition {
    TopLeft(FloatingDimension, FloatingDimension),
    TopRight(FloatingDimension, FloatingDimension),
    BottomLeft(FloatingDimension, FloatingDimension),
    BottomRight(FloatingDimension, FloatingDimension),
    Left(FloatingDimension),
    Right(FloatingDimension),
    Top(FloatingDimension),
    Bottom(FloatingDimension),
    Maximized,
}

impl Default for FloatingPosition {
    fn default() -> Self {
        let extent = FloatingDimension::Pixels(px(400.));
        Self::TopRight(extent, extent)
    }
}

#[derive(Clone, Copy)]
enum Axis {
    Near(FloatingDimension),
    Far(FloatingDimension),
    Stretch,
}

impl Axis {
    fn extent(self, extent: Pixels, compact: Pixels) -> Pixels {
        use FloatingDimension::*;
        match self {
            Self::Stretch => extent,
            Self::Near(Minimized) | Self::Far(Minimized) => compact.min(extent),
            Self::Near(Pixels(value)) | Self::Far(Pixels(value)) => value.max(px(0.)).min(extent),
        }
    }

    fn allows(self, edge: i8) -> bool {
        !matches!((self, edge), (Self::Near(_), -1) | (Self::Far(_), 1))
    }

    fn restore(self, expanded: Self) -> Self {
        use FloatingDimension::*;
        let extent = match expanded {
            Self::Near(Pixels(value)) | Self::Far(Pixels(value)) => value,
            _ => px(400.),
        };
        match self {
            Self::Near(Minimized) => Self::Near(Pixels(extent)),
            Self::Far(Minimized) => Self::Far(Pixels(extent)),
            _ => self,
        }
    }

    fn resize(self, edge: i8, delta: Pixels, area: Pixels, compact: Pixels) -> Self {
        let delta = (delta * f32::from(edge)).round();
        if delta == px(0.) {
            return self;
        }
        let extent = self.extent(area, compact) + delta;
        if extent > MINIMIZE
            && extent >= area - SNAP
            && (delta > px(0.) || matches!(self, Self::Stretch))
        {
            return Self::Stretch;
        }
        let dimension = if extent <= MINIMIZE {
            FloatingDimension::Minimized
        } else {
            FloatingDimension::Pixels(extent.clamp(px(0.), area))
        };
        if edge == -1 {
            Self::Far(dimension)
        } else {
            Self::Near(dimension)
        }
    }
}

impl FloatingPosition {
    fn axes(self) -> (Axis, Axis) {
        use Axis::{Far, Near, Stretch};
        match self {
            Self::TopLeft(w, h) => (Near(w), Near(h)),
            Self::TopRight(w, h) => (Far(w), Near(h)),
            Self::BottomLeft(w, h) => (Near(w), Far(h)),
            Self::BottomRight(w, h) => (Far(w), Far(h)),
            Self::Top(h) => (Stretch, Near(h)),
            Self::Bottom(h) => (Stretch, Far(h)),
            Self::Left(w) => (Near(w), Stretch),
            Self::Right(w) => (Far(w), Stretch),
            Self::Maximized => (Stretch, Stretch),
        }
    }

    fn from_axes(x: Axis, y: Axis) -> Self {
        use Axis::{Far, Near, Stretch};
        match (x, y) {
            (Near(w), Near(h)) => Self::TopLeft(w, h),
            (Far(w), Near(h)) => Self::TopRight(w, h),
            (Near(w), Far(h)) => Self::BottomLeft(w, h),
            (Far(w), Far(h)) => Self::BottomRight(w, h),
            (Stretch, Near(h)) => Self::Top(h),
            (Stretch, Far(h)) => Self::Bottom(h),
            (Near(w), Stretch) => Self::Left(w),
            (Far(w), Stretch) => Self::Right(w),
            (Stretch, Stretch) => Self::Maximized,
        }
    }

    pub fn is_minimized(self) -> bool {
        let (x, y) = self.axes();
        let minimized = |axis| {
            matches!(
                axis,
                Axis::Near(FloatingDimension::Minimized) | Axis::Far(FloatingDimension::Minimized)
            )
        };
        minimized(x) || minimized(y)
    }

    /// Compute displayed bounds without replacing a host's requested size.
    pub fn bounds(self, viewport: Bounds<Pixels>, compact: Pixels) -> Bounds<Pixels> {
        let (x, y) = self.axes();
        let width = x.extent(viewport.size.width, compact);
        let height = y.extent(viewport.size.height, compact);
        Bounds::new(
            point(
                if matches!(x, Axis::Far(_)) {
                    viewport.right() - width
                } else {
                    viewport.left()
                },
                if matches!(y, Axis::Far(_)) {
                    viewport.bottom() - height
                } else {
                    viewport.top()
                },
            ),
            size(width, height),
        )
    }
}

#[derive(Clone, Copy)]
struct Edge(i8, i8);

const EDGES: [Edge; 8] = [
    Edge(-1, 0),
    Edge(1, 0),
    Edge(0, -1),
    Edge(0, 1),
    Edge(-1, -1),
    Edge(1, -1),
    Edge(-1, 1),
    Edge(1, 1),
];

impl Edge {
    fn zone(self, position: FloatingPosition, bounds: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        let (x, y) = position.axes();
        if !x.allows(self.0) || !y.allows(self.1) {
            return None;
        }
        let strip = |edge, start, extent: Pixels| {
            let grip = (SNAP / 2.).min(extent / 3.);
            match edge {
                -1 => (start, grip),
                1 => (start + extent - grip, grip),
                _ => (start, extent),
            }
        };
        let (left, width) = strip(self.0, bounds.left(), bounds.size.width);
        let (top, height) = strip(self.1, bounds.top(), bounds.size.height);
        Some(Bounds::new(point(left, top), size(width, height)))
    }

    fn cursor(self) -> CursorStyle {
        match (self.0, self.1) {
            (0, _) => CursorStyle::ResizeUpDown,
            (_, 0) => CursorStyle::ResizeLeftRight,
            (x, y) if x == y => CursorStyle::ResizeUpLeftDownRight,
            _ => CursorStyle::ResizeUpRightDownLeft,
        }
    }
}

struct Resize {
    capture: DragCapture,
    edge: Edge,
    origin: Point<Pixels>,
    area: Size<Pixels>,
    compact: Pixels,
    preview: FloatingPosition,
}

type Content = dyn Fn(&mut Window, &mut App) -> AnyElement;

/// One notification after a successful resize or restoration. Persistence is host-owned.
pub struct FloatingChanged(pub FloatingPosition);

/// A window-anchored pane. Mount outside scrolling content and inside the host's modal boundary.
pub struct PaneFloating {
    title: SharedString,
    content: Option<Rc<Content>>,
    position: FloatingPosition,
    expanded: FloatingPosition,
    titlebar_inset: Pixels,
    palette: NumberPalette,
    focus: FocusHandle,
    minimize: Tween<f32>,
    last_minimized: Option<FloatingPosition>,
    resize: Option<Resize>,
    _window: [Subscription; 2],
}

impl EventEmitter<FloatingChanged> for PaneFloating {}

impl PaneFloating {
    pub fn new(
        title: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let resized = cx.observe_window_bounds(window, |this, window, cx| {
            if this
                .resize
                .as_ref()
                .is_some_and(|resize| resize.area != this.viewport(window).size)
            {
                this.cancel_resize(window, cx);
            }
        });
        let closed = on_gesture_window_closed(window, cx, |this, _| this.resize = None);
        Self {
            title: title.into(),
            content: None,
            position: FloatingPosition::default(),
            expanded: FloatingPosition::default(),
            titlebar_inset: px(0.),
            palette: NumberPalette::default(),
            focus: cx.focus_handle(),
            minimize: Tween::default(),
            last_minimized: None,
            resize: None,
            _window: [resized, closed],
        }
    }

    pub fn with_content<E: IntoElement>(
        mut self,
        content: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |window, cx| {
            content(window, cx).into_any_element()
        }));
        self
    }

    pub fn position(&self) -> FloatingPosition {
        self.position
    }

    /// Replace a persisted position. This supersedes any in-progress resize without emitting.
    pub fn set_position(
        &mut self,
        position: FloatingPosition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_resize(window, cx);
        if position.is_minimized() && self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        self.store(position);
        cx.notify();
    }

    pub fn set_titlebar_inset(
        &mut self,
        inset: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inset = inset.max(px(0.));
        if inset != self.titlebar_inset {
            self.cancel_resize(window, cx);
            self.titlebar_inset = inset;
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn cancel_resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(resize) = self.resize.take() {
            resize.capture.release(window);
            cx.notify();
        }
    }

    fn store(&mut self, position: FloatingPosition) {
        self.position = position;
        let (x, y) = position.axes();
        let (previous_x, previous_y) = self.expanded.axes();
        self.expanded = FloatingPosition::from_axes(x.restore(previous_x), y.restore(previous_y));
    }

    fn commit(&mut self, position: FloatingPosition, cx: &mut Context<Self>) {
        if self.position != position {
            self.store(position);
            cx.emit(FloatingChanged(position));
        }
        cx.notify();
    }

    fn viewport(&self, window: &Window) -> Bounds<Pixels> {
        let viewport = window.viewport_size();
        let top = self.titlebar_inset.min(viewport.height);
        Bounds::new(
            point(px(0.), top),
            size(viewport.width, viewport.height - top),
        )
    }

    fn sample(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(resize) = &mut self.resize else {
            return;
        };
        let (x, y) = self.position.axes();
        let delta = at - resize.origin;
        let next = FloatingPosition::from_axes(
            x.resize(resize.edge.0, delta.x, resize.area.width, resize.compact),
            y.resize(resize.edge.1, delta.y, resize.area.height, resize.compact),
        );
        if resize.preview != next {
            resize.preview = next;
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(resize) = &self.resize else { return };
        if event.button != MouseButton::Left {
            return;
        }
        if resize.capture.accepts_up(event, window) {
            self.sample(event.position, cx);
            let resize = self.resize.take().unwrap();
            resize.capture.release(window);
            self.commit(resize.preview, cx);
        } else {
            self.cancel_resize(window, cx);
        }
        cx.stop_propagation();
    }
}

impl Render for PaneFloating {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = StyleProfile::resolve(window, cx, self.palette);
        let themed = StyleProfile::active(window, cx).is_some();
        let viewport = self.viewport(window);
        let compact = style.metrics.button_height;
        let position = self
            .resize
            .as_ref()
            .map_or(self.position, |resize| resize.preview);
        let bounds = position.bounds(viewport, compact);
        let minimized = position.is_minimized();
        let restore_opacity = self
            .minimize
            .scalar(f32::from(minimized), Curve::Hover, window, cx);
        let body_opacity = 1. - restore_opacity;
        if minimized {
            self.last_minimized = Some(position);
        }
        let visible = bounds.size.width > px(0.) && bounds.size.height > px(0.);
        let view = cx.weak_entity();
        let ring = style.colors.ring;

        let body = visible.then(|| {
            let pad = if themed {
                style.metrics.dialog_padding
            } else {
                px(9.)
            };
            let title = div()
                .h(compact)
                .flex_none()
                .flex()
                .items_center()
                .px(pad)
                .border_b_1()
                .border_color(style.colors.border)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .truncate()
                .opacity(body_opacity)
                .child(self.title.clone());
            let pane = style.text(
                div()
                    .id("pane-floating")
                    .role(gpui::Role::Group)
                    .aria_label(self.title.clone())
                    .track_focus(&self.focus)
                    .when(self.resize.is_some(), |el| {
                        el.key_context("TweeqFloatingResize")
                    })
                    .relative()
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .occlude()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .rounded(style.metrics.dialog_radius)
                    .border_1()
                    .border_color(style.colors.border)
                    .bg(if restore_opacity == 1. {
                        style.colors.primary
                    } else {
                        style.colors.dialog
                    })
                    .children((restore_opacity > 0. && restore_opacity < 1.).then(|| {
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(style.metrics.dialog_radius)
                            .bg(style.colors.primary)
                            .opacity(restore_opacity)
                    }))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if this.resize.is_some() && event.keystroke.key == "escape" {
                            this.cancel_resize(window, cx);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    })),
            );
            let pane =
                if minimized {
                    pane.children((body_opacity > 0.).then(|| title.absolute().top_0().w_full()))
                        .child(
                            Button::new("floating-restore", "↗")
                                .render_with_style(
                                    &style,
                                    cx.listener(|this, _, window, cx| {
                                        if this.resize.is_none() {
                                            window.focus(&this.focus, cx);
                                            this.commit(this.expanded, cx);
                                        }
                                    }),
                                )
                                .aria_label(format!("Restore {}", self.title))
                                .size_full()
                                .opacity(restore_opacity),
                        )
                } else {
                    let content = self.content.as_ref().map(|content| content(window, cx));
                    pane.child(title)
                        .child(
                            div()
                                .id("floating-content")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .p(pad)
                                .opacity(body_opacity)
                                .children(content),
                        )
                        .children(self.last_minimized.filter(|_| restore_opacity > 0.).map(
                            |last| {
                                let glyph_bounds =
                                    last.bounds(viewport, compact).intersect(&bounds);
                                div()
                                    .absolute()
                                    .left(glyph_bounds.left() - bounds.left())
                                    .top(glyph_bounds.top() - bounds.top())
                                    .w(glyph_bounds.size.width)
                                    .h(glyph_bounds.size.height)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(style.colors.on_primary)
                                    .opacity(restore_opacity)
                                    .child("↗")
                            },
                        ))
                };

            deferred(
                anchored().position(bounds.origin).snap_to_window().child(
                    pane.child(
                        canvas(
                            move |measured, window, _| {
                                EDGES
                                    .into_iter()
                                    .filter_map(|edge| {
                                        let zone = edge.zone(position, measured)?;
                                        let hit = window.insert_hitbox(
                                            zone,
                                            HitboxBehavior::BlockMouseExceptScroll,
                                        );
                                        Some((edge, hit))
                                    })
                                    .collect::<Vec<_>>()
                            },
                            move |_, hits, window, _| {
                                for (edge, hit) in &hits {
                                    window.set_cursor_style(edge.cursor(), hit);
                                    if hit.is_hovered(window) {
                                        window.paint_quad(fill(hit.bounds, ring.opacity(0.65)));
                                    }
                                }
                                let hovered = hits.iter().any(|(_, hit)| hit.is_hovered(window));
                                let down_hits = hits.clone();
                                let down = view.clone();
                                window.on_mouse_event(
                                    move |event: &MouseDownEvent, phase, window, cx| {
                                        if phase != DispatchPhase::Bubble
                                            || event.button != MouseButton::Left
                                        {
                                            return;
                                        }
                                        let Some((edge, hit)) = down_hits
                                            .iter()
                                            .rev()
                                            .find(|(_, hit)| hit.is_hovered(window))
                                        else {
                                            return;
                                        };
                                        let _ = down.update(cx, |this, cx| {
                                            if this.resize.is_none()
                                                && let Some(capture) = DragCapture::begin(
                                                    hit.id,
                                                    window,
                                                    cx,
                                                    Self::cancel_resize,
                                                )
                                            {
                                                reserve_keys(
                                                    cx,
                                                    &["escape"],
                                                    "!(!TweeqFloatingResize)",
                                                );
                                                window.focus(&this.focus, cx);
                                                this.resize = Some(Resize {
                                                    capture,
                                                    edge: *edge,
                                                    origin: event.position,
                                                    area: viewport.size,
                                                    compact,
                                                    preview: this.position,
                                                });
                                                cx.notify();
                                            }
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        });
                                    },
                                );
                                let moving = view.clone();
                                window.on_mouse_event(
                                    move |event: &MouseMoveEvent, phase, window, cx| {
                                        if phase == DispatchPhase::Capture {
                                            if hovered
                                                != hits
                                                    .iter()
                                                    .any(|(_, hit)| hit.is_hovered(window))
                                            {
                                                window.refresh();
                                            }
                                            let _ = moving.update(cx, |this, cx| {
                                                if let Some(resize) = &this.resize {
                                                    if resize.capture.accepts_move(event, window) {
                                                        this.sample(event.position, cx);
                                                    } else {
                                                        this.cancel_resize(window, cx);
                                                    }
                                                    cx.stop_propagation();
                                                }
                                            });
                                        }
                                    },
                                );
                                window.on_mouse_event(
                                    move |event: &MouseUpEvent, phase, window, cx| {
                                        if phase == DispatchPhase::Capture {
                                            let _ = view.update(cx, |this, cx| {
                                                this.mouse_up(event, window, cx)
                                            });
                                        }
                                    },
                                );
                            },
                        )
                        .absolute()
                        .size_full(),
                    ),
                ),
            )
            .with_priority(1)
        });
        div().absolute().top_0().left_0().children(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        HitboxId, Hsla, Modifiers, TestAppContext, VisualTestContext, WindowBounds, WindowOptions,
        rgb,
    };

    #[test]
    fn minimizing_retires_body_focus_and_restoring_animates_the_host_body() {
        use FloatingDimension::{Minimized, Pixels as Extent};
        let cx = &mut TestAppContext::single();
        let (window, focus) = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(620.), px(520.)),
                ))),
                ..Default::default()
            };
            let focus = cx.focus_handle().tab_stop(true);
            let field = focus.clone();
            let window = cx
                .open_window(options, |window, cx| {
                    cx.new(|cx| {
                        PaneFloating::new("Pane", window, cx).with_content(move |_, _| {
                            div()
                                .id("field")
                                .track_focus(&field)
                                .h(px(40.))
                                .bg(rgb(0x264a72))
                        })
                    })
                })
                .unwrap();
            (window, focus)
        });
        let pane = cx.read(|cx| window.entity(cx).unwrap());
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, cx| {
            window.activate_window();
            window.focus(&focus, cx);
        });
        let compact = FloatingPosition::TopRight(Minimized, Extent(px(400.)));
        let set = |visual: &mut VisualTestContext, position| {
            visual.update(|window, cx| {
                pane.update(cx, |pane, cx| {
                    pane.set_position(position, window, cx);
                });
                window.draw(cx).clear(cx);
            });
        };
        let paint_alpha = |visual: &mut VisualTestContext, tint: Hsla| {
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                window
                    .painted_quads()
                    .into_iter()
                    .filter_map(|quad| quad.background.as_solid())
                    .find(|color| color.h == tint.h && color.s == tint.s && color.l == tint.l)
                    .map_or(0., |color| color.a)
            })
        };
        let body = rgb(0x264a72).into();
        assert_eq!(paint_alpha(&mut visual, body), 1.);
        set(&mut visual, compact);
        visual.update(|active, cx| {
            assert_eq!(pane.read(cx).position(), compact);
            assert!(!focus.is_rendered(active));
            assert!(pane.read(cx).focus.is_focused(active));
        });
        crate::motion::frame(&mut visual, 75);
        assert_eq!(paint_alpha(&mut visual, body), 0.);
        let primary = StyleProfile::tweeq(NumberPalette::default())
            .colors
            .primary
            .as_solid()
            .unwrap();
        let midpoint = paint_alpha(&mut visual, primary);
        assert!(midpoint > 0. && midpoint < 1.);
        crate::motion::frame(&mut visual, 75);
        assert_eq!(paint_alpha(&mut visual, primary), 1.);
        visual.simulate_click(point(px(610.), px(200.)), Modifiers::none());
        assert_eq!(
            cx.read(|cx| pane.read(cx).position()),
            FloatingPosition::default()
        );
        paint_alpha(&mut visual, body);
        crate::motion::frame(&mut visual, 75);
        let midpoint = paint_alpha(&mut visual, body);
        assert!(midpoint > 0. && midpoint < 1.);
        set(&mut visual, compact);
        assert_eq!(paint_alpha(&mut visual, body), 0.);
        crate::motion::frame(&mut visual, 150);
        assert_eq!(paint_alpha(&mut visual, primary), 1.);
    }

    #[test]
    fn free_edges_snap_at_twelve_pixels_and_detach_from_the_opposite_side() {
        use FloatingDimension::{Minimized, Pixels as Extent};
        let position = FloatingPosition::default();
        let viewport = Bounds::new(point(px(0.), px(40.)), size(px(620.), px(480.)));
        let bounds = position.bounds(viewport, px(24.));
        assert_eq!(
            bounds,
            Bounds::new(point(px(220.), px(40.)), size(px(400.), px(400.)))
        );
        assert!(Edge(1, 0).zone(position, bounds).is_none());
        assert!(Edge(0, -1).zone(position, bounds).is_none());
        let corner = Edge(-1, 1).zone(position, bounds).unwrap();
        assert_eq!(
            corner,
            Bounds::new(point(px(220.), px(434.)), size(px(6.), px(6.)))
        );
        let (x, y) = position.axes();
        let resize = |dx, dy| {
            FloatingPosition::from_axes(
                x.resize(-1, px(dx), px(620.), px(24.)),
                y.resize(1, px(dy), px(480.), px(24.)),
            )
        };
        assert_eq!(
            resize(-207., 0.),
            FloatingPosition::TopRight(Extent(px(607.)), Extent(px(400.)))
        );
        assert_eq!(resize(-208., 0.), FloatingPosition::Top(Extent(px(400.))));
        assert_eq!(
            resize(0., 67.),
            FloatingPosition::TopRight(Extent(px(400.)), Extent(px(467.)))
        );
        assert_eq!(resize(0., 68.), FloatingPosition::Right(Extent(px(400.))));
        assert_eq!(
            resize(309., 0.),
            FloatingPosition::TopRight(Extent(px(91.)), Extent(px(400.)))
        );
        assert_eq!(
            resize(310., 0.),
            FloatingPosition::TopRight(Minimized, Extent(px(400.)))
        );

        let (x, y) = FloatingPosition::Top(Extent(px(400.))).axes();
        for (edge, delta, expected) in [
            (
                -1,
                13.,
                FloatingPosition::TopRight(Extent(px(607.)), Extent(px(400.))),
            ),
            (
                1,
                -13.,
                FloatingPosition::TopLeft(Extent(px(607.)), Extent(px(400.))),
            ),
        ] {
            assert_eq!(
                FloatingPosition::from_axes(x.resize(edge, px(delta), px(620.), px(24.)), y),
                expected
            );
        }
    }

    #[test]
    fn resize_commits_one_corner_gesture_and_cancels_without_replacing_external_state() {
        use FloatingDimension::Pixels as Extent;
        let cx = &mut TestAppContext::single();
        let (window, pane, events, _subscription) = cx.update(|cx| {
            let handle = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(px(0.), px(0.)),
                            size(px(620.), px(520.)),
                        ))),
                        ..Default::default()
                    },
                    |window, cx| cx.new(|cx| PaneFloating::new("Pane", window, cx)),
                )
                .unwrap();
            let pane = handle.entity(cx).unwrap();
            let events = cx.new(|_| Vec::new());
            let sub = events.update(cx, |_, cx| {
                cx.subscribe(&pane, |events, _, event, _| events.push(event.0))
            });
            (handle, pane, events, sub)
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let origin = point(px(220.), px(440.));
        let end = point(px(11.), px(508.));
        let start = |visual: &mut VisualTestContext, owned| {
            visual.update(|window, cx| {
                pane.update(cx, |pane, cx| {
                    window.activate_window();
                    window.focus(&pane.focus, cx);
                    pane.set_titlebar_inset(px(40.), window, cx);
                    pane.set_position(FloatingPosition::default(), window, cx);
                    pane.resize = Some(Resize {
                        capture: DragCapture::simulated_release(
                            HitboxId::placeholder(),
                            None,
                            owned,
                            window,
                        ),
                        edge: Edge(-1, 1),
                        origin,
                        area: pane.viewport(window).size,
                        compact: px(24.),
                        preview: pane.position,
                    });
                    pane.sample(end, cx);
                    assert_eq!(
                        pane.resize.as_ref().unwrap().preview,
                        FloatingPosition::Maximized
                    );
                    assert_eq!(pane.position(), FloatingPosition::default());
                })
            });
            visual.run_until_parked();
        };
        let release = |visual: &mut VisualTestContext| {
            visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
            visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        };
        start(&mut visual, true);
        release(&mut visual);
        assert_eq!(
            cx.read(|cx| pane.read(cx).position()),
            FloatingPosition::Maximized
        );
        start(&mut visual, false);
        release(&mut visual);
        assert_eq!(
            cx.read(|cx| pane.read(cx).position()),
            FloatingPosition::default()
        );
        start(&mut visual, true);
        visual.simulate_keystrokes("escape");
        release(&mut visual);
        assert_eq!(
            cx.read(|cx| pane.read(cx).position()),
            FloatingPosition::default()
        );
        start(&mut visual, true);
        let external = FloatingPosition::Bottom(Extent(px(133.)));
        visual.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.set_position(external, window, cx))
        });
        release(&mut visual);
        cx.read(|cx| {
            assert_eq!(pane.read(cx).position(), external);
            assert_eq!(events.read(cx).as_slice(), [FloatingPosition::Maximized]);
        });
        assert_eq!(
            Axis::Far(Extent(px(400.)))
                .resize(-1, px(310.), px(620.), px(24.))
                .extent(px(620.), px(24.)),
            px(24.)
        );
    }
}

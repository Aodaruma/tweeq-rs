use gpui::{
    Anchor, AnyElement, App, AvailableSpace, Bounds, ElementId, IntoElement, KeyDownEvent,
    MouseDownEvent, Pixels, Point, Window, anchored, canvas, deferred, div, point, prelude::*, px,
    size,
};

use crate::motion::{Curve, Tween};

pub(crate) fn entrance(tween: &mut Tween<f32>, window: &Window, cx: &App) -> f32 {
    if tween.target().is_none() {
        tween.scalar(0., Curve::EaseOut, window, cx);
    }
    tween.scalar(1., Curve::EaseOut, window, cx)
}

/// Mount on a trigger so a deferred popup cannot receive input once its trigger is clipped.
pub(crate) fn at_visible_anchor(
    mut layer: AnyElement,
    on_clipped: impl FnOnce(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            if bounds.size.width > px(0.)
                && bounds.size.height > px(0.)
                && window.content_mask().bounds.intersects(&bounds)
            {
                layer.prepaint_as_root(
                    Point::default(),
                    size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                    window,
                    cx,
                );
            } else {
                window.defer(cx, on_clipped);
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[derive(Clone, Copy)]
pub enum PopoverPlacement {
    Top,
    BottomStart,
    BottomEnd,
    Bottom,
    Left,
    Right,
    /// An already resolved position in window coordinates (for an overlapping menu).
    At(Point<Pixels>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverDismiss {
    Outside,
    Escape,
}

/// A controlled layer. Render it while open, updating `reference` when the anchor moves.
pub struct Popover {
    reference: Bounds<Pixels>,
    placement: PopoverPlacement,
    gap: Pixels,
    priority: usize,
    opacity: f32,
}

impl Popover {
    pub fn new(reference: Bounds<Pixels>, placement: PopoverPlacement) -> Self {
        Self {
            reference,
            placement,
            gap: px(0.),
            priority: 1,
            opacity: 1.,
        }
    }

    pub fn with_gap(mut self, gap: Pixels) -> Self {
        self.gap = gap;
        self
    }

    pub fn with_priority(mut self, priority: usize) -> Self {
        self.priority = priority;
        self
    }

    /// Fade only the paint; the owner's lifetime, geometry and input are unchanged.
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0., 1.);
        self
    }

    /// Position a layer without owning focus, mouse events, or dismissal.
    pub fn layer(self, contents: impl IntoElement) -> impl IntoElement {
        let frame = anchored().snap_to_window();
        let padding = if matches!(self.placement, PopoverPlacement::At(_)) {
            px(0.)
        } else {
            px(8.)
        };
        // Fit the transparent gutter with the content, keeping real margins even
        // when the natural position is technically inside the window.
        let gap = self.gap - padding;
        let frame = match self.placement {
            PopoverPlacement::Top => frame
                .anchor(Anchor::BottomCenter)
                .attach(self.reference, Anchor::TopCenter)
                .offset(point(px(0.), -gap)),
            PopoverPlacement::BottomStart => frame
                .attach(self.reference, Anchor::BottomLeft)
                .offset(point(-padding, gap)),
            PopoverPlacement::BottomEnd => frame
                .anchor(Anchor::TopRight)
                .attach(self.reference, Anchor::BottomRight)
                .offset(point(padding, gap)),
            PopoverPlacement::Bottom => frame
                .anchor(Anchor::TopCenter)
                .attach(self.reference, Anchor::BottomCenter)
                .offset(point(px(0.), gap)),
            PopoverPlacement::Left => frame
                .anchor(Anchor::RightCenter)
                .attach(self.reference, Anchor::LeftCenter)
                .offset(point(-gap, px(0.))),
            PopoverPlacement::Right => frame
                .anchor(Anchor::LeftCenter)
                .attach(self.reference, Anchor::RightCenter)
                .offset(point(gap, px(0.))),
            PopoverPlacement::At(point) => frame.position(point),
        };
        deferred(
            frame.child(
                div()
                    .p(padding)
                    .when(self.opacity < 1., |el| el.opacity(self.opacity))
                    .child(contents),
            ),
        )
        .with_priority(self.priority)
    }

    /// A popover that contains pointer input and lets its owner decide how to dismiss it.
    /// Escape is delivered here when focus is in the popup; a focused trigger handles its own Escape.
    pub fn light(
        self,
        id: impl Into<ElementId>,
        contents: impl IntoElement,
        dismiss: impl Fn(PopoverDismiss, &mut Window, &mut App) + Clone + 'static,
    ) -> impl IntoElement {
        let reference = self.reference;
        let outside = dismiss.clone();
        self.layer(
            div()
                .id(id)
                .occlude()
                .on_mouse_down_out(move |event: &MouseDownEvent, window, cx| {
                    if !reference.contains(&event.position) {
                        outside(PopoverDismiss::Outside, window, cx);
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        dismiss(PopoverDismiss::Escape, window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                })
                .child(contents),
        )
    }
}

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Corners, Div, Element, ElementId, FocusHandle, FontWeight,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, PathBuilder, Pixels, Role,
    SharedString, Stateful, Styled, Window, canvas, div, point, prelude::*, px,
};

use crate::motion::{Curve, Tween};
use crate::style::{CONNECTED, CONTROL, RELATED};
use crate::{NumberPalette, StyleProfile};

#[derive(Clone, Copy, Default)]
pub enum GroupAxis {
    #[default]
    Horizontal,
    Vertical,
}

/// Position supplied to a widget by [`input_group`], to round only the group's outside corners.
#[derive(Clone, Copy, Default)]
pub enum GroupPosition {
    #[default]
    Only,
    Leading(GroupAxis),
    Middle,
    Trailing(GroupAxis),
}

impl GroupPosition {
    pub(crate) fn corners_at(self, radius: Pixels) -> Corners<Pixels> {
        let (top_left, top_right, bottom_left, bottom_right) = match self {
            Self::Only => (true, true, true, true),
            Self::Leading(GroupAxis::Horizontal) => (true, false, true, false),
            Self::Leading(GroupAxis::Vertical) => (true, true, false, false),
            Self::Middle => (false, false, false, false),
            Self::Trailing(GroupAxis::Horizontal) => (false, true, false, true),
            Self::Trailing(GroupAxis::Vertical) => (false, false, true, true),
        };
        let radius = |round| if round { radius } else { px(0.) };
        Corners {
            top_left: radius(top_left),
            top_right: radius(top_right),
            bottom_left: radius(bottom_left),
            bottom_right: radius(bottom_right),
        }
    }

    pub(crate) fn style_at<E: Styled>(self, element: E, radius: Pixels) -> E {
        let corners = self.corners_at(radius);
        element
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
    }
}

/// Connect inputs while letting each child size and retain its own focus behavior.
pub fn input_group<E: IntoElement>(
    axis: GroupAxis,
    count: usize,
    mut child: impl FnMut(usize, GroupPosition) -> E,
) -> Div {
    div()
        .flex()
        .min_w_0()
        .gap(CONNECTED)
        .when(matches!(axis, GroupAxis::Vertical), |el| el.flex_col())
        .children((0..count).map(|index| {
            let position = if count == 1 {
                GroupPosition::Only
            } else if index == 0 {
                GroupPosition::Leading(axis)
            } else if index + 1 == count {
                GroupPosition::Trailing(axis)
            } else {
                GroupPosition::Middle
            };
            child(index, position)
        }))
}

/// A parameter label and a shrinkable value slot aligned to the same row.
pub fn parameter_row(
    label: impl Into<SharedString>,
    label_width: Pixels,
    value_width: Pixels,
    value: impl IntoElement,
    palette: NumberPalette,
) -> Div {
    parameter_row_with_style(
        label,
        label_width,
        value_width,
        value,
        &StyleProfile::tweeq(palette),
    )
}

pub fn parameter_row_with_style(
    label: impl Into<SharedString>,
    label_width: Pixels,
    value_width: Pixels,
    value: impl IntoElement,
    style: &StyleProfile,
) -> Div {
    div()
        .flex()
        .items_start()
        .gap(style.metrics.gap)
        .w_full()
        .child(
            style
                .text(
                    div()
                        .w(label_width)
                        .h(style.metrics.input_height)
                        .flex_none()
                        .flex()
                        .items_center(),
                )
                .text_color(style.colors.muted)
                .child(div().w_full().min_w_0().truncate().child(label.into())),
        )
        .child(div().w(value_width).min_w_0().child(value))
}

/// A 24px heading spanning the two columns of a parameter panel.
pub fn parameter_heading(
    label: impl IntoElement,
    right: Option<AnyElement>,
    palette: NumberPalette,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(RELATED)
        .w_full()
        .h(CONTROL)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(palette.foreground)
                .child(label),
        )
        .children(right)
}

/// A controlled disclosure group. Its rows share the containing panel's value column.
pub fn parameter_group<E: IntoElement>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    expanded: bool,
    right: Option<AnyElement>,
    rows: impl IntoIterator<Item = E>,
    palette: NumberPalette,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let label = label.into();
    let heading = div()
        .id("heading")
        .role(Role::Button)
        .aria_expanded(expanded)
        .aria_label(label.clone())
        .h(CONTROL)
        .flex()
        .items_center()
        .gap(px(3.))
        .text_color(palette.muted())
        .cursor_pointer()
        .hover(move |el| el.text_color(palette.foreground))
        .focus(move |el| el.text_color(palette.focus))
        .on_click(toggle);
    div().flex().flex_col().w_full().child(ParameterGroup {
        id: id.into(),
        expanded,
        palette,
        label,
        children: Some((
            heading,
            right.filter(|_| expanded),
            expanded.then(|| {
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(RELATED)
                    .children(rows)
            }),
        )),
    })
}

struct GroupMotion {
    disclosure: Tween<f32>,
    natural_height: Rc<Cell<Pixels>>,
    scope: FocusHandle,
    heading: FocusHandle,
}

struct ParameterGroup {
    id: ElementId,
    expanded: bool,
    palette: NumberPalette,
    label: SharedString,
    children: Option<(Stateful<Div>, Option<AnyElement>, Option<Div>)>,
}

impl Element for ParameterGroup {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let mut group = window.with_element_state(id.unwrap(), |state, window| {
            let mut state = state.unwrap_or_else(|| GroupMotion {
                disclosure: Tween::default(),
                natural_height: Rc::default(),
                scope: cx.focus_handle(),
                heading: cx.focus_handle().tab_stop(true),
            });
            if !self.expanded
                && state.disclosure.target() == Some(1.)
                && state.scope.contains_focused(window, cx)
                && !state.heading.is_focused(window)
            {
                let previous = window.focused(cx);
                let heading = state.heading.clone();
                window.defer(cx, move |window, cx| {
                    if window.focused(cx) == previous && heading.is_rendered(window) {
                        window.focus(&heading, cx);
                    }
                });
            }
            let progress =
                state
                    .disclosure
                    .scalar(f32::from(self.expanded), Curve::Ease, window, cx);
            let (heading, right, rows) = self.children.take().unwrap();
            let heading = heading
                .track_focus(&state.heading)
                .child(group_chevron(progress))
                .child(div().truncate().child(self.label.clone()));
            let mut group = div()
                .id("parameter-group-scope")
                .track_focus(&state.scope)
                .flex()
                .flex_col()
                .w_full()
                .child(parameter_heading(heading, right, self.palette));
            let natural_height = state.natural_height.clone();
            let height = (natural_height.get() + RELATED) * progress;
            if let Some(rows) = rows {
                group = group.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .pt(RELATED * progress)
                        .when(progress < 1., |el| el.h(height).overflow_hidden())
                        .child(rows)
                        .on_children_prepainted(move |bounds, _, _| {
                            natural_height.set(bounds[0].size.height);
                        }),
                );
            } else if height > px(0.) {
                // Remove interactive descendants at collapse; only their layout extent animates out.
                group = group.child(div().h(height).flex_none());
            }
            (group.into_any_element(), state)
        });
        (group.request_layout(window, cx), group)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        group: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        group.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        group: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        group.paint(window, cx);
    }
}

fn group_chevron(progress: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let (sin, cos) = ((progress - 1.) * std::f32::consts::FRAC_PI_2).sin_cos();
            let center = bounds.center();
            let rotate =
                |x: f32, y: f32| center + point(px(x * cos - y * sin), px(x * sin + y * cos));
            let mut path = PathBuilder::stroke(px(1.25));
            path.move_to(rotate(-3., -1.5));
            path.line_to(rotate(0., 1.5));
            path.line_to(rotate(3., -1.5));
            if let Ok(path) = path.build() {
                window.paint_path(path, window.text_style().color);
            }
        },
    )
    .size(px(12.))
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{motion::frame, style::RADIUS};
    use gpui::{Hsla, TestAppContext, VisualTestContext, WindowOptions, rgb};

    #[test]
    fn a_group_preserves_only_its_outer_corners_on_either_axis() {
        let leading = GroupPosition::Leading(GroupAxis::Horizontal).corners_at(RADIUS);
        assert_eq!(
            (leading.top_left, leading.top_right, leading.bottom_left),
            (RADIUS, px(0.), RADIUS)
        );
        let trailing = GroupPosition::Trailing(GroupAxis::Vertical).corners_at(RADIUS);
        assert_eq!(
            (trailing.top_right, trailing.bottom_right),
            (px(0.), RADIUS)
        );
    }

    struct GroupHost {
        expanded: bool,
        child_focus: FocusHandle,
    }

    impl Render for GroupHost {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .child(parameter_group(
                    "group",
                    "Rows",
                    self.expanded,
                    Some(
                        div()
                            .w(px(10.))
                            .h(px(10.))
                            .bg(rgb(0x452b19))
                            .into_any_element(),
                    ),
                    [div()
                        .id("row")
                        .track_focus(&self.child_focus)
                        .flex_none()
                        .h(px(60.))
                        .bg(rgb(0x243859))],
                    NumberPalette::default(),
                    cx.listener(|this, _, _, cx| {
                        this.expanded = !this.expanded;
                        cx.notify();
                    }),
                ))
                .child(div().h(px(10.)).bg(rgb(0x215b30)))
        }
    }

    #[test]
    fn group_animates_real_rows_and_gap_then_releases_clip_and_restores_focus() {
        let cx = &mut TestAppContext::single();
        let window = cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |_, cx| {
                cx.new(|cx| GroupHost {
                    expanded: false,
                    child_focus: cx.focus_handle().tab_stop(true),
                })
            })
            .unwrap()
        });
        let host = cx.read(|cx| window.entity(cx).unwrap());
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, _| window.activate_window());
        visual.run_until_parked();
        let set = |visual: &mut VisualTestContext, expanded| {
            visual.update(|window, cx| {
                host.update(cx, |host, cx| {
                    host.expanded = expanded;
                    cx.notify();
                });
                window.draw(cx).clear(cx);
            });
        };
        let rect = |visual: &mut VisualTestContext, tint| {
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                let tint: Hsla = rgb(tint).into();
                let scale = window.scale_factor();
                window.painted_quads().into_iter().find_map(|quad| {
                    (quad.background == tint.into()).then_some((
                        quad.bounds.top().as_f32() / scale,
                        quad.content_mask.bounds.bottom().as_f32() / scale,
                    ))
                })
            })
        };
        let baseline = rect(&mut visual, 0x215b30).unwrap().0;
        assert_eq!(baseline, f32::from(CONTROL));
        assert!(rect(&mut visual, 0x452b19).is_none());
        set(&mut visual, true);
        frame(&mut visual, 75);
        let middle = rect(&mut visual, 0x215b30).unwrap().0;
        let mid_row = rect(&mut visual, 0x243859).unwrap();
        assert!(baseline < mid_row.0 && mid_row.0 < baseline + f32::from(RELATED));
        assert_eq!(mid_row.1, middle);
        frame(&mut visual, 75);
        let open = rect(&mut visual, 0x215b30).unwrap().0;
        let open_row = rect(&mut visual, 0x243859).unwrap();
        assert_eq!(open, baseline + f32::from(RELATED) + 60.);
        assert!(middle < open && open < open_row.1);
        visual.update(|window, cx| {
            let focus = host.read(cx).child_focus.clone();
            window.focus(&focus, cx);
        });
        set(&mut visual, false);
        visual.run_until_parked();
        visual.update(|window, cx| {
            assert!(!host.read(cx).child_focus.is_rendered(window));
            assert!(
                window
                    .focused(cx)
                    .is_some_and(|focus| focus.is_rendered(window))
            );
        });
        frame(&mut visual, 75);
        let closing = rect(&mut visual, 0x215b30).unwrap().0;
        assert!(baseline < closing && closing < open);
        set(&mut visual, true);
        assert_eq!(rect(&mut visual, 0x215b30).unwrap().0, closing);
        frame(&mut visual, 150);
        assert_eq!(rect(&mut visual, 0x215b30).unwrap().0, open);
        set(&mut visual, false);
        frame(&mut visual, 150);
        assert_eq!(rect(&mut visual, 0x215b30).unwrap().0, baseline);
    }
}

use gpui::{
    Bounds, Modifiers, Pixels, Point, Window, canvas, deferred, div, fill, point, prelude::*, px,
    quad, size,
};
use tweeq_core::{NumberConstraints, translate_delta};

use crate::{
    NumberPalette, StyleProfile,
    relative_motion::DragKeys,
    style::{CONTROL, digits},
};

const GRID: Pixels = px(300.);

#[derive(Clone, Copy, Default)]
pub(crate) struct TranslateKeys {
    pub(crate) shift: bool,
    pub(crate) alt: bool,
    pub(crate) axes: [bool; 2],
}

impl TranslateKeys {
    pub(crate) fn read(modifiers: Modifiers, keys: DragKeys) -> Self {
        Self {
            shift: modifiers.shift,
            alt: modifiers.alt,
            axes: [keys.held(b'X'), keys.held(b'Y')],
        }
    }

    pub(crate) fn grid_scale(self) -> f32 {
        if self.shift {
            0.5
        } else if self.alt {
            4.
        } else {
            2.
        }
    }
}

pub(crate) fn translated(
    current: [f64; 2],
    motion: [f64; 2],
    keys: TranslateKeys,
    constraints: &[NumberConstraints],
) -> [f64; 2] {
    let delta = translate_delta(motion, keys.shift, keys.alt, keys.axes);
    std::array::from_fn(|axis| {
        if delta[axis] == 0. {
            return current[axis];
        }
        let candidate = current[axis] + delta[axis];
        let bounded = constraints[axis].validate(candidate, false).value;
        if bounded.is_finite() {
            bounded
        } else {
            current[axis]
        }
    })
}

fn dot(window: &mut Window, center: Point<Pixels>, radius: Pixels, color: gpui::Hsla) {
    window.paint_quad(quad(
        Bounds::new(
            center - point(radius, radius),
            size(radius * 2., radius * 2.),
        ),
        radius,
        color,
        px(0.),
        color,
        gpui::BorderStyle::Solid,
    ));
}

pub(crate) fn paint_grid_icon(bounds: Bounds<Pixels>, window: &mut Window, color: gpui::Hsla) {
    for x in [-5., 0., 5.] {
        for y in [-5., 0., 5.] {
            dot(
                window,
                bounds.center() + point(px(x), px(y)),
                px(1.2),
                color,
            );
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct OverlayFrame {
    pub(crate) anchor: Bounds<Pixels>,
    pub(crate) value: [f64; 2],
    pub(crate) keys: TranslateKeys,
    pub(crate) grid_scale: f32,
}

pub(crate) fn overlay(
    frame: OverlayFrame,
    constraints: [NumberConstraints; 2],
    palette: NumberPalette,
    style: &StyleProfile,
    reveal: f32,
) -> impl IntoElement {
    let OverlayFrame {
        anchor,
        value,
        keys,
        ..
    } = frame;
    // Paint in window coordinates so a viewport edge clips the grid without shifting it.
    let grid = deferred(canvas(
        |_, _, _| (),
        move |_, (), window, _| paint_overlay(frame, constraints, palette, reveal, window),
    ))
    .with_priority(2);
    let scale = 0.5 + reveal * 0.5;
    let (text_size, line_height) = if style.surface_shadow.is_none() {
        (px(11.), px(15.))
    } else {
        (style.text_size, style.line_height)
    };
    let label_height = line_height + px(8.);
    let label = crate::Popover::new(anchor, crate::PopoverPlacement::Top)
        .with_gap(px(5.) * reveal + label_height * (1. - scale) / 2.)
        .with_priority(3)
        .layer(
            style
                .text(
                    div()
                        .debug_selector(|| "translate-readout".into())
                        .rounded(style.metrics.popover_radius * scale)
                        .border_1()
                        .border_color(style.colors.border)
                        .bg(style.colors.popover)
                        .px(px(7.) * scale)
                        .py(px(3.) * scale)
                        .flex()
                        .gap(px(6.) * scale)
                        .font_features(digits()),
                )
                .text_size(text_size * scale)
                .line_height(line_height * scale)
                .opacity(reveal)
                .text_color(style.colors.popover_text)
                .child(div().text_color(style.colors.muted).child("X"))
                .child(overlay_label(value[0], keys))
                .child(div().text_color(style.colors.muted).child("Y"))
                .child(overlay_label(value[1], keys)),
        );
    div().absolute().top_0().left_0().child(grid).child(label)
}

fn overlay_label(value: f64, keys: TranslateKeys) -> String {
    let precision = usize::from(keys.alt && !keys.shift);
    let text = format!("{value:.precision$}");
    if matches!(text.as_str(), "-0" | "-0.0") {
        text[1..].into()
    } else {
        text
    }
}

fn paint_overlay(
    frame: OverlayFrame,
    constraints: [NumberConstraints; 2],
    palette: NumberPalette,
    reveal: f32,
    window: &mut Window,
) {
    let OverlayFrame {
        anchor,
        value,
        keys,
        grid_scale: scale,
    } = frame;
    let spacing = 10. * scale;
    let center = anchor.center();
    let at = |x, y| center + point(px(x) * reveal, px(y) * reveal);
    let extent = GRID * reveal;
    let stroke = px(1.) * reveal;
    let half = f32::from(GRID / 2.);
    let offset = value.map(|value| (value.rem_euclid(10.) as f32) * scale);
    let count = (half / spacing).ceil() as i32 + 1;
    for col in -count..=count {
        for row in -count..=count {
            let x = col as f32 * spacing - offset[0];
            let y = row as f32 * spacing - offset[1];
            let opacity = ((1. - x.hypot(y) / half) * 2.).clamp(0., 1.) * 0.43;
            if opacity > 0. {
                dot(window, at(x, y), stroke, palette.muted().opacity(opacity));
            }
        }
    }
    for (axis, constrained) in keys.axes.into_iter().enumerate() {
        if constrained {
            let line = if axis == 0 {
                Bounds::new(
                    point(center.x - extent / 2., center.y - stroke / 2.),
                    size(extent, stroke),
                )
            } else {
                Bounds::new(
                    point(center.x - stroke / 2., center.y - extent / 2.),
                    size(stroke, extent),
                )
            };
            window.paint_quad(fill(line, palette.focus.opacity(0.9)));
        }
        for limit in [constraints[axis].min, constraints[axis].max]
            .into_iter()
            .flatten()
            .filter(|limit| limit.is_finite())
        {
            let offset = (limit - value[axis]) * f64::from(scale);
            if offset.abs() <= f64::from(half) {
                let offset = px(offset as f32) * reveal;
                let line = if axis == 0 {
                    Bounds::new(
                        point(center.x + offset, center.y - extent / 2.),
                        size(stroke, extent),
                    )
                } else {
                    Bounds::new(
                        point(center.x - extent / 2., center.y + offset),
                        size(extent, stroke),
                    )
                };
                window.paint_quad(fill(line, palette.focus.opacity(0.25)));
            }
        }
    }
    dot(window, center, CONTROL / 12. * reveal, palette.focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readout_rounds_for_the_gesture_speed_without_changing_the_coordinate() {
        let value = 42.087;
        assert_eq!(overlay_label(value, TranslateKeys::default()), "42");
        let fine = TranslateKeys {
            alt: true,
            ..Default::default()
        };
        assert_eq!(overlay_label(value, fine), "42.1");
        assert_eq!(overlay_label(-0.001, fine), "0.0");
        assert_eq!(
            translated(
                [value, 0.],
                [0., 0.],
                fine,
                &[NumberConstraints::default(); 2]
            )[0],
            value
        );
    }

    #[test]
    fn modifiers_scale_only_the_current_translation_sample() {
        let start = [10., 20.];
        let constraints = [NumberConstraints::default(); 2];
        let x = TranslateKeys {
            axes: [true, false],
            ..Default::default()
        };
        let fast = TranslateKeys {
            shift: true,
            alt: true,
            ..x
        };
        let fine = TranslateKeys { alt: true, ..x };
        let y = TranslateKeys {
            axes: [false, true],
            ..x
        };
        for (keys, expected) in [
            (TranslateKeys::default(), [20., 26.]),
            (x, [20., 20.]),
            (fast, [60., 20.]),
            (fine, [11., 20.]),
            (y, [10., 26.]),
            (TranslateKeys { shift: true, ..y }, [10., 50.]),
            (TranslateKeys { alt: true, ..y }, [10., 20.6]),
        ] {
            assert_eq!(translated(start, [10., 6.], keys, &constraints), expected);
        }
        let mut current = translated(start, [10., 6.], TranslateKeys::default(), &constraints);
        current = translated(current, [-2., 3.], fast, &constraints);
        assert_eq!(current, [10., 26.]);
        assert_eq!(
            translated(current, [10., 6.], fine, &constraints),
            [11., 26.]
        );
    }

    #[test]
    fn translate_clamps_each_sample_without_storing_edge_overshoot() {
        let constraints = [
            NumberConstraints {
                max: Some(15.),
                ..Default::default()
            },
            NumberConstraints {
                min: Some(18.),
                step: Some(5.),
                ..Default::default()
            },
        ];
        let keys = TranslateKeys::default();
        let bounded = translated([10., 20.], [100., -20.], keys, &constraints);
        assert_eq!(bounded, [15., 18.]);
        assert_eq!(
            translated(bounded, [-2., 1.], keys, &constraints),
            [13., 19.]
        );
    }
}

use std::{
    f32::consts::{FRAC_PI_2, TAU},
    time::{Duration, Instant},
};

use gpui::{
    Context, EventEmitter, IntoElement, Render, SharedString, Transformation, Window, prelude::*,
    radians, svg,
};

use crate::{Button, NumberPalette, StyleProfile};

const TURN: Duration = Duration::from_millis(300);

/// A request for the host to generate a value. The die face is purely decorative.
pub struct ShuffleAction;

/// A square action button. The current value, generator, and history belong to the host.
pub struct Shuffle {
    label: SharedString,
    icon: Option<SharedString>,
    disabled: bool,
    palette: NumberPalette,
    face: String,
    turn: Option<(Instant, f32)>,
    target: f32,
}

impl EventEmitter<ShuffleAction> for Shuffle {}

impl Shuffle {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            disabled: false,
            palette: NumberPalette::default(),
            face: dice(3),
            turn: None,
            target: 0.,
        }
    }

    /// Use an SVG asset from the host's GPUI asset source in place of the die.
    pub fn with_icon(mut self, asset: impl Into<SharedString>) -> Self {
        self.icon = Some(asset.into());
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    fn angle(&self, now: Instant) -> f32 {
        self.turn.map_or(self.target, |(start, initial)| {
            let fraction = (now.duration_since(start).as_secs_f32() / TURN.as_secs_f32()).min(1.);
            initial + (self.target - initial) * (1. - (1. - fraction).powi(3))
        })
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let now = cx.background_executor().now();
        let angle = self.angle(now);
        let initial = angle.rem_euclid(TAU);
        self.target = initial + (self.target - angle) + FRAC_PI_2;
        self.turn = (!cx.reduce_motion()).then_some((now, initial));
        self.face = dice(fastrand::u8(1..=6));
        cx.emit(ShuffleAction);
        cx.notify();
    }
}

impl Render for Shuffle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        if self
            .turn
            .is_some_and(|(start, _)| now.duration_since(start) < TURN)
            && !cx.reduce_motion()
        {
            window.request_animation_frame();
        } else {
            self.turn = None;
        }
        let icon = match &self.icon {
            Some(path) => svg().path(path.clone()),
            None => svg().data(self.face.as_bytes()),
        };
        let style = StyleProfile::resolve(window, cx, self.palette);
        let button = style.metrics.button_height;
        let icon_size = if self.icon.is_some() && StyleProfile::active(window, cx).is_some() {
            style.text_size
        } else {
            button
        };
        Button::new("shuffle", "")
            .with_disabled(self.disabled)
            .render_with_style(&style, cx.listener(|this, _, _, cx| this.activate(cx)))
            .aria_label(self.label.clone())
            .size(button)
            .child(
                icon.size(icon_size)
                    .text_color(style.colors.on_primary)
                    .with_transformation(Transformation::rotate(radians(self.angle(now)))),
            )
    }
}

fn dice(face: u8) -> String {
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="4.5" y="4.5" width="15" height="15" rx="3" fill="none" stroke="black"/>"#,
    );
    let mut pip = |x, y| {
        use std::fmt::Write as _;
        let _ = write!(svg, r#"<circle cx="{x}" cy="{y}" r="1"/>"#);
    };
    if face % 2 == 1 {
        pip(12, 12);
    }
    if face >= 2 {
        pip(8, 16);
        pip(16, 8);
    }
    if face >= 4 {
        pip(8, 8);
        pip(16, 16);
    }
    if face == 6 {
        pip(8, 12);
        pip(16, 12);
    }
    svg.push_str("</svg>");
    svg
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowOptions, point, px};

    use super::*;

    #[test]
    fn each_face_has_the_matching_number_of_pips() {
        for face in 1..=6 {
            assert_eq!(dice(face).matches("<circle").count(), usize::from(face));
        }
    }

    #[test]
    fn click_requests_one_action_and_disabled_click_requests_none() {
        let cx = &mut TestAppContext::single();
        for disabled in [false, true] {
            let (window, host, _subscription) = cx.update(|cx| {
                let window = cx
                    .open_window(WindowOptions::default(), |_, cx| {
                        cx.new(|_| Shuffle::new("Shuffle").with_disabled(disabled))
                    })
                    .unwrap();
                let view = window.entity(cx).unwrap();
                let host = cx.new(|_| 0);
                let subscription = host.update(cx, |_, cx| {
                    cx.subscribe(&view, |count, _, _, _| *count += 1)
                });
                (window, host, subscription)
            });
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.update(|window, cx| window.draw(cx).clear(cx));
            visual.simulate_click(point(px(12.), px(12.)), Modifiers::none());
            cx.read(|cx| assert_eq!(*host.read(cx), i32::from(!disabled)));
            visual.update(|window, cx| {
                let mut profile = StyleProfile::tweeq(NumberPalette::default());
                profile.metrics.button_height = px(32.);
                StyleProfile::apply(window, cx, Some(profile));
                window.draw(cx).clear(cx);
            });
            visual.simulate_click(point(px(29.), px(16.)), Modifiers::none());
            cx.read(|cx| assert_eq!(*host.read(cx), 2 * i32::from(!disabled)));
        }
    }
}

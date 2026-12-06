use std::time::{Duration, Instant};

use gpui::{App, Background, Hsla, Rgba, Window};

#[derive(Clone, Copy)]
pub(crate) enum Curve {
    Active,
    Hover,
    Ease,
    EaseOut,
    GridZoom,
}

impl Curve {
    fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Active | Self::EaseOut => 64,
            Self::Hover | Self::Ease => 150,
            Self::GridZoom => 200,
        })
    }

    pub(crate) fn progress(self, time: f32) -> f32 {
        if time <= 0. || time >= 1. {
            return time.clamp(0., 1.);
        }
        let (x1, y1, x2) = match self {
            Self::Active | Self::Hover => (0.4, 0., 0.2),
            Self::Ease => (0.25, 0.1, 0.25),
            Self::EaseOut => (0., 0., 0.58),
            // InputTranslate retains 60% of the distance per frame at 60 Hz.
            Self::GridZoom => return 1. - 0.6_f32.powf(time * 12.),
        };
        let bezier = |t: f32, a, b| {
            let u = 1. - t;
            3. * u * u * t * a + 3. * u * t * t * b + t * t * t
        };
        // CSS easing specifies X (time), so solve for the curve parameter first.
        let (mut low, mut high) = (0., 1.);
        for _ in 0..16 {
            let mid = (low + high) * 0.5;
            if bezier(mid, x1, x2) < time {
                low = mid;
            } else {
                high = mid;
            }
        }
        bezier((low + high) * 0.5, y1, 1.)
    }
}

struct Transition<T> {
    from: T,
    to: T,
    start: Instant,
}

pub(crate) struct Tween<T>(Option<Transition<T>>);

impl<T> Default for Tween<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Copy + PartialEq> Tween<T> {
    pub(crate) fn target(&self) -> Option<T> {
        self.0.as_ref().map(|transition| transition.to)
    }

    pub(crate) fn sample(
        &mut self,
        target: T,
        curve: Curve,
        lerp: impl Fn(T, T, f32) -> T,
        window: &Window,
        cx: &App,
    ) -> T {
        let now = cx.background_executor().now();
        let transition = self.0.get_or_insert(Transition {
            from: target,
            to: target,
            start: now,
        });
        let elapsed = now.duration_since(transition.start);
        let duration = curve.duration();
        let value = if cx.reduce_motion() {
            *transition = Transition {
                from: target,
                to: target,
                start: now,
            };
            target
        } else if transition.from == transition.to || elapsed >= duration {
            transition.to
        } else if elapsed.is_zero() {
            transition.from
        } else {
            lerp(
                transition.from,
                transition.to,
                curve.progress(elapsed.as_secs_f32() / duration.as_secs_f32()),
            )
        };
        if transition.to != target {
            *transition = Transition {
                from: value,
                to: target,
                start: now,
            };
        }
        if value != target {
            window.request_animation_frame();
        }
        value
    }
}

impl Tween<f32> {
    pub(crate) fn scalar(&mut self, target: f32, curve: Curve, window: &Window, cx: &App) -> f32 {
        self.sample(
            target,
            curve,
            |from, to, t| from + (to - from) * t,
            window,
            cx,
        )
    }
}

pub(crate) fn mix_color(from: Hsla, to: Hsla, t: f32) -> Hsla {
    if t == 0. || from == to {
        return from;
    }
    if t == 1. {
        return to;
    }
    let from = Rgba::from(from);
    let to = Rgba::from(to);
    let a = from.a * (1. - t) + to.a * t;
    if a == 0. {
        return Hsla::default();
    }
    let channel =
        |from_channel, to_channel| (from_channel * from.a * (1. - t) + to_channel * to.a * t) / a;
    Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a,
    }
    .into()
}

pub(crate) fn mix_fill(
    off: Background,
    on: Background,
    t: f32,
) -> (Background, Option<Background>) {
    if t == 0. || off == on {
        (off, None)
    } else if t == 1. {
        (on, None)
    } else if let (Some(off), Some(on)) = (off.as_solid(), on.as_solid()) {
        (mix_color(off, on, t).into(), None)
    } else {
        // Preserve host gradients; overlay the incoming fill instead of reducing it to a color.
        (off, Some(on.opacity(t)))
    }
}

#[cfg(test)]
pub(crate) fn frame(visual: &mut gpui::VisualTestContext, millis: u64) -> usize {
    visual
        .executor()
        .advance_clock(Duration::from_millis(millis));
    let scheduled = visual.update(|window, cx| window.simulate_next_frame(cx));
    visual.run_until_parked();
    scheduled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_transition_midpoints_and_durations() {
        for (curve, millis, midpoint) in [
            (Curve::Active, 64, 0.7756),
            (Curve::Hover, 150, 0.7756),
            (Curve::Ease, 150, 0.8024),
            (Curve::EaseOut, 64, 0.6846),
        ] {
            assert_eq!(curve.duration(), Duration::from_millis(millis));
            assert!((curve.progress(0.5) - midpoint).abs() < 0.0001);
        }
        assert!((Curve::GridZoom.progress(1. / 12.) - 0.4).abs() < 0.0001);
    }
}

use gpui::{Bounds, PathBuilder, Pixels, Point, point, px};

pub(crate) const SNAP_INNER: f32 = 96.;
pub(crate) const SNAP_OUTER: f32 = 160.;
const TURN_GAP: f32 = 6.;

pub(crate) struct Rotation {
    pub(crate) center: Point<Pixels>,
    previous: Option<f64>,
    pub(crate) delta: f64,
}

impl Rotation {
    pub(crate) fn new(center: Point<Pixels>, position: Point<Pixels>) -> Self {
        Self {
            center,
            previous: bearing(position - center),
            delta: 0.0,
        }
    }

    pub(crate) fn sample(&mut self, position: Point<Pixels>, fine: bool) {
        let next = bearing(position - self.center);
        if let (Some(previous), Some(next)) = (self.previous, next) {
            let change = shortest(next - previous);
            self.delta += if fine { change * 0.1 } else { change };
        }
        self.previous = next;
    }

    pub(crate) fn align(&mut self, value: f64, offset: f64) {
        if let Some(previous) = self.previous {
            self.delta = shortest(previous - 90. - offset - value);
        }
    }
}

fn shortest(delta: f64) -> f64 {
    (delta + 180.0).rem_euclid(360.0) - 180.0
}

pub(crate) fn needle_side(position: Point<Pixels>, value: f64, offset: f64) -> bool {
    bearing(position).is_some_and(|bearing| shortest(bearing - 90. - offset - value).abs() <= 90.)
}

pub(crate) fn distance(offset: Point<Pixels>) -> f64 {
    f64::from(f32::from(offset.x)).hypot(f64::from(f32::from(offset.y)))
}

fn bearing(offset: Point<Pixels>) -> Option<f64> {
    let x = f64::from(f32::from(offset.x));
    let y = f64::from(f32::from(offset.y));
    (distance(offset) >= 2.0).then(|| x.atan2(-y).to_degrees())
}

pub(crate) fn radial(center: Point<Pixels>, angle: f64, radius: f32) -> Point<Pixels> {
    let (sin, cos) = (angle % 360.).to_radians().sin_cos();
    center + point(px(cos as f32 * radius), px(sin as f32 * radius))
}

pub(crate) fn dial_label(degrees: f64) -> String {
    let turns = (degrees / 360.).trunc();
    let remainder = degrees % 360. + 0.;
    if turns == 0. {
        format!("{remainder:.1}°")
    } else if turns.abs() < 1e9 {
        format!("{turns:.0}x {remainder:.1}°")
    } else {
        format!("{turns:.2e}x {remainder:.1}°")
    }
}

pub(crate) struct DialSweep {
    start: f64,
    end: f64,
    direction: f64,
    turns: f64,
    remainder: f64,
}

impl DialSweep {
    pub(crate) fn new(initial: f64, degrees: f64, offset: f64) -> Option<Self> {
        if !initial.is_finite() || !degrees.is_finite() || !offset.is_finite() || degrees == initial
        {
            return None;
        }
        let delta = degrees - initial;
        let direction = delta.signum();
        let (turns, remainder) = if delta.is_finite() {
            ((delta.abs() / 360.).floor(), delta % 360.)
        } else {
            // Subtract the quotients and phases separately when the difference overflows.
            let turns = (degrees / 360. - initial / 360.).abs().floor();
            let remainder = (direction * (degrees % 360. - initial % 360.)).rem_euclid(360.);
            (turns, direction * remainder)
        };
        Some(Self {
            start: initial % 360. + offset % 360.,
            end: degrees % 360. + offset % 360.,
            direction,
            turns,
            remainder,
        })
    }

    pub(crate) fn draw(
        &self,
        path: &mut PathBuilder,
        center: Point<Pixels>,
        viewport: Bounds<Pixels>,
        dial_size: Pixels,
    ) -> Option<[Point<Pixels>; 3]> {
        let outer = distance(point(
            (center.x - viewport.left())
                .abs()
                .max((viewport.right() - center.x).abs()),
            (center.y - viewport.top())
                .abs()
                .max((viewport.bottom() - center.y).abs()),
        )) as f32;
        let last_visible = if self.direction > 0. {
            ((outer + 1. - SNAP_INNER) / TURN_GAP).floor()
        } else {
            ((SNAP_INNER - f32::from(dial_size).max(30.)) / TURN_GAP).floor()
        };
        let requested = self.turns + f64::from(self.remainder != 0.);
        let count = (requested.min(f64::from(last_visible + 1.))) as usize;
        for turn in 0..count {
            let radius = self.radius(turn);
            let complete = (turn as f64) < self.turns;
            let sweep = if complete {
                self.direction * 360.
            } else {
                self.remainder
            };
            let samples = (sweep.abs() / 6.).ceil() as usize;
            path.move_to(radial(center, self.start, radius));
            for index in 1..samples {
                let angle = self.start + sweep * index as f64 / samples as f64;
                path.line_to(radial(center, angle, radius));
            }
            if complete {
                path.close();
            } else {
                path.line_to(radial(center, self.end, radius));
            }
        }
        let radius = self.radius(count.checked_sub(1)?);
        let tip = radial(center, self.end, radius);
        let tangent = self.end + self.direction * 90.;
        let base = radial(tip, tangent, -6.);
        Some([
            radial(tip, tangent, 6.),
            radial(base, self.end, 5.),
            radial(base, self.end, -5.),
        ])
    }

    fn radius(&self, turn: usize) -> f32 {
        SNAP_INNER + self.direction as f32 * turn as f32 * TURN_GAP
    }
}

#[allow(unsafe_code)]
pub(crate) fn key_held(letter: u8) -> bool {
    // SAFETY: This reads one digital key from the calling UI thread's queue.
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(i32::from(letter)) < 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn rotation_accumulates_turns_in_both_directions_and_ignores_the_center() {
        let center = point(px(0.), px(0.));
        let top = point(px(0.), px(-10.));
        let right = point(px(10.), px(0.));
        let bottom = point(px(0.), px(10.));
        let left = point(px(-10.), px(0.));
        let mut dial = Rotation::new(center, top);
        for _ in 0..3 {
            for sample in [right, bottom, left, top] {
                dial.sample(sample, false);
            }
        }
        assert_eq!(dial.delta, 1080.0);
        for sample in [left, bottom, right, top] {
            dial.sample(sample, false);
        }
        assert_eq!(dial.delta, 720.0);
        dial.sample(center, false);
        dial.sample(bottom, false);
        assert_eq!(dial.delta, 720.0);
        dial.sample(left, true);
        assert_eq!(dial.delta, 729.0);
    }

    #[test]
    fn absolute_alignment_respects_offset_and_preserves_the_nearest_turn() {
        let center = point(px(0.), px(0.));
        let mut dial = Rotation::new(center, point(px(10.), px(0.)));
        dial.align(395., 0.);
        assert_eq!(dial.delta, -35.);
        dial.sample(point(px(0.), px(10.)), false);
        assert_eq!(395. + dial.delta, 450.);
        let mut relative = Rotation::new(center, point(px(10.), px(0.)));
        relative.sample(point(px(0.), px(10.)), false);
        assert_eq!(35. + relative.delta, 125.);
    }

    #[test]
    fn signed_turns_advance_to_the_next_radius_only_after_crossing_the_boundary() {
        let center = point(px(220.), px(220.));
        let viewport = Bounds::new(point(px(0.), px(0.)), size(px(440.), px(440.)));
        assert!(DialSweep::new(20., 20., -20.).is_none());
        for (degrees, radius, sign) in [
            (359.99, 96., 1.),
            (360., 96., 1.),
            (360.01, 102., 1.),
            (720., 102., 1.),
            (720.01, 108., 1.),
            (-359.99, 96., -1.),
            (-360., 96., -1.),
            (-360.01, 90., -1.),
            (-720., 90., -1.),
            (-720.01, 84., -1.),
        ] {
            let sweep = DialSweep::new(20., 20. + degrees, -20.).unwrap();
            let mut path = PathBuilder::stroke(px(2.));
            let [tip, wing_a, wing_b] = sweep.draw(&mut path, center, viewport, px(24.)).unwrap();
            assert!(path.build().is_ok());
            assert!((f32::from(tip.x - center.x) - radius).abs() < 0.01);
            assert!((f32::from(tip.y - center.y) - sign * 6.).abs() < 0.03);
            assert!(sign * f32::from(tip.y - wing_a.y) > 0.);
            assert!(sign * f32::from(tip.y - wing_b.y) > 0.);
        }
    }

    #[test]
    fn narrow_viewports_clip_the_sweep_without_losing_the_signed_value() {
        let center = point(px(16.), px(16.));
        let mut path = PathBuilder::stroke(px(2.));
        let narrow = Bounds::new(point(px(0.), px(0.)), size(px(70.), px(400.)));
        for (start, end) in [(0., 360_000.), (0., -360_000.), (-f64::MAX, f64::MAX)] {
            let sweep = DialSweep::new(start, end, 0.).unwrap();
            assert!(sweep.turns.is_finite());
            assert!(sweep.draw(&mut path, center, narrow, px(32.)).is_some());
        }
        let tiny = Bounds::new(point(px(0.), px(0.)), size(px(70.), px(70.)));
        assert!(
            DialSweep::new(0., 720., 0.)
                .unwrap()
                .draw(&mut path, center, tiny, px(32.))
                .is_none()
        );
        assert!(path.build().is_ok());
        for (degrees, label) in [
            (0., "0.0°"),
            (359.9, "359.9°"),
            (-359.9, "-359.9°"),
            (360., "1x 0.0°"),
            (-360., "-1x 0.0°"),
            (-737.5, "-2x -17.5°"),
            (360_000_012., "1000000x 12.0°"),
        ] {
            assert_eq!(dial_label(degrees), label);
        }
        assert!(dial_label(f64::MAX).len() < 28);
    }
}

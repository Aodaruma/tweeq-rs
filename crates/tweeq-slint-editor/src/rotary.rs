#[derive(Debug)]
pub(crate) struct Rotary {
    pub(crate) position: [f64; 2],
    previous: Option<f64>,
    degrees: f64,
    pub(crate) absolute: bool,
}

impl Rotary {
    pub(crate) fn new(
        position: [f32; 2],
        size: [f32; 2],
        mut degrees: f64,
        absolute: bool,
        offset: f64,
    ) -> Self {
        let [x, y] = position;
        let [width, height] = size;
        let position = [f64::from(x - width / 2.0), f64::from(y - height / 2.0)];
        let previous = bearing(position);
        if absolute
            && offset.is_finite()
            && let Some(angle) = previous
        {
            degrees += signed_delta(angle - offset, degrees);
        }
        Self {
            position,
            previous,
            degrees,
            absolute,
        }
    }

    pub(crate) fn update(&mut self, motion: [f32; 2], fine: bool) -> f64 {
        self.position[0] += f64::from(motion[0]);
        self.position[1] += f64::from(motion[1]);
        let current = bearing(self.position);
        if let (Some(previous), Some(next)) = (self.previous, current) {
            let delta = signed_delta(next, previous);
            self.degrees += delta * if fine { 0.1 } else { 1.0 };
        }
        self.previous = current;
        self.degrees
    }

    pub(crate) fn in_snap_band(&self) -> bool {
        (96.0..=160.0).contains(&self.position[0].hypot(self.position[1]))
    }
}

fn signed_delta(next: f64, previous: f64) -> f64 {
    (next - previous + 180.0).rem_euclid(360.0) - 180.0
}

fn bearing([x, y]: [f64; 2]) -> Option<f64> {
    (x.hypot(y) >= 2.0).then(|| y.atan2(x).to_degrees())
}

#[cfg(test)]
mod tests {
    use super::Rotary;

    #[test]
    fn crossing_the_branch_cut_accumulates_complete_turns() {
        let mut rotary = Rotary::new([20.0, 10.0], [20.0, 20.0], 15.0, false, -90.0);
        let mut degrees = 15.0;
        for _ in 0..3 {
            for motion in [[-10.0, 10.0], [-10.0, -10.0], [10.0, -10.0], [10.0, 10.0]] {
                degrees = rotary.update(motion, false);
            }
        }
        assert!((degrees - 1095.0).abs() < f64::EPSILON);
    }
}

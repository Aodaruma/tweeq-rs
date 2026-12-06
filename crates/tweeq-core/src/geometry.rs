/// Scales one Translate motion sample, with right and down positive.
///
/// `axis_keys` is `[x_held, y_held]`: each key zeroes the other axis. Shift
/// takes precedence over Alt. Add this delta to the current value and apply
/// bounds before processing the next sample.
#[must_use]
pub fn translate_delta(
    [dx, dy]: [f64; 2],
    shift: bool,
    alt: bool,
    [x_held, y_held]: [bool; 2],
) -> [f64; 2] {
    let speed = if shift {
        5.0
    } else if alt {
        0.1
    } else {
        1.0
    };
    [
        if y_held { 0.0 } else { dx * speed },
        if x_held { 0.0 } else { dy * speed },
    ]
}

/// Dimension edited in a linked Size control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeAxis {
    Width,
    Height,
}

/// Applies the edited dimension's scale to the other captured dimension.
///
/// The result is `[width, height]` before constraints. A zero starting
/// dimension or a non-finite scale leaves the other dimension unchanged.
#[must_use]
pub fn linked_size(start: [f64; 2], axis: SizeAxis, value: f64) -> [f64; 2] {
    let (edited, other) = match axis {
        SizeAxis::Width => (0, 1),
        SizeAxis::Height => (1, 0),
    };
    let mut size = start;
    size[edited] = value;
    if start[edited] != 0.0 {
        let scale = value / start[edited];
        if scale.is_finite() {
            size[other] *= scale;
        }
    }
    size
}

#[cfg(test)]
mod tests {
    use crate::{SizeAxis, linked_size, translate_delta};

    #[test]
    #[allow(clippy::float_cmp)]
    fn translate_scales_each_sample_and_respects_axis_keys() {
        let cases = [
            ([10.0, 6.0], false, false, [false, false], [20.0, 26.0]),
            ([10.0, 6.0], false, false, [true, false], [20.0, 20.0]),
            ([10.0, 6.0], false, false, [false, true], [10.0, 26.0]),
            ([10.0, 6.0], false, false, [true, true], [10.0, 20.0]),
            ([10.0, 0.0], true, true, [false, false], [60.0, 20.0]),
            ([10.0, 0.0], false, true, [false, false], [11.0, 20.0]),
        ];
        for (motion, shift, alt, axis_keys, expected) in cases {
            let [dx, dy] = translate_delta(motion, shift, alt, axis_keys);
            assert_eq!([10.0 + dx, 20.0 + dy], expected);
        }
        let [dx, dy] = translate_delta([10.0, 6.0], false, false, [false; 2]);
        let [x, y] = [10.0 + dx, 20.0 + dy];
        let [dx, dy] = translate_delta([-2.0, 8.0], true, false, [true, false]);
        assert_eq!([x + dx, y + dy], [10.0, 26.0]);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn linked_size_uses_captured_dimensions_and_handles_invalid_scales() {
        assert_eq!(
            linked_size([100.0, 250.0], SizeAxis::Width, 200.0),
            [200.0, 500.0]
        );
        assert_eq!(
            linked_size([100.0, 250.0], SizeAxis::Height, -50.0),
            [-20.0, -50.0]
        );
        assert_eq!(
            linked_size([0.0, 250.0], SizeAxis::Width, 50.0),
            [50.0, 250.0]
        );
        assert_eq!(
            linked_size([100.0, -0.0], SizeAxis::Height, 50.0),
            [100.0, 50.0]
        );
        assert_eq!(
            linked_size([f64::NAN, 250.0], SizeAxis::Width, 50.0),
            [50.0, 250.0]
        );
        assert_eq!(
            linked_size([f64::MIN_POSITIVE, 250.0], SizeAxis::Width, f64::MAX),
            [f64::MAX, 250.0]
        );
    }
}

/// Converts normalized RGBA to HSVA, with hue expressed in turns.
#[must_use]
pub fn rgba_to_hsva(rgba: [f32; 4]) -> [f32; 4] {
    let red = rgba[0].clamp(0.0, 1.0);
    let green = rgba[1].clamp(0.0, 1.0);
    let blue = rgba[2].clamp(0.0, 1.0);
    let maximum = red.max(green).max(blue);
    let minimum = red.min(green).min(blue);
    let delta = maximum - minimum;
    let hue = if delta <= f32::EPSILON {
        0.0
    } else if red >= green && red >= blue {
        ((green - blue) / delta).rem_euclid(6.0) / 6.0
    } else if green >= red && green >= blue {
        ((blue - red) / delta + 2.0) / 6.0
    } else {
        ((red - green) / delta + 4.0) / 6.0
    };
    let saturation = if maximum <= f32::EPSILON {
        0.0
    } else {
        delta / maximum
    };
    [hue, saturation, maximum, rgba[3].clamp(0.0, 1.0)]
}

/// Converts HSVA in turns and normalized channels to normalized RGBA.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn hsva_to_rgba(hsva: [f32; 4]) -> [f32; 4] {
    let hue = hsva[0].rem_euclid(1.0) * 6.0;
    let saturation = hsva[1].clamp(0.0, 1.0);
    let value = hsva[2].clamp(0.0, 1.0);
    let chroma = value * saturation;
    let x = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let (red, green, blue) = match hue as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let match_value = value - chroma;
    [
        red + match_value,
        green + match_value,
        blue + match_value,
        hsva[3].clamp(0.0, 1.0),
    ]
}

/// Applies the color pad's saturation/value change to a target's captured channel.
///
/// A decrease scales the target's distance from zero; an increase scales its
/// distance from one. Finite inputs are clamped to `[0, 1]`. If any input is
/// non-finite, `target_initial` is returned unchanged.
#[must_use]
pub fn apply_channel_ratio(source_initial: f32, source_current: f32, target_initial: f32) -> f32 {
    if ![source_initial, source_current, target_initial]
        .into_iter()
        .all(f32::is_finite)
    {
        return target_initial;
    }
    let initial = source_initial.clamp(0.0, 1.0);
    let current = source_current.clamp(0.0, 1.0);
    let target = target_initial.clamp(0.0, 1.0);
    if current < initial {
        target * (current / initial)
    } else if current > initial {
        // Equivalent to scaling the distance from one, without cancellation near zero.
        let fraction = (current - initial) / (1.0 - initial);
        target + (1.0 - target) * fraction
    } else {
        target
    }
}

#[cfg(test)]
mod tests {
    use super::apply_channel_ratio;

    #[test]
    fn color_pad_scales_the_distance_from_the_relevant_endpoint() {
        assert!((apply_channel_ratio(0.25, 0.5, 0.5) - 2.0 / 3.0).abs() <= f32::EPSILON);
        assert!((apply_channel_ratio(0.8, 0.4, 0.6) - 0.3).abs() <= f32::EPSILON);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn color_pad_handles_endpoint_and_unchanged_sources() {
        for initial in [0.0, 0.5, 1.0] {
            assert_eq!(apply_channel_ratio(initial, initial, 0.25), 0.25);
        }
        assert_eq!(apply_channel_ratio(0.0, 0.5, 0.5), 0.75);
        assert_eq!(apply_channel_ratio(1.0, 0.5, 0.5), 0.25);
        assert_eq!(apply_channel_ratio(0.5, 0.0, 1.0), 0.0);
        assert_eq!(apply_channel_ratio(0.5, 1.0, 0.0), 1.0);
        assert_eq!(apply_channel_ratio(0.5, 0.25, 0.0), 0.0);
        assert_eq!(apply_channel_ratio(0.5, 0.75, 1.0), 1.0);
        assert_eq!(
            apply_channel_ratio(0.0, f32::MIN_POSITIVE, 0.0),
            f32::MIN_POSITIVE
        );
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn color_pad_clamps_finite_and_ignores_non_finite_input() {
        assert_eq!(apply_channel_ratio(-1.0, 0.5, 0.5), 0.75);
        assert_eq!(apply_channel_ratio(0.5, 2.0, 0.5), 1.0);
        assert_eq!(apply_channel_ratio(0.5, 0.25, 2.0), 0.5);
        assert_eq!(apply_channel_ratio(f32::NAN, 0.5, 0.25), 0.25);
        assert_eq!(apply_channel_ratio(0.5, f32::INFINITY, 0.25), 0.25);
        assert!(apply_channel_ratio(0.25, 0.5, f32::NAN).is_nan());
    }
}

/// Unit of a frame-backed Timecode scrub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimecodeUnit {
    Frame = 0,
    Second = 1,
    Minute = 2,
    Hour = 3,
}

impl TimecodeUnit {
    /// Frames to add per horizontal logical pixel. A zero rate is treated as 1 fps.
    #[must_use]
    pub fn frames_per_pixel(self, frame_rate: u32) -> f64 {
        let fps = f64::from(frame_rate.max(1));
        match self {
            Self::Frame => 0.25,
            Self::Second => fps / 10.0,
            Self::Minute => fps * 6.0,
            Self::Hour => fps * 36.0,
        }
    }

    /// Snaps to the closest representable frame with the reference frame's unit remainder.
    ///
    /// Halfway values choose the greater frame, as in the original Timecode.
    /// A zero rate is treated as 1 fps.
    #[must_use]
    pub fn snap(self, frames: i64, reference: i64, frame_rate: u32) -> i64 {
        let step = i128::from(frame_steps(frame_rate)[self as usize]);
        let offset = i128::from(reference).rem_euclid(step);
        let value = i128::from(frames);
        let remainder = (value - offset).rem_euclid(step);
        let lower = value - remainder;
        let upper = lower + step;
        let (nearest, adjacent) = if remainder * 2 >= step {
            (upper, lower)
        } else {
            (lower, upper)
        };
        i64::try_from(nearest)
            .or_else(|_| i64::try_from(adjacent))
            .unwrap_or(reference)
    }
}

/// Formats signed frames as `MM:SS:FF` or `H:MM:SS:FF` at an integer,
/// non-drop frame rate. A zero rate is treated as 1 fps.
#[must_use]
pub fn format_timecode(frames: i64, frame_rate: u32) -> String {
    let fps = u64::from(frame_rate.max(1));
    let sign = if frames < 0 { "-" } else { "" };
    let absolute = frames.unsigned_abs();
    let frame = absolute % fps;
    let seconds = absolute / fps;
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hour == 0 {
        format!("{sign}{minute:02}:{second:02}:{frame:02}")
    } else {
        format!("{sign}{hour}:{minute:02}:{second:02}:{frame:02}")
    }
}

/// Parses one signed Timecode literal as frames. A zero rate is treated as 1 fps.
///
/// Accepts plain frame counts, frame/second/minute/hour suffixes, or two to four
/// colon fields (right-aligned to frames). Integral fields are evaluated exactly;
/// fractional results round to the nearest frame, with ties away from zero.
/// Malformed, non-finite or out-of-range results return `None`.
#[must_use]
pub fn parse_timecode(input: &str, frame_rate: u32) -> Option<i64> {
    let input = input.trim();
    let [frames, seconds, minutes, hours] = frame_steps(frame_rate);
    if input.contains(':') {
        let (fields, sign) = input
            .strip_prefix('-')
            .map_or((input, 1), |text| (text, -1));
        if fields.split(':').count() > 4 || (sign < 0 && fields.starts_with(['-', '+'])) {
            return None;
        }
        return parse_weighted(
            fields
                .split(':')
                .rev()
                .zip([frames, seconds, minutes, hours]),
            sign,
        );
    }

    let split = input
        .trim_end_matches(|c: char| c.is_ascii_alphabetic())
        .len();
    let (number, suffix) = input.split_at(split);
    let multiplier = match suffix.to_ascii_lowercase().as_str() {
        "" | "f" | "frame" | "frames" => frames,
        "s" | "sec" | "secs" | "second" | "seconds" => seconds,
        "m" | "min" | "mins" | "minute" | "minutes" => minutes,
        "h" | "hs" | "hr" | "hrs" | "hour" | "hours" => hours,
        _ => return None,
    };
    parse_weighted(std::iter::once((number, multiplier)), 1)
}

fn frame_steps(frame_rate: u32) -> [i64; 4] {
    let fps = i64::from(frame_rate.max(1));
    [1, fps, fps * 60, fps * 3600]
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn parse_weighted<'a>(
    mut parts: impl Iterator<Item = (&'a str, i64)> + Clone,
    sign: i8,
) -> Option<i64> {
    // The exclusive upper bound is exactly representable, unlike i64::MAX.
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;

    // Avoid losing frame counts near the i64 limits in integer literals.
    if let Some(total) = parts.clone().try_fold(0_i128, |total, (field, weight)| {
        total.checked_add(
            field
                .trim()
                .parse::<i128>()
                .ok()?
                .checked_mul(weight.into())?,
        )
    }) {
        return i64::try_from(total.checked_mul(sign.into())?).ok();
    }

    let total = parts.try_fold(0.0, |total, (field, weight)| {
        Some(total + field.trim().parse::<f64>().ok()? * weight as f64)
    })?;
    let rounded = (f64::from(sign) * total).round();
    (-LIMIT..LIMIT).contains(&rounded).then_some(rounded as i64)
}

#[cfg(test)]
mod tests {
    use crate::{TimecodeUnit, format_timecode, parse_timecode};

    #[test]
    fn formats_smpte_with_unpadded_hours_and_a_sign() {
        assert_eq!(format_timecode(1476, 24), "01:01:12");
        assert_eq!(format_timecode(30 * 3600 - 1, 30), "59:59:29");
        assert_eq!(format_timecode(30 * 3600, 30), "1:00:00:00");
        assert_eq!(format_timecode(-36, 24), "-00:01:12");
        assert_eq!(format_timecode(61, 0), "01:01:00");
    }

    #[test]
    fn parses_colon_fields_at_the_requested_rate_and_keeps_unit_aliases() {
        assert_eq!(parse_timecode("1:00", 30), Some(30));
        assert_eq!(parse_timecode("120:00", 60), Some(7200));
        assert_eq!(parse_timecode("-00:01:12", 24), Some(-36));
        assert_eq!(parse_timecode("01:02:03:12", 24), Some(89_364));
        assert_eq!(parse_timecode("1.5s", 24), Some(36));
        assert_eq!(parse_timecode("2m", 24), Some(2880));
        assert_eq!(parse_timecode(" -0.5 SEC ", 25), Some(-13));
        assert_eq!(parse_timecode("12F", 24), Some(12));
        assert_eq!(parse_timecode("7 Frames", 30), Some(7));
        assert_eq!(parse_timecode("0.5hour", 24), Some(43_200));
        assert_eq!(parse_timecode("1:00", 0), Some(1));
    }

    #[test]
    fn parses_exact_frame_limits_and_rejects_invalid_or_overflowing_input() {
        for rate in [0, 24, u32::MAX] {
            for frames in [i64::MIN, i64::MAX] {
                assert_eq!(
                    parse_timecode(&format_timecode(frames, rate), rate),
                    Some(frames)
                );
                assert_eq!(parse_timecode(&frames.to_string(), rate), Some(frames));
            }
        }
        for invalid in [
            "",
            "1::00",
            "1:2:3:4:5",
            "--1:00",
            "NaN",
            "inf",
            "1.5s+12f",
            "9223372036854775808",
            "-9223372036854775809",
            "1e99h",
            "1e999:00",
        ] {
            assert_eq!(parse_timecode(invalid, 30), None, "{invalid}");
        }
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn scrub_uses_unit_speed_and_preserves_reference_remainders() {
        let [frame, second, minute, hour] = [
            TimecodeUnit::Frame,
            TimecodeUnit::Second,
            TimecodeUnit::Minute,
            TimecodeUnit::Hour,
        ];
        assert_eq!(frame.frames_per_pixel(24), 0.25);
        assert_eq!(second.frames_per_pixel(24), 2.4);
        assert_eq!(minute.frames_per_pixel(24), 144.0);
        assert_eq!(hour.frames_per_pixel(24), 864.0);
        assert_eq!(second.frames_per_pixel(0), 0.1);
        assert_eq!(second.snap(29 + 24, 29, 24), 53);
        assert_eq!(second.snap(49, 29, 24), 53);
        assert_eq!(second.snap(31, 29, 24), 29);
        assert_eq!(second.snap(-49, -29, 24), -53);
        assert_eq!(second.snap(-7, 5, 24), 5);
        assert_eq!(second.snap(13, 5, 0), 13);
        for (frames, reference) in [(i64::MIN, 5), (i64::MAX, 8)] {
            let snapped = second.snap(frames, reference, 24);
            assert_eq!(snapped.rem_euclid(24), reference);
            assert!(snapped.abs_diff(frames) < 24);
        }
    }
}

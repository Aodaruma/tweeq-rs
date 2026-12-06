use std::ops::Range;

/// Produces a deterministic value in `[0, 1)` for a seed and stream index.
///
/// This is `SplitMix64` used as a small reproducible generator, not as a
/// cryptographic random number generator.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn seeded_unit(seed: u64, index: u64) -> f64 {
    let mut value = seed
        .wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15))
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    let mantissa = value >> 11;
    mantissa as f64 * (1.0 / 9_007_199_254_740_992.0)
}

/// Selects a readable ruler interval from the `1, 2, 5 × 10ⁿ` series.
#[must_use]
pub fn nice_tick_step(units_per_pixel: f64, minimum_pixels: f64) -> f64 {
    let requested = (units_per_pixel.abs() * minimum_pixels.max(1.0)).max(f64::MIN_POSITIVE);
    let exponent = requested.log10().floor();
    let magnitude = 10_f64.powf(exponent);
    let normalized = requested / magnitude;
    let factor = if normalized <= 1.0 {
        1.0
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 5.0 {
        5.0
    } else {
        10.0
    };
    factor * magnitude
}

/// Renderer-independent world/screen transform used by viewport adapters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewTransform {
    pub offset: [f64; 2],
    pub scale: f64,
}

impl ViewTransform {
    #[must_use]
    pub fn world_to_screen(self, world: [f64; 2]) -> [f64; 2] {
        [
            (world[0] - self.offset[0]) * self.scale,
            (world[1] - self.offset[1]) * self.scale,
        ]
    }

    #[must_use]
    pub fn screen_to_world(self, screen: [f64; 2]) -> [f64; 2] {
        let scale = self.scale.max(f64::MIN_POSITIVE);
        [
            screen[0] / scale + self.offset[0],
            screen[1] / scale + self.offset[1],
        ]
    }
}

/// Maps ruler values in `range` to local x coordinates spanning `width`.
///
/// The transform does not clip ticks or pointer positions. Returns `None` if
/// the range or width cannot produce a finite, invertible scale.
#[must_use]
pub fn ruler_transform(range: Range<f64>, width: f64) -> Option<ViewTransform> {
    let span = frame_span(&range).filter(|&span| span > 0.0)?;
    let scale = width / span;
    (scale.is_finite() && scale >= f64::MIN_POSITIVE).then_some(ViewTransform {
        offset: [range.start, 0.0],
        scale,
    })
}

const MIN_FRAME_WIDTH: f64 = 10.0;
const MAX_FRAME_WIDTH: f64 = 100.0;

/// Horizontal timeline viewport with half-open frame ranges and logical pixel coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineView {
    content: Range<f64>,
    width: f64,
    transform: ViewTransform,
}

impl TimelineView {
    /// Starts at the content's beginning (subject to overscroll), at 60 pixels per frame.
    ///
    /// Empty content and a zero width are valid. Reversed ranges and bounds that
    /// cannot produce a finite viewport at every supported zoom are rejected.
    #[must_use]
    pub fn new(content: Range<f64>, width: f64) -> Option<Self> {
        if !valid_timeline_bounds(&content, width) {
            return None;
        }
        let start = content.start;
        let mut view = Self {
            content,
            width,
            transform: ViewTransform {
                offset: [start, 0.0],
                scale: 60.0,
            },
        };
        view.set_start(start);
        Some(view)
    }

    /// Updates the content and viewport width, keeping the left edge if allowed.
    /// Returns `false` without changing the view if the new bounds are invalid.
    pub fn set_bounds(&mut self, content: Range<f64>, width: f64) -> bool {
        if !valid_timeline_bounds(&content, width) {
            return false;
        }
        self.content = content;
        self.width = width;
        self.set_start(self.transform.offset[0]);
        true
    }

    #[must_use]
    pub const fn pixels_per_frame(&self) -> f64 {
        self.transform.scale
    }

    /// Converts a frame to a local x coordinate, without clipping.
    #[must_use]
    pub fn frame_to_x(&self, frame: f64) -> f64 {
        self.transform.world_to_screen([frame, 0.0])[0]
    }

    /// Converts a local x coordinate to a fractional frame, without clipping.
    #[must_use]
    pub fn x_to_frame(&self, x: f64) -> f64 {
        self.transform.screen_to_world([x, 0.0])[0]
    }

    /// Exact viewport edges `[begin, end)`, including any overscroll.
    #[must_use]
    pub fn view_range(&self) -> Range<f64> {
        self.transform.offset[0]..self.x_to_frame(self.width)
    }

    /// Half-open content range covering the intersected frame cells, including
    /// partially visible cells. An empty viewport or intersection remains empty.
    #[must_use]
    pub fn visible_frame_range(&self) -> Range<f64> {
        let view = self.view_range();
        let begin = view.start.max(self.content.start);
        let end = view.end.min(self.content.end);
        if begin < end {
            begin.floor().max(self.content.start)..end.ceil().min(self.content.end)
        } else {
            let empty = begin.min(self.content.end);
            empty..empty
        }
    }

    /// Width of a half-open frame interval, before viewport clipping.
    #[must_use]
    pub fn interval_width(&self, interval: Range<f64>) -> Option<f64> {
        let width = frame_span(&interval)? * self.pixels_per_frame();
        width.is_finite().then_some(width)
    }

    /// Pans by one scroll sample. Positive pixels advance toward later frames.
    pub fn pan(&mut self, pixels: f64) {
        if pixels.is_finite() {
            self.set_start(self.x_to_frame(pixels));
        }
    }

    /// Sets an absolute zoom (clamped to 10–100 pixels per frame) while keeping
    /// the frame at local `x` stationary, unless the scroll bounds intervene.
    /// A finite `x` outside the viewport anchors to the nearest edge.
    pub fn zoom_at(&mut self, x: f64, pixels_per_frame: f64) {
        if !x.is_finite() || !pixels_per_frame.is_finite() {
            return;
        }
        let x = x.clamp(0.0, self.width);
        let scale = pixels_per_frame.clamp(MIN_FRAME_WIDTH, MAX_FRAME_WIDTH);
        let shift = x / self.pixels_per_frame() - x / scale;
        self.transform.scale = scale;
        self.set_start(self.transform.offset[0] + shift);
    }

    /// Centers a finite frame without changing zoom, subject to scroll bounds.
    pub fn center_frame(&mut self, frame: f64) {
        if frame.is_finite() {
            self.set_start(frame - self.duration() * 0.5);
        }
    }

    /// Moves just enough to show a short interval. Longer intervals zoom out and
    /// center on the interval even if the minimum zoom cannot show all of it.
    /// Scroll bounds apply in both cases. Invalid or empty requests and a zero
    /// viewport width leave the view unchanged.
    pub fn show_range(&mut self, interval: Range<f64>) {
        let Some(span) = frame_span(&interval).filter(|&span| span > 0.0 && self.width > 0.0)
        else {
            return;
        };
        let duration = self.duration();
        let view = self.view_range();
        if span > duration {
            self.transform.scale = (self.width / span).clamp(MIN_FRAME_WIDTH, MAX_FRAME_WIDTH);
            self.center_frame(f64::midpoint(interval.start, interval.end));
        } else if interval.start < view.start {
            self.set_start(interval.start);
        } else if interval.end > view.end {
            self.set_start(interval.end - duration);
        }
    }

    fn duration(&self) -> f64 {
        self.width / self.pixels_per_frame()
    }

    fn set_start(&mut self, start: f64) {
        let half = self.duration() * 0.5;
        // A content edge may travel as far as the center of the viewport.
        self.transform.offset[0] = start.clamp(self.content.start - half, self.content.end - half);
    }
}

fn frame_span(range: &Range<f64>) -> Option<f64> {
    let span = range.end - range.start;
    (span.is_finite() && span >= 0.0).then_some(span)
}

fn valid_timeline_bounds(content: &Range<f64>, width: f64) -> bool {
    let longest = width / MIN_FRAME_WIDTH;
    frame_span(content).is_some()
        && width.is_finite()
        && width >= 0.0
        && (content.start - longest * 0.5).is_finite()
        && (content.end + longest).is_finite()
}

#[cfg(test)]
mod tests {
    use super::{ViewTransform, nice_tick_step, seeded_unit};
    use crate::{TimelineView, ruler_transform};

    #[test]
    #[allow(clippy::float_cmp)]
    fn shuffle_is_reproducible_and_bounded() {
        let first = seeded_unit(42, 7);
        assert_eq!(first, seeded_unit(42, 7));
        assert_ne!(first, seeded_unit(42, 8));
        assert!((0.0..1.0).contains(&first));
    }

    #[test]
    fn ruler_uses_nice_intervals() {
        assert!((nice_tick_step(0.1, 50.0) - 5.0).abs() < f64::EPSILON);
        assert!((nice_tick_step(0.03, 50.0) - 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn viewport_round_trips_coordinates() {
        let transform = ViewTransform {
            offset: [10.0, -5.0],
            scale: 2.5,
        };
        let world = [12.0, 3.0];
        let round_trip = transform.screen_to_world(transform.world_to_screen(world));
        assert!((round_trip[0] - world[0]).abs() < f64::EPSILON);
        assert!((round_trip[1] - world[1]).abs() < f64::EPSILON);
    }

    #[test]
    #[allow(clippy::float_cmp, clippy::reversed_empty_ranges)]
    fn ruler_maps_arbitrary_ticks_with_the_shared_transform() {
        let ruler = ruler_transform(10.0..30.0, 200.0).unwrap();
        assert_eq!(ruler.world_to_screen([20.0, 0.0])[0], 100.0);
        assert_eq!(ruler.world_to_screen([12.5, 0.0])[0], 25.0);
        assert_eq!(ruler.world_to_screen([30.0, 0.0])[0], 200.0);
        assert_eq!(ruler.screen_to_world([100.0, 0.0])[0], 20.0);
        let step = nice_tick_step(ruler.scale.recip(), 50.0);
        assert_eq!(ruler.world_to_screen([20.0 + step, 0.0])[0], 150.0);
        assert_eq!(
            ruler_transform(-30.0..-10.0, 200.0)
                .unwrap()
                .world_to_screen([-20.0, 0.0])[0],
            100.0
        );
        assert!(ruler_transform(10.0..30.0, 0.0).is_none());
        assert!(ruler_transform(10.0..30.0, f64::INFINITY).is_none());
        assert!(ruler_transform(30.0..10.0, 200.0).is_none());
        assert!(ruler_transform(10.0..10.0, 200.0).is_none());
        assert!(ruler_transform(f64::NAN..30.0, 200.0).is_none());
        assert!(ruler_transform(-f64::MAX..f64::MAX, 200.0).is_none());
    }

    #[test]
    #[allow(clippy::float_cmp, clippy::reversed_empty_ranges)]
    fn timeline_pan_and_zoom_keep_half_open_geometry_consistent() {
        let mut view = TimelineView::new(0.0..120.0, 480.0).unwrap();
        assert_eq!(view.pixels_per_frame(), 60.0);
        assert_eq!(view.visible_frame_range(), 0.0..8.0);
        assert!(!view.visible_frame_range().contains(&8.0));
        assert_eq!(view.frame_to_x(2.0), 120.0);
        assert_eq!(view.interval_width(2.0..3.0), Some(60.0));
        assert_eq!(view.interval_width(2.0..2.0), Some(0.0));
        assert_eq!(view.interval_width(3.0..2.0), None);
        view.pan(120.0);
        assert_eq!(view.view_range(), 2.0..10.0);
        assert_eq!(view.x_to_frame(180.0), 5.0);
        view.zoom_at(180.0, 90.0);
        assert_eq!(view.view_range().start, 3.0);
        assert_eq!(view.visible_frame_range(), 3.0..9.0);
        assert_eq!(view.frame_to_x(5.0), 180.0);
        assert_eq!(view.x_to_frame(view.frame_to_x(5.25)), 5.25);

        view.zoom_at(180.0, f64::MAX);
        assert_eq!(view.pixels_per_frame(), 100.0);
        assert_eq!(view.x_to_frame(180.0), 5.0);
        view.zoom_at(180.0, 0.0);
        assert_eq!(view.pixels_per_frame(), 10.0);
        assert_eq!(view.x_to_frame(180.0), 5.0);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn timeline_overscroll_allows_each_content_edge_to_reach_the_center() {
        let mut view = TimelineView::new(-20.0..20.0, 480.0).unwrap();
        view.pan(f64::MAX);
        assert_eq!(view.view_range(), 16.0..24.0);
        assert_eq!(view.visible_frame_range(), 16.0..20.0);
        view.pan(-f64::MAX);
        assert_eq!(view.view_range(), -24.0..-16.0);
        assert_eq!(view.visible_frame_range(), -20.0..-16.0);

        view.zoom_at(0.0, 80.0);
        assert_eq!(view.x_to_frame(0.0), -23.0);
        assert_eq!(view.frame_to_x(-20.0), 240.0);
        assert!(view.set_bounds(-20.0..20.0, 160.0));
        assert_eq!(view.view_range(), -21.0..-19.0);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn timeline_shows_short_intervals_and_centers_long_fits() {
        let mut view = TimelineView::new(0.0..120.0, 480.0).unwrap();
        view.show_range(2.0..3.0);
        assert_eq!(view.view_range(), 0.0..8.0);
        view.show_range(12.0..15.0);
        assert_eq!(view.view_range(), 7.0..15.0);
        view.show_range(4.0..6.0);
        assert_eq!(view.view_range(), 4.0..12.0);
        view.show_range(20.0..44.0);
        assert_eq!(view.pixels_per_frame(), 20.0);
        assert_eq!(view.view_range(), 20.0..44.0);
        view.show_range(0.0..100.0);
        assert_eq!(view.pixels_per_frame(), 10.0);
        assert_eq!(view.view_range(), 26.0..74.0);
        view.center_frame(80.0);
        assert_eq!(view.view_range(), 56.0..104.0);
        view.center_frame(-100.0);
        assert_eq!(view.view_range(), -24.0..24.0);
        view.show_range(161.0..164.0);
        assert_eq!(view.view_range(), 96.0..144.0);
    }

    #[test]
    #[allow(clippy::float_cmp, clippy::reversed_empty_ranges)]
    fn timeline_handles_empty_invalid_and_extreme_inputs() {
        let mut view = TimelineView::new(0.5..10.0, 0.0).unwrap();
        assert_eq!(view.view_range(), 0.5..0.5);
        assert_eq!(view.visible_frame_range(), 0.5..0.5);
        view.show_range(2.0..8.0);
        assert_eq!(view.view_range(), 0.5..0.5);
        assert!(view.set_bounds(5.0..5.0, 480.0));
        assert_eq!(view.view_range(), 1.0..9.0);
        assert_eq!(view.visible_frame_range(), 5.0..5.0);

        let before = view.clone();
        assert!(!view.set_bounds(10.0..0.0, 480.0));
        view.pan(f64::INFINITY);
        view.zoom_at(f64::NAN, 20.0);
        view.zoom_at(20.0, f64::INFINITY);
        view.center_frame(f64::NAN);
        view.show_range(f64::NAN..1.0);
        view.show_range(1.0..0.0);
        view.show_range(1.0..1.0);
        assert_eq!(view, before);

        assert!(TimelineView::new(0.0..1.0, -1.0).is_none());
        assert!(TimelineView::new(0.0..1.0, f64::NAN).is_none());
        assert!(TimelineView::new(0.0..f64::MAX, f64::MAX).is_none());
        let mut huge = TimelineView::new(-1e300..1e300, f64::MAX).unwrap();
        huge.zoom_at(f64::MAX, f64::MIN_POSITIVE);
        huge.pan(f64::MAX);
        assert!(huge.view_range().start.is_finite());
        assert!(huge.view_range().end.is_finite());
        assert_eq!(huge.interval_width(0.0..f64::MAX), None);
    }
}

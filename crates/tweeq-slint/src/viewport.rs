use std::{fmt, ops::Range};

use tweeq_core::{TimelineView, ViewTransform, nice_tick_step, ruler_transform};

/// A fixed ruler requires finite, increasing endpoints and a positive width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulerError {
    NonFinite,
    EmptyRange,
    ReversedRange,
    NonPositiveWidth,
    UnrepresentableScale,
}

impl fmt::Display for RulerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NonFinite => "ruler endpoints, span and width must be finite",
            Self::EmptyRange => "ruler endpoints are equal",
            Self::ReversedRange => "ruler endpoints are reversed",
            Self::NonPositiveWidth => "ruler width must be positive",
            Self::UnrepresentableScale => "ruler scale is not representable",
        })
    }
}

impl std::error::Error for RulerError {}

/// A host tick. `None` shows the value; `Some("")` draws only the line.
#[derive(Debug, Clone, PartialEq)]
pub struct RulerTick {
    pub value: f64,
    pub label: Option<String>,
    pub opacity: f32,
}

/// A tick projected into the ruler's local logical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct RulerMark {
    pub x: f64,
    pub label: String,
    pub opacity: f32,
}

/// Coordinates for a fixed horizontal ruler, including its host-supplied children.
#[derive(Debug, Clone, PartialEq)]
pub struct RulerLayout {
    range: Range<f64>,
    width: f64,
    transform: ViewTransform,
}

impl RulerLayout {
    /// # Errors
    /// Rejects non-finite inputs, empty or reversed ranges, non-positive widths,
    /// and ranges whose scale cannot be represented.
    pub fn new(range: Range<f64>, width: f64) -> Result<Self, RulerError> {
        if !width.is_finite() || !(range.end - range.start).is_finite() {
            return Err(RulerError::NonFinite);
        }
        if range.is_empty() {
            return Err(if range.start > range.end {
                RulerError::ReversedRange
            } else {
                RulerError::EmptyRange
            });
        }
        if width <= 0.0 {
            return Err(RulerError::NonPositiveWidth);
        }
        let transform =
            ruler_transform(range.clone(), width).ok_or(RulerError::UnrepresentableScale)?;
        Ok(Self {
            range,
            width,
            transform,
        })
    }

    /// Projects a value into the ruler, including either endpoint.
    #[must_use]
    pub fn position(&self, value: f64) -> Option<f64> {
        (self.range.start..=self.range.end)
            .contains(&value)
            .then(|| {
                if value >= self.range.end {
                    self.width
                } else {
                    self.transform.world_to_screen([value, 0.0])[0]
                }
            })
    }

    /// Reads a continuous value; a captured pointer outside clamps to the nearest edge.
    #[must_use]
    pub fn value_at(&self, x: f64) -> Option<f64> {
        x.is_finite().then(|| {
            if x >= self.width {
                self.range.end
            } else {
                self.transform.screen_to_world([x.max(0.0), 0.0])[0]
                    .clamp(self.range.start, self.range.end)
            }
        })
    }

    /// Defaults to integer marks, increasing the step only when dense. Default
    /// labels leave room for their neighbors without removing the marks.
    /// Passing a slice replaces the defaults; out-of-range or non-finite ticks
    /// are skipped and custom labels are kept.
    #[must_use]
    pub fn marks(&self, custom: Option<&[RulerTick]>) -> Vec<RulerMark> {
        if let Some(custom) = custom {
            return custom
                .iter()
                .filter_map(|tick| {
                    Some(RulerMark {
                        x: self.position(tick.value)?,
                        label: tick.label.clone().unwrap_or_else(|| tick.value.to_string()),
                        opacity: tick
                            .opacity
                            .is_finite()
                            .then_some(tick.opacity.clamp(0.0, 1.0))?,
                    })
                })
                .collect();
        }
        // Avoid aliased ticks for large coordinates and bound model allocation.
        let precision = self.range.start.abs().max(self.range.end.abs()) * f64::EPSILON;
        let spacing = 4.0_f64.max(self.width / 4096.0);
        let step = if self.transform.scale >= spacing && precision <= 1.0 {
            1.0
        } else {
            nice_tick_step(
                self.transform.scale.recip().max(precision / spacing),
                spacing,
            )
            .max(1.0)
        };
        if !step.is_finite() {
            return Vec::new();
        }
        let first = (self.range.start / step).ceil();
        let mut next_label_x = f64::NEG_INFINITY;
        (0..=4096)
            .map(|i| (first + f64::from(i)) * step)
            .take_while(|&value| value <= self.range.end)
            .filter_map(|value| {
                let x = self.position(value)?;
                let label = if x >= next_label_x {
                    let label = value.to_string();
                    // Allow up to 7 logical pixels per character at 9px, plus a gap.
                    let chars = f64::from(u32::try_from(label.len()).unwrap_or(u32::MAX));
                    next_label_x = x + chars.mul_add(7.0, 4.0);
                    label
                } else {
                    String::new()
                };
                Some(RulerMark {
                    x,
                    label,
                    opacity: 1.0,
                })
            })
            .collect()
    }
}

/// Host-owned Timeline adapter. Frames stay in `f64`; the UI receives local pixels.
#[derive(Debug, Clone)]
pub struct TimelineViewport {
    content: Range<f64>,
    width: f64,
    view: TimelineView,
}

impl TimelineViewport {
    #[must_use]
    pub fn new(content: Range<f64>, width: f64) -> Option<Self> {
        let view = TimelineView::new(content.clone(), width)?;
        Some(Self {
            content,
            width,
            view,
        })
    }

    /// The Core coordinate and half-open range API.
    #[must_use]
    pub const fn view(&self) -> &TimelineView {
        &self.view
    }

    /// Updates bounds atomically; invalid bounds leave the current view intact.
    pub fn set_bounds(&mut self, content: Range<f64>, width: f64) -> bool {
        if !self.view.set_bounds(content.clone(), width) {
            return false;
        }
        self.content = content;
        self.width = width;
        true
    }

    pub fn resize(&mut self, width: f64) -> bool {
        self.set_bounds(self.content.clone(), width)
    }

    pub fn pan(&mut self, pixels: f64) {
        self.view.pan(pixels);
    }

    /// Returns whether zoom changed, including clamping at the limits.
    pub fn zoom_at(&mut self, x: f64, pixels_per_frame: f64) -> bool {
        let previous = self.view.pixels_per_frame();
        self.view.zoom_at(x, pixels_per_frame);
        // Core returns the exact same scale at a clamped or rejected zoom.
        previous.to_bits() != self.view.pixels_per_frame().to_bits()
    }

    /// Applies one Slint Alt+wheel sample, using Slint's signed vertical delta.
    pub fn zoom_wheel(&mut self, x: f64, delta: f64) -> bool {
        if !delta.is_finite() {
            return false;
        }
        let scale = self.view.pixels_per_frame() * 1.003_f64.powf(delta.clamp(-4096.0, 4096.0));
        self.zoom_at(x, scale)
    }

    pub fn center_frame(&mut self, frame: f64) {
        self.view.center_frame(frame);
    }

    pub fn show_range(&mut self, interval: Range<f64>) {
        self.view.show_range(interval);
    }

    /// Returns `[left, width]` of the rounded scroll indicator in local pixels.
    /// The viewport clips the overhanging half at either end of the track.
    #[must_use]
    pub fn scrollbar(&self) -> [f64; 2] {
        let span = self.content.end - self.content.start;
        let duration = self.width / self.view.pixels_per_frame();
        let (center, fraction) = if span > 0.0 {
            let minimum = self.content.start - duration * 0.5;
            let position = (self.view.view_range().start - minimum) / span;
            (position.clamp(0.0, 1.0), (duration / span).min(1.0))
        } else {
            (0.5, 1.0)
        };
        let width = fraction * self.width;
        [center * self.width - width * 0.5, width]
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn ruler_projects_integer_and_custom_ticks_and_keeps_continuous_drag() {
        let ruler = RulerLayout::new(10.0..30.0, 200.0).unwrap();
        assert_eq!(ruler.position(20.0), Some(100.0));
        assert_eq!(ruler.value_at(105.0), Some(20.5));
        assert_eq!(ruler.value_at(-1.0), Some(10.0));
        assert_eq!(ruler.value_at(201.0), Some(30.0));
        assert_eq!(ruler.value_at(f64::NAN), None);
        let defaults = ruler.marks(None);
        assert_eq!(defaults.len(), 21);
        assert_eq!(defaults[1].x, 10.0);
        assert!(defaults[1].label.is_empty());
        assert_eq!(defaults[2].label, "12");
        assert_eq!(defaults[10].label, "20");
        assert!(
            RulerLayout::new(10.0..30.0, 400.0)
                .unwrap()
                .marks(None)
                .iter()
                .all(|mark| !mark.label.is_empty())
        );
        let custom = ruler.marks(Some(&[
            RulerTick {
                value: 9.0,
                label: None,
                opacity: 1.0,
            },
            RulerTick {
                value: 20.5,
                label: Some("Middle".into()),
                opacity: 0.35,
            },
            RulerTick {
                value: 23.0,
                label: Some(String::new()),
                opacity: 0.5,
            },
        ]));
        assert_eq!(custom.len(), 2);
        assert_eq!(
            custom[0],
            RulerMark {
                x: 105.0,
                label: "Middle".into(),
                opacity: 0.35
            }
        );
        assert!(custom[1].label.is_empty());
        assert!(ruler.marks(Some(&[])).is_empty());
        assert!(
            RulerLayout::new(0.0..10_000.0, 200.0)
                .unwrap()
                .marks(None)
                .len()
                <= 51
        );
    }

    #[test]
    fn ruler_rejects_invalid_geometry() {
        assert_eq!(
            RulerLayout::new(f64::NAN..10.0, 200.0),
            Err(RulerError::NonFinite)
        );
        assert_eq!(
            RulerLayout::new(10.0..10.0, 200.0),
            Err(RulerError::EmptyRange)
        );
        let (start, end) = (30.0, 10.0);
        assert_eq!(
            RulerLayout::new(start..end, 200.0),
            Err(RulerError::ReversedRange)
        );
        assert_eq!(
            RulerLayout::new(10.0..30.0, 0.0),
            Err(RulerError::NonPositiveWidth)
        );
    }

    #[test]
    fn timeline_anchors_zoom_and_preserves_full_precision_at_large_origins() {
        for frame in [0.0, 16_777_217.0] {
            let mut timeline = TimelineViewport::new(frame..frame + 120.0, 480.0).unwrap();
            assert_eq!(timeline.view().visible_frame_range(), frame..frame + 8.0);
            assert_eq!(timeline.view().frame_to_x(frame + 2.0), 120.0);
            assert_eq!(timeline.scrollbar(), [0.0, 32.0]);
            timeline.pan(120.0);
            assert_eq!(timeline.view().view_range().start, frame + 2.0);
            assert_eq!(timeline.view().x_to_frame(180.0), frame + 5.0);
            assert!(timeline.zoom_at(180.0, 90.0));
            assert_eq!(timeline.view().view_range().start, frame + 3.0);
            assert_eq!(timeline.view().frame_to_x(frame + 5.0), 180.0);
            assert_eq!(
                timeline.view().interval_width(frame + 5.0..frame + 6.0),
                Some(90.0)
            );
            assert!(timeline.resize(360.0));
            assert_eq!(
                timeline.view().visible_frame_range(),
                frame + 3.0..frame + 7.0
            );
            timeline.center_frame(frame + 5.0);
            assert_eq!(timeline.view().frame_to_x(frame + 5.0), 180.0);
            timeline.show_range(frame + 2.0..frame + 14.0);
            assert_eq!(timeline.view().view_range(), frame + 2.0..frame + 14.0);
            assert_eq!(timeline.view().pixels_per_frame(), 30.0);
        }
    }

    #[test]
    fn timeline_clamps_pan_and_does_not_report_unchanged_zoom() {
        let mut timeline = TimelineViewport::new(0.0..120.0, 480.0).unwrap();
        timeline.pan(-1e6);
        assert_eq!(timeline.view().view_range().start, -4.0);
        assert_eq!(timeline.view().visible_frame_range(), 0.0..4.0);
        assert_eq!(timeline.scrollbar(), [-16.0, 32.0]);
        timeline.pan(1e6);
        assert_eq!(timeline.view().view_range().start, 116.0);
        assert_eq!(timeline.scrollbar(), [464.0, 32.0]);
        assert!(timeline.zoom_wheel(180.0, 4096.0));
        assert_eq!(timeline.view().pixels_per_frame(), 100.0);
        assert!(!timeline.zoom_wheel(180.0, 100.0));
        assert!(!timeline.zoom_wheel(180.0, f64::INFINITY));
        assert!(timeline.zoom_wheel(180.0, -4096.0));
        assert_eq!(timeline.view().pixels_per_frame(), 10.0);
        assert!(!timeline.zoom_wheel(180.0, -100.0));
        assert!(!timeline.resize(-1.0));
        let empty = TimelineViewport::new(6.0..6.0, 0.0).unwrap();
        assert!(empty.view().visible_frame_range().is_empty());
        assert_eq!(empty.scrollbar(), [0.0, 0.0]);
    }
}

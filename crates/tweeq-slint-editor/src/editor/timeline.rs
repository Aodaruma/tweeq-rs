use tweeq_core::{TimecodeUnit, format_timecode, parse_timecode};

use super::{EditOperation, Editor, ParamId, ParamSnapshot, ParamValue, Scrub, ValueParameter};
use crate::expression;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TimecodeFormat {
    #[default]
    Frames,
    Smpte,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimecodeView {
    /// Display text and exact draft, in the requested presentation format.
    pub text: String,
    /// Clock-hand turns, from frames to hours.
    pub turns: [f32; 4],
    pub fps: u32,
    pub active: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct TimecodeParameter {
    pub(super) frames: i64,
    fps: u32,
    pub(super) min: i64,
    pub(super) max: i64,
}

#[derive(Debug)]
pub(super) struct TimecodeSample {
    reference: i64,
    offset: f64,
    mode: Option<(TimecodeUnit, bool)>,
}

impl TimecodeSample {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    fn move_by(
        &mut self,
        frame: TimecodeParameter,
        dx: f32,
        unit: TimecodeUnit,
        snap: bool,
    ) -> i64 {
        let mode = Some((unit, snap));
        if self.mode != mode {
            self.reference = frame.frames;
            self.offset = 0.0;
            self.mode = mode;
        }
        if dx == 0.0 {
            return frame.frames;
        }
        let start = i128::from(self.reference);
        let lower = i128::from(frame.min);
        let upper = i128::from(frame.max);
        self.offset = (self.offset + f64::from(dx) * unit.frames_per_pixel(frame.fps))
            .clamp((lower - start) as f64, (upper - start) as f64);
        let raw = (start + (self.offset + 0.5).floor() as i128).clamp(lower, upper) as i64;
        let result = if snap {
            unit.snap(raw, self.reference, frame.fps)
        } else {
            raw
        };
        result.clamp(frame.min, frame.max)
    }
}

impl Editor {
    /// Registers an exact frame count. A zero frame rate is treated as 1 fps.
    pub fn insert_timecode(&mut self, id: ParamId, frames: i64, fps: u32) {
        self.insert_bounded_timecode(id, frames, fps, i64::MIN, i64::MAX);
    }

    pub(super) fn insert_bounded_timecode(
        &mut self,
        id: ParamId,
        frames: i64,
        fps: u32,
        min: i64,
        max: i64,
    ) {
        self.insert_value(
            id,
            ValueParameter::Timecode(TimecodeParameter {
                frames: frames.clamp(min, max),
                fps: fps.max(1),
                min,
                max,
            }),
        );
    }

    /// The current integer frame count, including a preview.
    #[must_use]
    pub fn frames(&self, id: ParamId) -> Option<i64> {
        Some(self.timecode_parameter(id)?.frames)
    }

    /// Applies an external frame count without changing the frame rate.
    pub fn set_frames(&mut self, id: ParamId, frames: i64) {
        if self.timecode_parameter(id).is_some() {
            self.set_snapshot(&ParamSnapshot {
                id,
                value: ParamValue::String(frames.to_string()),
            });
        }
    }

    fn timecode_parameter(&self, id: ParamId) -> Option<TimecodeParameter> {
        match self.values.get(&id)? {
            ValueParameter::Timecode(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn timecode_view(&self, id: ParamId, format: TimecodeFormat) -> Option<TimecodeView> {
        let TimecodeParameter { frames, fps, .. } = self.timecode_parameter(id)?;
        let rate = i64::from(fps);
        let seconds = frames.div_euclid(rate);
        Some(TimecodeView {
            text: match format {
                TimecodeFormat::Frames => format!("{frames}F"),
                TimecodeFormat::Smpte => format_timecode(frames, fps),
            },
            turns: [
                frames.rem_euclid(rate) as f32 / fps as f32,
                seconds.rem_euclid(60) as f32 / 60.0,
                seconds.div_euclid(60).rem_euclid(60) as f32 / 60.0,
                seconds.div_euclid(3600).rem_euclid(12) as f32 / 12.0,
            ],
            fps,
            active: self.active.as_ref().is_some_and(|edit| {
                edit.source == id && matches!(edit.scrub, Some(Scrub::Timecode(_)))
            }),
            selected: self.is_selected(id),
        })
    }

    /// Starts an edit on selected Timecode controls. Non-Timecode values retain their type.
    pub fn begin_timecode(&mut self, id: ParamId, drag: bool) -> bool {
        if self.timecode_parameter(id).is_none() {
            return false;
        }
        self.finish_before_edit();
        self.select(id, false, false);
        let (indices, targets): (Vec<_>, Vec<_>) = self
            .selected_ids()
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, id)| {
                self.frames(id).map(|frames| {
                    (
                        index,
                        ParamSnapshot {
                            id,
                            value: ParamValue::String(frames.to_string()),
                        },
                    )
                })
            })
            .unzip();
        let scrub = drag.then(|| {
            Scrub::Timecode(
                targets
                    .iter()
                    .map(|_| TimecodeSample {
                        reference: 0,
                        offset: 0.0,
                        mode: None,
                    })
                    .collect(),
            )
        });
        let active = self.capture(id, targets, scrub, None);
        active.number_indices = indices;
        active.text_valid = (!drag).then_some(true);
        true
    }

    /// Parses a draft per target using its own frame rate and captured `x` and `i`.
    pub fn preview_timecode(&mut self, id: ParamId, text: &str) -> bool {
        let Some(edit) = self
            .active
            .as_ref()
            .filter(|edit| edit.source == id && edit.text_valid.is_some())
            .filter(|_| self.timecode_parameter(id).is_some())
        else {
            return false;
        };
        let values: Option<Vec<_>> = edit
            .targets
            .iter()
            .zip(&edit.number_indices)
            .map(|(target, &index)| {
                let ParamValue::String(start) = &target.value else {
                    return None;
                };
                let fps = self.timecode_parameter(target.id)?.fps;
                let frames = parse_draft(text, start.parse().ok()?, index, fps)?;
                Some((target.id, frames))
            })
            .collect();
        if let Some(active) = &mut self.active {
            active.text_valid = Some(values.is_some());
        }
        if let Some(values) = values {
            self.publish_frames(&values);
            true
        } else {
            false
        }
    }

    pub fn commit_timecode(&mut self, id: ParamId, text: &str) -> bool {
        if !self.preview_timecode(id, text) {
            return false;
        }
        self.finish(true);
        true
    }

    pub fn scrub_timecode(&mut self, id: ParamId, dx: f32, unit: TimecodeUnit, snap: bool) -> bool {
        let Some(edit) = self
            .active
            .as_mut()
            .filter(|edit| edit.source == id && dx.is_finite())
        else {
            return false;
        };
        let Some(Scrub::Timecode(samples)) = edit.scrub.as_mut() else {
            return false;
        };
        let values: Vec<_> = edit
            .targets
            .iter()
            .zip(samples)
            .filter_map(|(target, sample)| {
                let ValueParameter::Timecode(frame) = self.values.get(&target.id)? else {
                    return None;
                };
                Some((target.id, sample.move_by(*frame, dx, unit, snap)))
            })
            .collect();
        self.publish_frames(&values);
        true
    }

    pub fn step_timecode(&mut self, id: ParamId, direction: i32, unit: TimecodeUnit) -> bool {
        if !self.begin_timecode(id, true) {
            return false;
        }
        let Some(active) = &self.active else {
            return false;
        };
        let targets = &active.targets;
        let values: Vec<_> = targets
            .iter()
            .filter_map(|target| {
                let frame = self.timecode_parameter(target.id)?;
                let fps = i64::from(frame.fps);
                let step = [1, fps, fps * 60, fps * 3600][unit as usize];
                Some((
                    target.id,
                    frame
                        .frames
                        .saturating_add(step.saturating_mul(i64::from(direction))),
                ))
            })
            .collect();
        self.publish_frames(&values);
        self.finish(true);
        true
    }

    fn publish_frames(&mut self, values: &[(ParamId, i64)]) {
        let mut changed = false;
        let values: Vec<_> = values
            .iter()
            .filter_map(|&(id, frames)| {
                let ValueParameter::Timecode(frame) = self.values.get_mut(&id)? else {
                    return None;
                };
                let frames = frames.clamp(frame.min, frame.max);
                changed |= frame.frames != frames;
                frame.frames = frames;
                Some(ParamSnapshot {
                    id,
                    value: ParamValue::String(frames.to_string()),
                })
            })
            .collect();
        if !changed {
            return;
        }
        let session = self.active.as_ref().expect("active Timecode").session;
        let legacy = values
            .first()
            .filter(|first| values.iter().all(|next| first.value == next.value))
            .and_then(|first| match &first.value {
                ParamValue::String(text) => Some(EditOperation::SetString(text.clone())),
                _ => None,
            });
        self.queue_targets(session, values, legacy);
    }

    /// Registers the two control points as one four-component value.
    pub fn insert_bezier(&mut self, id: ParamId, value: [f64; 4]) -> bool {
        if self.is_vector_member(id) || !value.iter().all(|v| v.is_finite()) {
            return false;
        }
        self.insert_value(id, ValueParameter::Bezier(value.map(|v| v.clamp(0.0, 1.0))));
        true
    }

    #[must_use]
    pub fn bezier(&self, id: ParamId) -> Option<[f64; 4]> {
        match self.values.get(&id)? {
            ValueParameter::Bezier(value) => Some(*value),
            _ => None,
        }
    }

    pub fn begin_bezier(&mut self, id: ParamId, point: usize) -> bool {
        if point > 1 || self.bezier(id).is_none() {
            return false;
        }
        self.finish_before_edit();
        self.select(id, false, false);
        let value = self.values[&id].snapshot();
        self.capture(
            id,
            vec![ParamSnapshot { id, value }],
            Some(Scrub::Bezier(point)),
            None,
        );
        true
    }

    pub fn preview_bezier(&mut self, id: ParamId, coords: [f32; 2]) -> bool {
        let Some(edit) = self.active.as_ref().filter(|edit| edit.source == id) else {
            return false;
        };
        let Some(Scrub::Bezier(point)) = edit.scrub else {
            return false;
        };
        if !coords.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some(ValueParameter::Bezier(value)) = self.values.get_mut(&id) else {
            return false;
        };
        let coords = coords.map(|v| f64::from(v.clamp(0.0, 1.0)));
        if value[point * 2..point * 2 + 2] != coords {
            value[point * 2..point * 2 + 2].copy_from_slice(&coords);
            let next = ParamValue::Vector {
                value: *value,
                dimensions: 4,
            };
            let legacy = super::vector::vector_delta(&edit.targets[0].value, &next);
            self.queue_targets(
                edit.session,
                vec![ParamSnapshot { id, value: next }],
                legacy,
            );
        }
        true
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn parse_draft(text: &str, start: i64, index: usize, fps: u32) -> Option<i64> {
    const EXACT: u64 = 1 << 53;
    if text.trim() == "x" {
        return Some(start);
    }
    parse_timecode(text, fps).or_else(|| {
        // Literal edits remain exact throughout i64; the arithmetic evaluator is f64.
        let x = if start.unsigned_abs() <= EXACT {
            start as f64
        } else {
            f64::NAN
        };
        let rounded = expression::timecode(text, x, index as f64, fps)?.round();
        (rounded.abs() <= EXACT as f64).then_some(rounded as i64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EditEvent, NumberOptions, SlintEditEvent};

    const A: ParamId = ParamId::from_u64(1);
    const B: ParamId = ParamId::from_u64(2);
    const N: ParamId = ParamId::from_u64(3);

    #[test]
    fn timecode_formats_parses_and_steps_exact_frames() {
        let mut editor = Editor::default();
        editor.insert_timecode(A, 1476, 24);
        assert_eq!(
            editor
                .timecode_view(A, TimecodeFormat::Frames)
                .unwrap()
                .text,
            "1476F"
        );
        assert_eq!(
            editor.timecode_view(A, TimecodeFormat::Smpte).unwrap().text,
            "01:01:12"
        );
        assert!(editor.begin_timecode(A, false));
        assert!(editor.commit_timecode(A, "1.5s"));
        assert_eq!(editor.frames(A), Some(36));
        assert!(editor.step_timecode(A, 1, TimecodeUnit::Second));
        assert!(editor.step_timecode(A, -1, TimecodeUnit::Frame));
        assert!(editor.step_timecode(A, 1, TimecodeUnit::Minute));
        assert_eq!(editor.frames(A), Some(1499));
        editor.insert_timecode(B, 0, 30);
        assert!(editor.begin_timecode(B, false));
        assert!(editor.commit_timecode(B, "1:00"));
        assert_eq!(editor.frames(B), Some(30));
        assert!(editor.begin_timecode(B, false));
        assert!(editor.commit_timecode(B, "9223372036854775806"));
        assert!(editor.step_timecode(B, 1, TimecodeUnit::Frame));
        assert_eq!(editor.frames(B), Some(i64::MAX));
        let event = editor.drain_events().collect::<Vec<_>>();
        assert!(matches!(&event[event.len() - 2],
            EditEvent::Update { operation: EditOperation::SetString(text), .. } if text == "9223372036854775807"
        ));
    }

    #[test]
    fn same_rate_and_mixed_rate_timecodes_eval_captured_x_index_and_fps() {
        let mut editor = Editor::default();
        editor.insert_timecode(A, 24, 24);
        editor.insert_number(N, 10.0, NumberOptions::default());
        editor.insert_timecode(B, 30, 30);
        editor.select(A, false, false);
        editor.select(N, false, true);
        editor.select(B, false, true);
        assert!(editor.begin_timecode(A, false));
        assert!(editor.preview_timecode(A, "x + i + fps + 1:00 + 2f"));
        assert_eq!([editor.frames(A), editor.frames(B)], [Some(74), Some(94)]);
        assert_eq!(editor.number(N), Some(10.0));
        editor.cancel_from(A);
        assert_eq!([editor.frames(A), editor.frames(B)], [Some(24), Some(30)]);
        let events = editor.drain_slint_events().collect::<Vec<_>>();
        assert!(matches!(events.as_slice(), [
            SlintEditEvent::Core(EditEvent::Begin { session, .. }),
            SlintEditEvent::SetTargets { session: update, values },
            SlintEditEvent::Core(EditEvent::Cancel { session: cancel }),
        ] if session == update && update == cancel && values.len() == 2));
    }

    #[test]
    fn timecode_snap_preserves_the_remainder_and_external_update_cancels_the_drag() {
        let mut editor = Editor::default();
        editor.insert_timecode(A, 29, 24);
        assert!(editor.begin_timecode(A, true));
        assert!(editor.scrub_timecode(A, 9.0, TimecodeUnit::Second, true));
        assert_eq!(editor.frames(A), Some(53));
        assert!(editor.scrub_timecode(A, 0.0, TimecodeUnit::Frame, false));
        assert_eq!(editor.frames(A), Some(53));
        assert!(editor.scrub_timecode(A, 4.0, TimecodeUnit::Frame, false));
        assert_eq!(editor.frames(A), Some(54));
        editor.cancel_from(A);
        assert_eq!(editor.frames(A), Some(29));
        editor.begin_timecode(A, true);
        editor.scrub_timecode(A, 10.0, TimecodeUnit::Second, true);
        editor.set_frames(A, i64::MIN);
        assert_eq!(editor.frames(A), Some(i64::MIN));
        assert!(!editor.commit_scrub(A));
        assert_eq!(
            editor.timecode_view(A, TimecodeFormat::Smpte).unwrap().fps,
            24
        );
    }

    #[test]
    fn bezier_clamps_and_emits_one_four_component_snapshot_per_preview() {
        let mut editor = Editor::default();
        let start = [0.25, 0.1, 0.25, 1.0];
        assert!(editor.insert_bezier(A, start));
        assert!(editor.begin_bezier(A, 0));
        assert!(editor.preview_bezier(A, [0.5, 0.75]));
        assert_eq!(editor.bezier(A), Some([0.5, 0.75, 0.25, 1.0]));
        assert!(editor.preview_bezier(A, [-0.5, 1.75]));
        assert_eq!(editor.bezier(A), Some([0.0, 1.0, 0.25, 1.0]));
        editor.cancel_from(A);
        assert_eq!(editor.bezier(A), Some(start));
        let events = editor.drain_slint_events().collect::<Vec<_>>();
        assert!(matches!(events.as_slice(), [
            SlintEditEvent::Core(EditEvent::Begin { targets, session, .. }),
            SlintEditEvent::SetTargets { session: a, .. },
            SlintEditEvent::SetTargets { session: b, values },
            SlintEditEvent::Core(EditEvent::Cancel { session: end }),
        ] if targets.len() == 1 && values.len() == 1 && session == a && a == b && b == end));
    }
}

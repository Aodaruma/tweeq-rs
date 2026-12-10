use std::collections::BTreeMap;

use tweeq_core::{
    EditEvent, EditOperation, EditSessionId, EditSessions, GestureModifiers, NumberConstraints,
    OrderedSelection, ParamId, ParamSnapshot, ParamValue, SelectionRect, TweakGesture, quantize,
};

use crate::color::{
    ColorAdjustment, ColorChannel, ColorMode, ColorParameter, ColorView, format_hex, parse_hex,
};
use crate::expression;
use crate::rotary::Rotary;
mod schema;
mod timeline;
pub use schema::{ComplexField, ComplexFieldError, ComplexInput};
mod vector;
pub use timeline::{TimecodeFormat, TimecodeView};
use timeline::{TimecodeParameter, TimecodeSample};
use vector::VectorParameter;
pub use vector::VectorRegistrationError;

/// Numeric constraints and interaction options kept on the Rust side.
#[derive(Debug, Clone, Copy, Default)]
pub struct NumberOptions {
    pub constraints: NumberConstraints,
    pub snap: Option<f64>,
    pub default_value: Option<f64>,
}

impl NumberOptions {
    fn range(self) -> Option<(f64, f64)> {
        let min = self.constraints.min?;
        let max = self.constraints.max?;
        let span = max - min;
        (span.is_finite() && span > 0.0).then_some((min, span))
    }

    fn constrain(self, value: f64, step: bool) -> f64 {
        let stepped = self.constraints.validate(value, step).value;
        self.constraints.validate(stepped, false).value
    }
}

/// Presentation data for one numeric control.
#[derive(Debug, Clone, PartialEq)]
pub struct NumberView {
    pub display: String,
    pub edit_text: String,
    pub fraction: f32,
    pub bounded: bool,
    pub selected: bool,
}

/// Coordinates of a numeric drag in logical pixels.
#[derive(Debug, Clone, Copy)]
pub struct ScrubStart {
    pub x: f32,
    pub width: f32,
    pub modifiers: GestureModifiers,
}

#[derive(Debug, Clone, Copy)]
struct NumberParameter {
    value: f64,
    options: NumberOptions,
    axis: Option<(ParamId, usize)>,
}

#[derive(Debug)]
enum Scrub {
    Numeric {
        gesture: TweakGesture,
        base: f64,
        speed: f64,
        bar: bool,
        absolute: bool,
    },
    Rotary(Rotary),
    Translate,
    Timecode(Vec<TimecodeSample>),
    Bezier(usize),
}

#[derive(Debug)]
struct Active {
    source: ParamId,
    session: EditSessionId,
    targets: Vec<ParamSnapshot>,
    event_targets: Vec<ParamSnapshot>,
    linked_axes: Vec<(ParamId, usize)>,
    number_indices: Vec<usize>,
    scrub: Option<Scrub>,
    last: Option<EditOperation>,
    text_valid: Option<bool>,
    absolute_color: Option<ColorParameter>,
    color_drag: Option<ColorDrag>,
    drum: Option<DrumDrag>,
    legacy_replay: bool,
}

#[derive(Debug)]
struct DrumDrag {
    position: f64,
    last: i32,
}

#[derive(Debug)]
enum ValueParameter {
    Boolean(bool),
    String(String),
    Choice(i32),
    Timecode(TimecodeParameter),
    Bezier([f64; 4]),
}

impl ValueParameter {
    fn snapshot(&self) -> ParamValue {
        match self {
            Self::Boolean(value) => ParamValue::Boolean(*value),
            Self::String(value) => ParamValue::String(value.clone()),
            Self::Choice(index) => ParamValue::Number(f64::from(*index)),
            Self::Timecode(value) => ParamValue::String(value.frames.to_string()),
            Self::Bezier(value) => ParamValue::Vector {
                value: *value,
                dimensions: 4,
            },
        }
    }

    fn restore(&mut self, value: &ParamValue) {
        match (self, value) {
            (Self::Boolean(slot), ParamValue::Boolean(value)) => *slot = *value,
            (Self::String(slot), ParamValue::String(value)) => slot.clone_from(value),
            (Self::Choice(slot), ParamValue::Number(value)) => {
                if let Some(index) = choice_index(*value) {
                    *slot = index;
                }
            }
            (Self::Timecode(slot), ParamValue::String(text)) => {
                if let Ok(frames) = text.parse::<i64>() {
                    slot.frames = frames.clamp(slot.min, slot.max);
                }
            }
            (
                Self::Bezier(slot),
                ParamValue::Vector {
                    value,
                    dimensions: 4,
                },
            ) => {
                if value.iter().all(|v| v.is_finite()) {
                    *slot = value.map(|v| v.clamp(0.0, 1.0));
                }
            }
            _ => {}
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn choice_index(value: f64) -> Option<i32> {
    (value.fract() == 0.0 && (-1.0..=f64::from(i32::MAX)).contains(&value)).then_some(value as i32)
}

#[derive(Debug)]
struct ColorDrag {
    captured: Vec<(ParamId, ColorParameter)>,
    baseline: Vec<(ParamId, ColorParameter)>,
    mode: Option<ColorMode>,
    motion: [f32; 2],
}

/// An edit event from the Slint adapter.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SlintEditEvent {
    Core(EditEvent),
    /// Replaces each listed target's preview with its already validated value.
    /// The matching `Begin` still owns the starting snapshots for Cancel and Undo.
    SetTargets {
        session: EditSessionId,
        values: Vec<ParamSnapshot>,
    },
    /// Cumulative relative gesture for a single color. Multiple colors use `SetTargets`.
    RelativeColor {
        session: EditSessionId,
        adjustment: ColorAdjustment,
    },
    /// Subsequent relative adjustments use the last preview as their baseline.
    RelativeColorRebase {
        session: EditSessionId,
    },
    /// Inverts each captured boolean independently within the current transaction.
    InvertBooleans {
        session: EditSessionId,
    },
}

#[derive(Debug)]
enum PendingEvent {
    Shared(EditEvent),
    Projected {
        slint: SlintEditEvent,
        legacy: Option<EditEvent>,
    },
}

/// Editing state shared by the controls in one Slint window.
#[derive(Debug, Default)]
pub struct Editor {
    numbers: BTreeMap<ParamId, NumberParameter>,
    vectors: BTreeMap<ParamId, VectorParameter>,
    colors: BTreeMap<ParamId, ColorParameter>,
    values: BTreeMap<ParamId, ValueParameter>,
    order: Vec<ParamId>,
    selection: OrderedSelection,
    registration_anchor: Option<ParamId>,
    sessions: EditSessions,
    slint_events: Vec<PendingEvent>,
    active: Option<Active>,
}

impl Editor {
    /// Registers a numeric parameter in visual selection order.
    pub fn insert_number(&mut self, id: ParamId, value: f64, options: NumberOptions) {
        if self.is_vector_member(id) {
            return;
        }
        self.cancel();
        if !self.contains(id) {
            self.order.push(id);
        }
        self.colors.remove(&id);
        self.values.remove(&id);
        self.numbers.insert(
            id,
            NumberParameter {
                value,
                options,
                axis: None,
            },
        );
    }

    /// Removes a parameter and cancels any edit that captured it.
    pub fn remove_number(&mut self, id: ParamId) {
        if !self.numbers.contains_key(&id) || self.is_vector_member(id) {
            return;
        }
        self.cancel_if_target(id);
        self.numbers.remove(&id);
        self.order.retain(|candidate| *candidate != id);
        self.selection.remove(id);
    }

    /// Applies a value from the host, such as an undo or external update.
    pub fn set_number(&mut self, id: ParamId, value: f64) {
        self.cancel_if_target(id);
        if let Some(parameter) = self.numbers.get_mut(&id) {
            parameter.value = value;
        }
    }

    /// Returns the current numeric value, including any active preview.
    #[must_use]
    pub fn number(&self, id: ParamId) -> Option<f64> {
        Some(self.numbers.get(&id)?.value)
    }

    /// Returns the constraints and interaction settings for a Number or vector axis.
    #[must_use]
    pub fn number_options(&self, id: ParamId) -> Option<NumberOptions> {
        Some(self.numbers.get(&id)?.options)
    }

    /// Registers a normalized RGBA color in visual selection order.
    pub fn insert_color(&mut self, id: ParamId, rgba: [f32; 4]) {
        if self.is_vector_member(id) {
            return;
        }
        self.cancel();
        if !self.contains(id) {
            self.order.push(id);
        }
        self.numbers.remove(&id);
        self.values.remove(&id);
        self.colors.insert(id, ColorParameter::new(rgba));
    }

    /// Registers a boolean in visual selection order.
    pub fn insert_boolean(&mut self, id: ParamId, value: bool) {
        self.insert_value(id, ValueParameter::Boolean(value));
    }

    /// Registers a string in visual selection order.
    pub fn insert_string(&mut self, id: ParamId, value: impl Into<String>) {
        self.insert_value(id, ValueParameter::String(value.into()));
    }

    /// Registers an option index for a Radio or Drum. Use -1 for no selection.
    pub fn insert_choice(&mut self, id: ParamId, index: i32) {
        self.insert_value(id, ValueParameter::Choice(index.max(-1)));
    }

    fn insert_value(&mut self, id: ParamId, value: ValueParameter) {
        if self.is_vector_member(id) {
            return;
        }
        self.cancel();
        if !self.contains(id) {
            self.order.push(id);
        }
        self.numbers.remove(&id);
        self.colors.remove(&id);
        self.values.insert(id, value);
    }

    /// Reports whether the given parameter belongs to the current selection.
    #[must_use]
    pub fn is_selected(&self, id: ParamId) -> bool {
        self.selection.as_slice().contains(&id)
    }

    /// Returns the full selection order, including parameters of other types.
    #[must_use]
    pub fn selected_ids(&self) -> &[ParamId] {
        self.selection.as_slice()
    }

    /// Reads a boolean value including any current preview.
    #[must_use]
    pub fn boolean(&self, id: ParamId) -> Option<bool> {
        match self.values.get(&id)? {
            ValueParameter::Boolean(value) => Some(*value),
            _ => None,
        }
    }

    /// Reads a string including any current preview.
    #[must_use]
    pub fn string(&self, id: ParamId) -> Option<&str> {
        match self.values.get(&id)? {
            ValueParameter::String(value) => Some(value),
            _ => None,
        }
    }

    /// Reads a Radio or Drum option index including any current preview.
    #[must_use]
    pub fn choice(&self, id: ParamId) -> Option<i32> {
        match self.values.get(&id)? {
            ValueParameter::Choice(index) => Some(*index),
            _ => None,
        }
    }

    /// Reads the current typed value, including any preview.
    #[must_use]
    pub fn value(&self, id: ParamId) -> Option<ParamValue> {
        self.number(id)
            .map(ParamValue::Number)
            .or_else(|| {
                self.colors
                    .get(&id)
                    .map(|color| ParamValue::Color(color.rgba))
            })
            .or_else(|| self.values.get(&id).map(ValueParameter::snapshot))
            .or_else(|| self.vector_snapshot(id).map(|snapshot| snapshot.value))
    }

    /// Restores a previously captured value, such as an undo.
    pub fn set_snapshot(&mut self, snapshot: &ParamSnapshot) {
        if self.vectors.contains_key(&snapshot.id)
            && let ParamValue::Vector { value, dimensions } = snapshot.value
            && let Some(values) = value.get(..usize::from(dimensions))
        {
            self.set_vector(snapshot.id, values);
            return;
        }
        if self.values.contains_key(&snapshot.id) {
            self.cancel_if_target(snapshot.id);
            if let Some(value) = self.values.get_mut(&snapshot.id) {
                value.restore(&snapshot.value);
            }
            return;
        }
        match snapshot.value {
            ParamValue::Number(value) => self.set_number(snapshot.id, value),
            ParamValue::Color(value) => {
                self.cancel_if_target(snapshot.id);
                if let Some(color) = self.colors.get_mut(&snapshot.id) {
                    color.set(value);
                }
            }
            _ => {}
        }
    }

    /// Returns the display data for a registered color.
    #[must_use]
    pub fn color_view(&self, id: ParamId) -> Option<ColorView> {
        let color = *self.colors.get(&id)?;
        Some(ColorView {
            rgba: color.rgba,
            hsva: color.hsva(),
            hex: format_hex(color.rgba),
            selected: self.is_selected(id),
        })
    }

    /// Opens a color transaction for a picker gesture.
    pub fn begin_color(&mut self, id: ParamId) -> bool {
        if !self.colors.contains_key(&id) {
            return false;
        }
        self.finish_before_edit();
        let color = self.colors[&id];
        self.select(id, false, false);
        self.capture(
            id,
            vec![ParamSnapshot {
                id,
                value: ParamValue::Color(color.rgba),
            }],
            None,
            Some(color),
        );
        true
    }

    /// Captures the selected colors for a relative edit.
    pub fn begin_relative_color(&mut self, id: ParamId) -> bool {
        if !self.colors.contains_key(&id) {
            return false;
        }
        self.finish_before_edit();
        self.select(id, false, false);
        let captured: Vec<_> = self
            .selection
            .as_slice()
            .iter()
            .copied()
            .filter_map(|key| self.colors.get(&key).map(|color| (key, *color)))
            .collect();
        let targets = captured
            .iter()
            .map(|(id, color)| ParamSnapshot {
                id: *id,
                value: ParamValue::Color(color.rgba),
            })
            .collect();
        let active = self.capture(id, targets, None, None);
        active.color_drag = Some(ColorDrag {
            baseline: captured.clone(),
            captured,
            mode: None,
            motion: [0.0, 0.0],
        });
        true
    }

    /// Applies one relative movement sample to every captured color.
    pub fn scrub_color(&mut self, id: ParamId, motion: [f32; 2], mode: ColorMode) -> bool {
        if !motion.into_iter().all(f32::is_finite) {
            return false;
        }
        let Some(active) = self.active.as_mut().filter(|edit| edit.source == id) else {
            return false;
        };
        let Some(drag) = &mut active.color_drag else {
            return false;
        };
        let rebase = drag.mode.is_some_and(|previous| previous != mode);
        if rebase {
            for (key, color) in &mut drag.baseline {
                *color = self.colors[key];
            }
            drag.motion = [0.0, 0.0];
        }
        drag.mode = Some(mode);
        let single = drag.baseline.len() == 1;
        let mut adjustment = ColorAdjustment {
            mode,
            motion: [drag.motion[0] + motion[0], drag.motion[1] + motion[1]],
        };
        let Some(&(_, initial)) = drag.baseline.iter().find(|(key, _)| *key == id) else {
            return false;
        };
        adjustment.clamp_motion(initial);
        if !adjustment.motion.into_iter().all(f32::is_finite) {
            return false;
        }
        drag.motion = adjustment.motion;
        let mut values = Vec::new();
        if motion != [0.0, 0.0] {
            let current = adjustment.transform(initial);
            for &(key, baseline) in &drag.baseline {
                let next = if key == id {
                    current
                } else {
                    adjustment.propagate(initial, current, baseline)
                };
                self.colors.insert(key, next);
                if !single {
                    values.push(ParamSnapshot {
                        id: key,
                        value: ParamValue::Color(next.rgba),
                    });
                }
            }
        }
        let session = active.session;
        if !single {
            if !values.is_empty() {
                self.queue_targets(session, values, None);
            }
            return true;
        }
        self.flush_sessions();
        if rebase {
            self.slint_events.push(PendingEvent::Projected {
                slint: SlintEditEvent::RelativeColorRebase { session },
                legacy: None,
            });
        }
        if motion != [0.0, 0.0] {
            let rgba = self.colors[&id].rgba;
            let update = EditEvent::Update {
                session,
                operation: EditOperation::SetColor(rgba),
            };
            let replayable = adjustment
                .apply(initial.rgba)
                .into_iter()
                .zip(rgba)
                .all(|(replayed, actual)| (replayed - actual).abs() <= f32::EPSILON);
            self.slint_events.push(PendingEvent::Projected {
                slint: if replayable {
                    SlintEditEvent::RelativeColor {
                        session,
                        adjustment,
                    }
                } else {
                    // An achromatic RGBA baseline may not encode the editor's HSVA.
                    SlintEditEvent::Core(update.clone())
                },
                legacy: Some(update),
            });
        }
        true
    }

    /// Updates one normalized channel during a color transaction.
    pub fn preview_channel(&mut self, id: ParamId, channel: ColorChannel, value: f32) -> bool {
        if !self.active_absolute_color(id) || !value.is_finite() {
            return false;
        }
        let Some(color) = self.colors.get_mut(&id) else {
            return false;
        };
        color.change(channel, value);
        let rgba = color.rgba;
        self.apply(EditOperation::SetColor(rgba), false);
        true
    }

    /// Updates both coordinates of a saturation/value pad.
    pub fn preview_sv(&mut self, id: ParamId, saturation: f32, value: f32) -> bool {
        if !self.active_absolute_color(id) || !saturation.is_finite() || !value.is_finite() {
            return false;
        }
        let Some(color) = self.colors.get_mut(&id) else {
            return false;
        };
        let [hue, _, _, alpha] = color.hsva();
        color.set_hsva([hue, saturation, value, alpha]);
        let rgba = color.rgba;
        self.apply(EditOperation::SetColor(rgba), false);
        true
    }

    /// Commits a channel typed as a normalized decimal.
    pub fn set_color_channel(&mut self, id: ParamId, channel: ColorChannel, text: &str) -> bool {
        let Ok(value) = text.trim().parse::<f32>() else {
            return false;
        };
        if !value.is_finite() || !self.begin_color(id) {
            return false;
        }
        self.preview_channel(id, channel, value);
        self.commit_color(id)
    }

    /// Commits RGB or RGBA hex input as one color edit.
    pub fn set_color_hex(&mut self, id: ParamId, text: &str) -> bool {
        self.set_color_hex_with_alpha(id, text, false)
    }

    /// When `keep_alpha` is set, RGB-only input leaves the separate alpha channel unchanged.
    pub fn set_color_hex_with_alpha(&mut self, id: ParamId, text: &str, keep_alpha: bool) -> bool {
        if !self.preview_color_hex_impl(id, text, keep_alpha, false) {
            return false;
        }
        self.commit_color(id)
    }

    /// Updates a typed hex preview in one color transaction, opened on the first valid input.
    pub fn preview_color_hex(&mut self, id: ParamId, text: &str, keep_alpha: bool) -> bool {
        self.preview_color_hex_impl(id, text, keep_alpha, true)
    }

    fn preview_color_hex_impl(
        &mut self,
        id: ParamId,
        text: &str,
        keep_alpha: bool,
        reuse: bool,
    ) -> bool {
        let Some(mut rgba) = parse_hex(text) else {
            return false;
        };
        if !(reuse && self.active_absolute_color(id) || self.begin_color(id)) {
            return false;
        }
        if keep_alpha
            && text.trim().trim_start_matches('#').len() == 6
            && let Some(ParamSnapshot {
                value: ParamValue::Color(initial),
                ..
            }) = self.active.as_ref().and_then(|edit| edit.targets.first())
        {
            rgba[3] = initial[3];
        }
        self.apply(EditOperation::SetColor(rgba), false);
        true
    }

    /// Closes a color gesture as a single undoable transaction.
    pub fn commit_color(&mut self, id: ParamId) -> bool {
        if !self.active.as_ref().is_some_and(|active| {
            active.source == id && (active.absolute_color.is_some() || active.color_drag.is_some())
        }) {
            return false;
        }
        self.finish(true);
        true
    }

    /// Returns the data needed for the Slint view.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn number_view(&self, id: ParamId) -> Option<NumberView> {
        let NumberParameter { value, options, .. } = *self.numbers.get(&id)?;
        let precision = usize::from(options.constraints.precision.min(15));
        let display = if value != 0.0 && !(1e-6..1e12).contains(&value.abs()) {
            format!("{value:.precision$e}")
        } else {
            let formatted = format!("{value:.precision$}");
            if formatted.contains('.') {
                formatted
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            } else {
                formatted
            }
        };
        let range = options.range();
        let fraction = range
            .filter(|_| value.is_finite())
            .map_or(0.0, |(min, span)| ((value - min) / span).clamp(0.0, 1.0));
        Some(NumberView {
            display,
            edit_text: value.to_string(),
            fraction: fraction as f32,
            bounded: range.is_some(),
            selected: self.is_selected(id),
        })
    }

    /// Updates selection without screen bounds. Ctrl toggles and Shift extends
    /// the inclusive registration-order interval from the last non-range anchor.
    pub fn select(&mut self, id: ParamId, range: bool, toggle: bool) {
        if !self.contains(id) {
            return;
        }
        if range {
            let start = self
                .registration_anchor
                .and_then(|anchor| self.order.iter().position(|candidate| *candidate == anchor));
            let end = self.order.iter().position(|candidate| *candidate == id);
            if let (Some(start), Some(end)) = (start, end) {
                let range = start.min(end)..=start.max(end);
                let previous = std::mem::take(&mut self.selection);
                for (index, &candidate) in self.order.iter().enumerate() {
                    if range.contains(&index) || previous.as_slice().contains(&candidate) {
                        self.selection.select(candidate);
                    }
                }
            } else {
                self.select_only(id);
            }
        } else if toggle {
            if !self.selection.remove(id) {
                self.selection.select(id);
                self.registration_anchor = Some(id);
            }
        } else if !self.is_selected(id) {
            self.select_only(id);
        }
    }

    fn select_only(&mut self, id: ParamId) {
        self.selection.clear();
        self.selection.select(id);
        self.registration_anchor = Some(id);
    }

    /// Selects using current input bounds in a common logical-pixel coordinate space.
    /// Ctrl/Command moves the new focus to the end; Shift extends from the last
    /// selected input by intersection and projection. An empty slice uses `select`.
    pub fn select_with_bounds(
        &mut self,
        id: ParamId,
        shift: bool,
        control: bool,
        bounds: &[(ParamId, SelectionRect)],
    ) {
        if bounds.is_empty() || !(shift || control) {
            self.select(id, shift, control);
        } else if self.contains(id) {
            if shift {
                let by_id: BTreeMap<_, _> = bounds.iter().copied().collect();
                let registered: Vec<_> = self
                    .order
                    .iter()
                    .filter_map(|id| by_id.get(id).map(|rect| (*id, *rect)))
                    .collect();
                self.selection.select_range(&registered, id);
            } else {
                self.selection.select(id);
            }
            self.registration_anchor = Some(id);
        }
    }

    /// Opens a transaction for a boolean, string, or choice. Boolean and string
    /// edits include selected parameters of their own type.
    pub fn begin_value(&mut self, source: ParamId) -> bool {
        if !matches!(
            self.values.get(&source),
            Some(
                ValueParameter::Boolean(_) | ValueParameter::String(_) | ValueParameter::Choice(_)
            )
        ) {
            return false;
        }
        self.finish_before_edit();
        self.select(source, false, false);
        let kind = std::mem::discriminant(&self.values[&source]);
        let targets = self
            .selection
            .as_slice()
            .iter()
            .copied()
            .filter_map(|id| {
                let value = self.values.get(&id)?;
                let compatible = id == source
                    || (!matches!(value, ValueParameter::Choice(_))
                        && std::mem::discriminant(value) == kind);
                compatible.then(|| ParamSnapshot {
                    id,
                    value: value.snapshot(),
                })
            })
            .collect();
        self.capture(source, targets, None, None);
        true
    }

    /// Updates a registered value during its edit. Choice indices use `SetNumber`.
    pub fn preview_value(&mut self, id: ParamId, operation: EditOperation) -> bool {
        if !self.active_value(id) {
            return false;
        }
        let compatible = match (&self.values[&id], &operation) {
            (ValueParameter::Boolean(_), EditOperation::SetBoolean(_))
            | (ValueParameter::String(_), EditOperation::SetString(_)) => true,
            (ValueParameter::Choice(_), EditOperation::SetNumber(value)) => {
                choice_index(*value).is_some()
            }
            _ => false,
        };
        if compatible
            && self
                .active
                .as_ref()
                .is_some_and(|active| active.last.as_ref() != Some(&operation))
        {
            self.apply(operation, false);
        }
        compatible
    }

    /// Inverts the registered boolean and each selected boolean as one edit.
    pub fn toggle_booleans(&mut self, id: ParamId) -> bool {
        let Some(initial) = self.boolean(id) else {
            return false;
        };
        if !self.begin_value(id) {
            return false;
        }
        if let Some(active) = &mut self.active {
            if active
                .targets
                .iter()
                .all(|target| target.value == ParamValue::Boolean(initial))
            {
                self.apply(EditOperation::SetBoolean(!initial), false);
                self.finish(true);
                return true;
            }
            for target in &active.targets {
                if let ParamValue::Boolean(value) = target.value {
                    self.values
                        .insert(target.id, ValueParameter::Boolean(!value));
                }
            }
            active.legacy_replay = false;
            let session = active.session;
            self.flush_sessions();
            self.slint_events.push(PendingEvent::Projected {
                slint: SlintEditEvent::InvertBooleans { session },
                legacy: None,
            });
        }
        self.finish(true);
        true
    }

    /// Finishes the registered value edit as a single undo step.
    pub fn commit_value(&mut self, id: ParamId) -> bool {
        if !self.active_value(id) {
            return false;
        }
        self.finish(true);
        true
    }

    /// Captures a Drum option and the number of items in its current list.
    pub fn begin_drum(&mut self, id: ParamId, count: i32) -> bool {
        let Some(index) = self.choice(id) else {
            return false;
        };
        if count <= 0 || !self.begin_value(id) {
            return false;
        }
        if let Some(active) = &mut self.active {
            active.drum = Some(DrumDrag {
                position: f64::from(index.clamp(0, count - 1)),
                last: count - 1,
            });
        }
        true
    }

    /// Drags one step per 40 logical pixels. No excess motion accumulates at the ends.
    pub fn scrub_drum(&mut self, id: ParamId, dx: f32) -> bool {
        if !dx.is_finite() {
            return false;
        }
        let Some(drum) = self
            .active
            .as_mut()
            .filter(|active| active.source == id)
            .and_then(|active| active.drum.as_mut())
        else {
            return false;
        };
        drum.position = (drum.position - f64::from(dx) / 40.0).clamp(0.0, f64::from(drum.last));
        let index = drum.position.round();
        if self.choice(id).map(f64::from) != Some(index) {
            self.preview_value(id, EditOperation::SetNumber(index));
        }
        true
    }

    /// Reads the fractional Drum position during a drag, otherwise the selected index.
    #[must_use]
    pub fn drum_position(&self, id: ParamId) -> Option<f64> {
        self.active
            .as_ref()
            .filter(|active| active.source == id)
            .and_then(|active| active.drum.as_ref())
            .map(|drum| drum.position)
            .or_else(|| self.choice(id).map(f64::from))
    }

    /// Selects the first option whose label starts with the typed prefix.
    pub fn choose_prefix(
        &mut self,
        id: ParamId,
        prefix: &str,
        labels: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> bool {
        let Some(current) = self.choice(id) else {
            return false;
        };
        let prefix = prefix.to_lowercase();
        let Some(index) = labels
            .into_iter()
            .position(|label| label.as_ref().to_lowercase().starts_with(&prefix))
            .and_then(|index| i32::try_from(index).ok())
        else {
            return false;
        };
        current == index
            || (self.begin_value(id)
                && self.preview_value(id, EditOperation::SetNumber(f64::from(index)))
                && self.commit_value(id))
    }

    /// Returns the live gesture sensitivity and horizontal weighting of a numeric scrub.
    #[must_use]
    pub fn number_drag_scale(&self, id: ParamId) -> Option<(f64, f64)> {
        let edit = self.active.as_ref().filter(|edit| edit.source == id)?;
        match edit.scrub.as_ref()? {
            Scrub::Numeric { gesture, .. } => Some((gesture.speed(), gesture.horizontal_weight())),
            _ => None,
        }
    }

    fn active_value(&self, id: ParamId) -> bool {
        self.values.contains_key(&id)
            && self
                .active
                .as_ref()
                .is_some_and(|active| active.source == id)
    }

    /// Opens a text edit, capturing the original values of all targets.
    pub fn begin_text(&mut self, id: ParamId) -> bool {
        self.begin(id, None)
    }

    /// Starts either a bounded bar drag or a relative scrub.
    pub fn begin_scrub(&mut self, id: ParamId, start: ScrubStart) -> bool {
        self.begin_number_drag(id, start, false, true)
    }

    /// Starts a drag on the bar or a relative scrub from its handle/grip.
    pub fn begin_number_drag(
        &mut self,
        id: ParamId,
        start: ScrubStart,
        relative: bool,
        bar: bool,
    ) -> bool {
        self.finish_before_edit();
        let Some(parameter) = self.numbers.get(&id) else {
            return false;
        };
        let width = f64::from(start.width).max(1.0);
        let range = parameter.options.range().filter(|_| bar);
        let mut absolute = false;
        let (base, speed) = range.map_or_else(
            || {
                let speed = parameter
                    .options
                    .constraints
                    .step
                    .filter(|step| step.is_finite() && *step > 0.0)
                    .map_or(1.0, |step| step / 20.0);
                (parameter.value, speed)
            },
            |(min, span)| {
                let fraction = (f64::from(start.x) / width).clamp(0.0, 1.0);
                absolute = !relative
                    && !start.modifiers.fine
                    && (min..=min + span).contains(&parameter.value);
                let base = if absolute {
                    span.mul_add(fraction, min)
                } else {
                    parameter.value
                };
                (base, span / width)
            },
        );
        self.begin(
            id,
            Some(Scrub::Numeric {
                gesture: TweakGesture::default(),
                base,
                speed,
                bar: range.is_some(),
                absolute,
            }),
        )
    }

    /// Starts an angular scrub around the center of a rotary control.
    pub fn begin_rotary(&mut self, id: ParamId, position: [f32; 2], size: [f32; 2]) -> bool {
        self.begin_rotary_drag(id, position, size, false, -90.0)
    }

    /// Starts continuous rotary motion, optionally aligning the dial to the initial bearing.
    pub fn begin_rotary_drag(
        &mut self,
        id: ParamId,
        position: [f32; 2],
        size: [f32; 2],
        absolute: bool,
        offset: f64,
    ) -> bool {
        self.finish_before_edit();
        let Some(degrees) = self.number(id) else {
            return false;
        };
        self.begin(
            id,
            Some(Scrub::Rotary(Rotary::new(
                position, size, degrees, absolute, offset,
            ))),
        )
    }

    /// The rotary's logical pointer offset from its center, including captured motion.
    #[must_use]
    pub fn rotary_pointer_offset(&self, id: ParamId) -> Option<[f64; 2]> {
        let active = self.active.as_ref().filter(|edit| edit.source == id)?;
        let Scrub::Rotary(rotary) = active.scrub.as_ref()? else {
            return None;
        };
        Some(rotary.position)
    }

    /// Switches the active rotary's selection mode without changing its accumulated angle.
    pub fn set_rotary_absolute(&mut self, id: ParamId, absolute: bool) {
        if let Some(active) = self.active.as_mut().filter(|edit| edit.source == id)
            && let Some(Scrub::Rotary(rotary)) = &mut active.scrub
        {
            rotary.absolute = absolute;
        }
    }

    /// Uses the source's step for a single keyboard edit of the selected numbers.
    pub fn increment_number(
        &mut self,
        id: ParamId,
        direction: i32,
        modifiers: GestureModifiers,
    ) -> bool {
        let Some(parameter) = self.numbers.get(&id).copied() else {
            return false;
        };
        let step = parameter
            .options
            .constraints
            .step
            .filter(|step| step.is_finite() && *step > 0.0);
        let unit = step.unwrap_or_else(|| {
            if parameter
                .options
                .range()
                .is_some_and(|(_, span)| span <= 1.0)
            {
                0.1
            } else {
                1.0
            }
        });
        let speed = if modifiers.fast {
            parameter.options.snap.unwrap_or(10.0)
        } else {
            1.0
        } * if modifiers.fine && step.is_none() {
            0.1
        } else {
            1.0
        };
        let delta = f64::from(direction.signum()) * unit * speed;
        if !delta.is_finite() || delta == 0.0 || !self.begin_text(id) {
            return false;
        }
        self.apply(EditOperation::AddNumber(delta), true);
        self.finish(true);
        true
    }

    /// Applies a logical-pixel motion sample to the active scrub.
    pub fn scrub(&mut self, id: ParamId, motion: [f32; 2], modifiers: GestureModifiers) -> bool {
        if !motion.into_iter().all(f32::is_finite) {
            return false;
        }
        let Some(active) = self.active.as_mut().filter(|edit| edit.source == id) else {
            return false;
        };
        let Some(scrub) = &mut active.scrub else {
            return false;
        };
        let Some(&parameter) = self.numbers.get(&id) else {
            return false;
        };
        let snap = parameter
            .options
            .snap
            .filter(|value| value.is_finite() && *value > 0.0);
        let mut snap_requested = modifiers.snap;
        let mut origin = parameter.options.constraints.min.unwrap_or(0.0);
        let absolute;
        let mut snap_step = snap.unwrap_or(10.0);
        let mut candidate = match scrub {
            Scrub::Numeric {
                gesture,
                base,
                speed,
                bar,
                absolute: align,
            } => {
                absolute = *align && active.targets.len() > 1;
                let update = gesture.update(
                    motion,
                    *speed,
                    modifiers,
                    snap_step,
                    10.0_f64.powi(-i32::from(parameter.options.constraints.precision.min(15)))
                        ..=if *bar { 1.0 } else { 1000.0 },
                );
                *base + update.accumulated_delta
            }
            Scrub::Rotary(rotary) => {
                let angle = rotary.update(motion, modifiers.fine);
                snap_requested |= modifiers.fast || rotary.in_snap_band();
                origin = 0.0;
                snap_step = snap.unwrap_or(45.0);
                absolute = rotary.absolute;
                angle
            }
            _ => return false,
        };
        if snap_requested {
            candidate = quantize(candidate, snap_step, origin);
        }
        if absolute && candidate.is_finite() {
            self.apply(EditOperation::SetNumber(candidate), false);
            return true;
        }
        let initial = active.targets.iter().find_map(|target| match target.value {
            ParamValue::Number(value) if target.id == id => Some(value),
            _ => None,
        });
        let Some(initial) = initial else { return false };
        let delta = candidate - initial;
        if !delta.is_finite() {
            return false;
        }
        self.apply(EditOperation::AddNumber(delta), false);
        true
    }

    /// Parses and commits a text edit. Invalid text leaves the edit open.
    pub fn commit_text(&mut self, id: ParamId, text: &str) -> bool {
        if !self.preview_text(id, text) {
            return false;
        }
        self.finish(true);
        true
    }

    /// Updates the preview for a number or arithmetic expression in the active text edit.
    pub fn preview_text(&mut self, id: ParamId, text: &str) -> bool {
        if !self.active.as_ref().is_some_and(|edit| {
            edit.source == id && edit.scrub.is_none() && self.numbers.contains_key(&id)
        }) {
            return false;
        }
        let valid = self.apply_text(id, text);
        if let Some(active) = &mut self.active {
            active.text_valid = Some(valid);
        }
        valid
    }

    fn apply_text(&mut self, id: ParamId, text: &str) -> bool {
        let active = self.active.as_ref().expect("active number text edit");
        let unchanged = active.targets.iter().any(|target| {
            target.id == id && matches!(target.value, ParamValue::Number(initial) if initial.is_finite() && text == initial.to_string())
        });
        let operation = if unchanged {
            if active.last.is_none() && active.legacy_replay {
                return true;
            }
            EditOperation::AddNumber(0.0)
        } else {
            if text.contains(['x', 'i']) {
                return self.preview_variable_expression(text);
            }
            let Some(value) = expression::number(text, 0.0, 0.0) else {
                return false;
            };
            EditOperation::SetNumber(value)
        };
        if active.last.as_ref() != Some(&operation) {
            self.apply(operation, !unchanged);
        }
        true
    }

    #[allow(clippy::cast_precision_loss, clippy::float_cmp)]
    fn preview_variable_expression(&mut self, text: &str) -> bool {
        let active = self.active.as_ref().expect("active number edit");
        // Evaluate every target first; an invalid result must not leave a partial preview.
        let Some(candidates) = active
            .targets
            .iter()
            .zip(&active.number_indices)
            .map(|(target, &index)| {
                let ParamValue::Number(initial) = target.value else {
                    return None;
                };
                expression::number(text, initial, index as f64)
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let first = candidates[0];
        if candidates.iter().all(|value| *value == first) {
            let operation = EditOperation::SetNumber(first);
            if active.last.as_ref() != Some(&operation) {
                self.apply(operation, true);
            }
            return true;
        }
        let session = active.session;
        let mut changed = false;
        let values = active
            .targets
            .iter()
            .zip(candidates)
            .map(|(target, candidate)| {
                let number = self.numbers.get_mut(&target.id).expect("captured number");
                let next = number.options.constrain(candidate, true);
                changed |= number.value != next;
                number.value = next;
                ParamSnapshot {
                    id: target.id,
                    value: ParamValue::Number(next),
                }
            })
            .collect();
        if changed {
            self.active.as_mut().expect("active number edit").last = None;
            if !self.publish_vector_previews() {
                self.queue_targets(session, values, None);
            }
        }
        true
    }

    /// Applies the configured default as one edit.
    pub fn reset_number(&mut self, id: ParamId) -> bool {
        let Some(value) = self
            .numbers
            .get(&id)
            .and_then(|parameter| parameter.options.default_value)
        else {
            return false;
        };
        if !value.is_finite() || !self.begin_text(id) {
            return false;
        }
        self.apply(EditOperation::SetNumber(value), true);
        self.finish(true);
        true
    }

    /// Finishes the active drag from this source and applies each target's step.
    pub fn commit_scrub(&mut self, id: ParamId) -> bool {
        let Some(active) = self
            .active
            .as_ref()
            .filter(|edit| edit.source == id && edit.scrub.is_some())
        else {
            return false;
        };
        if let Some(operation) = active.last.clone() {
            self.apply(operation, true);
        }
        self.finish(true);
        true
    }

    /// Cancels the active edit and restores its starting values.
    pub fn cancel(&mut self) {
        self.finish(false);
    }

    /// Cancels an edit only if it was started by this control.
    pub fn cancel_from(&mut self, id: ParamId) {
        if self.active.as_ref().is_some_and(|edit| edit.source == id) {
            self.cancel();
        }
    }

    /// Finishes a pending text field on focus loss. Other kinds of edits are untouched.
    pub fn blur_text(&mut self) {
        if let Some(valid) = self.active.as_ref().and_then(|edit| edit.text_valid) {
            self.finish(valid);
        }
    }

    fn finish_before_edit(&mut self) {
        // Slint may deliver the next field's begin before the previous field's blur.
        self.blur_text();
        self.cancel();
    }

    /// Returns core events including single-color swatch previews as `SetColor`.
    /// An edit with distinct per-target updates ends with `Cancel` in this projection.
    /// Hosts that need those updates should drain `drain_slint_events` instead.
    pub fn drain_events(&mut self) -> impl Iterator<Item = EditEvent> + '_ {
        self.flush_sessions();
        self.slint_events.drain(..).filter_map(|event| match event {
            PendingEvent::Shared(event) => Some(event),
            PendingEvent::Projected { legacy, .. } => legacy,
        })
    }

    /// Removes and returns both shared and Slint-specific events in order.
    pub fn drain_slint_events(&mut self) -> impl Iterator<Item = SlintEditEvent> + '_ {
        self.flush_sessions();
        self.slint_events.drain(..).map(|event| match event {
            PendingEvent::Shared(event) => SlintEditEvent::Core(event),
            PendingEvent::Projected { slint, .. } => slint,
        })
    }

    fn flush_sessions(&mut self) {
        self.slint_events
            .extend(self.sessions.drain().map(PendingEvent::Shared));
    }

    fn queue_targets(
        &mut self,
        session: EditSessionId,
        values: Vec<ParamSnapshot>,
        legacy: Option<EditOperation>,
    ) {
        if let Some(active) = &mut self.active {
            active.legacy_replay &= legacy.is_some();
        }
        self.flush_sessions();
        self.slint_events.push(PendingEvent::Projected {
            slint: SlintEditEvent::SetTargets { session, values },
            legacy: legacy.map(|operation| EditEvent::Update { session, operation }),
        });
    }

    fn cancel_if_target(&mut self, id: ParamId) {
        let owner = self.axis(id).map_or(id, |(parent, _)| parent);
        if self
            .active
            .as_ref()
            .is_some_and(|edit| edit.event_targets.iter().any(|target| target.id == owner))
        {
            self.cancel();
        }
    }

    fn begin(&mut self, source: ParamId, scrub: Option<Scrub>) -> bool {
        if !self.numbers.contains_key(&source) {
            return false;
        }
        self.finish_before_edit();
        self.select(source, false, false);
        let (indices, targets) = self
            .selection
            .as_slice()
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, id)| {
                self.number(id).map(|value| {
                    (
                        index,
                        ParamSnapshot {
                            id,
                            value: ParamValue::Number(value),
                        },
                    )
                })
            })
            .unzip();
        self.capture(source, targets, scrub, None).number_indices = indices;
        true
    }

    fn contains(&self, id: ParamId) -> bool {
        self.numbers.contains_key(&id)
            || self.colors.contains_key(&id)
            || self.values.contains_key(&id)
            || self.vectors.contains_key(&id)
    }

    fn active_absolute_color(&self, id: ParamId) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.source == id && active.absolute_color.is_some())
    }

    fn capture(
        &mut self,
        source: ParamId,
        targets: Vec<ParamSnapshot>,
        scrub: Option<Scrub>,
        absolute_color: Option<ColorParameter>,
    ) -> &mut Active {
        let (event_targets, linked_axes) = self.vector_capture(&targets);
        let event_source = self.axis(source).map_or(source, |(parent, _)| parent);
        let session = self.sessions.begin(event_source, event_targets.clone());
        self.active.insert(Active {
            source,
            session,
            targets,
            event_targets,
            linked_axes,
            number_indices: Vec::new(),
            scrub,
            last: None,
            text_valid: None,
            absolute_color,
            color_drag: None,
            drum: None,
            legacy_replay: true,
        })
    }

    fn apply(&mut self, operation: EditOperation, step: bool) {
        let Some(active) = &mut self.active else {
            return;
        };
        for target in &active.targets {
            if let Some(slot) = self.values.get_mut(&target.id) {
                match &operation {
                    EditOperation::SetBoolean(value) => slot.restore(&ParamValue::Boolean(*value)),
                    EditOperation::SetString(value) => {
                        if let ValueParameter::String(slot) = slot {
                            slot.clone_from(value);
                        }
                    }
                    EditOperation::SetNumber(value) => slot.restore(&ParamValue::Number(*value)),
                    _ => {}
                }
                continue;
            }
            if let EditOperation::SetColor(rgba) = operation {
                if let Some(color) = self.colors.get_mut(&target.id) {
                    color.set(rgba);
                }
                continue;
            }
            let ParamValue::Number(initial) = target.value else {
                continue;
            };
            let candidate = match operation {
                EditOperation::SetNumber(value) => value,
                EditOperation::AddNumber(delta) => initial + delta,
                _ => continue,
            };
            if candidate.is_finite()
                && let Some(parameter) = self.numbers.get_mut(&target.id)
            {
                parameter.value = parameter.options.constrain(candidate, step);
            }
        }
        let session = active.session;
        active.last = Some(operation.clone());
        if self.publish_vector_previews() {
            return;
        }
        let active = self.active.as_ref().expect("active edit");
        if active.targets.len() > 1 && active.number_indices.len() == active.targets.len() {
            let values = active
                .targets
                .iter()
                .map(|target| ParamSnapshot {
                    id: target.id,
                    value: ParamValue::Number(self.numbers[&target.id].value),
                })
                .collect();
            self.queue_targets(session, values, Some(operation));
        } else {
            self.sessions.update(session, operation);
        }
    }

    fn finish(&mut self, commit: bool) {
        let Some(active) = self.active.take() else {
            return;
        };
        if !commit {
            if let Some(drag) = active.color_drag {
                self.colors.extend(drag.captured);
            } else if let Some(color) = active.absolute_color {
                self.colors.insert(active.source, color);
            } else {
                for target in active.event_targets {
                    self.set_snapshot(&target);
                }
            }
        }
        if commit && !active.legacy_replay {
            self.flush_sessions();
            let session = active.session;
            self.slint_events.push(PendingEvent::Projected {
                slint: SlintEditEvent::Core(EditEvent::Commit { session }),
                legacy: Some(EditEvent::Cancel { session }),
            });
        } else {
            self.sessions.finish(active.session, commit);
        }
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use tweeq_core::hsva_to_rgba;

    fn bounds_at(x: f32, y: f32) -> SelectionRect {
        SelectionRect {
            min: [x, y],
            max: [x + 10.0, y + 10.0],
        }
    }

    #[test]
    fn screen_selection_uses_focus_and_projection_with_registration_fallback() {
        let [a, c, outside, b] = [4, 3, 2, 1].map(ParamId::from_u64);
        let mut editor = Editor::default();
        editor.insert_number(a, 10.0, NumberOptions::default());
        editor.insert_color(c, [0.5; 4]);
        editor.insert_boolean(outside, false);
        editor.insert_number(b, 20.0, NumberOptions::default());
        let bounds = [
            (a, bounds_at(0.0, 0.0)),
            (c, bounds_at(30.0, 12.0)),
            (outside, bounds_at(80.0, 10.0)),
            (b, bounds_at(50.0, 25.0)),
        ];

        editor.select_with_bounds(b, false, true, &bounds);
        editor.select_with_bounds(a, true, false, &bounds);
        assert_eq!(editor.selected_ids(), &[b, c, a]);
        editor.select_with_bounds(c, false, true, &bounds);
        assert_eq!(editor.selected_ids(), &[b, a, c]);
        editor.select_with_bounds(c, false, true, &bounds);
        assert_eq!(editor.selected_ids(), &[b, a, c]);

        let mut fallback = Editor::default();
        for id in [a, c, outside, b] {
            fallback.insert_number(id, 0.0, NumberOptions::default());
        }
        fallback.select(b, false, false);
        fallback.select_with_bounds(a, true, false, &[]);
        assert_eq!(fallback.selected_ids(), &[a, c, outside, b]);
        fallback.select(c, false, true);
        assert_eq!(fallback.selected_ids(), &[a, outside, b]);
    }

    #[test]
    fn mixed_expression_replays_exact_targets_against_captured_x_and_full_i() {
        let [a, color, b] = [1, 2, 3].map(ParamId::from_u64);
        let mut editor = Editor::default();
        editor.insert_number(a, 10.0, NumberOptions::default());
        editor.insert_color(color, [0.5; 4]);
        editor.insert_number(b, 20.0, NumberOptions::default());
        let bounds = [
            (a, bounds_at(0.0, 0.0)),
            (color, bounds_at(0.0, 15.0)),
            (b, bounds_at(0.0, 30.0)),
        ];
        editor.select_with_bounds(b, false, true, &bounds);
        editor.select_with_bounds(a, true, false, &bounds);

        assert!(editor.begin_text(a));
        assert!(editor.preview_text(a, "x*2 + i"));
        assert_eq!(
            [editor.number(a), editor.number(b)],
            [Some(22.0), Some(40.0)]
        );
        assert!(!editor.preview_text(a, "1/i"));
        assert_eq!(
            [editor.number(a), editor.number(b)],
            [Some(22.0), Some(40.0)]
        );
        editor.select_with_bounds(b, false, true, &bounds);
        assert!(editor.preview_text(a, "x + 2*i"));
        assert!(editor.commit_text(a, "x + 2*i"));
        let events: Vec<_> = editor.drain_slint_events().collect();
        let [
            SlintEditEvent::Core(EditEvent::Begin {
                session, targets, ..
            }),
            SlintEditEvent::SetTargets {
                session: update,
                values: preview,
            },
            SlintEditEvent::SetTargets {
                session: final_update,
                values,
            },
            SlintEditEvent::Core(EditEvent::Commit { session: commit }),
        ] = events.as_slice()
        else {
            panic!("unexpected stream: {events:?}");
        };
        assert_eq!([update, final_update, commit], [session; 3]);
        assert_eq!(
            targets.iter().map(|target| target.id).collect::<Vec<_>>(),
            [b, a]
        );
        assert_eq!(preview[0].value, ParamValue::Number(40.0));
        assert_eq!(values[0].value, ParamValue::Number(20.0));
        assert_eq!(values[1].value, ParamValue::Number(14.0));
        assert_eq!(editor.value(color), Some(ParamValue::Color([0.5; 4])));
        for before in targets {
            editor.set_snapshot(before);
        }
        assert_eq!(
            [editor.number(a), editor.number(b)],
            [Some(10.0), Some(20.0)]
        );

        assert!(editor.begin_text(a));
        assert!(editor.commit_text(a, "x+i"));
        assert!(
            matches!(editor.drain_events().collect::<Vec<_>>().as_slice(),
            [EditEvent::Begin { session, .. }, EditEvent::Cancel { session: canceled }] if session == canceled)
        );
        assert!(editor.begin_text(a));
        assert!(editor.preview_text(a, "x+2*i"));
        editor.cancel_from(a);
        assert_eq!(
            [editor.number(a), editor.number(b)],
            [Some(11.0), Some(22.0)]
        );
    }

    #[test]
    fn switching_fields_commits_valid_text_only_once_and_respects_host_replacement() {
        let [a, b] = [1, 2].map(ParamId::from_u64);
        let mut editor = Editor::default();
        editor.insert_number(a, 3.0, NumberOptions::default());
        editor.insert_number(b, 5.0, NumberOptions::default());

        assert!(editor.begin_text(a));
        assert!(editor.preview_text(a, "7"));
        assert!(editor.begin_text(b));
        assert!(!editor.commit_text(a, "7"));
        assert_eq!(editor.number(a), Some(7.0));
        let events: Vec<_> = editor.drain_events().collect();
        assert!(matches!(events.as_slice(), [
            EditEvent::Begin { session, source, .. },
            EditEvent::Update { session: update, operation: EditOperation::SetNumber(7.0) },
            EditEvent::Commit { session: committed },
            EditEvent::Begin { source: next, .. },
        ] if *source == a && *next == b && session == update && session == committed));

        assert!(editor.preview_text(b, "9"));
        assert!(!editor.preview_text(b, "abc"));
        assert!(editor.begin_text(a));
        assert_eq!(editor.number(b), Some(5.0));
        assert!(editor.preview_text(a, "8"));
        editor.set_number(a, 19.0);
        assert!(!editor.commit_text(a, "8"));
        assert_eq!(editor.number(a), Some(19.0));
        assert_eq!(
            editor
                .drain_events()
                .filter(|event| matches!(event, EditEvent::Cancel { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn color_sv_uses_ratio_and_reverses_at_the_bound_without_changing_undo_base() {
        let [a, b] = [1, 2].map(ParamId::from_u64);
        let initial = [
            hsva_to_rgba([0.9, 0.25, 0.8, 1.0]),
            hsva_to_rgba([0.4, 0.5, 0.6, 0.8]),
        ];
        let mut editor = Editor::default();
        editor.insert_color(a, initial[0]);
        editor.insert_color(b, initial[1]);
        editor.select(a, false, false);
        editor.select(b, false, true);
        let approx = |actual: f32, expected: f32| {
            assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
        };
        assert!(editor.begin_relative_color(a));
        assert!(editor.scrub_color(a, [60.0, 96.0], ColorMode::SaturationValue));
        let [_, s, v, _] = editor.color_view(b).unwrap().hsva;
        approx(s, 2.0 / 3.0);
        approx(v, 0.3);
        let value = ColorMode::Channel(ColorChannel::Value);
        assert!(editor.scrub_color(a, [0.0, 500.0], value));
        approx(editor.color_view(b).unwrap().hsva[2], 0.0);
        assert!(editor.scrub_color(a, [0.0, -24.0], value));
        approx(editor.color_view(b).unwrap().hsva[2], 0.075);
        approx(editor.color_view(b).unwrap().hsva[1], 2.0 / 3.0);
        let hue = ColorMode::Channel(ColorChannel::Hue);
        assert!(editor.scrub_color(a, [48.0, 0.0], hue));
        approx(editor.color_view(a).unwrap().hsva[0], 0.1);
        approx(editor.color_view(b).unwrap().hsva[0], 0.6);
        assert!(editor.commit_color(a));
        let events: Vec<_> = editor.drain_slint_events().collect();
        let Some(SlintEditEvent::Core(EditEvent::Begin { targets, .. })) = events.first() else {
            panic!("missing color capture");
        };
        assert_eq!(targets[0].value, ParamValue::Color(initial[0]));
        assert_eq!(targets[1].value, ParamValue::Color(initial[1]));
        assert!(matches!(
            events.last(),
            Some(SlintEditEvent::Core(EditEvent::Commit { .. }))
        ));
        for pair in &events[1..5] {
            assert!(matches!(pair, SlintEditEvent::SetTargets { values, .. } if values.len() == 2));
        }
        for snapshot in targets {
            editor.set_snapshot(snapshot);
        }
        assert_eq!(editor.value(a), Some(ParamValue::Color(initial[0])));
        assert_eq!(editor.value(b), Some(ParamValue::Color(initial[1])));
    }

    #[test]
    fn new_value_controls_keep_typed_preview_and_selection_boundaries() {
        let checkbox = ParamId::from_u64(10);
        let switch = ParamId::from_u64(11);
        let string = ParamId::from_u64(12);
        let mut editor = Editor::default();
        editor.insert_boolean(checkbox, true);
        editor.insert_boolean(switch, false);
        editor.insert_string(string, "Baby salmon");
        editor.select(checkbox, false, false);
        editor.select(switch, false, true);
        editor.select(string, false, true);
        assert!(editor.toggle_booleans(checkbox));
        assert_eq!(editor.boolean(checkbox), Some(false));
        assert_eq!(editor.boolean(switch), Some(true));
        assert_eq!(editor.string(string), Some("Baby salmon"));
        assert!(
            matches!(editor.drain_slint_events().collect::<Vec<_>>().as_slice(), [
            SlintEditEvent::Core(EditEvent::Begin { targets, .. }),
            SlintEditEvent::InvertBooleans { .. },
            SlintEditEvent::Core(EditEvent::Commit { .. }),
        ] if targets.len() == 2)
        );

        assert!(editor.begin_value(switch));
        assert!(editor.preview_value(switch, EditOperation::SetBoolean(false)));
        assert_eq!(editor.boolean(switch), Some(false));
        editor.cancel_from(switch);
        assert_eq!(editor.boolean(switch), Some(true));
        assert_eq!(editor.boolean(checkbox), Some(false));

        assert!(editor.begin_value(string));
        assert!(editor.preview_value(string, EditOperation::SetString("Trout".into())));
        assert_eq!(editor.string(string), Some("Trout"));
        editor.cancel_from(string);
        assert_eq!(editor.string(string), Some("Baby salmon"));
        assert!(editor.begin_value(string));
        assert!(editor.preview_value(string, EditOperation::SetString("Trout".into())));
        assert!(editor.commit_value(string));
        assert_eq!(editor.string(string), Some("Trout"));
    }

    #[test]
    fn drum_clamps_each_motion_and_can_reverse_immediately() {
        let drum = ParamId::from_u64(10);
        let radio = ParamId::from_u64(11);
        let mut editor = Editor::default();
        editor.insert_choice(drum, 1);
        editor.insert_choice(radio, 0);
        editor.select(drum, false, false);
        editor.select(radio, false, true);
        assert!(editor.begin_drum(drum, 3));
        assert!(editor.scrub_drum(drum, 40.0));
        assert_eq!(editor.choice(drum), Some(0));
        assert!(editor.scrub_drum(drum, 800.0));
        assert!(editor.scrub_drum(drum, -20.0));
        assert_eq!(editor.drum_position(drum), Some(0.5));
        assert_eq!(editor.choice(drum), Some(1));
        assert!(editor.commit_value(drum));
        assert!(editor.choose_prefix(drum, "Ch", ["apple", "banana", "cherry"]));
        assert_eq!(editor.choice(drum), Some(2));
        assert_eq!(editor.choice(radio), Some(0));
        editor.set_snapshot(&ParamSnapshot {
            id: drum,
            value: ParamValue::Number(1.0),
        });
        assert_eq!(editor.choice(drum), Some(1));
    }

    #[test]
    fn color_preview_cancels_to_the_captured_color_and_hex_keeps_alpha() {
        let id = ParamId::from_u64(1);
        let mut editor = Editor::default();
        editor.insert_color(id, [0.1, 0.2, 0.3, 0.4]);
        assert!(editor.begin_color(id));
        assert!(editor.preview_channel(id, ColorChannel::Hue, 0.25));
        assert!(editor.preview_sv(id, 0.8, 0.7));
        assert_ne!(
            editor.value(id),
            Some(ParamValue::Color([0.1, 0.2, 0.3, 0.4]))
        );
        editor.cancel();
        assert_eq!(
            editor.value(id),
            Some(ParamValue::Color([0.1, 0.2, 0.3, 0.4]))
        );
        assert!(!editor.set_color_hex(id, "#%#!invalid"));
        assert!(editor.set_color_hex(id, "#33669980"));
        assert_eq!(editor.color_view(id).unwrap().hex, "#33669980");
    }

    #[test]
    fn legacy_color_consumer_can_preview_commit_cancel_and_undo_without_reading_editor() {
        let id = ParamId::from_u64(1);
        let initial = [0.0, 0.5, 0.25, 1.0];
        let red = ColorMode::Channel(ColorChannel::Red);
        let alpha = ColorMode::Channel(ColorChannel::Alpha);
        let mut editor = Editor::default();
        editor.insert_color(id, initial);
        assert!(editor.begin_relative_color(id));
        let mut begin = editor.drain_events();
        let Some(EditEvent::Begin {
            session, targets, ..
        }) = begin.next()
        else {
            panic!("expected one captured color");
        };
        assert_eq!(targets[0].value, ParamValue::Color(initial));
        assert_eq!(begin.next(), None);
        drop(begin);
        assert!(editor.scrub_color(id, [60.0, 0.0], red));
        assert!(editor.scrub_color(id, [0.0, 0.0], alpha));
        assert!(editor.scrub_color(id, [-60.0, 0.0], alpha));
        assert!(editor.commit_color(id));
        let final_color = [0.25, 0.5, 0.25, 0.75];
        let events: Vec<_> = editor.drain_events().collect();
        assert_eq!(
            events,
            [
                EditEvent::Update {
                    session,
                    operation: EditOperation::SetColor([0.25, 0.5, 0.25, 1.0])
                },
                EditEvent::Update {
                    session,
                    operation: EditOperation::SetColor(final_color)
                },
                EditEvent::Commit { session },
            ]
        );
        let mut replayed = initial;
        let mut undo = Vec::new();
        for event in events {
            match event {
                EditEvent::Update {
                    operation: EditOperation::SetColor(color),
                    ..
                } => replayed = color,
                EditEvent::Commit { .. } => undo.push(targets[0].clone()),
                event => panic!("unexpected color event: {event:?}"),
            }
        }
        assert_eq!(replayed, final_color);
        assert!(editor.begin_relative_color(id));
        assert!(editor.scrub_color(id, [60.0, 0.0], red));
        editor.cancel_from(id);
        let events: Vec<_> = editor.drain_events().collect();
        assert!(matches!(events.as_slice(), [
            EditEvent::Begin { targets, session: start, .. },
            EditEvent::Update { operation: EditOperation::SetColor(color), .. },
            EditEvent::Cancel { session: end },
        ] if start == end && targets[0].value == ParamValue::Color(final_color)
            && *color == [0.5, 0.5, 0.25, 0.75]));
        assert_eq!(editor.value(id), Some(ParamValue::Color(final_color)));
        let undo = undo.pop().expect("one committed color edit");
        editor.set_snapshot(&undo);
        assert_eq!(editor.value(id), Some(ParamValue::Color(initial)));

        assert!(editor.begin_relative_color(id));
        assert!(editor.scrub_color(id, [60.0, 0.0], red));
        assert!(editor.commit_color(id));
        assert!(matches!(
            editor.drain_slint_events().collect::<Vec<_>>().as_slice(),
            [
                SlintEditEvent::Core(EditEvent::Begin { .. }),
                SlintEditEvent::RelativeColor { .. },
                SlintEditEvent::Core(EditEvent::Commit { .. }),
            ]
        ));
    }

    #[test]
    fn legacy_color_stream_does_not_report_a_commit_it_cannot_replay() {
        let a = ParamId::from_u64(1);
        let b = ParamId::from_u64(2);
        let mut editor = Editor::default();
        editor.insert_color(a, [0.0, 0.5, 0.25, 1.0]);
        editor.insert_color(b, [0.5, 0.5, 0.25, 1.0]);
        editor.select(a, false, false);
        editor.select(b, false, true);
        assert!(editor.begin_relative_color(a));
        assert!(editor.scrub_color(a, [60.0, 0.0], ColorMode::Channel(ColorChannel::Red)));
        assert!(editor.commit_color(a));
        assert!(
            matches!(editor.drain_events().collect::<Vec<_>>().as_slice(), [
            EditEvent::Begin { targets, session: start, .. },
            EditEvent::Cancel { session: end },
        ] if start == end && targets.len() == 2)
        );
        assert_eq!(
            editor.value(a),
            Some(ParamValue::Color([0.25, 0.5, 0.25, 1.0]))
        );
        assert_eq!(
            editor.value(b),
            Some(ParamValue::Color([0.625, 0.5, 0.25, 1.0]))
        );
    }

    #[test]
    fn relative_color_uses_each_snapshot_and_preserves_event_order() {
        let a = ParamId::from_u64(1);
        let b = ParamId::from_u64(2);
        let initial_a = [0.25, 0.5, 0.0, 0.5];
        let initial_b = [0.875, 0.0, 0.5, 1.0];
        let mut editor = Editor::default();
        editor.insert_color(a, initial_a);
        editor.insert_color(b, initial_b);
        editor.select(a, false, false);
        editor.select(b, false, true);
        assert!(editor.begin_relative_color(a));
        assert!(editor.scrub_color(a, [60.0, 0.0], ColorMode::Channel(ColorChannel::Red)));
        assert_eq!(
            editor.value(a),
            Some(ParamValue::Color([0.5, 0.5, 0.0, 0.5]))
        );
        assert_eq!(
            editor.value(b),
            Some(ParamValue::Color([1.0, 0.0, 0.5, 1.0]))
        );
        editor.cancel();
        assert_eq!(editor.value(a), Some(ParamValue::Color(initial_a)));
        assert_eq!(editor.value(b), Some(ParamValue::Color(initial_b)));
        let events: Vec<_> = editor.drain_slint_events().collect();
        assert!(matches!(events.as_slice(), [
            SlintEditEvent::Core(EditEvent::Begin { session: begin, targets, .. }),
            SlintEditEvent::SetTargets { session: update, values },
            SlintEditEvent::Core(EditEvent::Cancel { session: cancel }),
        ] if begin == update && update == cancel && targets.len() == 2
            && values[1].value == ParamValue::Color([1.0, 0.0, 0.5, 1.0])));
        let hue = ColorAdjustment {
            mode: ColorMode::Channel(ColorChannel::Hue),
            motion: [360.0, 0.0],
        };
        assert_eq!(format_hex(hue.apply([1.0, 0.0, 0.0, 1.0])), "#00FFFF");
    }

    #[test]
    fn switching_color_modes_keeps_previous_motion_and_cancel_restores_both_targets() {
        let a = ParamId::from_u64(1);
        let b = ParamId::from_u64(2);
        let initial_a = hsva_to_rgba([0.0, 0.25, 0.5, 0.5]);
        let initial_b = hsva_to_rgba([0.5, 0.125, 0.4, 0.75]);
        let mut editor = Editor::default();
        editor.insert_color(a, initial_a);
        editor.insert_color(b, initial_b);
        editor.select(a, false, false);
        editor.select(b, false, true);
        assert!(editor.begin_relative_color(a));
        assert!(editor.scrub_color(a, [60.0, -60.0], ColorMode::SaturationValue));
        let preview = editor.color_view(a).unwrap();
        assert_eq!(preview.hsva, [0.0, 0.5, 0.75, 0.5]);
        let mode = ColorMode::Channel(ColorChannel::Alpha);
        assert!(editor.scrub_color(a, [0.0, 0.0], mode));
        assert_eq!(editor.color_view(a).unwrap(), preview);
        assert!(editor.scrub_color(a, [60.0, 0.0], mode));
        assert_eq!(editor.color_view(a).unwrap().hsva, [0.0, 0.5, 0.75, 0.75]);
        assert_eq!(editor.color_view(b).unwrap().hsva[3], 1.0);
        editor.cancel_from(a);
        assert_eq!(editor.value(a), Some(ParamValue::Color(initial_a)));
        assert_eq!(editor.value(b), Some(ParamValue::Color(initial_b)));
        let events = editor.drain_slint_events().collect::<Vec<_>>();
        assert!(matches!(events.as_slice(), [
            SlintEditEvent::Core(EditEvent::Begin { session, .. }),
            SlintEditEvent::SetTargets { session: sv, .. },
            SlintEditEvent::SetTargets { session: alpha, values },
            SlintEditEvent::Core(EditEvent::Cancel { session: canceled }),
        ] if session == sv && sv == alpha && alpha == canceled
            && matches!(values[1].value, ParamValue::Color(rgba) if rgba[3] == 1.0)));
    }

    #[test]
    fn typed_previews_share_one_undo_boundary_and_can_be_reverted() {
        let number = ParamId::from_u64(1);
        let color = ParamId::from_u64(2);
        let mut editor = Editor::default();
        editor.insert_number(number, 35.0, NumberOptions::default());
        editor.insert_color(color, [1.0, 0.0, 0.0, 0.5]);
        assert!(editor.begin_text(number));
        assert!(editor.preview_text(number, "2+3*4"));
        assert_eq!(editor.number(number), Some(14.0));
        assert!(!editor.preview_text(number, "2+"));
        assert!(!editor.preview_text(number, "1/0"));
        assert!(editor.commit_text(number, "2+3*4"));
        let events: Vec<_> = editor.drain_events().collect();
        assert!(matches!(
            events.as_slice(),
            [
                EditEvent::Begin { .. },
                EditEvent::Update { .. },
                EditEvent::Commit { .. }
            ]
        ));
        assert!(editor.begin_text(number));
        assert!(editor.preview_text(number, "(2 + 1)*-3e1"));
        assert_eq!(editor.number(number), Some(-90.0));
        editor.cancel_from(number);
        assert_eq!(editor.number(number), Some(14.0));

        assert!(editor.preview_color_hex(color, "#0000ffaa", true));
        assert!(editor.preview_color_hex(color, "#00ff00", true));
        assert_eq!(
            editor.value(color),
            Some(ParamValue::Color([0.0, 1.0, 0.0, 0.5]))
        );
        editor.cancel_from(color);
        assert_eq!(
            editor.value(color),
            Some(ParamValue::Color([1.0, 0.0, 0.0, 0.5]))
        );
    }

    #[test]
    fn bounded_handle_does_not_jump_and_unbounded_uses_twenty_pixels_per_step() {
        let bounded = ParamId::from_u64(1);
        let unbounded = ParamId::from_u64(2);
        let mut editor = Editor::default();
        editor.insert_number(
            bounded,
            25.0,
            NumberOptions {
                constraints: NumberConstraints {
                    min: Some(0.0),
                    max: Some(100.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        editor.insert_number(
            unbounded,
            0.0,
            NumberOptions {
                constraints: NumberConstraints {
                    step: Some(0.1),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let modifiers = GestureModifiers::default();
        let start = ScrubStart {
            x: 55.0,
            width: 200.0,
            modifiers,
        };
        assert!(editor.begin_number_drag(bounded, start, true, true));
        editor.scrub(bounded, [20.0, 0.0], modifiers);
        assert_eq!(editor.number(bounded), Some(35.0));
        assert!(editor.commit_scrub(bounded));
        editor.set_number(bounded, 25.0);
        assert!(editor.begin_number_drag(bounded, start, false, true));
        editor.scrub(bounded, [20.0, 0.0], modifiers);
        assert_eq!(editor.number(bounded), Some(37.5));
        editor.cancel_from(bounded);
        assert!(editor.begin_scrub(unbounded, start));
        editor.scrub(unbounded, [20.0, 0.0], modifiers);
        assert!(editor.commit_scrub(unbounded));
        assert_eq!(editor.number(unbounded), Some(0.1));
    }

    #[test]
    fn rotary_modes_snap_at_zero_and_keep_continuous_rotation() {
        let id = ParamId::from_u64(1);
        let mut editor = Editor::default();
        editor.insert_number(id, 35.0, NumberOptions::default());
        let size = [24.0, 24.0];
        let free = GestureModifiers::default();
        assert!(editor.begin_rotary(id, [24.0, 12.0], size));
        editor.scrub(id, [-12.0, 12.0], free);
        assert_eq!(editor.number(id), Some(125.0));
        editor.cancel();
        assert!(editor.begin_rotary_drag(id, [24.0, 12.0], size, true, -90.0));
        editor.scrub(id, [0.0, 0.0], free);
        assert_eq!(editor.number(id), Some(90.0));
        editor.cancel();
        assert!(editor.begin_rotary(id, [24.0, 12.0], size));
        editor.scrub(id, [100.0, 0.0], free);
        assert_eq!(editor.number(id), Some(45.0));
        editor.scrub(id, [60.0, 0.0], free);
        assert_eq!(editor.number(id), Some(35.0));
        editor.scrub(id, [0.0, 0.0], GestureModifiers { fast: true, ..free });
        assert_eq!(editor.number(id), Some(45.0));
        editor.cancel();
        assert_eq!(editor.number(id), Some(35.0));
    }

    #[test]
    fn rotary_mode_switch_keeps_pointer_and_angle_and_cancel_restores_selection() {
        let source = ParamId::from_u64(1);
        let peer = ParamId::from_u64(2);
        let mut editor = Editor::default();
        editor.insert_number(source, 125.0, NumberOptions::default());
        editor.insert_number(peer, 20.0, NumberOptions::default());
        editor.select(source, false, false);
        editor.select(peer, false, true);
        let free = GestureModifiers::default();

        assert!(editor.begin_rotary_drag(source, [24.0, 12.0], [24.0, 24.0], false, 0.0));
        assert!(editor.scrub(source, [-12.0, 12.0], free));
        assert_eq!(editor.rotary_pointer_offset(source), Some([0.0, 12.0]));
        assert_eq!(editor.rotary_pointer_offset(peer), None);
        assert_eq!(editor.number(source), Some(215.0));
        assert_eq!(editor.number(peer), Some(110.0));

        editor.set_rotary_absolute(source, true);
        assert!(editor.scrub(source, [0.0; 2], free));
        assert_eq!(editor.number(source), Some(215.0));
        assert_eq!(editor.number(peer), Some(215.0));
        editor.set_rotary_absolute(source, false);
        assert!(editor.scrub(source, [0.0; 2], free));
        assert_eq!(editor.number(peer), Some(110.0));

        editor.cancel();
        assert_eq!(editor.rotary_pointer_offset(source), None);
        assert_eq!(editor.number(source), Some(125.0));
        assert_eq!(editor.number(peer), Some(20.0));
    }

    #[test]
    fn unchanged_text_keeps_double_precision_and_cancel_restores_a_selection() {
        let a = ParamId::from_u64(1);
        let b = ParamId::from_u64(2);
        let mut editor = Editor::default();
        editor.insert_number(a, 16_777_217.0, NumberOptions::default());
        editor.insert_number(b, 30.0, NumberOptions::default());
        editor.select(a, false, false);
        editor.select(b, false, true);
        assert!(editor.begin_text(a));
        assert!(editor.commit_text(a, "16777217"));
        assert_eq!(editor.number(a), Some(16_777_217.0));
        assert_eq!(editor.number(b), Some(30.0));
        assert!(editor.begin_scrub(
            a,
            ScrubStart {
                x: 0.0,
                width: 100.0,
                modifiers: GestureModifiers::default()
            }
        ));
        assert!(editor.scrub(a, [3.0, 0.0], GestureModifiers::default()));
        assert_eq!(editor.number(a), Some(16_777_220.0));
        assert_eq!(editor.number(b), Some(33.0));
        editor.cancel();
        assert_eq!(editor.number(a), Some(16_777_217.0));
        assert_eq!(editor.number(b), Some(30.0));
        assert!(matches!(
            editor.drain_events().last(),
            Some(EditEvent::Cancel { .. })
        ));
    }

    #[test]
    fn relative_commit_quantizes_each_target_against_its_own_constraints() {
        let a = ParamId::from_u64(1);
        let b = ParamId::from_u64(2);
        let mut editor = Editor::default();
        editor.insert_number(a, 0.0, NumberOptions::default());
        editor.insert_number(
            b,
            10.0,
            NumberOptions {
                constraints: NumberConstraints {
                    max: Some(12.5),
                    step: Some(2.0),
                    ..NumberConstraints::default()
                },
                ..NumberOptions::default()
            },
        );
        editor.select(a, false, false);
        editor.select(b, false, true);
        assert!(editor.begin_scrub(
            a,
            ScrubStart {
                x: 0.0,
                width: 100.0,
                modifiers: GestureModifiers::default()
            }
        ));
        assert!(editor.scrub(a, [3.0, 0.0], GestureModifiers::default()));
        assert!(editor.commit_scrub(a));
        assert_eq!(editor.number(a), Some(3.0));
        assert_eq!(editor.number(b), Some(12.0));
    }
}

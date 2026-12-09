use super::{
    EditOperation, Editor, NumberOptions, ParamId, ParamSnapshot, ParamValue, format_hex,
    parse_hex, vector::vector_delta,
};

const SAFE_FRAME: i64 = (1 << 53) - 1;

/// The child editors a shallow Complex schema can describe.
#[derive(Debug, Clone, Copy)]
pub enum ComplexInput {
    Number(NumberOptions),
    Angle(NumberOptions),
    Timecode { fps: u32, min: i64, max: i64 },
    String,
    Code,
    Color,
    Switch,
    Checkbox,
    Vec2([(ParamId, NumberOptions); 2]),
    Position([(ParamId, NumberOptions); 2]),
    Unsupported,
}

/// Stable edit identity and schema for one member of a host object.
#[derive(Debug, Clone, Copy)]
pub struct ComplexField {
    pub id: ParamId,
    pub input: ComplexInput,
}

/// Render these errors instead of substituting a field's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComplexFieldError {
    MissingValue,
    WrongType,
    InvalidValue,
    InvalidBounds,
    DuplicateId,
    Unsupported,
}

impl std::fmt::Display for ComplexFieldError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::MissingValue => "Missing value",
            Self::WrongType => "Value does not match the field type",
            Self::InvalidValue => "Invalid value for this field",
            Self::InvalidBounds => "Invalid frame limits",
            Self::DuplicateId => "Field ID is already registered",
            Self::Unsupported => "Unsupported field type",
        })
    }
}

impl std::error::Error for ComplexFieldError {}

impl ComplexField {
    #[must_use]
    pub fn axis_ids(self) -> Option<[ParamId; 2]> {
        match self.input {
            ComplexInput::Vec2(axes) | ComplexInput::Position(axes) => Some(axes.map(|(id, _)| id)),
            _ => None,
        }
    }

    /// Registers the corresponding child without converting other object members.
    ///
    /// # Errors
    /// Reports an unsupported field, duplicate ID, or an invalid or missing value.
    pub fn register(
        self,
        editor: &mut Editor,
        value: Option<&ParamValue>,
    ) -> Result<(), ComplexFieldError> {
        let value = self.editor_value(value)?;
        if editor.contains(self.id) {
            return Err(ComplexFieldError::DuplicateId);
        }
        match (self.input, value) {
            (
                ComplexInput::Number(options) | ComplexInput::Angle(options),
                ParamValue::Number(value),
            ) => {
                editor.insert_number(self.id, value, options);
            }
            (ComplexInput::Timecode { fps, min, max }, ParamValue::String(value)) => {
                let frames = value.parse().map_err(|_| ComplexFieldError::InvalidValue)?;
                editor.insert_bounded_timecode(self.id, frames, fps, min, max);
            }
            (ComplexInput::String | ComplexInput::Code, ParamValue::String(value)) => {
                editor.insert_string(self.id, value);
            }
            (ComplexInput::Color, ParamValue::Color(rgba)) => editor.insert_color(self.id, rgba),
            (ComplexInput::Switch | ComplexInput::Checkbox, ParamValue::Boolean(value)) => {
                editor.insert_boolean(self.id, value);
            }
            (
                ComplexInput::Vec2(axes) | ComplexInput::Position(axes),
                ParamValue::Vector { value, .. },
            ) => {
                let [(x, x_options), (y, y_options)] = axes;
                editor
                    .insert_vector(
                        self.id,
                        &[(x, value[0], x_options), (y, value[1], y_options)],
                    )
                    .map_err(|_| ComplexFieldError::DuplicateId)?;
            }
            _ => return Err(ComplexFieldError::WrongType),
        }
        Ok(())
    }

    /// Converts a child preview back to the schema's object value. Color uses
    /// hex text and Timecode uses a bounded integer frame count stored as a number.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn object_value(self, value: ParamValue) -> Option<ParamValue> {
        match (self.input, value) {
            (ComplexInput::Color, ParamValue::Color(value)) => {
                Some(ParamValue::String(format_hex(value)))
            }
            (ComplexInput::Timecode { min, max, .. }, ParamValue::String(value)) => {
                let frames = value.parse::<i64>().ok()?;
                ((min..=max).contains(&frames)
                    && frames.unsigned_abs() <= SAFE_FRAME.unsigned_abs())
                .then_some(ParamValue::Number(frames as f64))
            }
            (ComplexInput::Color | ComplexInput::Timecode { .. }, _) => None,
            (_, value) => self.editor_value(Some(&value)).ok().map(|_| value),
        }
    }

    /// Validates a replacement from the parent and converts it for `Editor::set_snapshot`.
    ///
    /// # Errors
    /// Reports an unsupported field or a missing, invalid, or incompatible value.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    pub fn editor_value(self, value: Option<&ParamValue>) -> Result<ParamValue, ComplexFieldError> {
        if matches!(self.input, ComplexInput::Unsupported) {
            return Err(ComplexFieldError::Unsupported);
        }
        let value = value.ok_or(ComplexFieldError::MissingValue)?;
        match (self.input, value) {
            (ComplexInput::Number(_) | ComplexInput::Angle(_), ParamValue::Number(value)) => value
                .is_finite()
                .then_some(ParamValue::Number(*value))
                .ok_or(ComplexFieldError::InvalidValue),
            (ComplexInput::Timecode { min, max, .. }, ParamValue::Number(value)) => {
                if min < -SAFE_FRAME || max > SAFE_FRAME || min > max {
                    return Err(ComplexFieldError::InvalidBounds);
                }
                if value.fract() != 0.0 || !(min as f64..=max as f64).contains(value) {
                    return Err(ComplexFieldError::InvalidValue);
                }
                Ok(ParamValue::String((*value as i64).to_string()))
            }
            (ComplexInput::Color, ParamValue::String(text)) => parse_hex(text)
                .map(ParamValue::Color)
                .ok_or(ComplexFieldError::InvalidValue),
            (ComplexInput::String | ComplexInput::Code, ParamValue::String(_))
            | (ComplexInput::Switch | ComplexInput::Checkbox, ParamValue::Boolean(_)) => {
                Ok(value.clone())
            }
            (
                ComplexInput::Vec2(_) | ComplexInput::Position(_),
                ParamValue::Vector {
                    value,
                    dimensions: 2,
                },
            ) => value[..2]
                .iter()
                .all(|axis| axis.is_finite())
                .then_some(ParamValue::Vector {
                    value: [value[0], value[1], 0.0, 0.0],
                    dimensions: 2,
                })
                .ok_or(ComplexFieldError::InvalidValue),
            _ => Err(ComplexFieldError::WrongType),
        }
    }
}

impl Editor {
    /// Replaces one registered value as a complete edit. No-op and incompatible
    /// values produce no history. Useful for host-generated Shuffle values or Code drafts.
    pub fn replace_value(&mut self, id: ParamId, value: ParamValue) -> bool {
        let Some(current) = self.value(id) else {
            return false;
        };
        if self.axis(id).is_some() || current == value || !compatible(&current, &value) {
            return false;
        }
        self.finish_before_edit();
        let Some(before) = self.value(id) else {
            return false;
        };
        self.set_snapshot(&ParamSnapshot { id, value });
        let Some(after) = self.value(id).filter(|after| *after != before) else {
            return false;
        };
        let legacy = match &after {
            ParamValue::Boolean(value) => Some(EditOperation::SetBoolean(*value)),
            ParamValue::Number(value) => Some(EditOperation::SetNumber(*value)),
            ParamValue::String(value) => Some(EditOperation::SetString(value.clone())),
            ParamValue::Color(value) => Some(EditOperation::SetColor(*value)),
            ParamValue::Vector { .. } => vector_delta(&before, &after),
        };
        let session = self
            .capture(id, vec![ParamSnapshot { id, value: before }], None, None)
            .session;
        self.queue_targets(session, vec![ParamSnapshot { id, value: after }], legacy);
        self.finish(true);
        true
    }
}

fn compatible(current: &ParamValue, next: &ParamValue) -> bool {
    match (current, next) {
        (ParamValue::Boolean(_), ParamValue::Boolean(_))
        | (ParamValue::String(_), ParamValue::String(_)) => true,
        (ParamValue::Number(_), ParamValue::Number(value)) => value.is_finite(),
        (ParamValue::Color(_), ParamValue::Color(value)) => {
            value.iter().all(|channel| channel.is_finite())
        }
        (
            ParamValue::Vector { dimensions: a, .. },
            ParamValue::Vector {
                value,
                dimensions: b,
            },
        ) => a == b && value.iter().all(|axis| axis.is_finite()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_validates_types_and_keeps_a_stable_vector_id() {
        let mut editor = Editor::default();
        let id = ParamId::from_u64(31);
        let pair = ComplexField {
            id,
            input: ComplexInput::Position(
                [32, 33].map(|id| (ParamId::from_u64(id), NumberOptions::default())),
            ),
        };
        assert_eq!(
            pair.register(&mut editor, None),
            Err(ComplexFieldError::MissingValue)
        );
        assert_eq!(
            pair.register(&mut editor, Some(&ParamValue::Number(42.0))),
            Err(ComplexFieldError::WrongType)
        );
        let vector = ParamValue::Vector {
            value: [10.0, 20.0, 0.0, 0.0],
            dimensions: 2,
        };
        assert!(pair.register(&mut editor, Some(&vector)).is_ok());
        assert_eq!(
            pair.register(&mut editor, Some(&vector)),
            Err(ComplexFieldError::DuplicateId)
        );
        assert_eq!(editor.number(pair.axis_ids().unwrap()[1]), Some(20.0));
        assert_eq!(pair.object_value(editor.value(id).unwrap()), Some(vector));
        let unsupported = ComplexField {
            id,
            input: ComplexInput::Unsupported,
        };
        assert_eq!(
            unsupported.editor_value(None),
            Err(ComplexFieldError::Unsupported)
        );
    }

    #[test]
    fn complex_projects_hex_and_bounded_numeric_frames_without_touching_other_values() {
        let mut editor = Editor::default();
        let color = ComplexField {
            id: ParamId::from_u64(25),
            input: ComplexInput::Color,
        };
        let time = ComplexField {
            id: ParamId::from_u64(26),
            input: ComplexInput::Timecode {
                fps: 30,
                min: 0,
                max: 60,
            },
        };
        assert_eq!(
            color.register(&mut editor, Some(&ParamValue::String("xyz".into()))),
            Err(ComplexFieldError::InvalidValue)
        );
        let tint = ParamValue::String("#296BFF".into());
        color.register(&mut editor, Some(&tint)).unwrap();
        time.register(&mut editor, Some(&ParamValue::Number(29.0)))
            .unwrap();
        editor.begin_timecode(time.id, false);
        assert!(editor.commit_timecode(time.id, "1:00"));
        assert_eq!(
            time.object_value(editor.value(time.id).unwrap()),
            Some(ParamValue::Number(30.0))
        );
        editor.set_frames(time.id, i64::MAX);
        assert_eq!(editor.frames(time.id), Some(60));
        assert_eq!(
            color.object_value(editor.value(color.id).unwrap()),
            Some(tint)
        );
    }
}

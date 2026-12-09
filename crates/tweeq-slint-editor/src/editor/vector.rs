use std::collections::BTreeSet;

use tweeq_core::{SizeAxis, linked_size, translate_delta};

use super::{
    EditOperation, Editor, GestureModifiers, NumberOptions, NumberParameter, ParamId,
    ParamSnapshot, ParamValue, Scrub,
};

#[derive(Debug)]
pub(super) struct VectorParameter {
    axes: Vec<ParamId>,
    linked: bool,
}

/// Why a vector could not be registered. IDs must be fresh and disjoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorRegistrationError {
    Dimensions(usize),
    OccupiedId(ParamId),
}

impl std::fmt::Display for VectorRegistrationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Dimensions(count) => {
                write!(formatter, "expected 2 to 4 vector components, got {count}")
            }
            Self::OccupiedId(id) => write!(formatter, "vector ID {id:?} is already in use"),
        }
    }
}

impl std::error::Error for VectorRegistrationError {}

impl Editor {
    /// Registers a parent and its ordinary Number fields as one vector.
    ///
    /// # Errors
    /// Rejects dimensions outside 2–4 and duplicate or occupied parent/axis IDs.
    pub fn insert_vector(
        &mut self,
        parent: ParamId,
        axes: &[(ParamId, f64, NumberOptions)],
    ) -> Result<(), VectorRegistrationError> {
        if !(2..=4).contains(&axes.len()) {
            return Err(VectorRegistrationError::Dimensions(axes.len()));
        }
        let mut used = BTreeSet::new();
        for id in std::iter::once(parent).chain(axes.iter().map(|axis| axis.0)) {
            if self.contains(id) || !used.insert(id) {
                return Err(VectorRegistrationError::OccupiedId(id));
            }
        }
        self.cancel();
        self.vectors.insert(
            parent,
            VectorParameter {
                axes: axes.iter().map(|axis| axis.0).collect(),
                linked: false,
            },
        );
        self.order.push(parent);
        for (index, &(id, value, options)) in axes.iter().enumerate() {
            self.numbers.insert(
                id,
                NumberParameter {
                    value,
                    options,
                    axis: Some((parent, index)),
                },
            );
            self.order.push(id);
        }
        Ok(())
    }

    /// Replaces a registered vector, cancelling and restoring any affected edit first.
    /// The supplied slice must have exactly the registered number of components.
    pub fn set_vector(&mut self, parent: ParamId, values: &[f64]) -> bool {
        if self
            .vectors
            .get(&parent)
            .is_none_or(|vector| vector.axes.len() != values.len())
        {
            return false;
        }
        self.cancel_if_target(parent);
        for (&id, &value) in self.vectors[&parent].axes.iter().zip(values) {
            if let Some(number) = self.numbers.get_mut(&id) {
                number.value = value;
            }
        }
        true
    }

    /// Configures Size linking for the next edit of a two-component vector.
    pub fn set_size_linked(&mut self, parent: ParamId, linked: bool) -> bool {
        let Some(vector) = self
            .vectors
            .get_mut(&parent)
            .filter(|vector| vector.axes.len() == 2)
        else {
            return false;
        };
        vector.linked = linked;
        true
    }

    /// Captures one two-dimensional vector for incremental translation.
    pub fn begin_translate(&mut self, parent: ParamId) -> bool {
        if self
            .vectors
            .get(&parent)
            .is_none_or(|vector| vector.axes.len() != 2)
        {
            return false;
        }
        self.finish_before_edit();
        let Some(before) = self.vector_snapshot(parent) else {
            return false;
        };
        self.select(parent, false, false);
        self.capture(parent, vec![before], Some(Scrub::Translate), None);
        true
    }

    /// Reports whether this parent is the current Translate gesture.
    #[must_use]
    pub fn is_translating(&self, parent: ParamId) -> bool {
        self.active.as_ref().is_some_and(|edit| {
            edit.source == parent && matches!(edit.scrub, Some(Scrub::Translate))
        })
    }

    /// Applies this sample's current modifiers to the last preview, then clamps each axis.
    pub fn scrub_translate(
        &mut self,
        parent: ParamId,
        motion: [f32; 2],
        modifiers: GestureModifiers,
        axes: [bool; 2],
    ) -> bool {
        if !self.is_translating(parent) || !motion.into_iter().all(f32::is_finite) {
            return false;
        }
        let delta = translate_delta(motion.map(f64::from), modifiers.fast, modifiers.fine, axes);
        let mut changed = false;
        for (&id, delta) in self.vectors[&parent].axes.iter().zip(delta) {
            if delta == 0.0 {
                continue;
            }
            let Some(number) = self.numbers.get_mut(&id) else {
                continue;
            };
            let next = number.options.constrain(number.value + delta, false);
            if next.is_finite() && number.value.to_bits() != next.to_bits() {
                number.value = next;
                changed = true;
            }
        }
        if changed {
            self.publish_vector_previews();
        }
        true
    }

    pub(super) fn axis(&self, id: ParamId) -> Option<(ParamId, usize)> {
        self.numbers.get(&id)?.axis
    }

    pub(super) fn is_vector_member(&self, id: ParamId) -> bool {
        self.vectors.contains_key(&id) || self.axis(id).is_some()
    }

    pub(super) fn vector_snapshot(&self, id: ParamId) -> Option<ParamSnapshot> {
        let vector = self.vectors.get(&id)?;
        let mut value = [0.0; 4];
        for (&axis, slot) in vector.axes.iter().zip(&mut value) {
            *slot = self.number(axis)?;
        }
        Some(ParamSnapshot {
            id,
            value: ParamValue::Vector {
                value,
                dimensions: u8::try_from(vector.axes.len()).ok()?,
            },
        })
    }

    pub(super) fn vector_capture(
        &self,
        targets: &[ParamSnapshot],
    ) -> (Vec<ParamSnapshot>, Vec<(ParamId, usize)>) {
        let mut event_targets = Vec::with_capacity(targets.len());
        let mut linked_axes = Vec::new();
        let mut captured_parents = BTreeSet::new();
        for target in targets {
            let Some((parent, index)) = self.axis(target.id) else {
                event_targets.push(target.clone());
                continue;
            };
            if captured_parents.insert(parent) {
                event_targets.extend(self.vector_snapshot(parent));
                let vector = &self.vectors[&parent];
                // Editing both axes explicitly takes precedence over the implicit linked update.
                if vector.linked
                    && !targets
                        .iter()
                        .any(|target| target.id == vector.axes[1 - index])
                {
                    linked_axes.push((parent, index));
                }
            }
        }
        (event_targets, linked_axes)
    }

    pub(super) fn publish_vector_previews(&mut self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        if !active
            .event_targets
            .iter()
            .any(|target| matches!(target.value, ParamValue::Vector { .. }))
        {
            return false;
        }
        for &(parent, index) in &active.linked_axes {
            let Some(start) = active
                .event_targets
                .iter()
                .find_map(|target| match target.value {
                    ParamValue::Vector {
                        value: [w, h, ..], ..
                    } if target.id == parent => Some([w, h]),
                    _ => None,
                })
            else {
                continue;
            };
            let fields = &self.vectors[&parent].axes;
            let edited = self.numbers[&fields[index]].value;
            let axis = if index == 0 {
                SizeAxis::Width
            } else {
                SizeAxis::Height
            };
            let other = 1 - index;
            let next = if start[index].is_finite() {
                linked_size(start, axis, edited)[other]
            } else {
                start[other]
            };
            if let Some(number) = self.numbers.get_mut(&fields[other]) {
                number.value = if next.is_finite() && next.to_bits() != start[other].to_bits() {
                    number.options.constrain(next, false)
                } else {
                    start[other]
                };
            }
        }
        let session = active.session;
        let values: Vec<_> = active
            .event_targets
            .iter()
            .filter_map(|target| {
                self.value(target.id).map(|value| ParamSnapshot {
                    id: target.id,
                    value,
                })
            })
            .collect();
        let legacy = match (active.event_targets.as_slice(), values.as_slice()) {
            ([before], [after]) => vector_delta(&before.value, &after.value),
            _ => None,
        };
        self.queue_targets(session, values, legacy);
        true
    }
}

pub(super) fn vector_delta(before: &ParamValue, after: &ParamValue) -> Option<EditOperation> {
    let (
        ParamValue::Vector {
            value: before,
            dimensions,
        },
        ParamValue::Vector { value: after, .. },
    ) = (before, after)
    else {
        return None;
    };
    let delta = std::array::from_fn(|axis| after[axis] - before[axis]);
    (0..usize::from(*dimensions))
        .all(|axis| {
            delta[axis].is_finite()
                && (before[axis] + delta[axis]).to_bits() == after[axis].to_bits()
        })
        .then_some(EditOperation::AddVector {
            delta,
            dimensions: *dimensions,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EditEvent, NumberConstraints, SlintEditEvent};

    const PARENT: ParamId = ParamId::from_u64(1);
    const X: ParamId = ParamId::from_u64(2);
    const Y: ParamId = ParamId::from_u64(3);
    const Z: ParamId = ParamId::from_u64(4);

    fn pair(values: [f64; 2]) -> Editor {
        let mut editor = Editor::default();
        let options = NumberOptions {
            constraints: NumberConstraints {
                min: Some(-100.0),
                max: Some(500.0),
                ..NumberConstraints::default()
            },
            ..NumberOptions::default()
        };
        editor
            .insert_vector(PARENT, &[(X, values[0], options), (Y, values[1], options)])
            .unwrap();
        editor
    }

    fn axes(editor: &Editor) -> [Option<f64>; 2] {
        [editor.number(X), editor.number(Y)]
    }

    #[test]
    fn translate_samples_use_current_keys_and_clamp_before_the_next_sample() {
        let free = GestureModifiers::default();
        let shift = GestureModifiers {
            fast: true,
            fine: true,
            ..free
        };
        let alt = GestureModifiers { fine: true, ..free };
        for (delta, mods, keys, expected) in [
            ([10.0, 6.0], free, [false; 2], [20.0, 26.0]),
            ([10.0, 6.0], free, [true, false], [20.0, 20.0]),
            ([10.0, 6.0], free, [false, true], [10.0, 26.0]),
            ([10.0, 0.0], shift, [false; 2], [60.0, 20.0]),
            ([10.0, 0.0], alt, [false; 2], [11.0, 20.0]),
        ] {
            let mut editor = pair([10.0, 20.0]);
            assert!(editor.begin_translate(PARENT));
            assert!(editor.scrub_translate(PARENT, delta, mods, keys));
            assert_eq!(axes(&editor), expected.map(Some));
        }
        let mut editor = pair([10.0, 20.0]);
        assert!(editor.begin_translate(PARENT));
        editor.scrub_translate(PARENT, [10.0, 6.0], free, [false; 2]);
        editor.scrub_translate(PARENT, [500.0, 50.0], shift, [true, false]);
        editor.scrub_translate(PARENT, [-10.0, 8.0], alt, [true, false]);
        assert_eq!(axes(&editor), [Some(499.0), Some(26.0)]);
        editor.cancel_from(PARENT);
        assert_eq!(axes(&editor), [Some(10.0), Some(20.0)]);
        assert!(!editor.commit_scrub(PARENT));
    }

    #[test]
    fn size_uses_the_start_ratio_and_external_axis_changes_restore_the_other_axis() {
        let mut editor = pair([100.0, 250.0]);
        editor.set_size_linked(PARENT, true);
        editor.begin_text(X);
        assert!(editor.preview_text(X, "150"));
        assert_eq!(axes(&editor), [Some(150.0), Some(375.0)]);
        assert!(editor.preview_text(X, "200"));
        assert_eq!(axes(&editor), [Some(200.0), Some(500.0)]);
        editor.set_number(X, 50.0);
        assert_eq!(axes(&editor), [Some(50.0), Some(250.0)]);
        assert!(!editor.commit_text(X, "200"));
        for start in [0.0, f64::INFINITY, f64::NAN] {
            editor.set_vector(PARENT, &[start, 250.0]);
            editor.begin_text(X);
            assert!(editor.commit_text(X, "50"));
            assert_eq!(axes(&editor), [Some(50.0), Some(250.0)]);
        }
        editor.set_vector(PARENT, &[100.0, 250.0]);
        editor.set_size_linked(PARENT, false);
        editor.begin_text(Y);
        assert!(editor.commit_text(Y, "300"));
        assert_eq!(axes(&editor), [Some(100.0), Some(300.0)]);
    }

    #[test]
    fn vector_axes_emit_one_parent_and_keep_mixed_numeric_selection() {
        let mut editor = Editor::default();
        let plain = NumberOptions::default();
        let stepped = NumberOptions {
            constraints: NumberConstraints {
                step: Some(0.5),
                ..NumberConstraints::default()
            },
            ..plain
        };
        let fields = [(X, 1.0, plain), (Y, 2.0, stepped), (Z, 3.0, plain)];
        assert_eq!(
            editor.insert_vector(PARENT, &fields[..1]),
            Err(VectorRegistrationError::Dimensions(1))
        );
        assert_eq!(
            editor.insert_vector(PARENT, &[fields[0]; 5]),
            Err(VectorRegistrationError::Dimensions(5))
        );
        editor.insert_vector(PARENT, &fields).unwrap();
        let scalar = ParamId::from_u64(5);
        editor.insert_number(scalar, 10.0, plain);
        editor.select(Y, false, false);
        editor.select(scalar, false, true);
        assert!(editor.begin_text(Y));
        assert!(editor.commit_text(Y, "x + 0.5"));
        assert_eq!(editor.number(Y), Some(2.5));
        assert_eq!(editor.number(scalar), Some(10.5));
        let events: Vec<_> = editor.drain_slint_events().collect();
        assert!(matches!(events.as_slice(), [
            SlintEditEvent::Core(EditEvent::Begin { source, targets, session }),
            SlintEditEvent::SetTargets { session: update, values },
            SlintEditEvent::Core(EditEvent::Commit { session: end }),
        ] if *source == PARENT && session == update && update == end &&
            targets.iter().map(|target| target.id).eq([PARENT, scalar]) &&
            values[0].value == ParamValue::Vector { value: [1.0, 2.5, 3.0, 0.0], dimensions: 3 }));
    }
}

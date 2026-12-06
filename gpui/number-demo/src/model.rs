use tweeq_gpui::{
    EditEvent, EditOperation, EditSessionId, ExactEditEvent, ParamSnapshot, ParamValue,
    SelectionEditEvent, VectorEditEvent, VectorValue,
};

pub(crate) const INITIAL: f64 = 16_777_217.0;

struct GroupChange {
    before: Vec<ParamSnapshot>,
    after: Vec<ParamSnapshot>,
}

#[derive(Default)]
pub(crate) struct GroupHistory {
    active: Option<EditSessionId>,
    undo: Vec<GroupChange>,
    redo: Vec<GroupChange>,
}

impl GroupHistory {
    pub(crate) fn record(&mut self, before: Vec<ParamSnapshot>, after: Vec<ParamSnapshot>) {
        if before != after {
            self.undo.push(GroupChange { before, after });
            self.redo.clear();
        }
    }

    pub(crate) fn edit<'a>(
        &mut self,
        event: &'a SelectionEditEvent,
    ) -> Option<(&'static str, &'a [ParamSnapshot])> {
        match event {
            SelectionEditEvent::Begin {
                session, before, ..
            } => {
                self.active = Some(*session);
                Some(("Begin", before))
            }
            SelectionEditEvent::Preview { session, values } if self.active == Some(*session) => {
                Some(("Preview", values))
            }
            SelectionEditEvent::Commit {
                session,
                before,
                after,
            } if self.active == Some(*session) => {
                self.active = None;
                self.record(before.clone(), after.clone());
                Some(("Commit", after))
            }
            SelectionEditEvent::Cancel { session, before } if self.active == Some(*session) => {
                self.active = None;
                Some(("Cancel", before))
            }
            _ => None,
        }
    }

    pub(crate) fn undo(&mut self) -> Option<&[ParamSnapshot]> {
        self.redo.push(self.undo.pop()?);
        Some(&self.redo.last()?.before)
    }

    pub(crate) fn redo(&mut self) -> Option<&[ParamSnapshot]> {
        self.undo.push(self.redo.pop()?);
        Some(&self.undo.last()?.after)
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

pub(crate) struct Model {
    pub(crate) value: ParamValue,
    pub(crate) undo: Vec<ParamValue>,
    redo: Vec<ParamValue>,
    pub(crate) status: &'static str,
    active: Option<(EditSessionId, ParamValue)>,
    initial: ParamValue,
    alternate: ParamValue,
}

impl Default for Model {
    fn default() -> Self {
        Self::new(ParamValue::Number(INITIAL), ParamValue::Number(42.0))
    }
}

impl Model {
    pub(crate) fn new(initial: ParamValue, alternate: ParamValue) -> Self {
        Self {
            value: initial.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            status: "Ready",
            active: None,
            initial,
            alternate,
        }
    }

    pub(crate) fn number(&self) -> f64 {
        let ParamValue::Number(value) = self.value else {
            unreachable!()
        };
        value
    }

    pub(crate) fn color(&self) -> [f32; 4] {
        let ParamValue::Color(value) = self.value else {
            unreachable!()
        };
        value
    }

    pub(crate) fn boolean(&self) -> bool {
        let ParamValue::Boolean(value) = self.value else {
            unreachable!()
        };
        value
    }

    pub(crate) fn string(&self) -> String {
        let ParamValue::String(value) = &self.value else {
            unreachable!()
        };
        value.clone()
    }

    pub(crate) fn vector(&self) -> VectorValue {
        let ParamValue::Vector { value, dimensions } = self.value else {
            unreachable!()
        };
        VectorValue::try_from(&value[..usize::from(dimensions)]).unwrap()
    }

    fn begin_edit(&mut self, session: EditSessionId, before: ParamValue) {
        self.active = Some((session, before));
        self.status = "Begin";
    }

    fn set_preview(&mut self, session: EditSessionId, value: ParamValue) {
        if self
            .active
            .as_ref()
            .is_some_and(|(active, _)| *active == session)
        {
            self.value = value;
            self.status = "Preview";
        }
    }

    fn finish_edit(&mut self, session: EditSessionId, commit: bool) {
        if self
            .active
            .as_ref()
            .is_none_or(|(active, _)| *active != session)
        {
            return;
        }
        let (_, before) = self.active.take().unwrap();
        if commit {
            if self.value != before {
                self.undo.push(before);
                self.redo.clear();
            }
            self.status = "Commit";
        } else {
            self.value = before;
            self.status = "Cancel";
        }
    }

    pub(crate) fn edit(&mut self, event: &EditEvent) {
        match event {
            EditEvent::Begin {
                session, targets, ..
            } => {
                if let [snapshot] = &targets[..] {
                    self.begin_edit(*session, snapshot.value.clone());
                }
            }
            EditEvent::Update { session, operation } => {
                let value = match operation {
                    EditOperation::SetNumber(value) => ParamValue::Number(*value),
                    EditOperation::SetColor(value) => ParamValue::Color(*value),
                    EditOperation::SetBoolean(value) => ParamValue::Boolean(*value),
                    EditOperation::SetString(value) => ParamValue::String(value.clone()),
                    _ => return,
                };
                self.set_preview(*session, value);
            }
            EditEvent::Commit { session } => self.finish_edit(*session, true),
            EditEvent::Cancel { session } => self.finish_edit(*session, false),
        }
    }

    pub(crate) fn edit_vector(&mut self, event: &VectorEditEvent) {
        match *event {
            VectorEditEvent::Begin {
                session, before, ..
            } => self.begin_edit(session, before.into()),
            VectorEditEvent::Preview { session, value } => self.set_preview(session, value.into()),
            VectorEditEvent::Commit { session } => self.finish_edit(session, true),
            VectorEditEvent::Cancel { session } => self.finish_edit(session, false),
        }
    }

    pub(crate) fn edit_exact<T: Clone>(
        &mut self,
        event: &ExactEditEvent<T>,
        encode: impl Fn(T) -> ParamValue,
    ) {
        match event.clone() {
            ExactEditEvent::Begin {
                session, before, ..
            } => self.begin_edit(session, encode(before)),
            ExactEditEvent::Preview { session, value } => self.set_preview(session, encode(value)),
            ExactEditEvent::Commit { session } => self.finish_edit(session, true),
            ExactEditEvent::Cancel { session } => self.finish_edit(session, false),
        }
    }

    pub(crate) fn replace(&mut self) {
        debug_assert!(self.active.is_none());
        self.value = if self.value == self.alternate {
            self.initial.clone()
        } else {
            self.alternate.clone()
        };
        self.undo.clear();
        self.redo.clear();
        self.status = "External update";
    }

    pub(crate) fn undo(&mut self) {
        debug_assert!(self.active.is_none());
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.value, before));
            self.status = "Undo";
        }
    }

    pub(crate) fn redo(&mut self) {
        debug_assert!(self.active.is_none());
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.value, after));
            self.status = "Redo";
        }
    }

    pub(crate) fn change(&mut self, next: ParamValue) {
        debug_assert!(self.active.is_none());
        if next != self.value {
            self.undo.push(std::mem::replace(&mut self.value, next));
            self.redo.clear();
            self.status = "Commit";
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tweeq_gpui::{ParamId, ParamSnapshot};

    #[test]
    fn shuffle_history_replays_the_result_without_generating_again() {
        let red = ParamValue::String("red".into());
        let blue = ParamValue::String("blue".into());
        let mut model = Model::new(red.clone(), blue.clone());
        model.change(blue.clone());
        model.change(blue.clone());
        assert_eq!(model.undo.len(), 1);
        model.undo();
        assert_eq!(model.value, red);
        model.change(red);
        model.redo();
        assert_eq!(model.value, blue);
        assert_eq!(model.undo.len(), 1);
    }

    #[test]
    fn timecode_and_curve_commit_one_host_undo_and_cancel_restores_every_coordinate() {
        fn verify<T: Copy>(before: T, preview: T, encode: impl Fn(T) -> ParamValue) {
            let source = ParamId::from_static("exact");
            let mut model = Model::new(encode(before), encode(preview));
            for (id, commit) in [(1, false), (2, true)] {
                let session = EditSessionId::from_u64(id);
                model.edit_exact(
                    &ExactEditEvent::Begin {
                        session,
                        source,
                        before,
                    },
                    &encode,
                );
                model.edit_exact(
                    &ExactEditEvent::Preview {
                        session,
                        value: preview,
                    },
                    &encode,
                );
                model.edit_exact(
                    &ExactEditEvent::Preview {
                        session,
                        value: preview,
                    },
                    &encode,
                );
                assert_eq!(model.value, encode(preview));
                let event = if commit {
                    ExactEditEvent::Commit { session }
                } else {
                    ExactEditEvent::Cancel { session }
                };
                model.edit_exact(&event, &encode);
                model.edit_exact(&event, &encode);
                assert_eq!(model.undo.len(), usize::from(commit));
                if commit {
                    model.undo();
                }
                assert_eq!(model.value, encode(before));
            }
        }
        verify(29_i64, 53_i64, |frames| ParamValue::Number(frames as f64));
        verify([0.25, 0.1, 0.25, 1.], [0.5, 0.75, 0.25, 1.], |curve| {
            VectorValue::try_from(curve).unwrap().into()
        });
    }

    #[test]
    fn position_gesture_and_following_field_commit_have_separate_parent_undo_steps() {
        let start = VectorValue::pair([24., -12.]);
        let moved = VectorValue::pair([34., -12.]);
        let final_value = VectorValue::pair([34., 5.]);
        let mut model = Model::new(start.into(), VectorValue::pair([0., 0.]).into());
        for (id, before, after) in [(1, start, moved), (2, moved, final_value)] {
            let session = EditSessionId::from_u64(id);
            model.edit_vector(&VectorEditEvent::Begin {
                session,
                source: ParamId::from_static("Position"),
                before,
            });
            model.edit_vector(&VectorEditEvent::Preview {
                session,
                value: after,
            });
            model.edit_vector(&VectorEditEvent::Commit { session });
            model.edit_vector(&VectorEditEvent::Commit { session });
        }
        assert_eq!(model.vector(), final_value);
        assert_eq!(model.undo.len(), 2);
        model.undo();
        assert_eq!(model.vector(), moved);
        model.undo();
        assert_eq!(model.vector(), start);
    }

    #[test]
    fn size_cancel_and_commit_are_atomic_for_both_dimensions() {
        let start = VectorValue::pair([100., 250.]);
        let resized = VectorValue::pair([200., 500.]);
        let mut model = Model::new(start.into(), VectorValue::pair([0., 0.]).into());
        for (id, commit) in [(1, false), (2, true)] {
            let session = EditSessionId::from_u64(id);
            model.edit_vector(&VectorEditEvent::Begin {
                session,
                source: ParamId::from_static("Size"),
                before: start,
            });
            model.edit_vector(&VectorEditEvent::Preview {
                session,
                value: resized,
            });
            assert_eq!(model.vector(), resized);
            if commit {
                model.edit_vector(&VectorEditEvent::Commit { session });
                assert_eq!(model.undo.len(), 1);
                model.undo();
            } else {
                model.edit_vector(&VectorEditEvent::Cancel { session });
                model.edit_vector(&VectorEditEvent::Commit { session });
                assert!(model.undo.is_empty());
            }
            assert_eq!(model.vector(), start);
        }
    }

    #[test]
    fn group_cancel_and_duplicate_terminal_do_not_add_undo_and_redo_replays_all_targets() {
        let session = EditSessionId::from_u64(1);
        let a = ParamId::from_static("A");
        let c = ParamId::from_static("C");
        let colors = |red, green| {
            vec![
                ParamSnapshot {
                    id: a,
                    value: ParamValue::Color([red, 0., 0., 1.]),
                },
                ParamSnapshot {
                    id: c,
                    value: ParamValue::Color([0., green, 0., 0.5]),
                },
            ]
        };
        let before = colors(0.8, 0.6);
        let after = colors(0.4, 0.3);
        let mut history = GroupHistory::default();
        let begin = SelectionEditEvent::Begin {
            session,
            source: a,
            before: before.clone(),
        };
        let preview = SelectionEditEvent::Preview {
            session,
            values: after.clone(),
        };
        let cancel = SelectionEditEvent::Cancel {
            session,
            before: before.clone(),
        };
        let commit = SelectionEditEvent::Commit {
            session,
            before: before.clone(),
            after: after.clone(),
        };
        assert_eq!(history.edit(&begin), Some(("Begin", before.as_slice())));
        assert_eq!(history.edit(&preview), Some(("Preview", after.as_slice())));
        assert_eq!(history.edit(&cancel), Some(("Cancel", before.as_slice())));
        assert!(history.edit(&commit).is_none());
        assert!(history.undo().is_none());

        history.edit(&begin);
        history.edit(&preview);
        assert_eq!(history.edit(&commit), Some(("Commit", after.as_slice())));
        assert!(history.edit(&commit).is_none());
        assert_eq!(history.undo(), Some(before.as_slice()));
        assert!(history.undo().is_none());
        assert_eq!(history.redo(), Some(after.as_slice()));
        assert!(history.redo().is_none());
    }

    #[test]
    fn boolean_and_string_previews_cancel_or_commit_as_one_host_undo() {
        for (initial, preview, operation) in [
            (
                ParamValue::Boolean(false),
                ParamValue::Boolean(true),
                EditOperation::SetBoolean(true),
            ),
            (
                ParamValue::String("Baby salmon".into()),
                ParamValue::String("Trout".into()),
                EditOperation::SetString("Trout".into()),
            ),
        ] {
            let mut model = Model::new(initial.clone(), preview.clone());
            let id = ParamId::from_static("example");
            let session = EditSessionId::from_u64(1);
            let begin = EditEvent::Begin {
                session,
                source: id,
                targets: vec![ParamSnapshot {
                    id,
                    value: initial.clone(),
                }],
            };
            let update = EditEvent::Update { session, operation };
            model.edit(&begin);
            model.edit(&update);
            assert_eq!(model.value, preview);
            assert!(model.undo.is_empty());
            model.edit(&EditEvent::Cancel { session });
            assert_eq!(model.value, initial);
            assert!(model.undo.is_empty());
            model.edit(&begin);
            model.edit(&update);
            model.edit(&EditEvent::Commit { session });
            model.edit(&EditEvent::Commit { session });
            assert_eq!(model.undo.as_slice(), std::slice::from_ref(&initial));
            model.undo();
            assert_eq!(model.value, initial);
        }
    }

    #[test]
    fn color_previews_are_one_edit_and_cancel_cannot_overwrite_an_external_value() {
        let initial = [0.1, 0.2, 0.8, 0.5];
        let external = [1., 0., 0., 1.];
        let mut model = Model::new(ParamValue::Color(initial), ParamValue::Color(external));
        let id = ParamId::from_static("color");
        let session = EditSessionId::from_u64(1);
        let begin = EditEvent::Begin {
            source: id,
            session,
            targets: vec![ParamSnapshot {
                id,
                value: ParamValue::Color(initial),
            }],
        };
        let update = |color| EditEvent::Update {
            session,
            operation: EditOperation::SetColor(color),
        };
        model.edit(&begin);
        model.edit(&update([1., 1., 1., 0.5]));
        model.edit(&update([0., 1., 0., 0.5]));
        assert_eq!(model.color(), [0., 1., 0., 0.5]);
        assert!(model.undo.is_empty());
        model.edit(&EditEvent::Commit { session });
        model.edit(&EditEvent::Commit { session });
        assert_eq!(model.undo, [ParamValue::Color(initial)]);
        model.undo();
        assert_eq!(model.color(), initial);
        model.edit(&begin);
        model.edit(&update([0., 0., 0., 0.]));
        model.edit(&EditEvent::Cancel { session });
        assert_eq!(model.color(), initial);
        assert!(model.undo.is_empty());
        model.replace();
        model.edit(&EditEvent::Cancel { session });
        assert_eq!(model.color(), external);
    }

    #[test]
    fn changed_commit_is_one_undo_cancel_restores_and_external_replacement_wins() {
        let mut model = Model::default();
        let id = ParamId::from_static("number");
        let session = EditSessionId::from_u64(1);
        let begin = EditEvent::Begin {
            session,
            source: id,
            targets: vec![ParamSnapshot {
                id,
                value: ParamValue::Number(INITIAL),
            }],
        };
        let update = |value| EditEvent::Update {
            session,
            operation: EditOperation::SetNumber(value),
        };
        model.edit(&begin);
        model.edit(&update(INITIAL + 1.0));
        model.edit(&update(INITIAL + 2.0));
        model.edit(&EditEvent::Commit { session });
        assert_eq!(model.undo, [ParamValue::Number(INITIAL)]);
        model.undo();
        assert_eq!(model.number(), INITIAL);

        model.edit(&begin);
        model.edit(&EditEvent::Commit { session });
        assert!(model.undo.is_empty());
        model.edit(&begin);
        model.edit(&update(INITIAL + 10.0));
        model.edit(&EditEvent::Cancel { session });
        assert_eq!(model.number(), INITIAL);
        assert!(model.undo.is_empty());
        model.replace();
        model.edit(&EditEvent::Cancel { session });
        assert_eq!(model.number(), 42.0);
    }
}

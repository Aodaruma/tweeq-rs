use crate::{Editor, ParamId, ParamSnapshot};

/// One host history entry for a confirmed modal form; id order is preserved.
#[derive(Debug, PartialEq)]
pub struct ModalFormChange {
    pub before: Vec<ParamSnapshot>,
    pub after: Vec<ParamSnapshot>,
}

/// Snapshot of the editable fields in one modal, scoped to a host revision.
///
/// The host can show live Editor values and keep any local field history
/// separately. Only `save` produces a form-wide history entry.
#[derive(Debug)]
pub struct ModalFormEdit {
    revision: u64,
    before: Vec<ParamSnapshot>,
}

impl ModalFormEdit {
    /// Captures registered field IDs. Unknown IDs reject the whole snapshot.
    #[must_use]
    pub fn begin(
        editor: &Editor,
        fields: impl IntoIterator<Item = ParamId>,
        revision: u64,
    ) -> Option<Self> {
        let before = Self::snapshots(editor, fields)?;
        Some(Self { revision, before })
    }

    fn snapshots(
        editor: &Editor,
        fields: impl IntoIterator<Item = ParamId>,
    ) -> Option<Vec<ParamSnapshot>> {
        fields
            .into_iter()
            .map(|id| {
                Some(ParamSnapshot {
                    id,
                    value: editor.value(id)?,
                })
            })
            .collect()
    }

    /// Builds one history entry after field edits have finished. A stale or
    /// unchanged form produces no entry.
    #[must_use]
    pub fn save(self, editor: &Editor, revision: u64) -> Option<ModalFormChange> {
        if self.revision != revision {
            return None;
        }
        let after = Self::snapshots(editor, self.before.iter().map(|entry| entry.id))?;
        let (before, after): (Vec<_>, Vec<_>) = self
            .before
            .into_iter()
            .zip(after)
            .filter(|(a, b)| a != b)
            .unzip();
        (!before.is_empty()).then_some(ModalFormChange { before, after })
    }

    /// Restores only this form's initial values, with no history entry. An
    /// obsolete snapshot never writes into the replacement object.
    pub fn cancel(self, editor: &mut Editor, revision: u64) -> bool {
        if self.revision != revision {
            return false;
        }
        for snapshot in &self.before {
            editor.set_snapshot(snapshot);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NumberOptions, ParamValue};

    #[test]
    fn confirms_one_change_for_multiple_fields_and_reverts_without_a_commit() {
        let a = ParamId::from_u64(1);
        let b = ParamId::from_u64(2);
        let external = ParamId::from_u64(3);
        let mut editor = Editor::default();
        editor.insert_number(a, 0.5, NumberOptions::default());
        editor.insert_string(b, "A");
        editor.insert_string(external, "Outside");
        let edit = ModalFormEdit::begin(&editor, [a, b], 7).unwrap();
        editor.set_number(a, 0.75);
        editor.set_snapshot(&ParamSnapshot {
            id: b,
            value: ParamValue::String("B".into()),
        });
        let entry = edit.save(&editor, 7).unwrap();
        assert_eq!(entry.before.len(), 2);
        assert_eq!(entry.after.len(), 2);
        let edit = ModalFormEdit::begin(&editor, [a, b], 7).unwrap();
        editor.set_number(a, 1.0);
        editor.set_snapshot(&ParamSnapshot {
            id: b,
            value: ParamValue::String("C".into()),
        });
        assert!(edit.cancel(&mut editor, 7));
        assert_eq!(editor.number(a), Some(0.75));
        assert_eq!(editor.string(b), Some("B"));
        assert_eq!(editor.string(external), Some("Outside"));
        assert!(editor.drain_events().next().is_none());
        assert!(
            ModalFormEdit::begin(&editor, [a, b], 7)
                .unwrap()
                .save(&editor, 7)
                .is_none()
        );
    }

    #[test]
    fn stale_cancel_or_save_cannot_overwrite_replacement() {
        let id = ParamId::from_u64(1);
        let mut editor = Editor::default();
        editor.insert_string(id, "Old");
        let cancel = ModalFormEdit::begin(&editor, [id], 1).unwrap();
        let save = ModalFormEdit::begin(&editor, [id], 1).unwrap();
        editor.set_snapshot(&ParamSnapshot {
            id,
            value: ParamValue::String("Replacement".into()),
        });
        assert!(!cancel.cancel(&mut editor, 2));
        assert!(save.save(&editor, 2).is_none());
        assert_eq!(editor.string(id), Some("Replacement"));
    }
}

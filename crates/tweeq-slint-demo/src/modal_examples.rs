use slint::SharedString;
use tweeq_slint_editor::{ComplexField, ComplexInput, ModalFormEdit};

use crate::{extra_inputs::Row, *};

const OPACITY: ParamId = ParamId::from_u64(201);
const NAME: ParamId = ParamId::from_u64(202);
const NOTES: ParamId = ParamId::from_u64(203);
const CHOICE: ParamId = ParamId::from_u64(205);
const FORM_IDS: [ParamId; 3] = [OPACITY, NAME, NOTES];

pub(super) struct ModalDemo {
    rows: [Row; 3],
    edit: Option<ModalFormEdit>,
    revision: u64,
    draft_revision: i32,
    saves: i32,
    code_preview: Option<String>,
    history: History,
}

impl ModalDemo {
    pub(super) fn new(editor: &mut Editor) -> Self {
        editor.insert_choice(CHOICE, 0);
        let constraints = NumberConstraints {
            min: Some(0.0),
            max: Some(1.0),
            step: Some(0.05),
            ..Default::default()
        };
        let rows = [
            (
                "Opacity",
                OPACITY,
                ComplexInput::Number(NumberOptions {
                    constraints,
                    ..Default::default()
                }),
                ParamValue::Number(0.75),
            ),
            (
                "Name",
                NAME,
                ComplexInput::String,
                ParamValue::String("Layer A".into()),
            ),
            (
                "Notes",
                NOTES,
                ComplexInput::Code,
                ParamValue::String("// Notes for Layer A".into()),
            ),
        ]
        .map(|(label, id, input, value)| {
            let field = ComplexField { id, input };
            field
                .register(editor, Some(&value))
                .expect("gallery modal schema");
            Row {
                name: label,
                label,
                field,
                error: None,
            }
        });
        Self {
            rows,
            edit: None,
            revision: 1,
            draft_revision: 0,
            saves: 0,
            code_preview: None,
            history: History::default(),
        }
    }

    pub(super) fn active(&self) -> bool {
        self.edit.is_some()
    }

    pub(super) fn record(&mut self, event: SlintEditEvent, editor: &Editor) {
        self.history.record(event, editor);
    }

    fn begin(&mut self, editor: &Editor) {
        self.edit = ModalFormEdit::begin(editor, FORM_IDS, self.revision);
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.history = History::default();
        self.code_preview = None;
    }

    fn save(&mut self, editor: &Editor, history: &mut History) -> bool {
        let Some(edit) = self.edit.take() else {
            return false;
        };
        if let Some(change) = edit.save(editor, self.revision) {
            history.undo.push(Change {
                before: change.before,
                after: change.after,
            });
            history.redo.clear();
            self.saves += 1;
        }
        self.code_preview = None;
        true
    }

    fn cancel(&mut self, editor: &mut Editor) {
        if let Some(edit) = self.edit.take() {
            edit.cancel(editor, self.revision);
        }
        self.code_preview = None;
        self.draft_revision = self.draft_revision.wrapping_add(1);
    }

    fn replace_externally(&mut self, editor: &mut Editor) {
        self.revision += 1;
        let name = format!("External {}", self.revision);
        editor.set_number(OPACITY, 0.45);
        editor.set_snapshot(&ParamSnapshot {
            id: NAME,
            value: ParamValue::String(name.clone()),
        });
        editor.set_snapshot(&ParamSnapshot {
            id: NOTES,
            value: ParamValue::String(format!("// {name}")),
        });
        // A Cancel after replacement rolls back only edits to the new object.
        self.begin(editor);
    }
}

impl State {
    pub(super) fn modal_fields(&self) -> Vec<TweeqComplexField> {
        self.modal
            .rows
            .iter()
            .map(|row| self.extra_field(row))
            .collect()
    }
}

impl Controller {
    pub(super) fn refresh_modal(&self, window: &Gallery) {
        let (fields, revision, choice, status) = {
            let state = self.state.borrow();
            let name = state.editor.string(NAME).unwrap_or_default();
            let opacity = state.editor.number(OPACITY).unwrap_or_default();
            let code = state
                .modal
                .code_preview
                .as_deref()
                .or_else(|| state.editor.string(NOTES))
                .unwrap_or_default();
            let lines = code.split('\n').count();
            (
                state.modal_fields(),
                state.modal.draft_revision,
                state.editor.choice(CHOICE).unwrap_or_default(),
                format!(
                    "Preview: {name} · {opacity:.2} · {lines} line(s) · rev {} · Saved {}",
                    state.modal.revision, state.modal.saves,
                ),
            )
        };
        let ui = window.global::<GalleryModal>();
        for (index, field) in fields.into_iter().enumerate() {
            if self.modal_model.row_data(index).as_ref() != Some(&field) {
                self.modal_model.set_row_data(index, field);
            }
        }
        ui.set_revision(revision);
        ui.set_choice(choice);
        ui.set_current_value(status.into());
    }

    pub(super) fn connect_modal(self: &Rc<Self>, window: &Gallery) {
        let ui = window.global::<GalleryModal>();
        ui.set_fields(ModelRc::from(self.modal_model.clone()));
        let controller = self.clone();
        ui.on_begin_form(move || {
            controller.cancel();
            let mut state = controller.state.borrow_mut();
            let State { modal, editor, .. } = &mut *state;
            modal.begin(editor);
            drop(state);
            controller.refresh();
        });
        let controller = self.clone();
        ui.on_save_form(move || {
            let mut state = controller.state.borrow_mut();
            state.editor.blur_text();
            state.record_events();
            let State {
                modal,
                editor,
                history,
                ..
            } = &mut *state;
            let saved = modal.save(editor, history);
            drop(state);
            controller.refresh();
            saved
        });
        let controller = self.clone();
        ui.on_cancel_form(move || {
            let mut state = controller.state.borrow_mut();
            state.editor.cancel();
            state.record_events();
            let State { modal, editor, .. } = &mut *state;
            modal.cancel(editor);
            drop(state);
            controller.refresh();
        });
        let controller = self.clone();
        ui.on_external_replace(move || {
            let mut state = controller.state.borrow_mut();
            if state.modal.active() {
                state.editor.cancel();
                state.record_events();
                let State { modal, editor, .. } = &mut *state;
                modal.replace_externally(editor);
            }
            drop(state);
            controller.refresh();
        });
        let controller = self.clone();
        ui.on_undo_field(move || {
            let mut state = controller.state.borrow_mut();
            if state.modal.active() {
                state.editor.blur_text();
                state.record_events();
                let State { modal, editor, .. } = &mut *state;
                modal.history.apply(editor, false);
                modal.code_preview = None;
                modal.draft_revision = modal.draft_revision.wrapping_add(1);
            }
            drop(state);
            controller.refresh();
        });
        let controller = self.clone();
        ui.on_commit_code(move |key, language, text| {
            let mut state = controller.state.borrow_mut();
            if !modal_code_edit(&state, &key, &language) {
                return false;
            }
            let accepted = state.editor.string(NOTES) == Some(text.as_str())
                || state
                    .editor
                    .replace_value(NOTES, ParamValue::String(text.to_string()));
            state.modal.code_preview = None;
            drop(state);
            controller.refresh();
            accepted
        });
        let controller = self.clone();
        ui.on_preview_code(move |key, language, text| {
            let mut state = controller.state.borrow_mut();
            if modal_code_edit(&state, &key, &language) {
                state.modal.code_preview = Some(text.to_string());
                drop(state);
                if let Some(window) = controller.window.upgrade() {
                    controller.refresh_modal(&window);
                }
            }
        });
    }
}

fn modal_code_edit(state: &State, key: &SharedString, language: &SharedString) -> bool {
    state.modal.active() && key.parse::<u64>() == Ok(NOTES.as_u64()) && language == "javascript"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_form_keeps_field_undo_separate_and_rebases_cancel_after_replacement() {
        let mut state = State::new();
        state.modal.begin(&state.editor);
        assert!(state.editor.replace_value(OPACITY, ParamValue::Number(0.5)));
        assert!(
            state
                .editor
                .replace_value(NAME, ParamValue::String("Edited".into()))
        );
        state.record_events();
        assert!(state.history.undo.is_empty());
        assert_eq!(state.modal.history.undo.len(), 2);
        state.modal.history.apply(&mut state.editor, false);
        assert_eq!(state.editor.string(NAME), Some("Layer A"));
        assert_eq!(state.editor.number(OPACITY), Some(0.5));
        assert!(
            state
                .editor
                .replace_value(NAME, ParamValue::String("Final".into()))
        );
        state.record_events();
        assert!(state.modal.save(&state.editor, &mut state.history));
        assert_eq!(state.history.undo.len(), 1);
        assert_eq!(state.history.undo[0].after.len(), 2);
        state.history.apply(&mut state.editor, false);
        assert_eq!(state.editor.number(OPACITY), Some(0.75));
        assert_eq!(state.editor.string(NAME), Some("Layer A"));
        state.history.apply(&mut state.editor, true);
        assert_eq!(state.editor.number(OPACITY), Some(0.5));
        assert_eq!(state.editor.string(NAME), Some("Final"));
        state.modal.begin(&state.editor);
        state.modal.replace_externally(&mut state.editor);
        assert!(
            state
                .editor
                .replace_value(NAME, ParamValue::String("Cancelled".into()))
        );
        state.record_events();
        state.modal.cancel(&mut state.editor);
        assert_eq!(state.editor.string(NAME), Some("External 2"));
        assert_eq!(state.history.undo.len(), 1);
    }
}

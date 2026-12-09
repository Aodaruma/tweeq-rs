use std::collections::BTreeMap;

use slint::SharedString;

use super::*;
use tweeq_slint_editor::{ComplexField, ComplexInput};

pub(super) const SHUFFLE: ParamId = ParamId::from_u64(32);
pub(super) const NUMERIC_SHUFFLE: ParamId = ParamId::from_u64(113);
pub(super) const CODE: ParamId = ParamId::from_u64(108);
const LANGUAGE: &str = "javascript";

type Object = BTreeMap<&'static str, ParamValue>;

pub(super) struct Row {
    pub(super) name: &'static str,
    pub(super) label: &'static str,
    pub(super) field: ComplexField,
    pub(super) error: Option<String>,
}

pub(super) struct Inspector {
    rows: Vec<Row>,
    initial: Object,
    object: Object,
    read_only: bool,
}

impl Inspector {
    #[allow(clippy::too_many_lines)] // The gallery keeps its ordered fixture together.
    pub(super) fn new(editor: &mut Editor) -> Self {
        let numeric = |min, max, step| NumberOptions {
            constraints: NumberConstraints {
                min: Some(min),
                max: Some(max),
                step,
                ..Default::default()
            },
            ..Default::default()
        };
        let pair = |ids: [u64; 2]| {
            ids.map(|id| (ParamId::from_u64(id), numeric(-100.0, 100.0, Some(1.0))))
        };
        let text = |text: &str| ParamValue::String(text.into());
        let vec = |x, y| ParamValue::Vector {
            value: [x, y, 0.0, 0.0],
            dimensions: 2,
        };
        let mut rows = Vec::new();
        let mut object = Object::from([("revision", ParamValue::Number(7.0))]);
        let mut add = |id, name, label, input, value| {
            let field = ComplexField {
                id: ParamId::from_u64(id),
                input,
            };
            let error = field
                .register(editor, Some(&value))
                .err()
                .map(|error| error.to_string());
            rows.push(Row {
                name,
                label,
                field,
                error,
            });
            object.insert(name, value);
        };
        add(
            101,
            "opacity",
            "Opacity",
            ComplexInput::Number(numeric(0.0, 1.0, Some(0.05))),
            ParamValue::Number(0.75),
        );
        add(
            102,
            "rotation",
            "Rotation",
            ComplexInput::Angle(NumberOptions {
                snap: Some(15.0),
                ..numeric(-360.0, 360.0, None)
            }),
            ParamValue::Number(35.0),
        );
        add(
            103,
            "visible",
            "Visible",
            ComplexInput::Switch,
            ParamValue::Boolean(true),
        );
        add(
            104,
            "locked",
            "Locked",
            ComplexInput::Checkbox,
            ParamValue::Boolean(false),
        );
        add(105, "name", "Name", ComplexInput::String, text("Layer A"));
        add(
            106,
            "start",
            "Start · 24 fps",
            ComplexInput::Timecode {
                fps: 24,
                min: 0,
                max: 86400,
            },
            ParamValue::Number(29.0),
        );
        add(107, "tint", "Tint", ComplexInput::Color, text("#296BFF"));
        add(
            CODE.as_u64(),
            "expression",
            "Code",
            ComplexInput::Code,
            text(
                "// Layer expression (text only)\nconst opacity = 0.75;\nconst rotation = 35;\n\n// Keep notes here.\n",
            ),
        );
        add(
            109,
            "offset",
            "Offset",
            ComplexInput::Vec2(pair([120, 121])),
            vec(2.0, 4.0),
        );
        add(
            110,
            "position",
            "Position",
            ComplexInput::Position(pair([122, 123])),
            vec(24.0, -12.0),
        );
        add(
            111,
            "mismatch",
            "Type mismatch",
            ComplexInput::Number(NumberOptions::default()),
            text("kept"),
        );
        add(
            112,
            "nested",
            "Nested field",
            ComplexInput::Unsupported,
            text("kept"),
        );
        Self {
            rows,
            initial: object.clone(),
            object,
            read_only: false,
        }
    }

    pub(super) fn patch(&mut self, snapshots: &[ParamSnapshot]) {
        for snapshot in snapshots {
            if let Some(row) = self
                .rows
                .iter()
                .find(|row| row.field.id == snapshot.id && row.error.is_none())
                && let Some(value) = row.field.object_value(snapshot.value.clone())
            {
                self.object.insert(row.name, value);
            }
        }
    }

    fn restore(&mut self, editor: &mut Editor, history: &mut History) {
        let mut change = Change {
            before: Vec::new(),
            after: Vec::new(),
        };
        for row in &self.rows {
            if row.error.is_some() || self.initial.get(row.name) == self.object.get(row.name) {
                continue;
            }
            let id = row.field.id;
            if let (Some(before), Ok(after)) = (
                editor.value(id),
                row.field.editor_value(self.initial.get(row.name)),
            ) {
                change.before.push(ParamSnapshot { id, value: before });
                change.after.push(ParamSnapshot { id, value: after });
                editor.set_snapshot(change.after.last().expect("inserted restore value"));
            }
        }
        if !change.before.is_empty() {
            self.patch(&change.after);
            history.undo.push(change);
            history.redo.clear();
        }
    }

    fn commit_code(&self, editor: &mut Editor, key: &str, language: &str, draft: &str) -> bool {
        if self.read_only || key.parse::<u64>() != Ok(CODE.as_u64()) || language != LANGUAGE {
            return false;
        }
        editor.string(CODE) == Some(draft)
            || editor.replace_value(CODE, ParamValue::String(draft.into()))
    }
}

impl State {
    pub(super) fn shuffle(&mut self, enabled: bool, generate: impl FnOnce(&str) -> String) -> bool {
        let Some(previous) = self.editor.string(SHUFFLE).filter(|_| enabled) else {
            return false;
        };
        self.editor
            .replace_value(SHUFFLE, ParamValue::String(generate(previous)))
    }

    fn shuffle_number(&mut self, generate: impl FnOnce(f64) -> f64) -> bool {
        let Some(previous) = self.editor.number(NUMERIC_SHUFFLE) else {
            return false;
        };
        self.editor
            .replace_value(NUMERIC_SHUFFLE, ParamValue::Number(generate(previous)))
    }

    pub(super) fn extra_fields(&self) -> Vec<TweeqComplexField> {
        self.form
            .rows
            .iter()
            .map(|row| self.extra_field(row))
            .collect()
    }

    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn extra_field(&self, row: &Row) -> TweeqComplexField {
        let id = row.field.id;
        let mut data = TweeqComplexField {
            key: id.as_u64().to_string().into(),
            label: row.label.into(),
            selected: self.editor.is_selected(id),
            ..Default::default()
        };
        if let Some(error) = &row.error {
            data.error = error.as_str().into();
            return data;
        }
        data.kind = match row.field.input {
            ComplexInput::Number(_) | ComplexInput::Angle(_) => {
                data.number = self
                    .axis_views(&[(id.as_u64(), "")])
                    .pop()
                    .expect("numeric field");
                if matches!(row.field.input, ComplexInput::Angle(_)) {
                    data.rotation =
                        self.editor.number(id).unwrap_or_default().rem_euclid(360.0) as f32;
                    data.snap_degrees = self
                        .editor
                        .number_options(id)
                        .and_then(|option| option.snap)
                        .unwrap_or(45.0) as f32;
                    TweeqComplexKind::Angle
                } else {
                    TweeqComplexKind::Number
                }
            }
            ComplexInput::Timecode { .. } => {
                data.time = timecode_view(&self.editor, id);
                TweeqComplexKind::Timecode
            }
            ComplexInput::String | ComplexInput::Code => {
                data.text = self.editor.string(id).unwrap_or_default().into();
                if matches!(row.field.input, ComplexInput::Code) {
                    data.code_language = LANGUAGE.into();
                    data.code_read_only = self.form.read_only;
                    TweeqComplexKind::Code
                } else {
                    TweeqComplexKind::String
                }
            }
            ComplexInput::Color => {
                data.color = self.color(id.as_u64());
                TweeqComplexKind::Color
            }
            ComplexInput::Switch | ComplexInput::Checkbox => {
                data.checked = self.editor.boolean(id).unwrap_or_default();
                if matches!(row.field.input, ComplexInput::Switch) {
                    TweeqComplexKind::Switch
                } else {
                    TweeqComplexKind::Checkbox
                }
            }
            ComplexInput::Vec2(_) | ComplexInput::Position(_) => {
                let [x, y] = row
                    .field
                    .axis_ids()
                    .expect("vector axes")
                    .map(ParamId::as_u64);
                data.axes = ModelRc::new(VecModel::from(self.axis_views(&[(x, "X"), (y, "Y")])));
                if matches!(row.field.input, ComplexInput::Position(_)) {
                    data.position = self.translate_view(id);
                    data.bounds = translate_bounds(&self.editor, [x, y]);
                    TweeqComplexKind::Position
                } else {
                    TweeqComplexKind::Vec2
                }
            }
            ComplexInput::Unsupported => TweeqComplexKind::Unsupported,
        };
        data
    }

    pub(super) fn committed_name(&self) -> &str {
        match self.form.object.get("name") {
            Some(ParamValue::String(name)) => name,
            _ => "",
        }
    }
}

impl Controller {
    pub(super) fn refresh_extra(&self, window: &Gallery) {
        let (fields, name, revision, shuffle, numeric_shuffle, read_only, code) = {
            let state = self.state.borrow();
            (
                state.extra_fields(),
                SharedString::from(state.committed_name()),
                match state.form.object.get("revision") {
                    Some(ParamValue::Number(value)) => SharedString::from(value.to_string()),
                    _ => SharedString::default(),
                },
                SharedString::from(state.editor.string(SHUFFLE).unwrap_or_default()),
                SharedString::from(
                    state
                        .editor
                        .number(NUMERIC_SHUFFLE)
                        .unwrap_or_default()
                        .to_string(),
                ),
                state.form.read_only,
                SharedString::from(state.editor.string(CODE).unwrap_or_default()),
            )
        };
        for (index, mut row) in fields.into_iter().enumerate() {
            if let Some(previous) = self.complex_model.row_data(index) {
                // Keep the axis repeaters mounted while the text field or drag has focus.
                if previous.axes.row_count() == row.axes.row_count() {
                    for (index, axis) in row.axes.iter().enumerate() {
                        if previous.axes.row_data(index).as_ref() != Some(&axis) {
                            previous.axes.set_row_data(index, axis);
                        }
                    }
                    row.axes = previous.axes.clone();
                }
                if previous == row {
                    continue;
                }
            }
            self.complex_model.set_row_data(index, row);
        }
        window.set_committed_name(name);
        window.set_object_revision(revision);
        window.set_shuffle_value(shuffle);
        window.set_numeric_shuffle_value(numeric_shuffle);
        window.set_code_readonly(read_only);
        window.set_code_value(code);
    }

    pub(super) fn connect_extra_inputs(self: &Rc<Self>, window: &Gallery) {
        let controller = self.clone();
        window.on_shuffle(move |no_change| {
            controller.state.borrow_mut().shuffle(true, |previous| {
                if no_change {
                    previous.into()
                } else if previous == "blue" {
                    "red".into()
                } else {
                    "blue".into()
                }
            });
            controller.refresh();
        });
        let controller = self.clone();
        window.on_shuffle_number(move || {
            controller
                .state
                .borrow_mut()
                .shuffle_number(|previous| previous + 7.0);
            controller.refresh();
        });
        let controller = self.clone();
        window.on_commit_code(move |key, language, draft| {
            let accepted = {
                let mut state = controller.state.borrow_mut();
                let State { editor, form, .. } = &mut *state;
                form.commit_code(editor, key.as_str(), language.as_str(), draft.as_str())
            };
            controller.refresh();
            accepted
        });
        let controller = self.clone();
        window.on_toggle_code_readonly(move || {
            let mut state = controller.state.borrow_mut();
            state.form.read_only = !state.form.read_only;
            drop(state);
            controller.refresh();
        });
        let controller = self.clone();
        window.on_cancel_form(move || {
            controller.cancel();
            let mut state = controller.state.borrow_mut();
            let State {
                editor,
                form,
                history,
                ..
            } = &mut *state;
            form.restore(editor, history);
            drop(state);
            controller.refresh();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuffle_does_not_generate_when_disabled_and_history_replays_the_result() {
        let mut state = State::new();
        assert!(!state.shuffle(false, |_| panic!("disabled generator ran")));
        assert!(!state.shuffle(true, str::to_owned));
        state.record_events();
        assert!(state.history.undo.is_empty());
        let mut calls = 0;
        assert!(state.shuffle(true, |previous| {
            calls += 1;
            assert_eq!(previous, "blue");
            "red".into()
        }));
        state.record_events();
        assert_eq!(state.history.undo.len(), 1);
        state.history.apply(&mut state.editor, false);
        assert_eq!(state.editor.string(SHUFFLE), Some("blue"));
        state.history.apply(&mut state.editor, true);
        assert_eq!(state.editor.string(SHUFFLE), Some("red"));
        assert_eq!(calls, 1);
    }

    #[test]
    fn numeric_shuffle_records_one_undo_and_does_not_generate_on_replay() {
        let mut state = State::new();
        let mut calls = 0;
        assert!(state.shuffle_number(|previous| {
            calls += 1;
            previous + 7.0
        }));
        state.record_events();
        assert_eq!(state.history.undo.len(), 1);
        assert_eq!(state.editor.number(NUMERIC_SHUFFLE), Some(17.0));
        state.history.apply(&mut state.editor, false);
        assert_eq!(state.editor.number(NUMERIC_SHUFFLE), Some(10.0));
        state.history.apply(&mut state.editor, true);
        assert_eq!(state.editor.number(NUMERIC_SHUFFLE), Some(17.0));
        assert_eq!(calls, 1);
    }

    #[test]
    fn inspector_patches_only_committed_fields_and_restores_the_form_as_one_change() {
        let name = ParamId::from_u64(105);
        let opacity = ParamId::from_u64(101);
        let mut state = State::new();
        assert!(state.form.rows[..10].iter().all(|row| row.error.is_none()));
        state.editor.begin_text(opacity);
        assert!(state.editor.preview_text(opacity, "0.4"));
        state.record_events();
        assert_eq!(state.form.object["opacity"], ParamValue::Number(0.75));
        state.editor.cancel_from(opacity);
        state.record_events();
        assert!(state.history.undo.is_empty());
        state.editor.begin_text(opacity);
        assert!(state.editor.commit_text(opacity, "0.5"));
        state.record_events();
        assert_eq!(state.form.object["opacity"], ParamValue::Number(0.5));
        assert!(
            state
                .editor
                .replace_value(name, ParamValue::String("Layer B".into()))
        );
        state.record_events();
        assert_eq!(state.committed_name(), "Layer B");
        assert_eq!(
            state.form.object["tint"],
            ParamValue::String("#296BFF".into())
        );
        assert_eq!(state.form.object["revision"], ParamValue::Number(7.0));
        assert_eq!(state.history.undo.len(), 2);
        state.form.restore(&mut state.editor, &mut state.history);
        assert_eq!(state.history.undo.len(), 3);
        assert_eq!(state.history.undo[2].after.len(), 2);
        assert_eq!(state.form.initial, state.form.object);
    }

    #[test]
    fn code_checks_its_language_and_readonly_and_commits_multiline_text_once() {
        let mut state = State::new();
        let key = CODE.as_u64().to_string();
        let code = "const opacity = 0.25;\n// 注記\n";
        assert!(
            !state
                .form
                .commit_code(&mut state.editor, &key, "wrong", code)
        );
        state.form.read_only = true;
        assert!(
            !state
                .form
                .commit_code(&mut state.editor, &key, LANGUAGE, code)
        );
        state.form.read_only = false;
        assert!(
            state
                .form
                .commit_code(&mut state.editor, &key, LANGUAGE, code)
        );
        assert!(
            state
                .form
                .commit_code(&mut state.editor, &key, LANGUAGE, code)
        );
        state.record_events();
        assert_eq!(state.history.undo.len(), 1);
        assert_eq!(
            state.form.object["expression"],
            ParamValue::String(code.into())
        );
    }
}

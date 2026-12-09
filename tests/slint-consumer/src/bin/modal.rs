use std::{cell::RefCell, rc::Rc};

use slint::{ComponentHandle, Model, ModelRc, VecModel};
use tweeq_slint_editor::{
    ComplexField, ComplexInput, EditOperation, Editor, ModalFormChange, ModalFormEdit, ParamId,
    ParamValue, tab_neighbor,
};

include!(concat!(env!("OUT_DIR"), "/modal.rs"));

const NAME: ParamId = ParamId::from_u64(1);
const ENABLED: ParamId = ParamId::from_u64(2);
const CHOICE: ParamId = ParamId::from_u64(3);

struct State {
    editor: Editor,
    draft: Option<ModalFormEdit>,
    undo: Vec<ModalFormChange>,
}

fn render(window: &ModalHost, state: &State) {
    let name = state.editor.string(NAME).unwrap_or_default();
    let enabled = state.editor.boolean(ENABLED).unwrap_or_default();
    let fields = window.get_fields();
    for (index, row) in [
        TweeqComplexField {
            key: "name".into(),
            label: "Name".into(),
            kind: TweeqComplexKind::String,
            text: name.into(),
            ..Default::default()
        },
        TweeqComplexField {
            key: "enabled".into(),
            label: "Enabled".into(),
            kind: TweeqComplexKind::Checkbox,
            checked: enabled,
            ..Default::default()
        },
    ]
    .into_iter()
    .enumerate()
    {
        if fields.row_data(index).as_ref() != Some(&row) {
            fields.set_row_data(index, row);
        }
    }
    window.set_form_value(format!("{name} / enabled {enabled}").into());
    window.set_choice(state.editor.choice(CHOICE).unwrap_or_default());
    window.set_saves(i32::try_from(state.undo.len()).unwrap_or(i32::MAX));
}

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(target_arch = "wasm32")]
    {
        let backend = i_slint_backend_winit::Backend::builder()
            .with_renderer_name("femtovg")
            .with_spawn_event_loop(true)
            .build()?;
        slint::platform::set_platform(Box::new(backend)).map_err(|error| error.to_string())?;
    }
    let window = ModalHost::new()?;
    let mut editor = Editor::default();
    for (id, input, value) in [
        (
            NAME,
            ComplexInput::String,
            ParamValue::String("External A".into()),
        ),
        (ENABLED, ComplexInput::Checkbox, ParamValue::Boolean(true)),
    ] {
        ComplexField { id, input }
            .register(&mut editor, Some(&value))
            .unwrap();
    }
    editor.insert_choice(CHOICE, 1);
    let state = Rc::new(RefCell::new(State {
        editor,
        draft: None,
        undo: Vec::new(),
    }));
    window.set_fields(ModelRc::new(VecModel::from(vec![
        TweeqComplexField::default(
        );
        2
    ])));
    render(&window, &state.borrow());
    let draft = state.clone();
    window.on_begin(move || {
        let mut state = draft.borrow_mut();
        state.draft = ModalFormEdit::begin(&state.editor, [NAME, ENABLED], 1);
    });
    let (weak, draft) = (window.as_weak(), state.clone());
    window.on_save(move || {
        let mut state = draft.borrow_mut();
        state.editor.commit_value(NAME);
        if let Some(edit) = state.draft.take()
            && let Some(entry) = edit.save(&state.editor, 1)
        {
            state.undo.push(entry);
        }
        if let Some(window) = weak.upgrade() {
            render(&window, &state);
        }
        true
    });
    let (weak, draft) = (window.as_weak(), state.clone());
    window.on_cancel(move || {
        let mut state = draft.borrow_mut();
        state.editor.cancel();
        if let Some(edit) = state.draft.take() {
            edit.cancel(&mut state.editor, 1);
        }
        if let Some(window) = weak.upgrade() {
            render(&window, &state);
        }
    });
    window.on_neighbor(|items, id, forward| {
        let selectable = items
            .iter()
            .filter_map(|item| (!item.disabled && !item.hidden).then_some(item.id));
        tab_neighbor(selectable, id.as_str(), forward).unwrap_or_default()
    });
    let weak = window.as_weak();
    window.global::<TweeqBridge>().on_value_input(move |input| {
        let id = match input.key.as_str() {
            "name" => NAME,
            "enabled" => ENABLED,
            "external-choice" => CHOICE,
            _ => return false,
        };
        let mut state = state.borrow_mut();
        if id != CHOICE && state.draft.is_none() {
            return false;
        }
        let editor = &mut state.editor;
        let accepted = match input.action {
            TweeqValueAction::Begin => editor.begin_value(id),
            TweeqValueAction::Text => {
                editor.preview_value(id, EditOperation::SetString(input.text.to_string()))
            }
            TweeqValueAction::Choice => {
                editor.preview_value(id, EditOperation::SetNumber(f64::from(input.index)))
            }
            TweeqValueAction::Toggle => editor.toggle_booleans(id),
            TweeqValueAction::Finish => editor.commit_value(id),
            TweeqValueAction::Cancel => {
                editor.cancel_from(id);
                true
            }
            _ => false,
        };
        editor.drain_events().for_each(drop);
        if let Some(window) = weak.upgrade() {
            render(&window, &state);
        }
        accepted
    });
    #[cfg(target_arch = "wasm32")]
    {
        window.show()?;
        slint::run_event_loop()
    }
    #[cfg(not(target_arch = "wasm32"))]
    window.run()
}

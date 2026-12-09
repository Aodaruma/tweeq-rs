use std::{cell::RefCell, rc::Rc};

use slint::{Color, ComponentHandle, Model, ModelRc, VecModel};
use tweeq_slint_editor::{
    ColorChannel, ColorMode, ComplexField, ComplexInput, EditOperation, Editor, GestureModifiers,
    NumberConstraints, NumberOptions, ParamId, ParamValue, ScrubStart, TimecodeFormat,
    TimecodeUnit, fuzzy_option_indices,
};

slint::include_modules!();

const ID: ParamId = ParamId::from_u64(1);
const ANGLE: ParamId = ParamId::from_u64(2);
const COLOR: ParamId = ParamId::from_u64(3);
const BAR: ParamId = ParamId::from_u64(4);
const BOOLEAN: ParamId = ParamId::from_u64(5);
const STRING: ParamId = ParamId::from_u64(6);
const RADIO: ParamId = ParamId::from_u64(7);
const DRUM: ParamId = ParamId::from_u64(8);
const DROPDOWN: ParamId = ParamId::from_u64(9);
const VEC: ParamId = ParamId::from_u64(10);
const TRANSLATE: ParamId = ParamId::from_u64(11);
const POSITION: ParamId = ParamId::from_u64(12);
const SIZE: ParamId = ParamId::from_u64(13);
const TIME: ParamId = ParamId::from_u64(14);
const BEZIER: ParamId = ParamId::from_u64(15);
const SHUFFLE: ParamId = ParamId::from_u64(16);
const OPACITY: ParamId = ParamId::from_u64(17);
const NOTES: ParamId = ParamId::from_u64(18);
const VEC_FIELDS: [(&str, &str); 3] = [("vx", "X"), ("vy", "Y"), ("vz", "Z")];
const POSITION_FIELDS: [(&str, &str); 2] = [("px", "X"), ("py", "Y")];
const SIZE_FIELDS: [(&str, &str); 2] = [("width", "↔"), ("height", "↕")];

fn id(key: &str) -> Option<ParamId> {
    match key {
        "sample" => Some(ID),
        "angle" => Some(ANGLE),
        "color" => Some(COLOR),
        "bar" => Some(BAR),
        "boolean" => Some(BOOLEAN),
        "string" => Some(STRING),
        "radio" => Some(RADIO),
        "drum" => Some(DRUM),
        "dropdown" => Some(DROPDOWN),
        "opacity" => Some(OPACITY),
        "notes" => Some(NOTES),
        "translate" => Some(TRANSLATE),
        "position" => Some(POSITION),
        "vx" | "vy" | "vz" | "px" | "py" | "width" | "height" => Some(ParamId::from_static(
            VEC_FIELDS
                .into_iter()
                .chain(POSITION_FIELDS)
                .chain(SIZE_FIELDS)
                .find(|(name, _)| *name == key)?
                .0,
        )),
        _ => None,
    }
}

fn view(editor: &Editor, id: ParamId, key: &str) -> TweeqNumberView {
    let data = editor.number_view(id).expect("registered number");
    TweeqNumberView {
        key: key.into(),
        display: data.display.into(),
        edit_text: data.edit_text.into(),
        fraction: data.fraction,
        bounded: data.bounded,
        selected: data.selected,
    }
}

fn geometry_model(editor: &Editor, fields: &[(&'static str, &str)]) -> ModelRc<TweeqVecAxis> {
    ModelRc::new(VecModel::from(
        fields
            .iter()
            .map(|&(key, mark)| TweeqVecAxis {
                view: view(editor, ParamId::from_static(key), key),
                mark: mark.into(),
                horizontal: 1.0,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    ))
}

fn translation(editor: &Editor, id: ParamId, key: &str) -> TweeqTranslateView {
    let Some(ParamValue::Vector {
        value: [x, y, ..], ..
    }) = editor.value(id)
    else {
        unreachable!("registered translation");
    };
    TweeqTranslateView {
        key: key.into(),
        x: x as f32,
        y: y as f32,
        selected: editor.is_selected(id),
        active: editor.is_translating(id),
        ..Default::default()
    }
}

fn register_geometry(editor: &mut Editor) {
    for (parent, fields, values) in [
        (VEC, VEC_FIELDS.as_slice(), &[1.0, 2.0, 3.0][..]),
        (
            TRANSLATE,
            [("tx", ""), ("ty", "")].as_slice(),
            &[10.0, 20.0][..],
        ),
        (POSITION, POSITION_FIELDS.as_slice(), &[24.0, -12.0][..]),
        (SIZE, SIZE_FIELDS.as_slice(), &[100.0, 250.0][..]),
    ] {
        let axes = fields
            .iter()
            .zip(values)
            .map(|(&(key, _), &value)| (ParamId::from_static(key), value, NumberOptions::default()))
            .collect::<Vec<_>>();
        editor
            .insert_vector(parent, &axes)
            .expect("disjoint example IDs");
    }
    editor.set_size_linked(SIZE, true);
}

fn refresh(window: &Consumer, state: &Editor) {
    let notes = state.string(NOTES).unwrap_or_default();
    window.set_code_text(notes.into());
    window.set_shuffle_text(state.number(SHUFFLE).unwrap_or_default().to_string().into());
    let fields = window.get_complex_fields();
    for (index, field) in [
        TweeqComplexField {
            key: "opacity".into(),
            label: "Opacity".into(),
            kind: TweeqComplexKind::Number,
            number: TweeqVecAxis {
                view: view(state, OPACITY, "opacity"),
                fully_clamped: true,
                step_fraction: 0.05,
                horizontal: 1.0,
                sensitivity: 1.0,
                ..Default::default()
            },
            ..Default::default()
        },
        TweeqComplexField {
            key: "notes".into(),
            label: "Notes".into(),
            kind: TweeqComplexKind::Code,
            text: notes.into(),
            code_language: "text".into(),
            ..Default::default()
        },
    ]
    .into_iter()
    .enumerate()
    {
        if fields.row_data(index).as_ref() != Some(&field) {
            fields.set_row_data(index, field);
        }
    }
    let time = state
        .timecode_view(TIME, TimecodeFormat::Smpte)
        .expect("registered Timecode");
    let length = i32::try_from(time.text.len()).expect("display length");
    let mut end = length;
    let digits = time
        .text
        .rsplit(':')
        .map(|part| {
            let start = end - i32::try_from(part.len()).expect("digit length");
            let digit = TweeqTimecodeDigit { start, end };
            end = start - 1;
            digit
        })
        .collect::<Vec<_>>();
    window.set_timecode_view(TweeqTimecodeView {
        key: "time".into(),
        frames_text: format!("{}F", state.frames(TIME).unwrap()).into(),
        smpte_text: time.text.into(),
        smpte_length: length,
        digits: ModelRc::new(VecModel::from(digits)),
        turns: ModelRc::new(VecModel::from(time.turns.to_vec())),
        fps: 24,
        selected: time.selected,
        active: time.active,
    });
    let [x1, y1, x2, y2] = state.bezier(BEZIER).unwrap().map(|value| value as f32);
    window.set_bezier_view(TweeqBezierView {
        key: "bezier".into(),
        x1,
        y1,
        x2,
        y2,
        selected: state.is_selected(BEZIER),
    });
    window.set_model(view(state, ID, "sample"));
    window.set_angle_model(view(state, ANGLE, "angle"));
    window.set_bar_model(view(state, BAR, "bar"));
    window.set_checked(state.boolean(BOOLEAN).unwrap_or_default());
    window.set_text_value(state.string(STRING).unwrap_or_default().into());
    window.set_choice(state.choice(RADIO).unwrap_or(-1));
    window.set_drum_choice(state.choice(DRUM).unwrap_or(-1));
    window.set_dropdown_choice(state.choice(DROPDOWN).unwrap_or(-1));
    window.set_drum_position(state.drum_position(DRUM).unwrap_or_default() as f32);
    window.set_translate_view(translation(state, TRANSLATE, "translate"));
    window.set_position_view(translation(state, POSITION, "position"));
    for (model, fields) in [
        (window.get_vec_axes(), VEC_FIELDS.as_slice()),
        (window.get_position_axes(), POSITION_FIELDS.as_slice()),
        (window.get_size_axes(), SIZE_FIELDS.as_slice()),
    ] {
        let data = geometry_model(state, fields);
        for (index, field) in data.iter().enumerate() {
            if model.row_data(index).as_ref() != Some(&field) {
                model.set_row_data(index, field);
            }
        }
    }
    window.set_degrees(state.number(ANGLE).unwrap_or_default().rem_euclid(360.0) as f32);
    let color = state.color_view(COLOR).expect("registered color");
    let [red, green, blue, alpha] = color.rgba;
    let [hue, saturation, value, _] = color.hsva;
    let [r, g, b, _] = tweeq_slint_editor::hsva_to_rgba([hue, 1.0, 1.0, 1.0]);
    window.set_color_model(TweeqColorView {
        key: "color".into(),
        rgba: Color::from_argb_f32(alpha, red, green, blue),
        pure_hue: Color::from_argb_f32(1.0, r, g, b),
        hex: color.hex.into(),
        red,
        green,
        blue,
        alpha,
        hue,
        saturation,
        value,
        selected: color.selected,
    });
}

fn connect_timeline(window: &Consumer, editor: &Rc<RefCell<Editor>>) {
    let unit = |index: i32| match index {
        1 => TimecodeUnit::Second,
        2 => TimecodeUnit::Minute,
        3 => TimecodeUnit::Hour,
        _ => TimecodeUnit::Frame,
    };
    let bridge = window.global::<TweeqBridge>();
    let weak = window.as_weak();
    let state = editor.clone();
    bridge.on_timecode_input(move |event, scale| {
        let mut state = state.borrow_mut();
        let ok = match event.action {
            TweeqAction::BeginText => state.begin_timecode(TIME, false),
            TweeqAction::CommitText => state.commit_timecode(TIME, event.text.as_str()),
            TweeqAction::BeginNumber => state.begin_timecode(TIME, true),
            TweeqAction::Move | TweeqAction::Modifiers => {
                state.scrub_timecode(TIME, event.dx, unit(scale), event.snap)
            }
            TweeqAction::Finish => state.commit_scrub(TIME),
            TweeqAction::Cancel => {
                state.cancel_from(TIME);
                true
            }
            TweeqAction::Select => {
                state.select(TIME, event.shift, event.control);
                true
            }
            _ => false,
        };
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
        ok
    });
    let weak = window.as_weak();
    let state = editor.clone();
    bridge.on_preview_timecode(move |_, text| {
        let mut state = state.borrow_mut();
        let ok = state.preview_timecode(TIME, text.as_str());
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
        ok
    });
    let weak = window.as_weak();
    let state = editor.clone();
    bridge.on_step_timecode(move |_, direction, scale| {
        let mut state = state.borrow_mut();
        let ok = state.step_timecode(TIME, direction, unit(scale));
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
        ok
    });
    let weak = window.as_weak();
    let state = editor.clone();
    bridge.on_bezier_input(move |event, point| {
        let mut state = state.borrow_mut();
        let ok = match event.action {
            TweeqAction::BeginNumber => {
                usize::try_from(point).is_ok_and(|point| state.begin_bezier(BEZIER, point))
            }
            TweeqAction::Move => state.preview_bezier(BEZIER, [event.x, event.y]),
            TweeqAction::Finish => state.commit_scrub(BEZIER),
            TweeqAction::Cancel => {
                state.cancel_from(BEZIER);
                true
            }
            TweeqAction::Select => {
                state.select(BEZIER, event.shift, event.control);
                true
            }
            _ => false,
        };
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
        ok
    });
}

fn channel(value: TweeqChannel) -> ColorChannel {
    match value {
        TweeqChannel::Red => ColorChannel::Red,
        TweeqChannel::Green => ColorChannel::Green,
        TweeqChannel::Blue => ColorChannel::Blue,
        TweeqChannel::Alpha => ColorChannel::Alpha,
        TweeqChannel::Hue => ColorChannel::Hue,
        TweeqChannel::Saturation => ColorChannel::Saturation,
        TweeqChannel::Value => ColorChannel::Value,
    }
}

fn color_mode(value: TweeqColorMode) -> ColorMode {
    let channel = match value {
        TweeqColorMode::SaturationValue => return ColorMode::SaturationValue,
        TweeqColorMode::Red => ColorChannel::Red,
        TweeqColorMode::Green => ColorChannel::Green,
        TweeqColorMode::Blue => ColorChannel::Blue,
        TweeqColorMode::Alpha => ColorChannel::Alpha,
        TweeqColorMode::Hue => ColorChannel::Hue,
        TweeqColorMode::Saturation => ColorChannel::Saturation,
        TweeqColorMode::Value => ColorChannel::Value,
    };
    ColorMode::Channel(channel)
}

fn main() -> Result<(), slint::PlatformError> {
    let window = Consumer::new()?;
    let editor = Rc::new(RefCell::new(Editor::default()));
    {
        let mut state = editor.borrow_mut();
        state.insert_number(SHUFFLE, 1.0, NumberOptions::default());
        let opacity = ComplexField {
            id: OPACITY,
            input: ComplexInput::Number(NumberOptions {
                constraints: NumberConstraints {
                    min: Some(0.0),
                    max: Some(1.0),
                    step: Some(0.05),
                    ..Default::default()
                },
                ..Default::default()
            }),
        };
        opacity
            .register(&mut state, Some(&ParamValue::Number(0.75)))
            .expect("valid opacity");
        ComplexField {
            id: NOTES,
            input: ComplexInput::Code,
        }
        .register(
            &mut state,
            Some(&ParamValue::String("Line one\nLine two".into())),
        )
        .expect("valid notes");
    }
    window.set_complex_fields(ModelRc::new(VecModel::from(vec![
        TweeqComplexField::default(
        );
        2
    ])));
    let weak = window.as_weak();
    let state = editor.clone();
    window.on_shuffle(move || {
        let mut state = state.borrow_mut();
        let previous = state.number(SHUFFLE).unwrap_or(1.0);
        state.replace_value(
            SHUFFLE,
            ParamValue::Number(if previous == 1.0 { 2.0 } else { 1.0 }),
        );
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
    });
    let weak = window.as_weak();
    let state = editor.clone();
    window.on_commit_code(move |language, draft| {
        if language != "text" {
            return false;
        }
        let mut state = state.borrow_mut();
        let accepted = state.string(NOTES) == Some(draft.as_str())
            || state.replace_value(NOTES, ParamValue::String(draft.to_string()));
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
        accepted
    });
    editor
        .borrow_mut()
        .insert_number(ID, 16_777_217.0, NumberOptions::default());
    editor
        .borrow_mut()
        .insert_number(ANGLE, 0.0, NumberOptions::default());
    editor
        .borrow_mut()
        .insert_color(COLOR, [1.0, 0.0, 0.0, 1.0]);
    editor.borrow_mut().insert_number(
        BAR,
        25.0,
        NumberOptions {
            constraints: NumberConstraints {
                min: Some(0.0),
                max: Some(100.0),
                step: Some(1.0),
                ..NumberConstraints::default()
            },
            default_value: Some(25.0),
            ..NumberOptions::default()
        },
    );
    editor.borrow_mut().insert_boolean(BOOLEAN, false);
    editor.borrow_mut().insert_string(STRING, "Baby salmon");
    editor.borrow_mut().insert_choice(RADIO, 0);
    editor.borrow_mut().insert_choice(DRUM, 1);
    editor.borrow_mut().insert_choice(DROPDOWN, 1);
    editor.borrow_mut().insert_timecode(TIME, 1476, 24);
    editor
        .borrow_mut()
        .insert_bezier(BEZIER, [0.25, 0.1, 0.25, 1.0]);
    connect_timeline(&window, &editor);
    {
        let mut state = editor.borrow_mut();
        register_geometry(&mut state);
        window.set_vec_axes(geometry_model(&state, &VEC_FIELDS));
        window.set_position_axes(geometry_model(&state, &POSITION_FIELDS));
        window.set_size_axes(geometry_model(&state, &SIZE_FIELDS));
    }
    let size = editor.clone();
    window.on_size_link_changed(move |linked| {
        size.borrow_mut().set_size_linked(SIZE, linked);
    });
    let weak = window.as_weak();
    let state = editor.clone();
    window
        .global::<TweeqBridge>()
        .on_translate_input(move |input, x, y| {
            let Some(id) = id(input.key.as_str()) else {
                return false;
            };
            let mut state = state.borrow_mut();
            let accepted = match input.action {
                TweeqAction::BeginNumber => state.begin_translate(id),
                TweeqAction::Move => state.scrub_translate(
                    id,
                    [input.dx, input.dy],
                    GestureModifiers {
                        fast: input.shift,
                        fine: input.alt,
                        snap: false,
                    },
                    [x, y],
                ),
                TweeqAction::Finish => state.commit_scrub(id),
                TweeqAction::Cancel => {
                    state.cancel_from(id);
                    true
                }
                TweeqAction::Select => {
                    state.select(id, input.shift, input.control);
                    true
                }
                _ => false,
            };
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
            accepted
        });
    window
        .global::<TweeqBridge>()
        .on_filter_options(|options, query| {
            ModelRc::new(VecModel::from(
                fuzzy_option_indices(query.as_str(), options.iter().map(|option| option.label))
                    .into_iter()
                    .filter_map(|index| i32::try_from(index).ok())
                    .collect::<Vec<_>>(),
            ))
        });
    refresh(&window, &editor.borrow());
    let weak = window.as_weak();
    let state = editor.clone();
    window.global::<TweeqBridge>().on_input(move |input| {
        let Some(id) = id(input.key.as_str()) else {
            return false;
        };
        let mut state = state.borrow_mut();
        let modifiers = GestureModifiers {
            fine: input.alt,
            fast: input.shift,
            snap: input.snap,
        };
        let ok = match input.action {
            TweeqAction::BeginText => state.begin_text(id),
            TweeqAction::CommitText => state.commit_text(id, input.text.as_str()),
            TweeqAction::BeginNumber => state.begin_number_drag(
                id,
                ScrubStart {
                    x: input.x,
                    width: input.width,
                    modifiers,
                },
                input.control,
                input.text != "no-bar",
            ),
            TweeqAction::BeginRotary => state.begin_rotary_drag(
                id,
                [input.x, input.y],
                [input.width, input.height],
                input.control,
                f64::from(input.dx),
            ),
            TweeqAction::Move | TweeqAction::Modifiers => {
                let delta = [input.dx, input.dy];
                state.scrub(id, delta, modifiers)
                    || state.scrub_color(id, delta, color_mode(input.color_mode))
            }
            TweeqAction::Finish => state.commit_scrub(id) || state.commit_color(id),
            TweeqAction::BeginColor => state.begin_color(id),
            TweeqAction::BeginRelativeColor => state.begin_relative_color(id),
            TweeqAction::PreviewChannel => {
                state.preview_channel(id, channel(input.channel), input.x)
            }
            TweeqAction::PreviewSv => state.preview_sv(id, input.x, input.y),
            TweeqAction::FinishColor => state.commit_color(id),
            TweeqAction::SetChannel => {
                state.set_color_channel(id, channel(input.channel), input.text.as_str())
            }
            TweeqAction::SetHex => {
                state.set_color_hex_with_alpha(id, input.text.as_str(), input.control)
            }
            TweeqAction::Cancel => {
                state.cancel_from(id);
                true
            }
            TweeqAction::Select => {
                state.select(id, input.shift, input.control);
                true
            }
            TweeqAction::Reset => state.reset_number(id),
        };
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
        ok
    });

    let weak = window.as_weak();
    let state = editor.clone();
    window.global::<TweeqBridge>().on_value_input(move |input| {
        let Some(id) = id(input.key.as_str()) else {
            return false;
        };
        let mut state = state.borrow_mut();
        let accepted = match input.action {
            TweeqValueAction::Begin => state.begin_value(id),
            TweeqValueAction::Toggle => state.toggle_booleans(id),
            TweeqValueAction::Boolean => {
                state.preview_value(id, EditOperation::SetBoolean(input.checked))
            }
            TweeqValueAction::Text => {
                state.preview_value(id, EditOperation::SetString(input.text.to_string()))
            }
            TweeqValueAction::Choice => {
                state.preview_value(id, EditOperation::SetNumber(f64::from(input.index)))
            }
            TweeqValueAction::BeginDrum => state.begin_drum(id, input.index),
            TweeqValueAction::MoveDrum => state.scrub_drum(id, input.dx),
            TweeqValueAction::TypeAhead => state.choose_prefix(
                id,
                input.text.as_str(),
                input.options.iter().map(|option| option.label),
            ),
            TweeqValueAction::Finish => state.commit_value(id),
            TweeqValueAction::Cancel => {
                state.cancel_from(id);
                true
            }
        };
        if let Some(window) = weak.upgrade() {
            refresh(&window, &state);
        }
        accepted
    });
    let weak = window.as_weak();
    let state = editor.clone();
    window
        .global::<TweeqBridge>()
        .on_step_number(move |key, direction, fine, fast| {
            let Some(id) = id(key.as_str()) else {
                return false;
            };
            let mut state = state.borrow_mut();
            let accepted = state.increment_number(
                id,
                direction,
                GestureModifiers {
                    fine,
                    fast,
                    snap: false,
                },
            );
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
            accepted
        });
    let weak = window.as_weak();
    let state = editor.clone();
    window
        .global::<TweeqBridge>()
        .on_preview_number(move |key, text| {
            let Some(id) = id(key.as_str()) else {
                return false;
            };
            let mut state = state.borrow_mut();
            let accepted = state.preview_text(id, text.as_str());
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
            accepted
        });
    let weak = window.as_weak();
    let state = editor.clone();
    window
        .global::<TweeqBridge>()
        .on_preview_hex(move |key, text, keep_alpha| {
            let Some(id) = id(key.as_str()) else {
                return false;
            };
            let mut state = state.borrow_mut();
            let accepted = state.preview_color_hex(id, text.as_str(), keep_alpha);
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
            accepted
        });

    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args().any(|arg| arg == "--smoke") {
        return smoke(window, editor);
    }
    window.run()
}

#[cfg(not(target_arch = "wasm32"))]
fn smoke(window: Consumer, editor: Rc<RefCell<Editor>>) -> Result<(), slint::PlatformError> {
    use slint::{
        LogicalPosition,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    use tweeq_slint_editor::EditEvent;

    window.show()?;
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(100), move || {
        let window = weak.upgrade().expect("visible consumer");
        let target = window.window();
        let start = LogicalPosition::new(100.0, 34.0);
        let end = LogicalPosition::new(115.0, 34.0);
        let press = |position| {
            target.dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            })
        };
        let release = |position| {
            target.dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            })
        };
        target.dispatch_event(WindowEvent::PointerMoved { position: start });
        press(start);
        release(start);
        target.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Return.into(),
        });
        assert_eq!(editor.borrow().number(ID), Some(16_777_217.0));
        let events: Vec<_> = editor.borrow_mut().drain_events().collect();
        assert!(matches!(
            events.as_slice(),
            [EditEvent::Begin { .. }, EditEvent::Commit { .. }]
        ));
        press(start);
        release(start);
        target.dispatch_event(WindowEvent::KeyPressed { text: "4".into() });
        assert_eq!(editor.borrow().number(ID), Some(4.0), "before Enter");
        target.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Return.into(),
        });
        assert_eq!(editor.borrow().number(ID), Some(4.0));
        editor.borrow_mut().set_number(ID, 16_777_217.0);
        refresh(&window, &editor.borrow());
        press(start);
        target.dispatch_event(WindowEvent::PointerMoved { position: end });
        release(end);
        assert_eq!(editor.borrow().number(ID), Some(16_777_232.0));
        press(end);
        target.dispatch_event(WindowEvent::PointerMoved { position: start });
        target.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        });
        release(start);
        assert_eq!(editor.borrow().number(ID), Some(16_777_232.0));
        let grip = LogicalPosition::new(80.0, 144.0);
        let grip_end = LogicalPosition::new(104.0, 144.0);
        let bar_text = LogicalPosition::new(133.0, 153.0);
        target.dispatch_event(WindowEvent::PointerMoved { position: bar_text });
        press(bar_text);
        release(bar_text);
        target.dispatch_event(WindowEvent::PointerMoved { position: grip });
        press(grip);
        target.dispatch_event(WindowEvent::PointerMoved { position: grip_end });
        release(grip_end);
        assert_eq!(editor.borrow().number(BAR), Some(35.0));
        target.dispatch_event(WindowEvent::KeyPressed {
            text: Key::UpArrow.into(),
        });
        assert_eq!(editor.borrow().number(BAR), Some(36.0));
        target.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        });
        let dial = LogicalPosition::new(42.0, 76.0);
        target.dispatch_event(WindowEvent::PointerMoved { position: dial });
        press(dial);
        release(dial);
        target.dispatch_event(WindowEvent::KeyPressed { text: "r".into() });
        press(dial);
        for (x, y) in [(32.0, 86.0), (22.0, 76.0), (32.0, 66.0), (42.0, 76.0)] {
            target.dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(x, y),
            });
        }
        release(dial);
        target.dispatch_event(WindowEvent::KeyReleased { text: "r".into() });
        assert_eq!(editor.borrow().number(ANGLE), Some(360.0));
        let color_start = editor.borrow().value(COLOR);
        let swatch = LogicalPosition::new(32.0, 115.0);
        target.dispatch_event(WindowEvent::PointerMoved { position: swatch });
        press(swatch);
        release(swatch);
        let pad = LogicalPosition::new(120.0, 190.0);
        target.dispatch_event(WindowEvent::PointerMoved { position: pad });
        press(pad);
        release(pad);
        assert_ne!(editor.borrow().value(COLOR), color_start);
        println!(
            "External Slint consumer: text, scrub/abort, focused handle, arrows, rotary and picker passed"
        );
        slint::quit_event_loop().expect("running event loop");
    });
    slint::run_event_loop()
}

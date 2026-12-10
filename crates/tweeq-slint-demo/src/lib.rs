//! Tweeq Slint gallery.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use slint::{Color, ComponentHandle, Model, ModelRc, VecModel};
use tweeq_slint_editor::{
    ColorChannel, ColorMode, EditEvent, EditOperation, Editor, GestureModifiers, NumberConstraints,
    NumberOptions, ParamId, ParamSnapshot, ParamValue, ScrubStart, SelectionRect, SlintEditEvent,
    TimecodeFormat, TimecodeUnit, fuzzy_option_indices, hsva_to_rgba,
};

slint::include_modules!();
mod extra_inputs;
use extra_inputs::{Inspector, NUMERIC_SHUFFLE, SHUFFLE};

mod app_tools;
mod modal_examples;
use modal_examples::ModalDemo;
mod pointer;
mod shell_camera;
mod workspace;

const ANGLE: u64 = 4;
const COLOR_A: u64 = 5;
const COLOR_B: u64 = 6;
const TOGGLE: ParamId = ParamId::from_u64(7);
const CHECKBOX: ParamId = ParamId::from_u64(8);
const SWITCH: ParamId = ParamId::from_u64(9);
const STRING: ParamId = ParamId::from_u64(10);
const RADIO: ParamId = ParamId::from_u64(11);
const DRUM: ParamId = ParamId::from_u64(12);
const COLOR_COMPACT: u64 = 13;
const ANGLE_COMPACT: u64 = 14;
const DROPDOWN: ParamId = ParamId::from_u64(15);
const VECTOR: ParamId = ParamId::from_u64(16);
const TRANSLATE: ParamId = ParamId::from_u64(17);
const POSITION: ParamId = ParamId::from_u64(18);
const SIZE: ParamId = ParamId::from_u64(19);
const TIMECODE: ParamId = ParamId::from_u64(29);
const TIMECODE_30: ParamId = ParamId::from_u64(30);
const BEZIER: ParamId = ParamId::from_u64(31);
const AXES: [&[(u64, &str)]; 3] = [
    &[(20, "X"), (21, "Y"), (22, "Z")],
    &[(25, "X"), (26, "Y")],
    &[(27, "↔"), (28, "↕")],
];
const ROWS: [(u64, &str, &str); 5] = [
    (1, "Number", " px"),
    (2, "Unbounded", ""),
    (3, "Precise number", ""),
    (ANGLE, "Angle", ""),
    (ANGLE_COMPACT, "Angle · compact", ""),
];

#[derive(Default)]
struct History {
    capture: Option<Vec<ParamSnapshot>>,
    preview: Option<Vec<ParamSnapshot>>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

struct Change {
    before: Vec<ParamSnapshot>,
    after: Vec<ParamSnapshot>,
}

impl History {
    fn record(&mut self, event: SlintEditEvent, editor: &Editor) {
        match event {
            SlintEditEvent::Core(EditEvent::Begin { targets, .. }) => {
                self.capture = Some(targets);
                self.preview = None;
            }
            SlintEditEvent::SetTargets { values, .. } => self.preview = Some(values),
            SlintEditEvent::Core(EditEvent::Commit { .. }) => {
                if let Some(before) = self.capture.take() {
                    let after = self.preview.take().unwrap_or_else(|| {
                        before
                            .iter()
                            .filter_map(|entry| {
                                editor.value(entry.id).map(|value| ParamSnapshot {
                                    id: entry.id,
                                    value,
                                })
                            })
                            .collect()
                    });
                    if before.len() != after.len()
                        || before.iter().zip(&after).any(|(a, b)| !same_value(a, b))
                    {
                        self.undo.push(Change { before, after });
                        self.redo.clear();
                    }
                }
            }
            SlintEditEvent::Core(EditEvent::Cancel { .. }) => {
                self.capture = None;
                self.preview = None;
            }
            _ => {}
        }
    }

    fn apply(&mut self, editor: &mut Editor, redo: bool) {
        let (source, destination) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(change) = source.pop() {
            let values = if redo { &change.after } else { &change.before };
            for snapshot in values {
                editor.set_snapshot(snapshot);
            }
            destination.push(change);
        }
    }
}

fn same_value(a: &ParamSnapshot, b: &ParamSnapshot) -> bool {
    if a.id != b.id {
        return false;
    }
    match (&a.value, &b.value) {
        (
            ParamValue::Vector {
                value: a,
                dimensions: da,
            },
            ParamValue::Vector {
                value: b,
                dimensions: db,
            },
        ) => da == db && a.map(f64::to_bits) == b.map(f64::to_bits),
        (a, b) => a == b,
    }
}

fn register_geometry(editor: &mut Editor) {
    let stepped = |min, max, step| NumberOptions {
        constraints: NumberConstraints {
            min,
            max,
            step,
            ..Default::default()
        },
        ..Default::default()
    };
    for (parent, axes) in [
        (
            VECTOR,
            &[
                (20, 1.0, stepped(None, None, Some(0.1))),
                (21, 2.0, stepped(None, None, Some(0.5))),
                (22, 3.0, stepped(Some(0.0), Some(10.0), Some(0.1))),
            ][..],
        ),
        (
            TRANSLATE,
            &[
                (23, 10.0, stepped(Some(-100.0), Some(100.0), None)),
                (24, 20.0, stepped(Some(-75.0), Some(75.0), None)),
            ][..],
        ),
        (
            POSITION,
            &[
                (25, 24.0, stepped(Some(-100.0), Some(100.0), None)),
                (26, -12.0, stepped(Some(-100.0), Some(100.0), None)),
            ][..],
        ),
        (
            SIZE,
            &[
                (27, 100.0, stepped(Some(0.0), None, None)),
                (28, 250.0, stepped(Some(0.0), None, None)),
            ][..],
        ),
    ] {
        let fields: Vec<_> = axes
            .iter()
            .map(|&(key, value, options)| (ParamId::from_u64(key), value, options))
            .collect();
        editor
            .insert_vector(parent, &fields)
            .expect("disjoint gallery geometry IDs");
    }
    editor.set_size_linked(SIZE, true);
}

struct State {
    editor: Editor,
    history: History,
    form: Inspector,
    modal: ModalDemo,
    translate_axes: [bool; 2],
    timecode_unit: TimecodeUnit,
}

impl State {
    fn new() -> Self {
        let mut editor = Editor::default();
        editor.insert_number(
            ParamId::from_u64(1),
            0.625,
            NumberOptions {
                constraints: NumberConstraints {
                    min: Some(0.0),
                    max: Some(2.0),
                    step: Some(0.125),
                    precision: 3,
                    clamp_min: false,
                    clamp_max: false,
                },
                snap: Some(10.0),
                default_value: Some(0.5),
            },
        );
        editor.insert_number(
            ParamId::from_u64(2),
            10.0,
            NumberOptions {
                constraints: NumberConstraints {
                    step: Some(0.1),
                    ..NumberConstraints::default()
                },
                snap: Some(10.0),
                default_value: Some(10.0),
            },
        );
        editor.insert_number(ParamId::from_u64(3), 16_777_217.0, NumberOptions::default());
        editor.insert_number(
            ParamId::from_u64(ANGLE),
            35.0,
            NumberOptions {
                snap: Some(45.0),
                default_value: Some(35.0),
                ..NumberOptions::default()
            },
        );
        editor.insert_color(
            ParamId::from_u64(COLOR_A),
            hsva_to_rgba([0.62, 0.25, 0.8, 1.0]),
        );
        editor.insert_color(
            ParamId::from_u64(COLOR_B),
            hsva_to_rgba([0.04, 0.5, 0.6, 0.8]),
        );
        editor.insert_boolean(TOGGLE, false);
        editor.insert_boolean(CHECKBOX, true);
        editor.insert_boolean(SWITCH, true);
        editor.insert_string(STRING, "Baby salmon");
        editor.insert_choice(RADIO, 0);
        editor.insert_choice(DRUM, 1);
        editor.insert_choice(DROPDOWN, 17);
        editor.insert_color(
            ParamId::from_u64(COLOR_COMPACT),
            [41.0 / 255.0, 107.0 / 255.0, 1.0, 1.0],
        );
        editor.insert_number(
            ParamId::from_u64(ANGLE_COMPACT),
            35.0,
            NumberOptions {
                snap: Some(45.0),
                default_value: Some(35.0),
                ..NumberOptions::default()
            },
        );
        register_geometry(&mut editor);
        editor.insert_timecode(TIMECODE, 1476, 24);
        editor.insert_timecode(TIMECODE_30, 0, 30);
        editor.insert_bezier(BEZIER, [0.25, 0.1, 0.25, 1.0]);
        editor.insert_string(SHUFFLE, "blue");
        editor.insert_number(NUMERIC_SHUFFLE, 10.0, NumberOptions::default());
        let form = Inspector::new(&mut editor);
        let modal = ModalDemo::new(&mut editor);
        Self {
            editor,
            history: History::default(),
            form,
            modal,
            translate_axes: [false; 2],
            timecode_unit: TimecodeUnit::Frame,
        }
    }

    fn input(&mut self, input: &TweeqInput, bounds: &[(ParamId, SelectionRect)]) -> bool {
        let Ok(key) = input.key.parse::<u64>() else {
            return false;
        };
        let id = ParamId::from_u64(key);
        let modifiers = GestureModifiers {
            fine: input.alt,
            fast: input.shift,
            snap: input.snap,
        };
        match input.action {
            TweeqAction::Select => {
                self.editor
                    .select_with_bounds(id, input.shift, input.control, bounds);
                true
            }
            TweeqAction::BeginText => self.editor.begin_text(id),
            TweeqAction::CommitText => self.editor.commit_text(id, input.text.as_str()),
            TweeqAction::BeginNumber => self.editor.begin_number_drag(
                id,
                ScrubStart {
                    x: input.x,
                    width: input.width,
                    modifiers,
                },
                input.control,
                input.text != "no-bar",
            ),
            TweeqAction::BeginRotary => self.editor.begin_rotary_drag(
                id,
                [input.x, input.y],
                [input.width, input.height],
                input.control,
                f64::from(input.dx),
            ),
            TweeqAction::BeginRelativeColor => self.editor.begin_relative_color(id),
            TweeqAction::Move => {
                self.drag_motion(id, [input.dx, input.dy], modifiers, input.color_mode)
            }
            TweeqAction::Modifiers => {
                self.editor.set_rotary_absolute(id, input.control);
                self.drag_motion(id, [0.0; 2], modifiers, input.color_mode)
            }
            TweeqAction::Finish => self.editor.commit_scrub(id) || self.editor.commit_color(id),
            TweeqAction::Cancel => {
                self.editor.cancel_from(id);
                true
            }
            TweeqAction::Reset => self.editor.reset_number(id),
            TweeqAction::BeginColor => self.editor.begin_color(id),
            TweeqAction::PreviewChannel => {
                self.editor
                    .preview_channel(id, channel(input.channel), input.x)
            }
            TweeqAction::PreviewSv => self.editor.preview_sv(id, input.x, input.y),
            TweeqAction::FinishColor => self.editor.commit_color(id),
            TweeqAction::SetChannel => {
                self.editor
                    .set_color_channel(id, channel(input.channel), input.text.as_str())
            }
            TweeqAction::SetHex => {
                self.editor
                    .set_color_hex_with_alpha(id, input.text.as_str(), input.control)
            }
        }
    }

    fn drag_motion(
        &mut self,
        id: ParamId,
        motion: [f32; 2],
        modifiers: GestureModifiers,
        mode: TweeqColorMode,
    ) -> bool {
        self.editor.scrub(id, motion, modifiers)
            || self
                .editor
                .scrub_translate(id, motion, modifiers, self.translate_axes)
            || self.editor.scrub_color(id, motion, color_mode(mode))
            || self.editor.scrub_drum(id, motion[0])
            || self
                .editor
                .scrub_timecode(id, motion[0], self.timecode_unit, modifiers.snap)
    }

    fn special_input(
        &mut self,
        id: ParamId,
        input: &TweeqInput,
        bounds: &[(ParamId, SelectionRect)],
        special: Option<SpecialInput>,
    ) -> bool {
        match special {
            Some(SpecialInput::Translate(axes)) => {
                self.translate_axes = axes;
                if input.action == TweeqAction::BeginNumber {
                    return self.editor.begin_translate(id);
                }
            }
            Some(SpecialInput::Timecode(unit)) => {
                self.timecode_unit = unit;
                match input.action {
                    TweeqAction::BeginText => return self.editor.begin_timecode(id, false),
                    TweeqAction::BeginNumber => return self.editor.begin_timecode(id, true),
                    TweeqAction::CommitText => {
                        return self.editor.commit_timecode(id, input.text.as_str());
                    }
                    _ => {}
                }
            }
            Some(SpecialInput::Bezier(index)) => match input.action {
                TweeqAction::BeginNumber => {
                    return usize::try_from(index)
                        .is_ok_and(|index| self.editor.begin_bezier(id, index));
                }
                TweeqAction::Move => return self.editor.preview_bezier(id, [input.x, input.y]),
                _ => {}
            },
            None => {}
        }
        self.input(input, bounds)
    }

    fn value_input(&mut self, id: ParamId, input: &TweeqValueInput) -> bool {
        let editor = &mut self.editor;
        match input.action {
            TweeqValueAction::Begin => editor.begin_value(id),
            TweeqValueAction::Toggle => editor.toggle_booleans(id),
            TweeqValueAction::Boolean => {
                editor.preview_value(id, EditOperation::SetBoolean(input.checked))
            }
            TweeqValueAction::Text => {
                editor.preview_value(id, EditOperation::SetString(input.text.to_string()))
            }
            TweeqValueAction::Choice => {
                editor.preview_value(id, EditOperation::SetNumber(f64::from(input.index)))
            }
            TweeqValueAction::BeginDrum => editor.begin_drum(id, input.index),
            TweeqValueAction::MoveDrum => editor.scrub_drum(id, input.dx),
            TweeqValueAction::TypeAhead => editor.choose_prefix(
                id,
                input.text.as_str(),
                input.options.iter().map(|option| option.label),
            ),
            TweeqValueAction::Finish => editor.commit_value(id),
            TweeqValueAction::Cancel => {
                editor.cancel_from(id);
                true
            }
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn parameters(&self) -> GalleryInputs {
        let editor = &self.editor;
        GalleryInputs {
            toggle: editor.boolean(TOGGLE).unwrap_or_default(),
            checkbox: editor.boolean(CHECKBOX).unwrap_or_default(),
            switch_value: editor.boolean(SWITCH).unwrap_or_default(),
            string_value: editor.string(STRING).unwrap_or_default().into(),
            radio: editor.choice(RADIO).unwrap_or(-1),
            drum: editor.choice(DRUM).unwrap_or(-1),
            dropdown: editor.choice(DROPDOWN).unwrap_or(-1),
            dropdown_selected: editor.is_selected(DROPDOWN),
            drum_position: editor.drum_position(DRUM).unwrap_or_default() as f32,
            toggle_selected: editor.is_selected(TOGGLE),
            checkbox_selected: editor.is_selected(CHECKBOX),
            switch_selected: editor.is_selected(SWITCH),
            string_selected: editor.is_selected(STRING),
            radio_selected: editor.is_selected(RADIO),
            drum_selected: editor.is_selected(DRUM),
        }
    }

    fn record_events(&mut self) {
        let events: Vec<_> = self.editor.drain_slint_events().collect();
        for event in events {
            if self.modal.active() {
                self.modal.record(event, &self.editor);
                continue;
            }
            let before = self.history.undo.len();
            self.history.record(event, &self.editor);
            if self.history.undo.len() > before
                && let Some(edit) = self.history.undo.last()
            {
                self.form.patch(&edit.after);
            }
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn axis_views(&self, axes: &[(u64, &str)]) -> Vec<TweeqVecAxis> {
        axes.iter()
            .map(|&(key, mark)| {
                let id = ParamId::from_u64(key);
                let view = self.editor.number_view(id).expect("registered axis");
                let value = self.editor.number(id).expect("numeric axis");
                let options = self.editor.number_options(id).expect("axis constraints");
                let constraints = options.constraints;
                let side = i32::from(constraints.max.is_some_and(|max| value > max))
                    - i32::from(constraints.min.is_some_and(|min| value < min));
                let fraction = constraints
                    .min
                    .zip(constraints.max)
                    .zip(constraints.step)
                    .filter(|((min, max), _)| max > min)
                    .map_or(0.0, |((min, max), step)| step / (max - min))
                    as f32;
                let (scale, horizontal) = self.editor.number_drag_scale(id).unwrap_or((1.0, 1.0));
                TweeqVecAxis {
                    view: TweeqNumberView {
                        key: key.to_string().into(),
                        display: view.display.into(),
                        edit_text: view.edit_text.into(),
                        fraction: view.fraction,
                        bounded: view.bounded,
                        selected: view.selected,
                    },
                    mark: (*mark).into(),
                    step_fraction: fraction,
                    fully_clamped: constraints.clamp_min && constraints.clamp_max,
                    range_side: side,
                    sensitivity: scale as f32,
                    horizontal: horizontal as f32,
                    has_default: options.default_value.is_some(),
                    ..Default::default()
                }
            })
            .collect()
    }

    #[allow(clippy::cast_possible_truncation)]
    fn translate_view(&self, id: ParamId) -> TweeqTranslateView {
        let Some(ParamValue::Vector {
            value: [x, y, ..], ..
        }) = self.editor.value(id)
        else {
            return TweeqTranslateView::default();
        };
        let finite = |coordinate: f64| {
            if coordinate.is_finite() {
                coordinate.clamp(-1e30, 1e30) as f32
            } else {
                0.0
            }
        };
        TweeqTranslateView {
            key: id.as_u64().to_string().into(),
            x: finite(x),
            y: finite(y),
            selected: self.editor.is_selected(id),
            active: self.editor.is_translating(id),
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn rows(&self) -> impl Iterator<Item = GalleryRow> + '_ {
        ROWS.into_iter().map(|(id, label, suffix)| {
            let view = self
                .editor
                .number_view(ParamId::from_u64(id))
                .expect("registered row");
            let rotary_pointer = self.editor.rotary_pointer_offset(ParamId::from_u64(id));
            let [pointer_x, pointer_y] = rotary_pointer.unwrap_or_default();
            GalleryRow {
                label: label.into(),
                suffix: suffix.into(),
                drag_sensitivity: self
                    .editor
                    .number_drag_scale(ParamId::from_u64(id))
                    .map_or(1.0, |(sensitivity, _)| sensitivity)
                    as f32,
                drag_horizontal: self
                    .editor
                    .number_drag_scale(ParamId::from_u64(id))
                    .map_or(1.0, |(_, horizontal)| horizontal)
                    as f32,
                step_fraction: if id == 1 { 0.125 / 2.0 } else { 0.0 },
                range_side: if id == 1 {
                    let value = self
                        .editor
                        .number(ParamId::from_u64(id))
                        .unwrap_or_default();
                    i32::from(value > 2.0) - i32::from(value < 0.0)
                } else {
                    0
                },
                has_default: id != 3,
                rotation: if matches!(id, ANGLE | ANGLE_COMPACT) {
                    self.editor
                        .number(ParamId::from_u64(id))
                        .unwrap_or_default() as f32
                } else {
                    0.0
                },
                rotary_x: pointer_x as f32,
                rotary_y: pointer_y as f32,
                rotary_active: rotary_pointer.is_some(),
                number: TweeqNumberView {
                    key: id.to_string().into(),
                    display: view.display.into(),
                    edit_text: view.edit_text.into(),
                    fraction: view.fraction,
                    bounded: view.bounded,
                    selected: view.selected,
                },
            }
        })
    }

    fn color(&self, id: u64) -> TweeqColorView {
        let view = self
            .editor
            .color_view(ParamId::from_u64(id))
            .expect("registered color");
        let [red, green, blue, alpha] = view.rgba;
        let [hue, saturation, value, _] = view.hsva;
        let [hue_r, hue_g, hue_b, _] = tweeq_slint_editor::hsva_to_rgba([hue, 1.0, 1.0, 1.0]);
        TweeqColorView {
            key: id.to_string().into(),
            rgba: Color::from_argb_f32(alpha, red, green, blue),
            pure_hue: Color::from_argb_f32(1.0, hue_r, hue_g, hue_b),
            hex: view.hex.into(),
            red,
            green,
            blue,
            alpha,
            hue,
            saturation,
            value,
            selected: view.selected,
        }
    }
}

fn timecode_unit(index: i32) -> TimecodeUnit {
    match index {
        1 => TimecodeUnit::Second,
        2 => TimecodeUnit::Minute,
        3 => TimecodeUnit::Hour,
        _ => TimecodeUnit::Frame,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn translate_bounds(editor: &Editor, axes: [u64; 2]) -> TweeqTranslateBounds {
    let [x, y] = axes.map(|id| {
        editor
            .number_options(ParamId::from_u64(id))
            .expect("registered translation axis")
            .constraints
    });
    TweeqTranslateBounds {
        min_x: x.min.unwrap_or_default() as f32,
        max_x: x.max.unwrap_or_default() as f32,
        min_y: y.min.unwrap_or_default() as f32,
        max_y: y.max.unwrap_or_default() as f32,
        has_min_x: x.clamp_min && x.min.is_some(),
        has_max_x: x.clamp_max && x.max.is_some(),
        has_min_y: y.clamp_min && y.min.is_some(),
        has_max_y: y.clamp_max && y.max.is_some(),
    }
}

fn timecode_view(editor: &Editor, id: ParamId) -> TweeqTimecodeView {
    let view = editor
        .timecode_view(id, TimecodeFormat::Smpte)
        .expect("registered Timecode");
    let length = i32::try_from(view.text.len()).expect("short timecode display");
    let mut end = length;
    let digits = view
        .text
        .rsplit(':')
        .map(|field| {
            let start = end - i32::try_from(field.len()).expect("short digit group");
            let group = TweeqTimecodeDigit { start, end };
            end = start - 1;
            group
        })
        .collect::<Vec<_>>();
    TweeqTimecodeView {
        key: id.as_u64().to_string().into(),
        frames_text: format!("{}F", editor.frames(id).expect("registered Timecode")).into(),
        smpte_text: view.text.into(),
        smpte_length: length,
        digits: ModelRc::new(VecModel::from(digits)),
        turns: ModelRc::new(VecModel::from(view.turns.to_vec())),
        fps: i32::try_from(view.fps).unwrap_or(i32::MAX),
        selected: view.selected,
        active: view.active,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn bezier_view(editor: &Editor) -> TweeqBezierView {
    let [x1, y1, x2, y2] = editor
        .bezier(BEZIER)
        .expect("registered Bézier")
        .map(|v| v as f32);
    TweeqBezierView {
        key: BEZIER.as_u64().to_string().into(),
        x1,
        y1,
        x2,
        y2,
        selected: editor.is_selected(BEZIER),
    }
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
        TweeqColorMode::Hue => ColorChannel::Hue,
        TweeqColorMode::Saturation => ColorChannel::Saturation,
        TweeqColorMode::Value => ColorChannel::Value,
        TweeqColorMode::Red => ColorChannel::Red,
        TweeqColorMode::Green => ColorChannel::Green,
        TweeqColorMode::Blue => ColorChannel::Blue,
        TweeqColorMode::Alpha => ColorChannel::Alpha,
    };
    ColorMode::Channel(channel)
}

fn refresh(
    window: &Gallery,
    model: &VecModel<GalleryRow>,
    vector_models: &[Rc<VecModel<TweeqVecAxis>>; 3],
    state: &RefCell<State>,
) {
    let (rows, colors, parameters, can_undo, can_redo, axes, translations) = {
        let mut state = state.borrow_mut();
        state.record_events();
        (
            state.rows().collect::<Vec<_>>(),
            [
                state.color(COLOR_A),
                state.color(COLOR_B),
                state.color(COLOR_COMPACT),
            ],
            state.parameters(),
            !state.history.undo.is_empty(),
            !state.history.redo.is_empty(),
            AXES.map(|axes| state.axis_views(axes)),
            [
                state.translate_view(TRANSLATE),
                state.translate_view(POSITION),
            ],
        )
    };
    for (index, row) in rows.into_iter().enumerate() {
        if model.row_data(index).as_ref() != Some(&row) {
            model.set_row_data(index, row);
        }
    }
    for (model, fields) in vector_models.iter().zip(axes) {
        for (index, field) in fields.into_iter().enumerate() {
            if model.row_data(index).as_ref() != Some(&field) {
                model.set_row_data(index, field);
            }
        }
    }
    let [translate, position] = translations;
    window.set_translate_view(translate);
    window.set_position_view(position);
    let [first, second, compact] = colors;
    window.set_hex_a(first.hex.as_str()[..7].into());
    window.set_hex_b(second.hex.as_str()[..7].into());
    window.set_color_a(first);
    window.set_color_b(second);
    window.set_color_compact(compact);
    window.set_parameters(parameters);
    window.set_can_undo(can_undo);
    window.set_can_redo(can_redo);
    let (timecode, timecode_30, bezier) = {
        let state = state.borrow();
        (
            timecode_view(&state.editor, TIMECODE),
            timecode_view(&state.editor, TIMECODE_30),
            bezier_view(&state.editor),
        )
    };
    window.set_timecode_view(timecode);
    window.set_timecode_30_view(timecode_30);
    window.set_bezier_view(bezier);
}

#[derive(Clone, Copy)]
enum SpecialInput {
    Translate([bool; 2]),
    Timecode(TimecodeUnit),
    Bezier(i32),
}

struct Controller {
    window: slint::Weak<Gallery>,
    state: RefCell<State>,
    model: Rc<VecModel<GalleryRow>>,
    vector_models: [Rc<VecModel<TweeqVecAxis>>; 3],
    complex_model: Rc<VecModel<TweeqComplexField>>,
    modal_model: Rc<VecModel<TweeqComplexField>>,
    pointer: pointer::Capture,
    color_mode: Cell<TweeqColorMode>,
    initial_move: Cell<Option<ParamId>>,
}

impl Controller {
    fn input(&self, input: &TweeqInput) -> bool {
        self.dispatch_input(input, None)
    }

    fn dispatch_input(&self, input: &TweeqInput, special: Option<SpecialInput>) -> bool {
        let Ok(key) = input.key.parse::<u64>() else {
            return false;
        };
        let id = ParamId::from_u64(key);
        let Some(window) = self.window.upgrade() else {
            return false;
        };
        let action = input.action;
        if action == TweeqAction::Modifiers && self.pointer.targets(id) {
            self.pointer.set_modifiers(GestureModifiers {
                snap: input.snap,
                fine: input.alt,
                fast: input.shift,
            });
            self.color_mode.set(input.color_mode);
        }
        if action == TweeqAction::Move
            && self.pointer.active() == Some(id)
            && self.initial_move.replace(None) != Some(id)
        {
            return true;
        }
        let starts_edit = matches!(
            action,
            TweeqAction::BeginText
                | TweeqAction::BeginNumber
                | TweeqAction::BeginRotary
                | TweeqAction::BeginColor
                | TweeqAction::BeginRelativeColor
                | TweeqAction::SetChannel
                | TweeqAction::SetHex
                | TweeqAction::Reset
        );
        if starts_edit {
            self.initial_move.set(None);
            self.pointer.release(&window);
        }
        let bounds: Vec<_> = if action == TweeqAction::Select && (input.shift || input.control) {
            window
                .get_selection_bounds()
                .iter()
                .filter_map(|entry| {
                    let id = ParamId::from_u64(entry.key.parse().ok()?);
                    (entry.width > 0.0 && entry.height > 0.0).then_some((
                        id,
                        SelectionRect {
                            min: [entry.x, entry.y],
                            max: [entry.x + entry.width, entry.y + entry.height],
                        },
                    ))
                })
                .collect()
        } else {
            Vec::new()
        };
        let accepted = self
            .state
            .borrow_mut()
            .special_input(id, input, &bounds, special);
        if accepted
            && input.capture
            && window.get_unbounded()
            && matches!(
                action,
                TweeqAction::BeginNumber
                    | TweeqAction::BeginRotary
                    | TweeqAction::BeginRelativeColor
            )
        {
            self.color_mode.set(input.color_mode);
            self.pointer.request(
                &window,
                id,
                GestureModifiers {
                    fine: input.alt,
                    fast: input.shift,
                    snap: input.snap,
                },
            );
            self.initial_move.set(self.pointer.active());
        }
        if matches!(action, TweeqAction::Finish | TweeqAction::Cancel) && self.pointer.targets(id) {
            self.initial_move.set(None);
            self.pointer.release(&window);
        }
        self.refresh();
        accepted
    }

    fn value_input(&self, input: &TweeqValueInput) -> bool {
        let Ok(key) = input.key.parse::<u64>() else {
            return false;
        };
        let Some(window) = self.window.upgrade() else {
            return false;
        };
        let id = ParamId::from_u64(key);
        let action = input.action;
        if matches!(
            action,
            TweeqValueAction::Begin
                | TweeqValueAction::BeginDrum
                | TweeqValueAction::Toggle
                | TweeqValueAction::TypeAhead
        ) {
            self.initial_move.set(None);
            self.pointer.release(&window);
        }
        if action == TweeqValueAction::MoveDrum
            && self.pointer.active() == Some(id)
            && self.initial_move.replace(None) != Some(id)
        {
            return true;
        }
        let accepted = self.state.borrow_mut().value_input(id, input);
        if accepted
            && action == TweeqValueAction::BeginDrum
            && input.capture
            && window.get_unbounded()
        {
            self.pointer
                .request(&window, id, GestureModifiers::default());
            self.initial_move.set(self.pointer.active());
        }
        if matches!(action, TweeqValueAction::Finish | TweeqValueAction::Cancel)
            && self.pointer.targets(id)
        {
            self.initial_move.set(None);
            self.pointer.release(&window);
        }
        self.refresh();
        accepted
    }

    #[cfg(any(windows, target_arch = "wasm32"))]
    fn relative_motion(&self, motion: [f32; 2]) {
        if let Some(id) = self.pointer.active() {
            self.state.borrow_mut().drag_motion(
                id,
                motion,
                self.pointer.modifiers(),
                self.color_mode.get(),
            );
            self.refresh();
        }
    }

    fn cancel(&self) {
        self.initial_move.set(None);
        self.state.borrow_mut().editor.cancel();
        if let Some(window) = self.window.upgrade() {
            self.pointer.release(&window);
        }
        self.refresh();
    }

    fn close(&self) -> slint::CloseRequestResponse {
        if let Some(window) = self.window.upgrade() {
            window.invoke_cancel_dialogs();
            window.invoke_cancel_viewport_zoom();
        }
        self.cancel();
        slint::CloseRequestResponse::HideWindow
    }

    #[cfg(any(windows, target_arch = "wasm32"))]
    fn blur(&self) {
        self.state.borrow_mut().editor.blur_text();
        self.cancel();
        if let Some(window) = self.window.upgrade() {
            window.invoke_reset_held_keys();
        }
    }

    fn history(&self, redo: bool) {
        self.cancel();
        {
            let mut state = self.state.borrow_mut();
            state.record_events();
            let State {
                editor,
                history,
                form,
                ..
            } = &mut *state;
            if redo {
                if let Some(change) = history.redo.last() {
                    form.patch(&change.after);
                }
            } else if let Some(change) = history.undo.last() {
                form.patch(&change.before);
            }
            history.apply(editor, redo);
        }
        self.refresh();
    }

    fn refresh(&self) {
        if let Some(window) = self.window.upgrade() {
            refresh(&window, &self.model, &self.vector_models, &self.state);
            self.refresh_extra(&window);
            self.refresh_modal(&window);
            window.set_pointer_status(self.pointer.status().into());
        }
    }

    fn connect_timeline(self: &Rc<Self>, window: &Gallery) {
        let bridge = window.global::<TweeqBridge>();
        let controller = self.clone();
        bridge.on_timecode_input(move |event, unit| {
            controller.dispatch_input(&event, Some(SpecialInput::Timecode(timecode_unit(unit))))
        });
        let controller = self.clone();
        bridge.on_bezier_input(move |event, point| {
            controller.dispatch_input(&event, Some(SpecialInput::Bezier(point)))
        });
        let controller = self.clone();
        bridge.on_preview_timecode(move |key, text| {
            let Ok(key) = key.parse::<u64>() else {
                return false;
            };
            let accepted = controller
                .state
                .borrow_mut()
                .editor
                .preview_timecode(ParamId::from_u64(key), text.as_str());
            controller.refresh();
            accepted
        });
        let controller = self.clone();
        bridge.on_step_timecode(move |key, direction, unit| {
            let Ok(key) = key.parse::<u64>() else {
                return false;
            };
            let accepted = controller.state.borrow_mut().editor.step_timecode(
                ParamId::from_u64(key),
                direction,
                timecode_unit(unit),
            );
            controller.refresh();
            accepted
        });
    }
}

fn connect(window: &Gallery) -> Rc<Controller> {
    let state = State::new();
    window.set_translate_bounds(translate_bounds(&state.editor, [23, 24]));
    window.set_position_bounds(translate_bounds(&state.editor, [25, 26]));
    let model = Rc::new(VecModel::from(state.rows().collect::<Vec<_>>()));
    window.set_rows(ModelRc::from(model.clone()));
    let vector_models = AXES.map(|axes| Rc::new(VecModel::from(state.axis_views(axes))));
    let [vector, position, size] = vector_models.clone().map(ModelRc::from);
    window.set_vector_axes(vector);
    window.set_position_axes(position);
    window.set_size_axes(size);
    let complex_model = Rc::new(VecModel::from(state.extra_fields()));
    window.set_complex_fields(ModelRc::from(complex_model.clone()));
    let controller = Rc::new(Controller {
        window: window.as_weak(),
        modal_model: Rc::new(VecModel::from(state.modal_fields())),
        state: RefCell::new(state),
        model,
        vector_models,
        complex_model,
        pointer: pointer::Capture::default(),
        color_mode: Cell::default(),
        initial_move: Cell::default(),
    });
    controller.refresh();
    let bridge = window.global::<TweeqBridge>();
    bridge.on_filter_options(|options, query| {
        ModelRc::new(VecModel::from(
            fuzzy_option_indices(query.as_str(), options.iter().map(|option| option.label))
                .into_iter()
                .filter_map(|index| i32::try_from(index).ok())
                .collect::<Vec<_>>(),
        ))
    });

    let input = controller.clone();
    bridge.on_input(move |event| input.input(&event));
    let translate = controller.clone();
    bridge.on_translate_input(move |event, x, y| {
        translate.dispatch_input(&event, Some(SpecialInput::Translate([x, y])))
    });
    let size = controller.clone();
    window.on_size_link_changed(move |linked| {
        size.state.borrow_mut().editor.set_size_linked(SIZE, linked);
    });
    let input = controller.clone();
    bridge.on_value_input(move |event| input.value_input(&event));
    let step = controller.clone();
    bridge.on_step_number(move |key, direction, fine, fast| {
        let Ok(key) = key.parse::<u64>() else {
            return false;
        };
        let accepted = step.state.borrow_mut().editor.increment_number(
            ParamId::from_u64(key),
            direction,
            GestureModifiers {
                fine,
                fast,
                snap: false,
            },
        );
        step.refresh();
        accepted
    });
    let preview = controller.clone();
    bridge.on_preview_number(move |key, text| {
        let Ok(key) = key.parse::<u64>() else {
            return false;
        };
        let accepted = preview
            .state
            .borrow_mut()
            .editor
            .preview_text(ParamId::from_u64(key), text.as_str());
        preview.refresh();
        accepted
    });
    let preview = controller.clone();
    bridge.on_preview_hex(move |key, text, keep_alpha| {
        let Ok(key) = key.parse::<u64>() else {
            return false;
        };
        let accepted = preview.state.borrow_mut().editor.preview_color_hex(
            ParamId::from_u64(key),
            text.as_str(),
            keep_alpha,
        );
        preview.refresh();
        accepted
    });
    let undo = controller.clone();
    window.on_undo(move || undo.history(false));
    let redo = controller.clone();
    window.on_redo(move || redo.history(true));
    let close = controller.clone();
    window.window().on_close_requested(move || close.close());
    controller.connect_timeline(window);
    controller.connect_extra_inputs(window);
    controller.connect_modal(window);
    app_tools::connect(window);
    workspace::connect(window);
    controller
}

/// Launches the gallery on a native window.
///
/// # Errors
///
/// Returns a Slint error if the window or event loop cannot start.
pub fn run() -> Result<(), slint::PlatformError> {
    #[cfg(windows)]
    let handler = pointer::NativeHandler::default();
    #[cfg(windows)]
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_custom_application_handler(handler.clone())
        .select()?;
    let window = Gallery::new()?;
    let controller = connect(&window);
    #[cfg(windows)]
    handler.connect(&controller);
    let _ = controller;
    window.run()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
/// Starts the gallery on the page's canvas.
///
/// # Errors
///
/// Returns a JavaScript error if the Web window cannot be initialized.
pub fn start() -> Result<(), wasm_bindgen::JsValue> {
    start_web().map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))
}

#[cfg(target_arch = "wasm32")]
fn start_web() -> Result<(), slint::PlatformError> {
    // A spawned Winit loop returns normally to Trunk's WASM initializer.
    let touch = shell_camera::touch::ShellTouch::default();
    let backend = i_slint_backend_winit::Backend::builder()
        .with_renderer_name("femtovg")
        .with_spawn_event_loop(true)
        .with_custom_application_handler(Box::new(touch.clone()))
        .build()?;
    slint::platform::set_platform(Box::new(backend)).map_err(|error| error.to_string())?;
    let window = Gallery::new()?;
    touch.connect(
        &window,
        Gallery::invoke_shell_accepts_touch_at,
        Gallery::set_shell_touch_blocked,
    );
    let controller = connect(&window);
    controller.pointer.install_web(&controller);
    window.show()?;
    let fragment = js_sys::Reflect::get(&js_sys::global(), &"location".into())
        .and_then(|location| js_sys::Reflect::get(&location, &"hash".into()));
    if fragment.is_ok_and(|hash| hash == "#workspace") {
        window.invoke_open_workspace();
    }
    slint::run_event_loop()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_color_motion_preserves_the_source_ratio_through_history() {
        let [a, b] = [COLOR_A, COLOR_B].map(ParamId::from_u64);
        for (source, dx, mode, expected) in [
            (a, 60.0, TweeqColorMode::SaturationValue, [0.5, 2.0 / 3.0]),
            (b, -60.0, TweeqColorMode::Saturation, [0.125, 0.25]),
        ] {
            let mut state = State::new();
            for (id, saturation) in [(a, 0.25), (b, 0.5)] {
                state.editor.set_snapshot(&ParamSnapshot {
                    id,
                    value: ParamValue::Color(tweeq_slint_editor::hsva_to_rgba([
                        0.0, saturation, 1.0, 1.0,
                    ])),
                });
            }
            state.editor.select(b, false, false);
            state.editor.select(a, false, true);
            let send = |state: &mut State, action, dx| {
                assert!(state.input(
                    &TweeqInput {
                        key: source.as_u64().to_string().into(),
                        action,
                        dx,
                        color_mode: mode,
                        ..Default::default()
                    },
                    &[]
                ));
                state.record_events();
            };
            let check = |state: &State, values: [f32; 2]| {
                for (id, saturation) in [COLOR_A, COLOR_B].into_iter().zip(values) {
                    let view = state.color(id);
                    assert!(view.selected);
                    assert!((view.saturation - saturation).abs() <= f32::EPSILON);
                    assert!((view.green - (1.0 - saturation)).abs() <= f32::EPSILON);
                }
            };
            send(&mut state, TweeqAction::BeginRelativeColor, 0.0);
            send(&mut state, TweeqAction::Move, dx / 2.0);
            send(&mut state, TweeqAction::Move, dx / 2.0);
            check(&state, expected);
            send(&mut state, TweeqAction::Finish, 0.0);
            assert_eq!(state.history.undo.len(), 1);
            state.history.apply(&mut state.editor, false);
            check(&state, [0.25, 0.5]);
            state.history.apply(&mut state.editor, true);
            check(&state, expected);
        }
    }

    #[test]
    fn position_uses_one_parent_snapshot_per_gesture_and_two_undo_entries() {
        let mut state = State::new();
        let y = ParamId::from_u64(26);
        assert!(state.editor.begin_translate(POSITION));
        for dx in [4.0, 6.0] {
            assert!(state.drag_motion(
                POSITION,
                [dx, 0.0],
                GestureModifiers::default(),
                TweeqColorMode::SaturationValue
            ));
            state.record_events();
        }
        assert!(state.editor.commit_scrub(POSITION));
        state.record_events();
        assert!(state.editor.begin_text(y));
        assert!(state.editor.commit_text(y, "5"));
        state.record_events();
        let position = |editor: &Editor, x, y| {
            assert_eq!(
                editor.value(POSITION),
                Some(ParamValue::Vector {
                    value: [x, y, 0.0, 0.0],
                    dimensions: 2,
                })
            );
        };
        position(&state.editor, 34.0, 5.0);
        assert_eq!(state.history.undo.len(), 2);
        assert!(
            state
                .history
                .undo
                .iter()
                .all(|change| change.before.len() == 1 && change.before[0].id == POSITION)
        );
        state.history.apply(&mut state.editor, false);
        position(&state.editor, 34.0, -12.0);
        state.history.apply(&mut state.editor, false);
        position(&state.editor, 24.0, -12.0);
        state.history.apply(&mut state.editor, true);
        state.history.apply(&mut state.editor, true);
        position(&state.editor, 34.0, 5.0);
    }

    #[test]
    fn dropdown_previews_share_one_undo_and_cancel_restores_the_choice() {
        let mut state = State::new();
        let input = |action, index| TweeqValueInput {
            key: "15".into(),
            action,
            index,
            ..Default::default()
        };
        let send = |state: &mut State, action, index| {
            assert!(state.value_input(DROPDOWN, &input(action, index)));
            state.record_events();
        };
        send(&mut state, TweeqValueAction::Begin, -1);
        send(&mut state, TweeqValueAction::Choice, 3);
        send(&mut state, TweeqValueAction::Choice, 12);
        assert!(state.history.undo.is_empty());
        send(&mut state, TweeqValueAction::Cancel, -1);
        assert_eq!(state.editor.choice(DROPDOWN), Some(17));
        send(&mut state, TweeqValueAction::Begin, -1);
        send(&mut state, TweeqValueAction::Choice, 8);
        send(&mut state, TweeqValueAction::Finish, -1);
        assert_eq!(state.history.undo.len(), 1);
        assert!(!state.value_input(DROPDOWN, &input(TweeqValueAction::Finish, -1)));
        state.history.apply(&mut state.editor, false);
        assert_eq!(state.editor.choice(DROPDOWN), Some(17));
    }

    #[test]
    fn gallery_uses_ordered_bounds_and_groups_per_target_formula_undo() {
        let number = ParamId::from_u64(1);
        let unbounded = ParamId::from_u64(2);
        let color = ParamId::from_u64(COLOR_A);
        let mut state = State::new();
        let bounds = [
            (
                unbounded,
                SelectionRect {
                    min: [0.0, 0.0],
                    max: [24.0, 24.0],
                },
            ),
            (
                color,
                SelectionRect {
                    min: [0.0, 33.0],
                    max: [24.0, 57.0],
                },
            ),
            (
                number,
                SelectionRect {
                    min: [0.0, 66.0],
                    max: [24.0, 90.0],
                },
            ),
        ];
        let control = TweeqInput {
            key: "2".into(),
            action: TweeqAction::Select,
            control: true,
            ..Default::default()
        };
        let shift = TweeqInput {
            key: "1".into(),
            action: TweeqAction::Select,
            shift: true,
            ..Default::default()
        };
        assert!(state.input(&control, &bounds));
        assert!(state.input(&shift, &bounds));
        assert_eq!(state.editor.selected_ids(), &[unbounded, color, number]);
        let color_before = state.editor.value(color);
        let begin = TweeqInput {
            key: "1".into(),
            action: TweeqAction::BeginText,
            ..Default::default()
        };
        assert!(state.input(&begin, &[]));
        assert!(state.editor.preview_text(number, "x + i + 1"));
        let commit = TweeqInput {
            key: "1".into(),
            action: TweeqAction::CommitText,
            text: "x + i + 1".into(),
            ..Default::default()
        };
        assert!(state.input(&commit, &[]));
        state.record_events();
        assert_eq!(state.history.undo.len(), 1);
        assert_eq!(state.editor.number(number), Some(3.625));
        assert_eq!(state.editor.number(unbounded), Some(11.0));
        assert_eq!(state.editor.value(color), color_before);
        state.history.apply(&mut state.editor, false);
        assert_eq!(state.editor.number(number), Some(0.625));
        assert_eq!(state.editor.number(unbounded), Some(10.0));
        state.history.apply(&mut state.editor, true);
        assert_eq!(state.editor.number(number), Some(3.625));
        assert_eq!(state.editor.number(unbounded), Some(11.0));
    }
}

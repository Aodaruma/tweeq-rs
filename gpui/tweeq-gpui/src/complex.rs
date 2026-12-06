use std::{collections::HashSet, ops::RangeInclusive, rc::Rc};

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, Pixels, SharedString,
    Subscription, Window, div, prelude::*, px,
};

use crate::{
    Boolean, BooleanKind, Code, Color, EditEvent, EditOperation, EditSessionId, ExactEditEvent,
    InputString, Number, NumberConstraints, NumberPalette, ParamId, ParamValue, StyleProfile,
    Timecode, TimecodeFormat, VectorComponent, VectorEditEvent, VectorInput, VectorValue,
    color::{format_hex, parse_hex},
    parameter_heading, parameter_row_with_style,
};

// This schema stores Time as the original's numeric frame count.
const SAFE_FRAME: i64 = (1 << 53) - 1;

/// A flat schema's editor choices. Each child retains its normal constraints.
pub enum ComplexInput {
    Number(NumberConstraints),
    Angle {
        constraints: NumberConstraints,
        snap_degrees: f64,
    },
    Time {
        fps: u32,
        bounds: RangeInclusive<i64>,
        format: TimecodeFormat,
    },
    String,
    Code {
        language: SharedString,
        read_only: bool,
    },
    /// Accepts and produces a hex string with six or eight digits and an optional `#`.
    Color {
        alpha: bool,
    },
    Boolean(BooleanKind),
    Vec([VectorComponent; 2]),
    Position([NumberConstraints; 2]),
    /// An imported schema kind outside this editor's vocabulary.
    Unsupported(SharedString),
}

pub struct ComplexField {
    pub id: ParamId,
    pub label: SharedString,
    pub input: ComplexInput,
    validator: Option<Rc<Validator>>,
}

type Validator = dyn Fn(&str) -> bool;

impl ComplexField {
    pub fn new(id: ParamId, label: impl Into<SharedString>, input: ComplexInput) -> Self {
        Self {
            id,
            label: label.into(),
            input,
            validator: None,
        }
    }

    /// A String field uses this same validator for drafts and updates.
    pub fn with_string_validator(mut self, validate: impl Fn(&str) -> bool + 'static) -> Self {
        self.validator = Some(Rc::new(validate));
        self
    }
}

/// Session IDs are local to a field; use `(field, session)` as the transaction key.
#[derive(Clone, Debug, PartialEq)]
pub struct ComplexEditEvent {
    pub field: ParamId,
    pub event: ExactEditEvent<ParamValue>,
}

type ReadObject = dyn Fn(ParamId, &App) -> Option<ParamValue>;

/// An ordered set of stable child editors. Reads and previews concern just
/// one field; object copies, object-wide cancellation and history are host policy.
pub struct Complex {
    title: Option<SharedString>,
    label_width: Pixels,
    value_width: Pixels,
    read: Rc<ReadObject>,
    rows: Vec<Row>,
    palette: NumberPalette,
}

struct Row {
    field: ComplexField,
    child: Option<Child>,
    schema_error: Option<SharedString>,
    active: Option<(EditSessionId, ParamValue)>,
    _edit: Option<Subscription>,
}

#[derive(Clone)]
enum Child {
    Number(Entity<Number>),
    Time(Entity<Timecode>),
    String(Entity<InputString>),
    Code(Entity<Code>),
    Color(Entity<Color>),
    Boolean(Entity<Boolean>),
    Vector(Entity<VectorInput>),
}

macro_rules! child {
    ($child:expr, $view:ident => $body:expr) => {
        match $child {
            Child::Number($view) => $body,
            Child::Time($view) => $body,
            Child::String($view) => $body,
            Child::Code($view) => $body,
            Child::Color($view) => $body,
            Child::Boolean($view) => $body,
            Child::Vector($view) => $body,
        }
    };
}

impl EventEmitter<ComplexEditEvent> for Complex {}

impl Complex {
    pub fn new(
        fields: impl IntoIterator<Item = ComplexField>,
        read: impl Fn(ParamId, &App) -> Option<ParamValue> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let read: Rc<ReadObject> = Rc::new(read);
        let mut ids = HashSet::new();
        let rows = fields
            .into_iter()
            .map(|field| {
                let schema_error = if ids.insert(field.id) {
                    field.input.schema_error()
                } else {
                    Some("Duplicate field ID".into())
                };
                let (child, edit) = if schema_error.is_none() {
                    let (child, edit) = Child::build(&field, read.clone(), window, cx);
                    (Some(child), Some(edit))
                } else {
                    (None, None)
                };
                Row {
                    field,
                    child,
                    schema_error,
                    active: None,
                    _edit: edit,
                }
            })
            .collect();
        Self {
            title: None,
            label_width: px(94.),
            value_width: px(260.),
            read,
            rows,
            palette: NumberPalette::default(),
        }
    }

    pub fn with_title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn with_widths(mut self, label: Pixels, value: Pixels) -> Self {
        self.label_width = label;
        self.value_width = value;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        for row in &self.rows {
            if let Some(child) = &row.child {
                child!(child, view => view.update(cx, |view, cx| view.set_palette(palette, cx)));
            }
        }
        cx.notify();
    }

    pub fn focused_field(&self, window: &Window, cx: &App) -> Option<ParamId> {
        self.rows.iter().find_map(|row| {
            let child = row.child.as_ref()?;
            child!(child, view => view.read(cx).focus_handle(cx))
                .contains_focused(window, cx)
                .then_some(row.field.id)
        })
    }

    /// Before replacing an active host field, cancel it and apply the new value
    /// after the queued cancel event. Other editors retain their state.
    pub fn cancel_field(&mut self, id: ParamId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(child) = self.field(id) {
            child!(child, view => view.update(cx, |view, cx| view.cancel(window, cx)));
        }
    }

    /// Invalidate only the changed child after the host has written a value.
    pub fn refresh_field(&self, id: ParamId, cx: &mut Context<Self>) {
        if let Some(child) = self.field(id) {
            child!(child, view => view.update(cx, |_, cx| cx.notify()));
        }
        cx.notify();
    }

    pub(crate) fn finish_focused(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(child) = self.focused_field(window, cx).and_then(|id| self.field(id)) else {
            return;
        };
        match child {
            Child::Number(view) => view.update(cx, |view, cx| view.finish_text(window, cx)),
            Child::Time(view) => view.update(cx, |view, cx| {
                view.finish_text(window, cx);
            }),
            Child::String(view) => view.update(cx, |view, cx| view.finish(window, cx, true)),
            Child::Code(view) => view.update(cx, |view, cx| view.commit(window, cx)),
            Child::Color(view) => view.update(cx, |view, cx| view.accept_text(window, cx)),
            Child::Boolean(_) | Child::Vector(_) => {}
        }
    }

    fn field(&self, id: ParamId) -> Option<&Child> {
        self.rows
            .iter()
            .find(|row| row.field.id == id)?
            .child
            .as_ref()
    }

    fn forward(&mut self, id: ParamId, event: ExactEditEvent<ParamValue>, cx: &mut Context<Self>) {
        let row = self.rows.iter_mut().find(|row| row.field.id == id).unwrap();
        let event = match event {
            ExactEditEvent::Begin { session, .. } => {
                let Some(before) =
                    (self.read)(id, cx).filter(|value| row.field.input.accepts(value))
                else {
                    return;
                };
                row.active = Some((session, before.clone()));
                ExactEditEvent::Begin {
                    session,
                    source: id,
                    before,
                }
            }
            ExactEditEvent::Preview { session, value } => {
                let Some((_, before)) =
                    row.active.as_ref().filter(|(active, _)| *active == session)
                else {
                    return;
                };
                let value = if let (ParamValue::Color(rgba), ParamValue::String(original)) =
                    (&value, before)
                {
                    ParamValue::String(color_string(*rgba, original))
                } else {
                    value
                };
                ExactEditEvent::Preview { session, value }
            }
            ExactEditEvent::Commit { session } | ExactEditEvent::Cancel { session } => {
                if row
                    .active
                    .as_ref()
                    .is_none_or(|(active, _)| *active != session)
                {
                    return;
                }
                row.active = None;
                event
            }
        };
        cx.emit(ComplexEditEvent { field: id, event });
    }
}

impl Render for Complex {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .w_full()
            .children(
                self.title
                    .clone()
                    .map(|title| parameter_heading(title, None, palette)),
            )
            .children(self.rows.iter().map(|row| {
                let field = &row.field;
                let error = row
                    .schema_error
                    .clone()
                    .or_else(|| match (self.read)(field.id, cx) {
                        None => Some("Missing value".into()),
                        Some(value) if !field.input.accepts(&value) => {
                            Some(field.input.expected().into())
                        }
                        Some(_) => None,
                    });
                let value = match error {
                    Some(error) => div()
                        .text_color(style.colors.invalid)
                        .child(error)
                        .into_any_element(),
                    None => {
                        child!(row.child.as_ref().unwrap(), view => view.clone().into_any_element())
                    }
                };
                parameter_row_with_style(
                    field.label.clone(),
                    self.label_width,
                    self.value_width,
                    value,
                    &style,
                )
            }))
    }
}

impl ComplexInput {
    fn schema_error(&self) -> Option<SharedString> {
        match self {
            Self::Unsupported(kind) => Some(format!("Unsupported input: {kind}").into()),
            Self::Time { fps, bounds, .. } if *fps == 0 || frame_bounds(bounds).is_empty() => {
                Some("Invalid time settings".into())
            }
            _ => None,
        }
    }

    fn accepts(&self, value: &ParamValue) -> bool {
        match (self, value) {
            (Self::Number(_) | Self::Angle { .. }, ParamValue::Number(value)) => value.is_finite(),
            (Self::Time { .. }, ParamValue::Number(value)) => {
                value.fract() == 0. && value.abs() <= SAFE_FRAME as f64
            }
            (Self::String | Self::Code { .. }, ParamValue::String(_)) => true,
            (Self::Color { .. }, ParamValue::String(value)) => parse_hex(value, 1.).is_some(),
            (Self::Boolean(_), ParamValue::Boolean(_)) => true,
            (
                Self::Vec(_) | Self::Position(_),
                ParamValue::Vector {
                    value,
                    dimensions: 2,
                },
            ) => value[..2].iter().all(|component| component.is_finite()),
            _ => false,
        }
    }

    fn expected(&self) -> &'static str {
        match self {
            Self::Number(_) | Self::Angle { .. } => "Expected a finite number",
            Self::Time { .. } => "Expected an integer frame count",
            Self::String | Self::Code { .. } => "Expected a string",
            Self::Color { .. } => "Expected a hex color string",
            Self::Boolean(_) => "Expected a boolean",
            Self::Vec(_) | Self::Position(_) => "Expected a finite vec2",
            Self::Unsupported(_) => "Unsupported input",
        }
    }
}

fn frame_bounds(bounds: &RangeInclusive<i64>) -> RangeInclusive<i64> {
    (*bounds.start()).max(-SAFE_FRAME)..=(*bounds.end()).min(SAFE_FRAME)
}

fn color_string(rgba: [f32; 4], before: &str) -> String {
    let encoded = format_hex(rgba);
    if parse_hex(&encoded, 1.) == parse_hex(before, 1.) {
        before.to_owned()
    } else {
        encoded
    }
}

impl Child {
    fn build(
        field: &ComplexField,
        read: Rc<ReadObject>,
        window: &mut Window,
        cx: &mut Context<Complex>,
    ) -> (Self, Subscription) {
        let id = field.id;
        let label = &field.label;
        let read = move |cx: &App| read(id, cx);
        match &field.input {
            ComplexInput::Number(constraints) | ComplexInput::Angle { constraints, .. } => {
                let view = cx.new(|cx| {
                    let child = Number::new(
                        id,
                        label.clone(),
                        *constraints,
                        move |cx| {
                            if let Some(ParamValue::Number(value)) = read(cx) {
                                value
                            } else {
                                0.
                            }
                        },
                        window,
                        cx,
                    );
                    if let ComplexInput::Angle { snap_degrees, .. } = field.input {
                        child.with_angle_dial(snap_degrees)
                    } else {
                        child
                    }
                });
                let edit = plain_subscription(&view, id, cx);
                (Self::Number(view), edit)
            }
            ComplexInput::Time {
                fps,
                bounds,
                format,
            } => {
                let view = cx.new(|cx| {
                    Timecode::new(
                        id,
                        label.clone(),
                        *fps,
                        move |cx| {
                            if let Some(ParamValue::Number(value)) = read(cx) {
                                value as i64
                            } else {
                                0
                            }
                        },
                        window,
                        cx,
                    )
                    .with_bounds(frame_bounds(bounds))
                    .with_format(*format)
                });
                let edit = cx.subscribe(&view, move |this, _, event, cx| {
                    this.forward(
                        id,
                        map_exact(*event, |frame| ParamValue::Number(frame as f64)),
                        cx,
                    );
                });
                (Self::Time(view), edit)
            }
            ComplexInput::String => {
                let validator = field.validator.clone();
                let view = cx.new(|cx| {
                    InputString::new(id, label.clone(), move |cx| string(read(cx)), window, cx)
                        .with_validator(move |value| {
                            validator.as_ref().is_none_or(|validate| validate(value))
                        })
                });
                let edit = plain_subscription(&view, id, cx);
                (Self::String(view), edit)
            }
            ComplexInput::Code {
                language,
                read_only,
            } => {
                let view = cx.new(|cx| {
                    Code::new(id, label.clone(), move |cx| string(read(cx)), window, cx)
                        .with_language(language.clone())
                        .with_read_only(*read_only)
                });
                let edit = plain_subscription(&view, id, cx);
                (Self::Code(view), edit)
            }
            ComplexInput::Color { alpha } => {
                let view = cx.new(|cx| {
                    Color::new(
                        id,
                        move |cx| parse_hex(&string(read(cx)), 1.).unwrap_or([0., 0., 0., 1.]),
                        window,
                        cx,
                    )
                    .with_alpha(*alpha)
                });
                let edit = plain_subscription(&view, id, cx);
                (Self::Color(view), edit)
            }
            ComplexInput::Boolean(kind) => {
                let view = cx.new(|cx| {
                    Boolean::new(
                        id,
                        label.clone(),
                        *kind,
                        move |cx| matches!(read(cx), Some(ParamValue::Boolean(true))),
                        window,
                        cx,
                    )
                });
                let edit = plain_subscription(&view, id, cx);
                (Self::Boolean(view), edit)
            }
            ComplexInput::Vec(_) | ComplexInput::Position(_) => {
                let pair = move |cx: &App| match read(cx) {
                    Some(ParamValue::Vector {
                        value: [x, y, ..],
                        dimensions: 2,
                    }) => [x, y],
                    _ => [0., 0.],
                };
                let view = cx.new(|cx| match &field.input {
                    ComplexInput::Vec(components) => VectorInput::new(
                        id,
                        components.clone(),
                        move |cx| VectorValue::pair(pair(cx)),
                        window,
                        cx,
                    )
                    .expect("two vector components"),
                    ComplexInput::Position(constraints) => {
                        VectorInput::position(id, *constraints, pair, window, cx)
                    }
                    _ => unreachable!(),
                });
                let edit = cx.subscribe(&view, move |this, _, event, cx| {
                    let event = match *event {
                        VectorEditEvent::Begin {
                            session,
                            source,
                            before,
                        } => ExactEditEvent::Begin {
                            session,
                            source,
                            before,
                        },
                        VectorEditEvent::Preview { session, value } => {
                            ExactEditEvent::Preview { session, value }
                        }
                        VectorEditEvent::Commit { session } => ExactEditEvent::Commit { session },
                        VectorEditEvent::Cancel { session } => ExactEditEvent::Cancel { session },
                    };
                    this.forward(id, map_exact(event, ParamValue::from), cx);
                });
                (Self::Vector(view), edit)
            }
            ComplexInput::Unsupported(_) => unreachable!("unsupported fields have no child"),
        }
    }
}

fn string(value: Option<ParamValue>) -> String {
    if let Some(ParamValue::String(value)) = value {
        value
    } else {
        String::new()
    }
}

fn plain_subscription<T: EventEmitter<EditEvent>>(
    view: &Entity<T>,
    id: ParamId,
    cx: &mut Context<Complex>,
) -> Subscription {
    cx.subscribe(view, move |this, _, event, cx| {
        route_edit(this, id, event, cx)
    })
}

fn route_edit(this: &mut Complex, id: ParamId, event: &EditEvent, cx: &mut Context<Complex>) {
    let event = match event {
        EditEvent::Begin {
            source,
            session,
            targets,
        } => {
            let [target] = targets.as_slice() else { return };
            ExactEditEvent::Begin {
                source: *source,
                session: *session,
                before: target.value.clone(),
            }
        }
        EditEvent::Update { session, operation } => {
            let value = match operation {
                EditOperation::SetNumber(value) => ParamValue::Number(*value),
                EditOperation::SetBoolean(value) => ParamValue::Boolean(*value),
                EditOperation::SetString(value) => ParamValue::String(value.clone()),
                EditOperation::SetColor(value) => ParamValue::Color(*value),
                _ => return,
            };
            ExactEditEvent::Preview {
                session: *session,
                value,
            }
        }
        EditEvent::Commit { session } => ExactEditEvent::Commit { session: *session },
        EditEvent::Cancel { session } => ExactEditEvent::Cancel { session: *session },
    };
    this.forward(id, event, cx);
}

fn map_exact<T>(
    event: ExactEditEvent<T>,
    encode: impl Fn(T) -> ParamValue,
) -> ExactEditEvent<ParamValue> {
    match event {
        ExactEditEvent::Begin {
            session,
            source,
            before,
        } => ExactEditEvent::Begin {
            session,
            source,
            before: encode(before),
        },
        ExactEditEvent::Preview { session, value } => ExactEditEvent::Preview {
            session,
            value: encode(value),
        },
        ExactEditEvent::Commit { session } => ExactEditEvent::Commit { session },
        ExactEditEvent::Cancel { session } => ExactEditEvent::Cancel { session },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use gpui::{TestAppContext, VisualTestContext, WindowOptions};

    use super::*;

    #[test]
    fn schema_checks_types_without_coercing_unrelated_values() {
        let color = ComplexInput::Color { alpha: true };
        assert!(color.accepts(&ParamValue::String("#33669980".into())));
        assert!(!color.accepts(&ParamValue::Color([1.; 4])));
        assert!(!color.accepts(&ParamValue::String("blue".into())));
        assert_eq!(color_string([1., 0., 0., 1.], "#ff0000"), "#ff0000");
        let time = ComplexInput::Time {
            fps: 24,
            bounds: 0..=1000,
            format: TimecodeFormat::Frames,
        };
        assert!(time.accepts(&ParamValue::Number(24.)));
        assert!(!time.accepts(&ParamValue::Number(24.5)));
        assert!(!time.accepts(&ParamValue::Number(2. * SAFE_FRAME as f64)));
        let position = ComplexInput::Position([NumberConstraints::default(); 2]);
        assert!(position.accepts(&VectorValue::pair([1., 2.]).into()));
        assert!(!position.accepts(&VectorValue::try_from([1., 2., 3.]).unwrap().into()));
        assert!(
            ComplexInput::Unsupported("array".into())
                .schema_error()
                .is_some()
        );
    }

    #[test]
    fn keyboard_edit_emits_one_field_transaction_and_preserves_order_and_children() {
        const VISIBLE: ParamId = ParamId::from_static("visible");
        const NAME: ParamId = ParamId::from_static("name");
        let cx = &mut TestAppContext::single();
        let (window, view, model, events, _subscription) = cx.update(|cx| {
            let model = cx.new(|_| {
                BTreeMap::from([
                    (VISIBLE, ParamValue::Boolean(false)),
                    (NAME, ParamValue::String("other".into())),
                ])
            });
            let window = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    let model = model.clone();
                    cx.new(|cx| {
                        Complex::new(
                            [
                                ComplexField::new(NAME, "Name", ComplexInput::String),
                                ComplexField::new(
                                    VISIBLE,
                                    "Visible",
                                    ComplexInput::Boolean(BooleanKind::Checkbox),
                                ),
                            ],
                            move |id, cx| model.read(cx).get(&id).cloned(),
                            window,
                            cx,
                        )
                    })
                })
                .unwrap();
            let view = window.entity(cx).unwrap();
            let events = cx.new(|_| Vec::new());
            let subscription = events.update(cx, |_, cx| {
                let model = model.clone();
                cx.subscribe(&view, move |events, _, edit, cx| {
                    if let ExactEditEvent::Preview { value, .. } = &edit.event {
                        model.update(cx, |model, _| model.insert(edit.field, value.clone()));
                    }
                    events.push(edit.clone());
                })
            });
            (window, view, model, events, subscription)
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let name_focus = visual.update(|window, cx| {
            let complex = view.read(cx);
            assert_eq!(
                complex
                    .rows
                    .iter()
                    .map(|row| row.field.id)
                    .collect::<Vec<_>>(),
                [NAME, VISIBLE]
            );
            let focus =
                child!(complex.field(VISIBLE).unwrap(), view => view.read(cx).focus_handle(cx));
            let name = child!(complex.field(NAME).unwrap(), view => view.read(cx).focus_handle(cx));
            window.focus(&focus, cx);
            name
        });
        visual.simulate_keystrokes("space");
        visual.update(|_, cx| {
            assert_eq!(model.read(cx)[&VISIBLE], ParamValue::Boolean(true));
            assert_eq!(model.read(cx)[&NAME], ParamValue::String("other".into()));
            let edits = events.read(cx);
            assert!(edits.iter().all(|event| event.field == VISIBLE));
            assert!(matches!(
                edits.as_slice(),
                [
                    ComplexEditEvent {
                        event: ExactEditEvent::Begin { .. },
                        ..
                    },
                    ComplexEditEvent {
                        event: ExactEditEvent::Preview { .. },
                        ..
                    },
                    ComplexEditEvent {
                        event: ExactEditEvent::Commit { .. },
                        ..
                    },
                ]
            ));
            view.update(cx, |this, cx| this.refresh_field(VISIBLE, cx));
            assert_eq!(
                child!(view.read(cx).field(NAME).unwrap(), view => view.read(cx).focus_handle(cx)),
                name_focus
            );
        });
    }
}

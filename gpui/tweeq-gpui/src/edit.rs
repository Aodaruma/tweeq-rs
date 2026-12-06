use tweeq_core::{
    EditOperation, EditSessionId, EditSessions, NumberConstraints, ParamId, ParamSnapshot,
    ParamValue, quantize,
};

pub(crate) struct NumberEdit {
    pub(crate) id: ParamId,
    pub(crate) constraints: NumberConstraints,
    pub(crate) sessions: EditSessions,
    active: Option<ActiveEdit>,
}

#[derive(Clone, Copy)]
pub(crate) enum NumberSnap {
    None,
    Angle(f64),
    Scrub,
}

#[derive(Clone, Copy)]
pub(crate) struct NumberMotion {
    pub(crate) absolute: Option<f64>,
    pub(crate) delta: f64,
    pub(crate) snap: NumberSnap,
}

impl NumberMotion {
    pub(crate) fn resolve(self, start: f64, constraints: NumberConstraints) -> Option<f64> {
        let candidate = self.absolute.unwrap_or(start) + self.delta;
        match self.snap {
            NumberSnap::Angle(snap) if snap.is_finite() && snap > 0. => {
                validated(constraints, quantize(candidate, snap, 0.))
            }
            NumberSnap::Scrub => {
                let stepped = validated(constraints, candidate)?;
                let value = constraints
                    .validate(quantize(stepped, 10., 0.), false)
                    .value;
                value.is_finite().then_some(value)
            }
            _ if self.absolute.is_none() && self.delta == 0. => Some(start),
            _ => validated(constraints, candidate),
        }
    }
}

struct ActiveEdit {
    session: EditSessionId,
    start: f64,
    preview: f64,
}

impl NumberEdit {
    pub(crate) fn new(id: ParamId, constraints: NumberConstraints) -> Self {
        Self {
            id,
            constraints,
            sessions: EditSessions::default(),
            active: None,
        }
    }

    pub(crate) fn begin(&mut self, value: f64) -> bool {
        if self.active.is_some() || !value.is_finite() {
            return false;
        }
        self.active = Some(ActiveEdit {
            session: self.sessions.begin(
                self.id,
                vec![ParamSnapshot {
                    id: self.id,
                    value: ParamValue::Number(value),
                }],
            ),
            start: value,
            preview: value,
        });
        true
    }

    #[cfg(test)]
    pub(crate) fn drag_to_snapped(&mut self, accumulated_delta: f64, snap: Option<f64>) {
        self.drag_from(None, accumulated_delta, snap);
    }

    pub(crate) fn preview_value(&self) -> Option<f64> {
        self.active.as_ref().map(|edit| edit.preview)
    }

    pub(crate) fn initial_value(&self) -> Option<f64> {
        self.active.as_ref().map(|edit| edit.start)
    }

    #[cfg(test)]
    pub(crate) fn drag_from(&mut self, base: Option<f64>, delta: f64, snap: Option<f64>) {
        self.motion(NumberMotion {
            absolute: base,
            delta,
            snap: snap.map_or(NumberSnap::None, NumberSnap::Angle),
        });
    }

    #[cfg(test)]
    pub(crate) fn scrub(&mut self, base: Option<f64>, delta: f64, snap: bool) {
        self.motion(NumberMotion {
            absolute: base,
            delta,
            snap: if snap {
                NumberSnap::Scrub
            } else {
                NumberSnap::None
            },
        });
    }

    pub(crate) fn motion(&mut self, motion: NumberMotion) {
        if let Some(edit) = &self.active
            && let Some(value) = motion.resolve(edit.start, self.constraints)
        {
            self.preview(value);
        }
    }

    #[cfg(test)]
    pub(crate) fn finish_text(&mut self, text: &str) {
        let valid = self.preview_text_index(text, 0);
        self.finish(valid);
    }

    #[cfg(test)]
    pub(crate) fn preview_text(&mut self, text: &str) -> bool {
        self.preview_text_index(text, 0)
    }

    pub(crate) fn preview_text_index(&mut self, text: &str, index: usize) -> bool {
        let Some(edit) = &self.active else {
            return false;
        };
        let value = validated_expression(text, edit.start, index, self.constraints);
        if let Some(value) = value {
            self.preview(value);
        }
        value.is_some()
    }

    fn preview(&mut self, value: f64) {
        if let Some(edit) = &mut self.active
            && edit.preview != value
        {
            edit.preview = value;
            self.sessions
                .update(edit.session, EditOperation::SetNumber(value));
        }
    }

    pub(crate) fn finish(&mut self, commit: bool) {
        if let Some(edit) = self.active.take() {
            self.sessions.finish(edit.session, commit);
        }
    }
}

pub(crate) fn parse_number(text: &str) -> Option<f64> {
    // Japanese numeric input can commit full-width ASCII forms.
    let text = text.trim();
    let value = if text.is_ascii() {
        text.parse::<f64>().ok()?
    } else {
        text.chars()
            .map(|ch| match ch {
                '０'..='９' | '＋' | '－' | '．' | 'Ｅ' | 'ｅ' => {
                    char::from_u32(u32::from(ch) - 0xfee0).unwrap_or(ch)
                }
                '−' => '-',
                _ => ch,
            })
            .collect::<String>()
            .parse::<f64>()
            .ok()?
    };
    value.is_finite().then_some(value)
}

#[cfg(test)]
pub(crate) fn parse_number_expression(text: &str, x: f64) -> Option<f64> {
    parse_number_expression_index(text, x, 0)
}

pub(crate) fn parse_number_expression_index(text: &str, x: f64, i: usize) -> Option<f64> {
    parse_number(text).or_else(|| parse_arithmetic(text, x, i, None))
}

pub(crate) fn parse_arithmetic(text: &str, x: f64, i: usize, fps: Option<u32>) -> Option<f64> {
    if !text.is_ascii() || text.len() > 1024 {
        return None;
    }
    let mut expr = text.trim();
    let bindings = Bindings {
        x,
        i: i as f64,
        fps,
    };
    let value = expression(&mut expr, bindings, 0)?;
    expr.trim().is_empty().then_some(value)
}

#[derive(Clone, Copy)]
struct Bindings {
    x: f64,
    i: f64,
    fps: Option<u32>,
}

fn expression(rest: &mut &str, bindings: Bindings, minimum: u8) -> Option<f64> {
    *rest = rest.trim_start();
    let prefix = *rest.as_bytes().first()?;
    let mut value = match prefix {
        b'+' | b'-' => {
            *rest = &rest[1..];
            let operand = expression(rest, bindings, 4)?;
            if prefix == b'-' { -operand } else { operand }
        }
        b'(' => {
            *rest = &rest[1..];
            let value = expression(rest, bindings, 0)?;
            *rest = rest.trim_start().strip_prefix(')')?;
            value
        }
        b'x' | b'i' => {
            *rest = &rest[1..];
            if prefix == b'x' {
                bindings.x
            } else {
                bindings.i
            }
        }
        b'f' if bindings.fps.is_some() => {
            *rest = rest.strip_prefix("fps")?;
            f64::from(bindings.fps?)
        }
        _ => numeric_atom(rest, bindings.fps)?,
    };
    loop {
        *rest = rest.trim_start();
        let Some(operator) = rest.as_bytes().first().copied() else {
            break;
        };
        let (priority, length) = match operator {
            b'+' | b'-' => (1, 1),
            b'*' if rest.starts_with("**") => (3, 2),
            b'*' | b'/' | b'%' => (2, 1),
            _ => break,
        };
        if priority < minimum {
            break;
        }
        *rest = &rest[length..];
        let rhs = expression(rest, bindings, priority + u8::from(length == 1))?;
        value = match operator {
            b'+' => value + rhs,
            b'-' => value - rhs,
            b'*' if length == 2 => value.powf(rhs),
            b'*' => value * rhs,
            b'/' => value / rhs,
            _ => value % rhs,
        };
    }
    value.is_finite().then_some(value)
}

fn take_number<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let mut length = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_digit() || *byte == b'.')
        .count();
    if length == 0 {
        return None;
    }
    if let Some(exp) = rest[length..].strip_prefix(['e', 'E']) {
        let signed = usize::from(exp.starts_with(['+', '-']));
        length += 1 + signed + exp[signed..].bytes().take_while(u8::is_ascii_digit).count();
    }
    let (token, suffix) = rest.split_at(length);
    *rest = suffix;
    Some(token)
}

fn numeric_atom(rest: &mut &str, fps: Option<u32>) -> Option<f64> {
    let start = *rest;
    let number = take_number(rest)?;
    if let Some(fps) = fps {
        if rest.starts_with(':') {
            while let Some(field) = rest.strip_prefix(':') {
                *rest = field;
                take_number(rest)?;
            }
            return tweeq_core::parse_timecode(&start[..start.len() - rest.len()], fps)
                .map(|value| value as f64);
        }
        let suffix = rest.trim_start();
        let len = suffix.bytes().take_while(u8::is_ascii_alphabetic).count();
        if len > 0 {
            *rest = &suffix[len..];
            return tweeq_core::parse_timecode(&start[..start.len() - rest.len()], fps)
                .map(|value| value as f64);
        }
    }
    number.parse().ok()
}

pub(crate) fn validated_expression(
    text: &str,
    start: f64,
    index: usize,
    constraints: NumberConstraints,
) -> Option<f64> {
    let value = parse_number_expression_index(text, start, index)?;
    if value == start {
        Some(start)
    } else {
        validated(constraints, value)
    }
}

pub(crate) fn validated(constraints: NumberConstraints, value: f64) -> Option<f64> {
    if !value.is_finite() {
        return None;
    }
    // Core clamps before snapping; rounding near an off-grid boundary can cross it.
    let snapped = constraints.validate(value, true).value;
    let value = constraints.validate(snapped, false).value;
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tweeq_core::EditEvent;

    impl NumberEdit {
        fn drag_to(&mut self, delta: f64) {
            self.drag_to_snapped(delta, None);
        }
    }

    #[test]
    fn angle_snap_uses_zero_but_the_regular_step_uses_the_minimum() {
        for (step, expected) in [(1.0, [0.0, 15.0, 18.0]), (7.0, [-2.0, 12.0, 19.0])] {
            let constraints = NumberConstraints {
                min: Some(-100.0),
                step: Some(step),
                ..Default::default()
            };
            let mut edit = NumberEdit::new(ParamId::from_static("angle"), constraints);
            assert!(edit.begin(10.0));
            edit.drag_to_snapped(-8.0, Some(15.0));
            edit.drag_to_snapped(8.0, Some(15.0));
            edit.drag_to(8.0);
            let values = edit
                .sessions
                .drain()
                .filter_map(|event| match event {
                    EditEvent::Update {
                        operation: EditOperation::SetNumber(value),
                        ..
                    } => Some(value),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(values, expected);
        }
    }

    #[test]
    fn angle_snaps_before_step_and_clamps_off_grid_bounds() {
        let constraints = NumberConstraints {
            min: Some(0.0),
            max: Some(22.0),
            step: Some(4.0),
            ..Default::default()
        };
        let mut edit = NumberEdit::new(ParamId::from_static("angle"), constraints);
        assert!(edit.begin(4.0));
        edit.drag_to_snapped(7.0, Some(15.0));
        edit.drag_to_snapped(30.0, Some(15.0));
        edit.drag_to_snapped(-30.0, Some(15.0));
        edit.finish(true);
        assert!(matches!(
            &edit.sessions.drain().collect::<Vec<_>>()[..],
            [
                EditEvent::Begin { .. },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(16.0),
                    ..
                },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(22.0),
                    ..
                },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(0.0),
                    ..
                },
                EditEvent::Commit { .. },
            ]
        ));
    }

    #[test]
    fn text_round_trips_f64_and_normalizes_full_width_numbers() {
        let mut edit = NumberEdit::new(ParamId::from_static("value"), NumberConstraints::default());
        assert!(edit.begin(16_777_216.0));
        edit.finish_text("１６７７７２１７");
        edit.finish(false);
        let events = edit.sessions.drain().collect::<Vec<_>>();
        assert!(matches!(
            &events[..],
            [
                EditEvent::Begin { .. },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(16_777_217.0),
                    ..
                },
                EditEvent::Commit { .. }
            ]
        ));
        assert!(
            events
                .iter()
                .all(|event| event.session() == events[0].session())
        );
        assert_eq!(
            parse_number(&16_777_217.0_f64.to_string()),
            Some(16_777_217.0)
        );
    }

    #[test]
    fn invalid_input_has_one_cancel_and_no_update() {
        let mut edit = NumberEdit::new(ParamId::from_static("value"), NumberConstraints::default());
        assert!(!edit.begin(f64::NAN));
        for text in ["", "日本語", "NaN", "inf", "1e999"] {
            assert!(edit.begin(25.0));
            edit.finish_text(text);
            edit.finish(false);
            assert!(matches!(
                &edit.sessions.drain().collect::<Vec<_>>()[..],
                [EditEvent::Begin { .. }, EditEvent::Cancel { .. }]
            ));
        }
    }

    #[test]
    fn numeric_expressions_use_the_edit_snapshot_and_cancel_the_live_preview() {
        assert_eq!(parse_number_expression("2 + 3 * 4", 0.), Some(14.));
        assert_eq!(parse_number_expression("(x - 2) * 3 + i", 5.), Some(9.));
        assert_eq!(
            parse_number_expression("2 ** 3 ** 2 + 1e-1", 0.),
            Some(512.1)
        );
        for invalid in ["2 +", "x / 0", "i++", "foo()", "2;3", "(4", "１＋2"] {
            assert_eq!(parse_number_expression(invalid, 5.), None);
        }
        let mut edit = NumberEdit::new(ParamId::from_static("value"), NumberConstraints::default());
        assert!(edit.begin(5.));
        assert!(edit.preview_text("x * 2"));
        assert!(edit.preview_text("x + 1"));
        assert!(!edit.preview_text("x +"));
        edit.finish(false);
        assert!(matches!(
            &edit.sessions.drain().collect::<Vec<_>>()[..],
            [
                EditEvent::Begin { .. },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(10.),
                    ..
                },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(6.),
                    ..
                },
                EditEvent::Cancel { .. }
            ]
        ));
    }

    #[test]
    fn number_snap_applies_after_step_and_returns_to_unsnapped_motion() {
        let mut edit = NumberEdit::new(
            ParamId::from_static("value"),
            NumberConstraints {
                step: Some(0.3),
                ..Default::default()
            },
        );
        assert!(edit.begin(0.));
        edit.scrub(None, 10.1, true);
        assert_eq!(edit.preview_value(), Some(10.));
        edit.scrub(None, 10.1, false);
        assert!((edit.preview_value().unwrap() - 10.2).abs() < 1e-12);
    }

    #[test]
    fn drag_uses_snapshot_step_and_bounds_and_ends_once() {
        let mut edit = NumberEdit::new(
            ParamId::from_static("value"),
            NumberConstraints {
                min: Some(0.0),
                max: Some(9.0),
                step: Some(2.0),
                ..Default::default()
            },
        );
        assert!(edit.begin(4.0));
        assert!(!edit.begin(100.0));
        edit.drag_to(1.0);
        edit.drag_to(2.9); // 4 + 2.9 -> 6, not 6 + 2.9 -> 9.
        edit.drag_to(6.0);
        edit.drag_to(-7.0);
        edit.drag_to(0.0);
        edit.finish(false);
        edit.finish(true);
        assert!(matches!(
            &edit.sessions.drain().collect::<Vec<_>>()[..],
            [
                EditEvent::Begin { .. },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(6.0),
                    ..
                },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(9.0),
                    ..
                },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(0.0),
                    ..
                },
                EditEvent::Update {
                    operation: EditOperation::SetNumber(4.0),
                    ..
                },
                EditEvent::Cancel { .. },
            ]
        ));
    }
}

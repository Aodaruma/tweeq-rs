use std::{mem::discriminant, rc::Rc};

use gpui::{
    App, Bounds, Context, DispatchPhase, Entity, EventEmitter, HitboxBehavior, Modifiers,
    MouseButton, MouseDownEvent, Pixels, Window, canvas, div, prelude::*, px, quad,
};
use tweeq_core::{
    EditEvent, EditSessionId, NumberConstraints, OrderedSelection, ParamId, ParamSnapshot,
    ParamValue, SelectionRect, apply_channel_ratio,
};

use crate::{
    NumberPalette,
    color::{Channel, Sample},
    edit::{NumberMotion, validated_expression},
    style::RADIUS,
};

pub(crate) type ValidateString = dyn Fn(&str) -> bool;

#[derive(Clone)]
pub(crate) enum SelectionKind {
    Number(NumberConstraints),
    Color { alpha: bool },
    Boolean,
    String(Rc<ValidateString>),
}

/// Multi-target events use complete, ordered snapshots. Subscribe to these on the
/// selection context and to the widgets' normal `EditEvent` for single-target edits.
#[derive(Clone, Debug, PartialEq)]
pub enum SelectionEditEvent {
    Begin {
        session: EditSessionId,
        source: ParamId,
        before: Vec<ParamSnapshot>,
    },
    Preview {
        session: EditSessionId,
        values: Vec<ParamSnapshot>,
    },
    Commit {
        session: EditSessionId,
        before: Vec<ParamSnapshot>,
        after: Vec<ParamSnapshot>,
    },
    Cancel {
        session: EditSessionId,
        before: Vec<ParamSnapshot>,
    },
}

type ReadValue = dyn Fn(&App) -> ParamValue;
type Settle = dyn Fn(&mut Window, &mut App);

struct Registration {
    id: ParamId,
    kind: SelectionKind,
    read: Box<ReadValue>,
    settle: Rc<Settle>,
    rect: Option<SelectionRect>,
    hue: f32,
}

#[derive(Clone, Copy)]
pub(crate) enum Intent<'a> {
    Motion(NumberMotion),
    Expression(&'a str),
    Boolean(Option<bool>),
    String(&'a str),
    ColorDrag {
        mode: Option<Channel>,
        before: Sample,
        after: Sample,
    },
    ColorChannel {
        channel: Channel,
        source: Sample,
    },
    ColorHex {
        source: Sample,
        keep_alpha: bool,
    },
}

struct Target {
    id: ParamId,
    index: usize,
    kind: SelectionKind,
    before: ParamValue,
    current: ParamValue,
    initial_color: Option<Sample>,
    color: Option<Sample>,
}

impl Target {
    fn new(id: ParamId, index: usize, kind: SelectionKind, value: ParamValue, hue: f32) -> Self {
        let color = match value {
            ParamValue::Color(rgba) if rgba.iter().all(|value| value.is_finite()) => {
                Some(Sample::new(rgba, hue))
            }
            _ => None,
        };
        Self {
            id,
            index,
            kind,
            current: value.clone(),
            before: value,
            initial_color: color,
            color,
        }
    }
}

struct ColorBasis {
    mode: Option<Channel>,
    source: Sample,
    targets: Vec<Option<Sample>>,
}

struct Batch {
    id: EditSessionId,
    source: ParamId,
    local: EditSessionId,
    targets: Vec<Target>,
    color_basis: Option<ColorBasis>,
    valid: bool,
}

impl Batch {
    fn terminal(&self, commit: bool) -> SelectionEditEvent {
        if commit && self.valid {
            SelectionEditEvent::Commit {
                session: self.id,
                before: self.before(),
                after: self.current(),
            }
        } else {
            SelectionEditEvent::Cancel {
                session: self.id,
                before: self.before(),
            }
        }
    }

    fn before(&self) -> Vec<ParamSnapshot> {
        self.targets
            .iter()
            .map(|target| ParamSnapshot {
                id: target.id,
                value: target.before.clone(),
            })
            .collect()
    }

    fn current(&self) -> Vec<ParamSnapshot> {
        self.targets
            .iter()
            .map(|target| ParamSnapshot {
                id: target.id,
                value: target.current.clone(),
            })
            .collect()
    }

    fn update(&mut self, intent: Intent<'_>) -> Option<SelectionEditEvent> {
        if let Intent::ColorDrag { mode, before, .. } = intent
            && self
                .color_basis
                .as_ref()
                .is_none_or(|basis| basis.mode != mode)
        {
            // Rebase the calculation on the last preview; the Cancel snapshot stays unchanged.
            self.color_basis = Some(ColorBasis {
                mode,
                source: before,
                targets: self.targets.iter().map(|target| target.color).collect(),
            });
        }
        let previews = self
            .targets
            .iter()
            .enumerate()
            .map(|(position, target)| match intent {
                Intent::Motion(motion) => {
                    let (ParamValue::Number(start), SelectionKind::Number(constraints)) =
                        (&target.before, &target.kind)
                    else {
                        return None;
                    };
                    if !start.is_finite() {
                        return None;
                    }
                    motion
                        .resolve(*start, *constraints)
                        .map(|value| (ParamValue::Number(value), None))
                }
                Intent::Expression(text) => {
                    let (ParamValue::Number(start), SelectionKind::Number(constraints)) =
                        (&target.before, &target.kind)
                    else {
                        return None;
                    };
                    validated_expression(text, *start, target.index, *constraints)
                        .map(|value| (ParamValue::Number(value), None))
                }
                Intent::Boolean(force) => match target.before {
                    ParamValue::Boolean(value) => {
                        Some((ParamValue::Boolean(force.unwrap_or(!value)), None))
                    }
                    _ => None,
                },
                Intent::String(value) => match &target.kind {
                    SelectionKind::String(validate) if validate(value) => {
                        Some((ParamValue::String(value.to_owned()), None))
                    }
                    _ => None,
                },
                Intent::ColorDrag { mode, after, .. } => {
                    let basis = self.color_basis.as_ref()?;
                    let baseline = basis.targets[position]?;
                    let sample = if target.id == self.source {
                        after
                    } else {
                        let change_alpha =
                            matches!(target.kind, SelectionKind::Color { alpha: true });
                        if mode == Some(Channel::A) && !change_alpha {
                            baseline
                        } else {
                            relative_color(mode, basis.source, after, baseline)
                        }
                    };
                    Some((ParamValue::Color(sample.rgba), Some(sample)))
                }
                Intent::ColorChannel { channel, source } => {
                    let mut sample = target.initial_color?;
                    if channel != Channel::A
                        || target.id == self.source
                        || matches!(target.kind, SelectionKind::Color { alpha: true })
                    {
                        sample.change(channel, source.value(channel));
                    }
                    Some((ParamValue::Color(sample.rgba), Some(sample)))
                }
                Intent::ColorHex { source, keep_alpha } => {
                    let initial = target.initial_color?;
                    let mut rgba = source.rgba;
                    if keep_alpha
                        || target.id != self.source
                            && !matches!(target.kind, SelectionKind::Color { alpha: true })
                    {
                        rgba[3] = initial.rgba[3];
                    }
                    let sample = Sample::new(rgba, initial.hsva[0]);
                    Some((ParamValue::Color(rgba), Some(sample)))
                }
            })
            .collect::<Option<Vec<_>>>();
        self.valid = previews.is_some();
        let mut changed = false;
        for (target, (value, color)) in self.targets.iter_mut().zip(previews?) {
            changed |= target.current != value;
            target.current = value;
            target.color = color;
        }
        changed.then(|| SelectionEditEvent::Preview {
            session: self.id,
            values: self.current(),
        })
    }
}

fn relative_color(
    mode: Option<Channel>,
    before: Sample,
    after: Sample,
    mut target: Sample,
) -> Sample {
    match mode {
        None => {
            target.position(
                apply_channel_ratio(before.hsva[1], after.hsva[1], target.hsva[1]),
                apply_channel_ratio(before.hsva[2], after.hsva[2], target.hsva[2]),
            );
        }
        Some(channel) => {
            let initial = before.value(channel);
            let current = after.value(channel);
            let baseline = target.value(channel);
            if current == initial {
                return target;
            }
            let value = match channel {
                Channel::H => (baseline + (current - initial)).rem_euclid(1.),
                Channel::S | Channel::V => apply_channel_ratio(initial, current, baseline),
                _ if initial > 0. => baseline * (current / initial),
                _ => baseline + current - initial,
            };
            target.change(channel, value);
        }
    }
    target
}

/// A window-local registry and edit coordinator. Use one entity per window.
#[derive(Default)]
pub struct SelectionContext {
    entries: Vec<Registration>,
    ordered: OrderedSelection,
    batch: Option<Batch>,
    active: Option<(ParamId, EditSessionId)>,
    pending: Vec<(EditSessionId, ParamSnapshot)>,
    last_session: u64,
}

impl EventEmitter<SelectionEditEvent> for SelectionContext {}

impl SelectionContext {
    fn register(
        &mut self,
        id: ParamId,
        kind: SelectionKind,
        read: impl Fn(&App) -> ParamValue + 'static,
        settle: Rc<Settle>,
    ) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.kind = kind;
            entry.read = Box::new(read);
            entry.settle = settle;
        } else {
            self.entries.push(Registration {
                id,
                kind,
                read: Box::new(read),
                settle,
                rect: None,
                hue: 0.,
            });
        }
    }

    /// Returns false while the widget participates in an edit. Cancel the source first.
    pub fn unregister(&mut self, id: ParamId, cx: &mut Context<Self>) -> bool {
        if self.active_source() == Some(id)
            || self
                .batch
                .as_ref()
                .is_some_and(|batch| batch.targets.iter().any(|target| target.id == id))
        {
            return false;
        }
        self.ordered.remove(id);
        self.entries.retain(|entry| entry.id != id);
        cx.notify();
        true
    }

    pub fn selected(&self) -> &[ParamId] {
        self.ordered.as_slice()
    }

    pub fn active_source(&self) -> Option<ParamId> {
        self.active.map(|(source, _)| source)
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.ordered.clear();
        cx.notify();
    }

    fn select(&mut self, id: ParamId, modifiers: Modifiers) {
        if !self.entries.iter().any(|entry| entry.id == id) {
            return;
        }
        if modifiers.shift {
            let rects: Vec<_> = self
                .entries
                .iter()
                .filter_map(|entry| entry.rect.map(|rect| (entry.id, rect)))
                .collect();
            self.ordered.select_range(&rects, id);
        } else if modifiers.control || modifiers.platform {
            if !self.ordered.remove(id) {
                self.ordered.select(id);
            }
        } else if !self.selected().contains(&id) {
            self.ordered.clear();
            self.ordered.select(id);
        }
    }

    fn compatible_selection(&self, id: ParamId) -> bool {
        let Some(source) = self.entries.iter().find(|entry| entry.id == id) else {
            return false;
        };
        self.selected().contains(&id)
            && self.entries.iter().any(|entry| {
                entry.id != id
                    && discriminant(&source.kind) == discriminant(&entry.kind)
                    && self.selected().contains(&entry.id)
            })
    }

    fn begin(
        &mut self,
        id: ParamId,
        local: EditSessionId,
        before: &[ParamSnapshot],
        cx: &mut Context<Self>,
    ) {
        if self.batch.is_some() || !self.selected().contains(&id) {
            return;
        }
        let Some(snapshot) = before.iter().find(|item| item.id == id) else {
            return;
        };
        let targets = self.capture(id, &snapshot.value, |entry| (entry.read)(cx));
        if targets.len() < 2 {
            return;
        }
        self.last_session = self.last_session.wrapping_add(1).max(1);
        let batch = Batch {
            id: EditSessionId::from_u64(self.last_session),
            source: id,
            local,
            targets,
            color_basis: None,
            valid: true,
        };
        cx.emit(SelectionEditEvent::Begin {
            session: batch.id,
            source: id,
            before: batch.before(),
        });
        self.batch = Some(batch);
    }

    fn pending_value(&self, id: ParamId) -> Option<&ParamValue> {
        self.pending
            .iter()
            .rev()
            .find(|(_, value)| value.id == id)
            .map(|(_, value)| &value.value)
    }

    fn capture(
        &self,
        id: ParamId,
        source_value: &ParamValue,
        read: impl Fn(&Registration) -> ParamValue,
    ) -> Vec<Target> {
        let Some(source) = self.entries.iter().find(|entry| entry.id == id) else {
            return Vec::new();
        };
        self.selected()
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, target)| {
                let entry = self.entries.iter().find(|entry| entry.id == target)?;
                if discriminant(&source.kind) != discriminant(&entry.kind) {
                    return None;
                }
                let value = if target == id {
                    source_value.clone()
                } else {
                    self.pending_value(target)
                        .cloned()
                        .unwrap_or_else(|| read(entry))
                };
                Some(Target::new(
                    target,
                    index,
                    entry.kind.clone(),
                    value,
                    entry.hue,
                ))
            })
            .collect()
    }

    fn preview(&mut self, intent: Intent<'_>, cx: &mut Context<Self>) {
        if let Some(batch) = &mut self.batch
            && let Some(event) = batch.update(intent)
        {
            cx.emit(event);
        }
    }

    fn finish(&mut self, commit: bool, cx: &mut Context<Self>) {
        let Some(batch) = self.batch.take() else {
            return;
        };
        let terminal = batch.terminal(commit);
        let values = match &terminal {
            SelectionEditEvent::Commit { after, .. } => after,
            SelectionEditEvent::Cancel { before, .. } => before,
            _ => unreachable!(),
        };
        // The next gesture can start before subscribers receive this terminal event.
        self.pending
            .extend(values.iter().cloned().map(|value| (batch.id, value)));
        if commit && batch.valid {
            for target in &batch.targets {
                if let Some(color) = target.color
                    && let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == target.id)
                {
                    entry.hue = color.hsva[0];
                }
            }
        }
        cx.emit(terminal);
        let id = batch.id;
        let selection = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = selection.update(cx, |this, _| {
                this.pending.retain(|(session, _)| *session != id)
            });
        });
    }
}

#[derive(Clone)]
pub(crate) struct SelectionLink {
    context: Entity<SelectionContext>,
    id: ParamId,
}

impl SelectionLink {
    pub(crate) fn register<T: 'static>(
        context: Entity<SelectionContext>,
        id: ParamId,
        kind: SelectionKind,
        read: impl Fn(&App) -> ParamValue + 'static,
        settle: fn(&mut T, &mut Window, &mut Context<T>),
        cx: &mut Context<T>,
    ) -> Self {
        let widget = cx.weak_entity();
        let settle = Rc::new(move |window: &mut Window, cx: &mut App| {
            let _ = widget.update(cx, |widget, cx| settle(widget, window, cx));
        });
        context.update(cx, |this, _| this.register(id, kind, read, settle));
        Self { context, id }
    }

    pub(crate) fn can_batch(&self, cx: &App) -> bool {
        self.context.read(cx).compatible_selection(self.id)
    }

    pub(crate) fn reader<T: 'static>(
        &self,
        read: Rc<dyn Fn(&App) -> T>,
        extract: fn(&ParamValue) -> Option<T>,
    ) -> Rc<dyn Fn(&App) -> T> {
        let link = self.clone();
        Rc::new(move |cx| {
            link.context
                .read(cx)
                .pending_value(link.id)
                .and_then(extract)
                .unwrap_or_else(|| read(cx))
        })
    }

    pub(crate) fn in_batch(&self, cx: &App) -> bool {
        self.context
            .read(cx)
            .batch
            .as_ref()
            .is_some_and(|batch| batch.targets.iter().any(|target| target.id == self.id))
    }

    pub(crate) fn index(&self, cx: &App) -> usize {
        self.context
            .read(cx)
            .selected()
            .iter()
            .position(|id| *id == self.id)
            .unwrap_or(0)
    }

    pub(crate) fn invalid(&self, cx: &App) -> bool {
        self.context
            .read(cx)
            .batch
            .as_ref()
            .is_some_and(|batch| batch.source == self.id && !batch.valid)
    }

    pub(crate) fn hue(&self, cx: &App) -> Option<f32> {
        let context = self.context.read(cx);
        if let Some(color) = context
            .batch
            .as_ref()
            .and_then(|batch| batch.targets.iter().find(|target| target.id == self.id))
            .and_then(|target| target.color)
        {
            return Some(color.hsva[0]);
        }
        context
            .entries
            .iter()
            .find(|entry| entry.id == self.id)
            .map(|entry| entry.hue)
    }

    pub(crate) fn remember_hue(&self, hue: f32, cx: &mut App) {
        self.context.update(cx, |this, _| {
            if let Some(entry) = this.entries.iter_mut().find(|entry| entry.id == self.id) {
                entry.hue = hue;
            }
        });
    }
}

pub(crate) fn route<T: EventEmitter<EditEvent> + 'static>(
    link: Option<&SelectionLink>,
    events: impl Iterator<Item = EditEvent>,
    mut intent: Option<Intent<'_>>,
    cx: &mut Context<T>,
) {
    let Some(link) = link else {
        for event in events {
            cx.emit(event);
        }
        return;
    };
    let legacy = link.context.update(cx, |this, cx| {
        let mut legacy = Vec::new();
        for event in events {
            if let EditEvent::Begin {
                session, targets, ..
            } = &event
            {
                this.active = Some((link.id, *session));
                this.begin(link.id, *session, targets, cx);
            }
            if matches!(event, EditEvent::Commit { .. } | EditEvent::Cancel { .. })
                && this.active == Some((link.id, event.session()))
            {
                this.active = None;
            }
            let is_group = this
                .batch
                .as_ref()
                .is_some_and(|batch| batch.source == link.id && batch.local == event.session());
            if !is_group {
                legacy.push(event);
                continue;
            }
            match event {
                EditEvent::Update { .. } => {
                    if let Some(intent) = intent.take() {
                        this.preview(intent, cx);
                    } else if let Some(batch) = &mut this.batch {
                        batch.valid = false;
                        debug_assert!(false, "multi-target update requires a typed widget intent");
                    }
                }
                EditEvent::Commit { .. } => {
                    if let Some(intent) = intent.take() {
                        this.preview(intent, cx);
                    }
                    this.finish(true, cx);
                }
                EditEvent::Cancel { .. } => this.finish(false, cx),
                EditEvent::Begin { .. } => {}
            }
        }
        // Raw intent matters even if the source is clamped or x+i leaves its value unchanged.
        if let Some(intent) = intent
            && this
                .batch
                .as_ref()
                .is_some_and(|batch| batch.source == link.id)
        {
            this.preview(intent, cx);
        }
        legacy
    });
    for event in legacy {
        cx.emit(event);
    }
}

/// Marks and tracks a registered input's logical window bounds. Modifier-clicks
/// select without editing; a plain click on an already selected widget edits the group.
pub fn selectable(
    selection: Entity<SelectionContext>,
    id: ParamId,
    palette: NumberPalette,
    child: impl IntoElement,
) -> impl IntoElement {
    let selection = selection.downgrade();
    div().relative().w_full().child(child).child(
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox, window, cx| {
                let Some(view) = selection.upgrade() else {
                    return;
                };
                let selected = view.read(cx).selected();
                if selected.contains(&id) {
                    let anchor = selected.last() == Some(&id);
                    window.paint_quad(quad(
                        bounds.inset(px(-1.)),
                        RADIUS,
                        palette.focus.opacity(0.),
                        px(if anchor { 2. } else { 1. }),
                        palette.focus.opacity(if anchor { 1. } else { 0.56 }),
                        gpui::BorderStyle::Solid,
                    ));
                }
                view.update(cx, |this, _| {
                    if let Some(entry) = this.entries.iter_mut().find(|entry| entry.id == id) {
                        entry.rect = Some(SelectionRect {
                            min: [bounds.left().into(), bounds.top().into()],
                            max: [bounds.right().into(), bounds.bottom().into()],
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || event.button != MouseButton::Left
                        || !hitbox.id.is_hovered(window)
                    {
                        return;
                    }
                    let Some(context) = selection.upgrade() else {
                        return;
                    };
                    if !context.read(cx).entries.iter().any(|entry| entry.id == id) {
                        return;
                    }
                    let modifier = event.modifiers.control
                        || event.modifiers.platform
                        || event.modifiers.shift;
                    if let Some(source) = context.read(cx).active_source()
                        && (modifier || source != id)
                        && let Some(settle) = context
                            .read(cx)
                            .entries
                            .iter()
                            .find(|entry| entry.id == source)
                            .map(|entry| entry.settle.clone())
                    {
                        settle(window, cx);
                    }
                    context.update(cx, |this, cx| {
                        this.select(id, event.modifiers);
                        cx.notify();
                    });
                    window.refresh();
                    if modifier {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::NumberSnap;
    use tweeq_core::hsva_to_rgba;

    const A: ParamId = ParamId::from_static("A");
    const B: ParamId = ParamId::from_static("B");
    const C: ParamId = ParamId::from_static("C");
    const D: ParamId = ParamId::from_static("D");

    fn register(context: &mut SelectionContext, id: ParamId, kind: SelectionKind, x: f32, y: f32) {
        context.register(id, kind, |_| unreachable!(), Rc::new(|_, _| {}));
        context.entries.last_mut().unwrap().rect = Some(SelectionRect {
            min: [x, y],
            max: [x + 20., y + 10.],
        });
    }

    fn batch(targets: Vec<Target>) -> Batch {
        Batch {
            id: EditSessionId::from_u64(1),
            source: A,
            local: EditSessionId::from_u64(7),
            targets,
            color_basis: None,
            valid: true,
        }
    }

    fn numbers(batch: &Batch) -> Vec<f64> {
        batch
            .current()
            .into_iter()
            .map(|item| match item.value {
                ParamValue::Number(value) => value,
                _ => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn ctrl_command_and_shift_use_window_rectangles_and_projection() {
        let mut context = SelectionContext::default();
        // Register out of geometric order; D lies left of and outside the range.
        for (id, x, y) in [(C, 80., 60.), (D, -25., 30.), (B, 80., 0.), (A, 0., 0.)] {
            register(&mut context, id, SelectionKind::Boolean, x, y);
        }
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        let command = Modifiers {
            platform: true,
            ..Default::default()
        };
        context.select(D, ctrl);
        context.select(A, command);
        context.select(
            C,
            Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        assert_eq!(context.selected(), &[D, A, B, C]);
        context.select(B, ctrl);
        assert_eq!(context.selected(), &[D, A, C]);
        context.select(A, Modifiers::default());
        assert_eq!(context.selected(), &[D, A, C]);
    }

    #[test]
    fn mixed_expression_uses_original_x_full_order_i_and_atomic_validation() {
        let mut context = SelectionContext::default();
        let number = SelectionKind::Number(NumberConstraints::default());
        for (id, kind) in [
            (A, number.clone()),
            (B, SelectionKind::Boolean),
            (C, number),
        ] {
            register(&mut context, id, kind, 0., 0.);
            context.select(
                id,
                Modifiers {
                    control: true,
                    ..Default::default()
                },
            );
        }
        let mut batch = batch(context.capture(A, &ParamValue::Number(10.), |entry| {
            assert_eq!(entry.id, C);
            ParamValue::Number(20.)
        }));
        let initial = batch.before();
        assert!(batch.update(Intent::Expression("x*2+i")).is_some());
        assert_eq!(numbers(&batch), [20., 42.]);
        assert!(batch.update(Intent::Expression("x+1")).is_some());
        assert_eq!(numbers(&batch), [11., 21.]);
        for expression in ["x/0", "1/(2-i)"] {
            assert!(batch.update(Intent::Expression(expression)).is_none());
            assert_eq!(numbers(&batch), [11., 21.]);
            assert_eq!(
                batch.terminal(true),
                SelectionEditEvent::Cancel {
                    session: batch.id,
                    before: initial.clone()
                }
            );
        }
        assert!(batch.update(Intent::Expression("x+i")).is_some());
        assert_eq!(numbers(&batch), [10., 22.]); // Source value alone would deduplicate.
        assert_eq!(
            batch.terminal(false),
            SelectionEditEvent::Cancel {
                session: batch.id,
                before: initial
            }
        );
    }

    #[test]
    fn relative_and_absolute_motion_validate_each_target_independently() {
        let first = NumberConstraints {
            max: Some(15.),
            ..Default::default()
        };
        let second = NumberConstraints {
            step: Some(5.),
            ..Default::default()
        };
        let mut batch = batch(vec![
            Target::new(
                A,
                0,
                SelectionKind::Number(first),
                ParamValue::Number(15.),
                0.,
            ),
            Target::new(
                C,
                2,
                SelectionKind::Number(second),
                ParamValue::Number(20.),
                0.,
            ),
        ]);
        batch.update(Intent::Motion(NumberMotion {
            absolute: None,
            delta: 8.,
            snap: NumberSnap::None,
        }));
        assert_eq!(numbers(&batch), [15., 30.]);
        batch.update(Intent::Motion(NumberMotion {
            absolute: Some(23.),
            delta: 0.,
            snap: NumberSnap::None,
        }));
        assert_eq!(numbers(&batch), [15., 25.]);
        assert!(matches!(
            batch.terminal(true),
            SelectionEditEvent::Commit { .. }
        ));
    }

    #[test]
    fn color_rebases_saturation_to_value_without_replacing_cancel_snapshots() {
        let (a, b) = (
            hsva_to_rgba([0.95, 0.25, 0.8, 1.]),
            hsva_to_rgba([0.98, 0.5, 0.6, 0.5]),
        );
        let mut batch = batch(vec![
            Target::new(
                A,
                0,
                SelectionKind::Color { alpha: true },
                ParamValue::Color(a),
                0.,
            ),
            Target::new(
                C,
                1,
                SelectionKind::Color { alpha: true },
                ParamValue::Color(b),
                0.,
            ),
        ]);
        let initial = batch.before();
        let mut sample = Sample::new(a, 0.);
        let mut step = |mode, value| {
            let before = sample;
            sample.change(mode, value);
            batch.update(Intent::ColorDrag {
                mode: Some(mode),
                before,
                after: sample,
            });
            batch.targets[1].color.unwrap()
        };
        assert!((step(Channel::S, 0.5).hsva[1] - 2. / 3.).abs() < 1e-6);
        let value = step(Channel::V, 0.4);
        assert!((value.hsva[1] - 2. / 3.).abs() < 1e-6);
        assert!((value.hsva[2] - 0.3).abs() < 1e-6);
        let hue = step(Channel::H, 0.05);
        assert!((hue.hsva[0] - 0.08).abs() < 1e-6);
        assert_eq!(hue.hsva[3], 0.5);
        let gray = step(Channel::S, 0.);
        assert!((gray.hsva[0] - hue.hsva[0]).abs() < 1e-6);
        assert_eq!(gray.hsva[1], 0.);
        assert_eq!(
            batch.terminal(false),
            SelectionEditEvent::Cancel {
                session: batch.id,
                before: initial
            }
        );
    }

    #[test]
    fn boolean_toggle_is_per_target_and_string_validators_are_atomic() {
        let mut booleans = batch(vec![
            Target::new(A, 0, SelectionKind::Boolean, ParamValue::Boolean(false), 0.),
            Target::new(C, 2, SelectionKind::Boolean, ParamValue::Boolean(true), 0.),
        ]);
        booleans.update(Intent::Boolean(None));
        assert_eq!(booleans.targets[0].current, ParamValue::Boolean(true));
        assert_eq!(booleans.targets[1].current, ParamValue::Boolean(false));
        booleans.update(Intent::Boolean(Some(false)));
        assert!(
            booleans
                .targets
                .iter()
                .all(|target| target.current == ParamValue::Boolean(false))
        );
        let mut strings = batch(vec![
            Target::new(
                A,
                0,
                SelectionKind::String(Rc::new(|_| true)),
                ParamValue::String("A".into()),
                0.,
            ),
            Target::new(
                C,
                1,
                SelectionKind::String(Rc::new(|text| text.len() < 4)),
                ParamValue::String("B".into()),
                0.,
            ),
        ]);
        assert!(strings.update(Intent::String("AB")).is_some());
        assert!(strings.update(Intent::String("ABCD")).is_none());
        assert!(
            strings
                .targets
                .iter()
                .all(|target| target.current == ParamValue::String("AB".into()))
        );
        assert!(matches!(
            strings.terminal(true),
            SelectionEditEvent::Cancel { .. }
        ));
    }
}

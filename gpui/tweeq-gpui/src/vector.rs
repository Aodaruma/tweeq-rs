use std::{cell::Cell, fmt, rc::Rc};

use gpui::{
    App, AppContext as _, Bounds, Context, CursorStyle, DispatchPhase, Entity, EventEmitter,
    FocusHandle, Focusable, HitboxBehavior, HitboxId, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, SharedString, Subscription, Window,
    canvas, div, point, prelude::*, px,
};
use tweeq_core::{
    EditEvent, EditOperation, EditSessionId, NumberConstraints, ParamId, ParamValue, SizeAxis,
    linked_size,
};

use crate::{
    GroupAxis, GroupPosition, Number, NumberPalette, StyleProfile,
    capture::DragCapture,
    edit::validated,
    input_group,
    motion::{Curve, Tween},
    relative_motion::{DragKeys, DragSample},
    translate::{OverlayFrame, TranslateKeys, overlay, paint_grid_icon, translated},
};

/// A vector with the same fixed 2–4 dimensional representation as `ParamValue::Vector`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorValue {
    value: [f64; 4],
    dimensions: u8,
}

/// The supplied number of components is outside the supported range (2 through 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VectorDimensionsError(pub usize);

impl fmt::Display for VectorDimensionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "expected 2 to 4 vector components, got {}", self.0)
    }
}

impl std::error::Error for VectorDimensionsError {}

fn dimensions(len: usize) -> Result<u8, VectorDimensionsError> {
    if (2..=4).contains(&len) {
        Ok(len as u8)
    } else {
        Err(VectorDimensionsError(len))
    }
}

impl VectorValue {
    pub const fn pair([x, y]: [f64; 2]) -> Self {
        Self {
            value: [x, y, 0., 0.],
            dimensions: 2,
        }
    }

    pub fn as_slice(&self) -> &[f64] {
        &self.value[..usize::from(self.dimensions)]
    }

    fn first_pair(self) -> [f64; 2] {
        [self.value[0], self.value[1]]
    }
}

impl TryFrom<&[f64]> for VectorValue {
    type Error = VectorDimensionsError;

    fn try_from(values: &[f64]) -> Result<Self, Self::Error> {
        let dimensions = dimensions(values.len())?;
        let mut value = [0.; 4];
        value[..values.len()].copy_from_slice(values);
        Ok(Self { value, dimensions })
    }
}

impl<const N: usize> TryFrom<[f64; N]> for VectorValue {
    type Error = VectorDimensionsError;

    fn try_from(value: [f64; N]) -> Result<Self, Self::Error> {
        Self::try_from(value.as_slice())
    }
}

impl From<VectorValue> for ParamValue {
    fn from(value: VectorValue) -> Self {
        Self::Vector {
            value: value.value,
            dimensions: value.dimensions,
        }
    }
}

/// Exact, whole-vector previews. Subscribe to the parent; each gesture or field
/// edit produces one session regardless of the number of components it changes.
#[derive(Clone, Debug, PartialEq)]
pub enum VectorEditEvent {
    Begin {
        session: EditSessionId,
        source: ParamId,
        before: VectorValue,
    },
    Preview {
        session: EditSessionId,
        value: VectorValue,
    },
    Commit {
        session: EditSessionId,
    },
    Cancel {
        session: EditSessionId,
    },
}

#[derive(Clone)]
pub struct VectorComponent {
    label: SharedString,
    constraints: NumberConstraints,
    icon: Option<SharedString>,
}

impl VectorComponent {
    pub fn new(label: impl Into<SharedString>, constraints: NumberConstraints) -> Self {
        Self {
            label: label.into(),
            constraints,
            icon: None,
        }
    }

    pub fn with_icon(mut self, glyph: impl Into<SharedString>) -> Self {
        self.icon = Some(glyph.into());
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Axis(usize, EditSessionId),
    Drag,
}

struct Active {
    owner: Owner,
    session: EditSessionId,
    before: VectorValue,
    current: VectorValue,
    linked: bool,
}

#[derive(Default)]
struct CompoundEdit {
    last: u64,
    active: Option<Active>,
}

impl CompoundEdit {
    fn begin(
        &mut self,
        source: ParamId,
        owner: Owner,
        before: VectorValue,
        linked: bool,
    ) -> Option<VectorEditEvent> {
        if self.active.is_some() || before.as_slice().iter().any(|value| !value.is_finite()) {
            return None;
        }
        self.last = self.last.wrapping_add(1).max(1);
        let session = EditSessionId::from_u64(self.last);
        self.active = Some(Active {
            owner,
            session,
            before,
            current: before,
            linked,
        });
        Some(VectorEditEvent::Begin {
            session,
            source,
            before,
        })
    }

    fn preview(&mut self, value: VectorValue) -> Option<VectorEditEvent> {
        let edit = self.active.as_mut()?;
        if value == edit.current || value.as_slice().iter().any(|value| !value.is_finite()) {
            return None;
        }
        edit.current = value;
        Some(VectorEditEvent::Preview {
            session: edit.session,
            value,
        })
    }

    fn finish(&mut self, commit: bool) -> Option<(VectorEditEvent, VectorValue)> {
        let edit = self.active.take()?;
        Some(if commit {
            (
                VectorEditEvent::Commit {
                    session: edit.session,
                },
                edit.current,
            )
        } else {
            (
                VectorEditEvent::Cancel {
                    session: edit.session,
                },
                edit.before,
            )
        })
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Vec,
    Translate,
    Position,
    Size,
}

struct Drag {
    capture: DragCapture,
    anchor: Bounds<Pixels>,
    last: Point<Pixels>,
    keys: TranslateKeys,
}

type ReadVector = dyn Fn(&App) -> VectorValue;

/// An InputVec or related compound control. The host owns the value and its history.
pub struct VectorInput {
    id: ParamId,
    dimensions: u8,
    kind: Kind,
    fields: Vec<Entity<Number>>,
    constraints: Vec<NumberConstraints>,
    read: Rc<ReadVector>,
    working: Rc<Cell<Option<VectorValue>>>,
    edit: CompoundEdit,
    linked: bool,
    palette: NumberPalette,
    focus: FocusHandle,
    drag_focus: FocusHandle,
    drag: Option<Drag>,
    drag_overlay: Option<OverlayFrame>,
    overlay_reveal: Tween<f32>,
    grid_zoom: Tween<f32>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for VectorInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<VectorEditEvent> for VectorInput {}

impl VectorInput {
    /// Creates an InputVec with two through four fields. `read` must supply the same number
    /// of components as the configuration. Mismatched and non-finite values cannot be edited.
    pub fn new(
        id: ParamId,
        components: impl IntoIterator<Item = VectorComponent>,
        read: impl Fn(&App) -> VectorValue + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Self, VectorDimensionsError> {
        let components: Vec<_> = components.into_iter().collect();
        let dimensions = dimensions(components.len())?;
        Ok(Self::build(
            id,
            dimensions,
            Kind::Vec,
            components,
            Rc::new(read),
            window,
            cx,
        ))
    }

    pub fn size(
        id: ParamId,
        constraints: [NumberConstraints; 2],
        read: impl Fn(&App) -> [f64; 2] + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let components = ["Width", "Height"]
            .into_iter()
            .zip(["↔", "↕"])
            .zip(constraints)
            .map(|((label, icon), constraints)| {
                VectorComponent::new(label, constraints).with_icon(icon)
            })
            .collect();
        Self::build(
            id,
            2,
            Kind::Size,
            components,
            Rc::new(move |cx| VectorValue::pair(read(cx))),
            window,
            cx,
        )
    }

    /// A 24px two-axis translation handle. Dragging applies per-axis bounds;
    /// `step` is used only by the Number fields in `position`.
    pub fn translate(
        id: ParamId,
        constraints: [NumberConstraints; 2],
        read: impl Fn(&App) -> [f64; 2] + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::position_or_translate(id, Kind::Translate, constraints, read, window, cx)
    }

    /// A Translate handle and X/Y Number fields editing the same value.
    pub fn position(
        id: ParamId,
        constraints: [NumberConstraints; 2],
        read: impl Fn(&App) -> [f64; 2] + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::position_or_translate(id, Kind::Position, constraints, read, window, cx)
    }

    fn position_or_translate(
        id: ParamId,
        kind: Kind,
        constraints: [NumberConstraints; 2],
        read: impl Fn(&App) -> [f64; 2] + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let components = ["X", "Y"]
            .into_iter()
            .zip(constraints)
            .map(|(axis, constraints)| VectorComponent::new(axis, constraints).with_icon(axis))
            .collect();
        Self::build(
            id,
            2,
            kind,
            components,
            Rc::new(move |cx| VectorValue::pair(read(cx))),
            window,
            cx,
        )
    }

    fn build(
        id: ParamId,
        dimensions: u8,
        kind: Kind,
        components: Vec<VectorComponent>,
        read: Rc<ReadVector>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let working: Rc<Cell<Option<VectorValue>>> = Rc::default();
        let focus = cx.focus_handle();
        let drag_focus = cx.focus_handle().tab_stop(true);
        let constraints = components
            .iter()
            .map(|component| component.constraints)
            .collect();
        let count = components.len();
        let mut fields = Vec::with_capacity(count);
        let mut subscriptions = Vec::with_capacity(count + 1);
        for (i, component) in components
            .into_iter()
            .enumerate()
            .filter(|_| !matches!(kind, Kind::Translate))
        {
            let working = working.clone();
            let read = read.clone();
            let view = cx.new(|cx| {
                let mut field = Number::new(
                    id,
                    component.label,
                    component.constraints,
                    move |cx| {
                        let value = working.get().unwrap_or_else(|| read(cx));
                        if value.dimensions == dimensions {
                            value.value[i]
                        } else {
                            f64::NAN
                        }
                    },
                    window,
                    cx,
                )
                .with_position(if i == 0 {
                    GroupPosition::Leading(GroupAxis::Horizontal)
                } else if i + 1 == count {
                    GroupPosition::Trailing(GroupAxis::Horizontal)
                } else {
                    GroupPosition::Middle
                });
                if let Some(icon) = component.icon {
                    field = field.with_leading_icon(icon);
                }
                if matches!(kind, Kind::Size) {
                    field = if i == 0 {
                        field.with_inner_padding(px(0.), px(9.))
                    } else {
                        field.with_inner_padding(px(9.), px(0.))
                    };
                }
                field
            });
            subscriptions.push(
                cx.subscribe_in(&view, window, move |this, _, event, _, cx| {
                    this.axis_event(i, event, cx);
                }),
            );
            fields.push(view);
        }
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
        }));
        Self {
            id,
            dimensions,
            kind,
            fields,
            constraints,
            read,
            working,
            edit: CompoundEdit::default(),
            linked: matches!(kind, Kind::Size),
            palette: NumberPalette::default(),
            focus,
            drag_focus,
            drag: None,
            drag_overlay: None,
            overlay_reveal: Tween::default(),
            grid_zoom: Tween::default(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        for field in &self.fields {
            field.update(cx, |field, cx| field.set_palette(palette, cx));
        }
        cx.notify();
    }

    /// Cancel before externally replacing the host value.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            drag.capture.release(window);
        }
        for field in &self.fields {
            field.update(cx, |field, cx| field.cancel(window, cx));
        }
        self.finish(false, cx);
        cx.notify();
    }

    fn window_closed(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.finish(false, cx);
        }
    }

    fn begin(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let before = self.working.get().unwrap_or_else(|| (self.read)(cx));
        if before.dimensions == self.dimensions
            && let Some(event) = self.edit.begin(self.id, owner, before, self.linked)
        {
            self.working.set(Some(before));
            cx.emit(event);
        }
    }

    fn preview(&mut self, value: VectorValue, cx: &mut Context<Self>) {
        if let Some(event) = self.edit.preview(value) {
            self.working.set(Some(value));
            cx.emit(event);
            self.refresh(cx);
        }
    }

    fn finish(&mut self, commit: bool, cx: &mut Context<Self>) {
        if let Some((event, final_value)) = self.edit.finish(commit) {
            self.working.set(Some(final_value));
            cx.emit(event);
            self.refresh(cx);
            let last = self.edit.last;
            let this = cx.weak_entity();
            // A following field may begin before the host receives the terminal event.
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, _| {
                    if this.edit.active.is_none() && this.edit.last == last {
                        this.working.set(None);
                    }
                });
            });
        }
    }

    fn refresh(&self, cx: &mut Context<Self>) {
        for field in &self.fields {
            field.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    fn axis_event(&mut self, axis: usize, event: &EditEvent, cx: &mut Context<Self>) {
        let owner = Owner::Axis(axis, event.session());
        if matches!(event, EditEvent::Begin { .. }) {
            self.finish(false, cx);
            self.begin(owner, cx);
        }
        let Some(edit) = self.edit.active.as_ref().filter(|edit| edit.owner == owner) else {
            return;
        };
        match event {
            EditEvent::Update {
                operation: EditOperation::SetNumber(value),
                ..
            } => {
                self.preview(axis_value(edit, axis, *value, &self.constraints), cx);
            }
            EditEvent::Commit { .. } => self.finish(true, cx),
            EditEvent::Cancel { .. } => self.finish(false, cx),
            _ => {}
        }
    }

    fn drag_down(
        &mut self,
        event: &MouseDownEvent,
        bounds: Bounds<Pixels>,
        hitbox: HitboxId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag.is_none()
            && let Some(capture) = DragCapture::begin_relative(
                hitbox,
                event.position,
                window,
                cx,
                Self::cancel,
                (Self::sample, Self::window_closed),
            )
        {
            window.focus(&self.drag_focus, cx);
            self.drag = Some(Drag {
                capture,
                anchor: bounds,
                last: event.position,
                keys: TranslateKeys::read(event.modifiers, DragKeys::default()),
            });
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn sample(&mut self, sample: DragSample, cx: &mut Context<Self>) {
        let DragSample {
            position,
            modifiers,
            keys,
        } = sample;
        let Some(drag) = &mut self.drag else { return };
        let movement = position - drag.last;
        drag.last = position;
        let keys = TranslateKeys::read(modifiers, keys);
        drag.keys = keys;
        if movement == point(px(0.), px(0.)) {
            return;
        }
        if self.edit.active.is_none() {
            self.begin(Owner::Drag, cx);
        }
        if let Some(edit) = self
            .edit
            .active
            .as_ref()
            .filter(|edit| edit.owner == Owner::Drag)
        {
            let motion = [f32::from(movement.x).into(), f32::from(movement.y).into()];
            let next = translated(edit.current.first_pair(), motion, keys, &self.constraints);
            self.preview(VectorValue::pair(next), cx);
        }
        cx.notify();
    }

    fn refresh_drag_keys(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        for motion in drag.capture.pending_motion() {
            self.sample(motion, cx);
        }
        self.drag.as_mut().unwrap().keys = TranslateKeys::read(modifiers, DragKeys::default());
        cx.notify();
    }

    fn translate_button(
        &self,
        style: &StyleProfile,
        themed: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = cx.weak_entity();
        let color = style.colors.on_primary;
        let ring = if themed { style.colors.ring } else { color };
        let hover = style.colors.primary_hover;
        div()
            .id("translate-handle")
            .debug_selector(|| "translate-handle".into())
            .track_focus(&self.drag_focus)
            .role(gpui::Role::Button)
            .aria_label("Translate")
            .aria_description("Drag to move. Hold X or Y to constrain the axis; Escape to cancel.")
            .size(style.metrics.button_height)
            .flex_none()
            .rounded(style.metrics.radius)
            .cursor(if self.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .bg(style.colors.primary)
            .border_1()
            .border_color(ring.opacity(0.))
            .focus(move |style| style.border_color(ring))
            .hover(move |style| style.bg(hover))
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, _| {
                        paint_grid_icon(bounds, window, color);
                        let down = view.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && hitbox.is_hovered(window)
                            {
                                let _ = down.update(cx, |this, cx| {
                                    this.drag_down(event, bounds, hitbox.id, window, cx)
                                });
                            }
                        });
                        let motion = view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let _ = motion.update(cx, |this, cx| {
                                if let Some(drag) = &this.drag {
                                    if drag.capture.accepts_move(event, window) {
                                        for motion in drag.capture.motion(
                                            event.position,
                                            event.modifiers,
                                            false,
                                        ) {
                                            this.sample(motion, cx);
                                        }
                                    } else {
                                        this.cancel(window, cx);
                                    }
                                    cx.stop_propagation();
                                }
                            });
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture || event.button != MouseButton::Left
                            {
                                return;
                            }
                            let _ = view.update(cx, |this, cx| {
                                let Some(drag) = &this.drag else {
                                    return;
                                };
                                if let Some(samples) = drag.capture.release_motion(event, window) {
                                    for motion in samples {
                                        this.sample(motion, cx);
                                    }
                                    this.drag.take().unwrap().capture.release(window);
                                    this.finish(true, cx);
                                    cx.notify();
                                } else {
                                    this.cancel(window, cx);
                                }
                                cx.stop_propagation();
                            });
                        });
                    },
                )
                .size_full(),
            )
    }
}

fn axis_value(
    edit: &Active,
    index: usize,
    value: f64,
    constraints: &[NumberConstraints],
) -> VectorValue {
    let mut next = edit.before;
    next.value[index] = value;
    if edit.linked {
        let axis = if index == 0 {
            SizeAxis::Width
        } else {
            SizeAxis::Height
        };
        let scaled = linked_size(edit.before.first_pair(), axis, value);
        let other = 1 - index;
        if scaled[other] != edit.before.value[other]
            && let Some(bounded) = validated(constraints[other], scaled[other])
        {
            next.value[other] = bounded;
        }
    }
    next
}

impl Render for VectorInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let themed = StyleProfile::active(window, cx).is_some();
        let group_gap = style.metrics.grouped_gap;
        let lock_width = if themed {
            style.metrics.input_padding + px(12.)
        } else {
            px(20.)
        };
        let selection = style.colors.selection;
        let ring = style.colors.ring;
        let fields = input_group(GroupAxis::Horizontal, self.fields.len(), |index, _| {
            div().flex_1().min_w_0().child(self.fields[index].clone())
        })
        .gap(group_gap)
        .flex_1();
        let movable = matches!(self.kind, Kind::Translate | Kind::Position);
        let overlay = if movable {
            let show = self.drag.is_some();
            let reveal =
                self.overlay_reveal
                    .scalar(u8::from(show) as f32, Curve::Hover, window, cx);
            // A click shows feedback immediately, without beginning a vector edit.
            if let Some(drag) = &self.drag {
                let zoom =
                    self.grid_zoom
                        .scalar(drag.keys.grid_scale(), Curve::GridZoom, window, cx);
                self.drag_overlay = Some(OverlayFrame {
                    anchor: drag.anchor,
                    value: self
                        .working
                        .get()
                        .unwrap_or_else(|| (self.read)(cx))
                        .first_pair(),
                    keys: drag.keys,
                    grid_scale: zoom,
                });
            } else {
                if reveal == 0. {
                    self.drag_overlay = None;
                }
                let zoom = self.drag_overlay.map_or(2., |frame| frame.grid_scale);
                self.grid_zoom = Tween::default();
                self.grid_zoom.scalar(zoom, Curve::GridZoom, window, cx);
            }
            self.drag_overlay.filter(|_| reveal > 0.).map(|frame| {
                overlay(
                    frame,
                    [self.constraints[0], self.constraints[1]],
                    palette,
                    &style,
                    reveal,
                )
            })
        } else {
            None
        };
        div()
            .id("vector-input")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .gap(if themed { group_gap * 2. } else { px(3.) })
            .when(!matches!(self.kind, Kind::Translate), |el| el.w_full())
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.drag.is_none() {
                    return;
                }
                if event.keystroke.key == "escape" {
                    this.cancel(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                } else if matches!(event.keystroke.key.as_str(), "x" | "y") {
                    this.refresh_drag_keys(event.keystroke.modifiers, cx);
                }
            }))
            .on_modifiers_changed(cx.listener(
                |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                    this.refresh_drag_keys(event.modifiers, cx);
                },
            ))
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "x" | "y") {
                    this.refresh_drag_keys(event.keystroke.modifiers, cx);
                }
            }))
            .children(movable.then(|| self.translate_button(&style, themed, cx)))
            .children((!self.fields.is_empty()).then_some(fields))
            .children(overlay)
            .children(matches!(self.kind, Kind::Size).then(|| {
                div()
                    .absolute()
                    .left(gpui::relative(0.5))
                    .top_0()
                    .ml(-lock_width / 2.)
                    .w(lock_width)
                    .h(style.metrics.input_height)
                    .id("size-link")
                    .occlude()
                    .role(gpui::Role::Switch)
                    .aria_label("Lock aspect ratio")
                    .aria_toggled(if self.linked {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .tab_index(0)
                    .rounded(style.metrics.radius)
                    .when(themed, |el| el.bg(style.colors.button))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(ring.opacity(0.))
                    .focus(move |style| style.bg(selection).border_color(ring))
                    .hover(move |style| style.bg(selection))
                    .child(chain_icon(
                        if self.linked {
                            ring
                        } else {
                            style.colors.muted
                        },
                        self.linked,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.linked = !this.linked;
                        cx.notify();
                    }))
            }))
    }
}

fn chain_icon(color: gpui::Hsla, linked: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let center = bounds.center();
            let at = |x, y| center + point(px(x), px(y));
            let mut icon = PathBuilder::stroke(px(1.4));
            icon.move_to(at(-1., -3.));
            icon.line_to(at(-4., -3.));
            icon.curve_to(at(-7., 0.), at(-7., -3.));
            icon.curve_to(at(-4., 3.), at(-7., 3.));
            icon.line_to(at(-1., 3.));
            icon.move_to(at(1., -3.));
            icon.line_to(at(4., -3.));
            icon.curve_to(at(7., 0.), at(7., -3.));
            icon.curve_to(at(4., 3.), at(7., 3.));
            icon.line_to(at(1., 3.));
            if linked {
                icon.move_to(at(-3., 0.));
                icon.line_to(at(3., 0.));
            } else {
                icon.move_to(at(-2., 5.));
                icon.line_to(at(2., -5.));
            }
            if let Ok(icon) = icon.build() {
                window.paint_path(icon, color);
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{edit::validated_expression, motion::frame};
    use gpui::{TestAppContext, VisualTestContext, WindowOptions};

    const ID: ParamId = ParamId::from_static("vector");

    struct DragHarness {
        control: Entity<VectorInput>,
        standalone: bool,
        clicks: usize,
    }

    impl Render for DragHarness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .relative()
                .p(px(48.))
                .when(self.standalone, |el| el.pl(px(8.)).pr_0())
                .child(
                    div()
                        .w(px(if self.standalone { 48. } else { 224. }))
                        .child(self.control.clone()),
                )
                .child(
                    div()
                        .id("above-drag-handle")
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(160.))
                        .h(px(48.))
                        .on_click(cx.listener(|this, _, _, _| this.clicks += 1)),
                )
        }
    }

    #[test]
    fn position_click_and_drag_share_an_input_transparent_animated_readout() {
        check_drag_overlay(false);
    }

    #[test]
    fn translate_uses_the_same_overlay_at_a_narrow_window_edge() {
        check_drag_overlay(true);
    }

    fn check_drag_overlay(standalone: bool) {
        let constraints = [
            NumberConstraints {
                max: Some(35.),
                ..Default::default()
            },
            NumberConstraints {
                min: Some(-20.),
                ..Default::default()
            },
        ];
        for kit in [false, true] {
            let cx = &TestAppContext::single();
            let mut profile = StyleProfile::tweeq(NumberPalette::default());
            if kit {
                profile.metrics.input_height = px(32.);
                profile.metrics.button_height = px(32.);
                profile.text_size = px(14.);
                profile.line_height = px(18.);
                profile.surface_shadow = Some(Vec::new());
                profile.colors.popover = gpui::rgb(0xefe1d5).into();
            }
            let readout_fill = profile.colors.popover;
            let (handle, root, control, events, _sub) = cx.update(|cx| {
                let handle = cx
                    .open_window(WindowOptions::default(), |window, cx| {
                        if kit {
                            StyleProfile::apply(window, cx, Some(profile));
                        }
                        let control = cx.new(|cx| {
                            let read = |_: &App| [24., -12.];
                            if standalone {
                                VectorInput::translate(ID, constraints, read, window, cx)
                            } else {
                                VectorInput::position(ID, constraints, read, window, cx)
                            }
                        });
                        cx.new(|_| DragHarness {
                            control,
                            standalone,
                            clicks: 0,
                        })
                    })
                    .unwrap();
                let root = handle.entity(cx).unwrap();
                let control = root.read(cx).control.clone();
                let events = cx.new(|_| Vec::new());
                let subscription = events.update(cx, |_, cx| {
                    cx.subscribe(&control, |events, _, event, _| events.push(event.clone()))
                });
                (handle, root, control, events, subscription)
            });
            let mut visual = VisualTestContext::from_window(handle.into(), cx);
            if standalone {
                visual.simulate_resize(gpui::size(px(120.), px(160.)));
            }
            visual.update(|window, cx| {
                window.activate_window();
                window.draw(cx).clear(cx);
            });
            visual.run_until_parked();
            let anchor = visual.debug_bounds("translate-handle").unwrap();
            let at = anchor.center();
            let press = |visual: &mut VisualTestContext| {
                visual.update(|window, cx| {
                    control.update(cx, |control, cx| {
                        window.focus(&control.drag_focus, cx);
                        control.drag = Some(Drag {
                            capture: DragCapture::simulated_release(
                                HitboxId::placeholder(),
                                None,
                                true,
                                window,
                            ),
                            anchor,
                            last: at,
                            keys: TranslateKeys {
                                axes: [true, true],
                                ..Default::default()
                            },
                        });
                        cx.notify();
                    })
                });
                visual.run_until_parked();
            };
            let dot = |visual: &mut VisualTestContext| {
                visual.update(|window, _| {
                    let scale = window.scale_factor();
                    window
                        .painted_quads()
                        .into_iter()
                        .find(|quad| {
                            let offset = quad.bounds.center() - at.scale(scale);
                            quad.background == NumberPalette::default().focus.into()
                                && offset.x.as_f32().abs() < 1.
                                && offset.y.as_f32().abs() < 1.
                                && quad.bounds.size.width <= px(4.).scale(scale)
                        })
                        .map(|quad| quad.bounds.size.width.as_f32() / scale)
                })
            };

            assert!(visual.debug_bounds("translate-readout").is_none());
            press(&mut visual);
            frame(&mut visual, 45);
            let growing = visual.debug_bounds("translate-readout").unwrap();
            let growing_dot = dot(&mut visual).unwrap();
            assert!(0. < growing_dot && growing_dot < 4.);
            frame(&mut visual, 106);
            let open = visual.debug_bounds("translate-readout").unwrap();
            assert!(open.size.width > growing.size.width && open.top() < growing.top());
            assert_eq!(dot(&mut visual), Some(4.));
            visual.update(|window, _| {
                let scale = window.scale_factor();
                let quads = window.painted_quads();
                let focus = NumberPalette::default().focus;
                let axis = quads
                    .iter()
                    .find(|quad| {
                        quad.background == focus.opacity(0.9).into()
                            && quad.bounds.size.width == px(300.).scale(scale)
                    })
                    .unwrap();
                let center_offset = axis.bounds.center() - at.scale(scale);
                assert!(center_offset.x.as_f32().abs() < 1. && center_offset.y.as_f32().abs() < 1.);
                let viewport = Bounds::new(Point::default(), window.viewport_size()).scale(scale);
                assert_eq!(axis.content_mask.bounds, viewport);
                assert!(axis.bounds.left() < viewport.left());
                if standalone {
                    assert!(axis.bounds.right() > viewport.right());
                }
                let limits: Vec<_> = quads
                    .iter()
                    .filter(|quad| quad.background == focus.opacity(0.25).into())
                    .map(|quad| quad.bounds)
                    .collect();
                for (position, vertical) in [(at.x + px(22.), true), (at.y - px(16.), false)] {
                    assert!(
                        limits.iter().any(|bounds| {
                            let coordinate = if vertical {
                                bounds.left()
                            } else {
                                bounds.top()
                            };
                            (coordinate - position.scale(scale)).as_f32().abs() < 1.
                        }),
                        "expected limit at {position:?}, got {limits:?}"
                    );
                }
                assert!(quads.iter().any(|quad| {
                    quad.background == readout_fill
                        && (quad.bounds.left() - open.left().scale(scale))
                            .as_f32()
                            .abs()
                            < 1.
                        && (quad.bounds.top() - open.top().scale(scale)).as_f32().abs() < 1.
                }));
            });
            visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
            assert!(cx.read(|cx| events.read(cx).is_empty()));
            frame(&mut visual, 50);
            let closing = visual.debug_bounds("translate-readout").unwrap();
            assert!(closing.size.width < open.size.width);
            let opacity = visual.update(|window, _| {
                window
                    .painted_quads()
                    .into_iter()
                    .find(|quad| {
                        let bounds = closing.scale(window.scale_factor());
                        let offset = quad.bounds.origin - bounds.origin;
                        offset.x.as_f32().abs() < 1.
                            && offset.y.as_f32().abs() < 1.
                            && (quad.bounds.size.width - bounds.size.width).as_f32().abs() < 1.
                    })
                    .unwrap()
                    .background
                    .as_solid()
                    .unwrap()
                    .a
            });
            assert!(opacity > 0. && opacity < 1.);
            visual.simulate_mouse_move(closing.center(), None, Modifiers::none());
            visual.simulate_click(closing.center(), Modifiers::none());
            assert_eq!(cx.read(|cx| root.read(cx).clicks), 1);

            press(&mut visual);
            let reopened = visual.debug_bounds("translate-readout").unwrap();
            assert!((reopened.size.width - closing.size.width).abs() <= px(2.));
            visual.update(|_, cx| {
                control.update(cx, |control, cx| {
                    control.sample(
                        DragSample::pointer(at + point(px(8.), px(1.)), Modifiers::none()),
                        cx,
                    )
                })
            });
            frame(&mut visual, 35);
            assert!(
                visual.debug_bounds("translate-readout").unwrap().size.width > reopened.size.width
            );
            visual.simulate_keystrokes("escape");
            frame(&mut visual, 151);
            assert!(visual.debug_bounds("translate-readout").is_none());
            assert!(dot(&mut visual).is_none());
            assert_eq!(frame(&mut visual, 16), 0);
            assert!(visual.update(|window, _| window.captured_hitbox().is_none()));

            press(&mut visual);
            let end = at + point(px(8.), px(-6.));
            visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
            visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
            assert!(matches!(
                cx.read(|cx| events.read(cx).clone()).as_slice(),
                [
                    VectorEditEvent::Begin { session: cancelled, .. },
                    VectorEditEvent::Preview { session: preview_cancelled, value: from_cancelled },
                    VectorEditEvent::Cancel { session: cancel },
                    VectorEditEvent::Begin { session: committed, .. },
                    VectorEditEvent::Preview { session: preview_committed, value: from_committed },
                    VectorEditEvent::Commit { session: commit },
                ] if cancelled == preview_cancelled && cancelled == cancel
                    && committed == preview_committed && committed == commit && cancelled != committed
                    && *from_cancelled == VectorValue::pair([32., -11.])
                    && *from_committed == VectorValue::pair([32., -18.])
            ));
        }
    }

    #[test]
    fn dimensions_are_checked_without_truncating_values() {
        for len in [0, 1, 5, 8] {
            assert_eq!(
                VectorValue::try_from(&[0.; 8][..len]),
                Err(VectorDimensionsError(len))
            );
        }
        for len in 2..=4 {
            let data = &[1., 2., 3., 4.][..len];
            let vector = VectorValue::try_from(data).unwrap();
            assert_eq!(vector.as_slice(), data);
        }
    }

    #[test]
    fn vector_field_uses_one_whole_value_transaction_and_can_cancel_only_once() {
        let start = VectorValue::try_from([1., 2., 3.]).unwrap();
        let owner = Owner::Axis(1, EditSessionId::from_u64(17));
        let mut compound = CompoundEdit::default();
        let session = EditSessionId::from_u64(1);
        assert_eq!(
            compound.begin(ID, owner, start, false),
            Some(VectorEditEvent::Begin {
                session,
                source: ID,
                before: start
            })
        );
        let constraints = [NumberConstraints {
            step: Some(0.1),
            ..Default::default()
        }; 3];
        let value = validated_expression("2.5", 2., 0, constraints[1]).unwrap();
        let next = axis_value(compound.active.as_ref().unwrap(), 1, value, &constraints);
        assert_eq!(next.as_slice(), [1., 2.5, 3.]);
        assert_eq!(
            compound.preview(next),
            Some(VectorEditEvent::Preview {
                session,
                value: next
            })
        );
        assert!(compound.preview(next).is_none());
        assert_eq!(
            compound.finish(true),
            Some((VectorEditEvent::Commit { session }, next))
        );
        assert!(compound.finish(false).is_none());

        compound.begin(ID, Owner::Drag, VectorValue::pair([24., -12.]), false);
        compound.preview(VectorValue::pair([34., -6.]));
        assert_eq!(
            compound.finish(false),
            Some((
                VectorEditEvent::Cancel {
                    session: EditSessionId::from_u64(2)
                },
                VectorValue::pair([24., -12.])
            ))
        );
        assert!(compound.finish(true).is_none());
    }

    #[test]
    fn size_uses_start_ratio_only_when_locked_and_preserves_other_axis_for_bad_scales() {
        let constraints = [NumberConstraints::default(); 2];
        let cases = [
            ([100., 250.], true, 0, 200., [200., 500.]),
            ([100., 250.], false, 1, 300., [100., 300.]),
            ([0., 250.], true, 0, 50., [50., 250.]),
            (
                [f64::MIN_POSITIVE, 250.],
                true,
                0,
                f64::MAX,
                [f64::MAX, 250.],
            ),
            ([1., f64::MAX], true, 0, 2., [2., f64::MAX]),
        ];
        for (start, linked, axis, scalar, expected) in cases {
            let mut compound = CompoundEdit::default();
            let owner = Owner::Axis(axis, EditSessionId::from_u64(5));
            let before = VectorValue::pair(start);
            compound.begin(ID, owner, before, linked);
            let prior = axis_value(compound.active.as_ref().unwrap(), axis, 123., &constraints);
            compound.preview(prior);
            let actual = axis_value(
                compound.active.as_ref().unwrap(),
                axis,
                scalar,
                &constraints,
            );
            assert_eq!(actual.first_pair(), expected);
            compound.preview(actual);
            assert_eq!(compound.finish(false).unwrap().1, before);
        }
    }
}

use std::{rc::Rc, time::Duration};

use gpui::{
    Animation, AnimationExt, AnyElement, AnyWindowHandle, App, Bounds, Context, Element, ElementId,
    Entity, EventEmitter, FocusHandle, Focusable, FontWeight, GlobalElementId, InspectorElementId,
    KeyBinding, KeyDownEvent, LayoutId, MouseButton, NoAction, Pixels, Role, SharedString,
    Subscription, WeakEntity, WeakFocusHandle, Window, div, prelude::*, px, relative,
};

use crate::{Button, NumberPalette, StyleProfile, motion::Curve};

pub(crate) const MODAL_CONTEXT: &str = "TweeqModal";

pub(crate) fn in_modal(window: &Window) -> bool {
    window
        .context_stack()
        .iter()
        .any(|context| context.contains(MODAL_CONTEXT))
}

fn reserve_modal_keys(cx: &mut App) {
    // Double negation matches the modal anywhere in the focus path, even
    // when a host child supplies a deeper key context.
    let missing = {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        ["escape", "enter", "tab", "shift-tab"]
            .map(|key| KeyBinding::new(key, NoAction, Some("!(!TweeqModal)")))
            .into_iter()
            .filter(|mask| {
                keymap
                    .bindings()
                    .rev()
                    .find(|binding| binding.keystrokes() == mask.keystrokes())
                    .is_none_or(|binding| {
                        !binding.action().as_any().is::<NoAction>()
                            || binding.predicate() != mask.predicate()
                    })
            })
            .collect::<Vec<_>>()
    };
    if !missing.is_empty() {
        cx.bind_keys(missing);
    }
}

type Content = dyn Fn(&mut Window, &mut App) -> AnyElement;
type BeforeAccept = dyn Fn(&mut Window, &mut App);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalClose {
    Accepted,
    Cancelled,
    External,
    ParentClosed,
    WindowClosed,
    RootReleased,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaneModalClosed(pub ModalClose);

struct Layer {
    modal: Entity<PaneModal>,
    ticket: u64,
    trigger: Option<WeakFocusHandle>,
}

/// Optional window content boundary. The host retains its background entities;
/// only the top dialog participates in layout, input and accessibility while open.
/// Mount one boundary around the window's interactive content (inside Kit is fine).
pub struct ModalRoot {
    window: AnyWindowHandle,
    content: Option<Rc<Content>>,
    stack: Vec<Layer>,
    next_ticket: u64,
    background_focus: FocusHandle,
    restore: Option<WeakFocusHandle>,
    _lifetime: [Subscription; 2],
}

impl ModalRoot {
    pub fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let handle = window.window_handle();
        let root = cx.weak_entity();
        let closed = cx.on_window_closed(move |cx, id| {
            if id == handle.window_id() {
                let _ = root.update(cx, |root, cx| root.drain(ModalClose::WindowClosed, cx));
            }
        });
        let released = cx.on_release(|root, cx| root.drain(ModalClose::RootReleased, cx));
        Self {
            window: handle,
            content: None,
            stack: Vec::new(),
            next_ticket: 0,
            background_focus: cx.focus_handle(),
            restore: None,
            _lifetime: [closed, released],
        }
    }

    pub fn with_content<E: IntoElement>(
        mut self,
        content: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |window, cx| {
            content(window, cx).into_any_element()
        }));
        self
    }

    pub fn is_modal_open(&self) -> bool {
        !self.stack.is_empty()
    }

    /// Push a dialog onto this window's stack. The trigger defaults to current focus.
    /// An already open dialog cannot be pushed again or moved to a different root.
    pub fn open(
        &mut self,
        modal: Entity<PaneModal>,
        trigger: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.window != window.window_handle()
            || modal.read(cx).is_open()
            || modal.read(cx).finished
        {
            return false;
        }
        reserve_modal_keys(cx);
        let trigger = trigger
            .cloned()
            .or_else(|| window.focused(cx))
            .filter(|focus| focus.is_rendered(window))
            .map(|focus| focus.downgrade());
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        let root = cx.weak_entity();
        if let Some(layer) = self.stack.last() {
            layer.modal.update(cx, |modal, cx| {
                modal.emphasis = None;
                cx.notify();
            });
        }
        modal.update(cx, |modal, cx| {
            modal.owner = Some((root, ticket));
            modal.close_pending = false;
            modal.scroll.set_offset(gpui::Point::default());
            window.focus(&modal.focus, cx);
            cx.notify();
        });
        self.restore = None;
        self.stack.push(Layer {
            modal,
            ticket,
            trigger,
        });
        cx.notify();
        true
    }

    /// An external close also cancels all dialogs opened above this one.
    pub fn close(
        &mut self,
        modal: &Entity<PaneModal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.window != window.window_handle() {
            return false;
        }
        let Some(index) = self.stack.iter().position(|layer| layer.modal == *modal) else {
            return false;
        };
        self.remove(index, ModalClose::External, window, cx);
        true
    }

    fn complete(
        &mut self,
        ticket: u64,
        reason: ModalClose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .stack
            .last()
            .is_some_and(|layer| layer.ticket == ticket)
        {
            self.remove(self.stack.len() - 1, reason, window, cx);
        } else if let Some(layer) = self.stack.iter().find(|layer| layer.ticket == ticket) {
            layer
                .modal
                .update(cx, |modal, _| modal.close_pending = false);
        }
    }

    fn remove(
        &mut self,
        index: usize,
        reason: ModalClose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trigger = self.stack[index].trigger.take();
        for (layer_index, layer) in self.stack.drain(index..).enumerate().rev() {
            layer.modal.update(cx, |modal, cx| {
                modal.end(
                    if layer_index == 0 {
                        reason
                    } else {
                        ModalClose::ParentClosed
                    },
                    cx,
                );
            });
        }
        self.restore = if window.is_window_active() {
            trigger
        } else {
            None
        };
        window.focus(&self.scope(cx), cx);
        cx.notify();
    }

    fn drain(&mut self, reason: ModalClose, cx: &mut App) {
        self.restore = None;
        for layer in self.stack.drain(..).rev() {
            layer.modal.update(cx, |modal, cx| modal.end(reason, cx));
        }
    }

    fn scope(&self, cx: &App) -> FocusHandle {
        self.stack.last().map_or_else(
            || self.background_focus.clone(),
            |layer| layer.modal.read(cx).focus.clone(),
        )
    }
}

impl Render for ModalRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(trigger) = self.restore.take() {
            let scope = self.scope(cx);
            // Check the *new* tree: the trigger's tab may have been removed while covered.
            window.defer(cx, move |window, cx| {
                if window.is_window_active()
                    && scope.is_focused(window)
                    && let Some(trigger) = trigger.upgrade()
                    && scope.contains(&trigger, window)
                {
                    window.focus(&trigger, cx);
                }
            });
        }
        if let Some(layer) = self.stack.last() {
            let scope = layer.modal.read(cx).focus.clone();
            if !scope.is_focused(window) && !scope.contains_focused(window, cx) {
                window.defer(cx, move |window, cx| {
                    if scope.is_rendered(window) && !scope.contains_focused(window, cx) {
                        window.focus(&scope, cx);
                    }
                });
            }
            return layer.modal.clone().into_any_element();
        }
        div()
            .id("tweeq-modal-background")
            .size_full()
            .track_focus(&self.background_focus)
            .children(self.content.as_ref().map(|content| content(window, cx)))
            .into_any_element()
    }
}

/// A named dialog for arbitrary host content. Open it through `ModalRoot`,
/// and subscribe to `PaneModalClosed` for its single terminal notification.
pub struct PaneModal {
    title: SharedString,
    content: Option<Rc<Content>>,
    accept: Option<SharedString>,
    before_accept: Option<Rc<BeforeAccept>>,
    width: Pixels,
    focus: FocusHandle,
    scroll: gpui::ScrollHandle,
    owner: Option<(WeakEntity<ModalRoot>, u64)>,
    close_pending: bool,
    single_use: bool,
    finished: bool,
    emphasis: Option<usize>,
    next_emphasis: usize,
    palette: NumberPalette,
}

impl EventEmitter<PaneModalClosed> for PaneModal {}

impl Focusable for PaneModal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PaneModal {
    pub fn new(title: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            title: title.into(),
            content: None,
            accept: None,
            before_accept: None,
            width: px(416.),
            focus: cx.focus_handle(),
            scroll: gpui::ScrollHandle::new(),
            owner: None,
            close_pending: false,
            single_use: false,
            finished: false,
            emphasis: None,
            next_emphasis: 0,
            palette: NumberPalette::default(),
        }
    }

    pub fn with_content<E: IntoElement>(
        mut self,
        content: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |window, cx| {
            content(window, cx).into_any_element()
        }));
        self
    }

    /// Add standard Cancel and accept buttons below the scrolling body.
    pub fn with_actions(mut self, accept: impl Into<SharedString>) -> Self {
        self.accept = Some(accept.into());
        self
    }

    pub fn with_width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.owner.is_some()
    }

    pub(crate) fn with_before_accept(
        mut self,
        f: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.single_use = true;
        self.before_accept = Some(Rc::new(f));
        self
    }

    /// Request a close from the topmost dialog. Repeated requests collapse into one.
    pub fn request_close(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((root, ticket)) = self.owner.clone() else {
            return;
        };
        let Some(owner) = root.upgrade() else { return };
        if self.close_pending
            || !owner
                .read(cx)
                .stack
                .last()
                .is_some_and(|top| top.ticket == ticket)
        {
            return;
        }
        self.close_pending = true;
        let reason = if accept {
            ModalClose::Accepted
        } else {
            ModalClose::Cancelled
        };
        if accept && let Some(before_accept) = &self.before_accept {
            before_accept(window, cx);
        }
        // Editors emit first, then Complex forwards their field events.
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |window, cx| {
                let _ = root.update(cx, |root, cx| root.complete(ticket, reason, window, cx));
            });
        });
    }

    fn end(&mut self, reason: ModalClose, cx: &mut Context<Self>) {
        self.owner = None;
        self.finished = self.single_use;
        self.close_pending = false;
        self.emphasis = None;
        cx.emit(PaneModalClosed(reason));
        cx.notify();
    }

    fn emphasize(&mut self, cx: &mut Context<Self>) {
        self.next_emphasis = self.next_emphasis.wrapping_add(1);
        self.emphasis = Some(self.next_emphasis);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        match key.key.as_str() {
            "escape" if !event.is_held && !window.default_prevented() => {
                self.request_close(false, window, cx);
            }
            "enter"
                if !event.is_held
                    && !key.modifiers.modified()
                    && self.focus.is_focused(window)
                    && self.accept.is_some() =>
            {
                self.request_close(true, window, cx);
                window.prevent_default();
            }
            "tab" if !key.modifiers.control && !key.modifiers.platform && !key.modifiers.alt => {
                if key.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                window.prevent_default();
            }
            _ if key.key_char.is_some() && !self.focus.is_focused(window) => {
                // GPUI must still deliver printable input to the focused text handler.
                return;
            }
            _ => {}
        }
        // Raw keys from descendants may bubble here, never to the host shell.
        cx.stop_propagation();
    }
}

impl Render for PaneModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = StyleProfile::resolve(window, cx, self.palette);
        let styled = StyleProfile::active(window, cx).is_some();
        let colors = &style.colors;
        let content = self.content.as_ref().map(|render| render(window, cx));
        let size = window.viewport_size();
        let gutter = style
            .metrics
            .dialog_padding
            .min(size.width / 8.)
            .min(size.height / 8.);
        let border = if styled { px(1.) } else { px(2.) };
        // Only the chrome moves; the dialog's focus scope and backdrop hit area stay fixed.
        let chrome = style
            .surface(div().absolute().inset_0())
            .rounded(style.metrics.dialog_radius)
            .border(border)
            .bg(colors.dialog);
        let (ring, outline) = (colors.ring, colors.border);
        let chrome = match self.emphasis {
            Some(generation) => chrome
                .with_animation(
                    ("modal-pulse", generation),
                    Animation::new(Duration::from_millis(200)),
                    move |el, t| {
                        let inset = relative((1. - emphasis_scale(t)) / 2.);
                        el.left(inset)
                            .right(inset)
                            .top(inset)
                            .bottom(inset)
                            .border_color(if t < 1. { ring } else { outline })
                    },
                )
                .into_any_element(),
            None => chrome.into_any_element(),
        };
        let footer = self.accept.clone().map(|label| {
            div().flex().flex_none().gap(px(6.)).justify_end().children(
                [("cancel", "Cancel".into(), false), ("accept", label, true)].map(
                    |(id, label, accept)| {
                        Button::new(id, label)
                            .with_subtle(!accept)
                            .render_with_style(
                                &style,
                                cx.listener(move |modal, _, window, cx| {
                                    modal.request_close(accept, window, cx);
                                }),
                            )
                    },
                ),
            )
        });
        ActionBoundary(
            div()
                .size_full()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.backdrop)
                .child(
                    div()
                        .id("modal-backdrop")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|modal, _, window, cx| {
                                window.prevent_default();
                                modal.emphasize(cx);
                                cx.stop_propagation();
                            }),
                        ),
                )
                .child(
                    div()
                        .id("tweeq-modal-dialog")
                        .role(Role::Dialog)
                        .aria_label(self.title.clone())
                        .a11y_synthetic_children(|builder| builder.parent_node().set_modal())
                        .track_focus(&self.focus)
                        .key_context(MODAL_CONTEXT)
                        .on_key_down(cx.listener(Self::key))
                        .on_key_up(|_, _, cx| cx.stop_propagation())
                        .occlude()
                        .relative()
                        .w(self.width.min(size.width - gutter * 2.))
                        .max_h(size.height - gutter * 2.)
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(gutter + border)
                        .text_color(colors.foreground)
                        .text_size(style.text_size)
                        .line_height(style.line_height)
                        .when_some(style.font.clone(), |element, font| {
                            element.font_family(font)
                        })
                        .child(chrome)
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.title.clone()),
                        )
                        .child(
                            div()
                                .id("modal-body")
                                .min_h_0()
                                .min_w_0()
                                .w_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .children(content),
                        )
                        .children(footer),
                )
                .into_any_element(),
        )
    }
}

fn emphasis_scale(t: f32) -> f32 {
    let amplitude = if t < 0.35 {
        Curve::Ease.progress(t / 0.35)
    } else {
        1. - Curve::Ease.progress((t - 0.35) / 0.65)
    };
    1. + 0.03 * amplitude
}

// Stop any unhandled bound action before it can reach the host or App listeners.
// Descendant action handlers still run first.
struct ActionBoundary(AnyElement);
impl Element for ActionBoundary {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.prepaint(window, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let keymap = cx.key_bindings();
        let mut registered = std::collections::HashSet::new();
        for binding in keymap.borrow().bindings() {
            let action = binding.action().as_any().type_id();
            if registered.insert(action) {
                window.on_action(action, |_, phase, _, cx| {
                    if phase.bubble() {
                        cx.stop_propagation();
                    }
                });
            }
        }
        self.0.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{
        Modifiers, TestAppContext, VisualTestContext, WindowBounds, WindowOptions, point, size,
    };

    #[test]
    fn outside_press_restarts_the_chrome_bounce_without_moving_focus_or_closing() {
        let cx = &mut TestAppContext::single();
        let (window, modal, field) = cx.update(|cx| {
            let field = cx.focus_handle().tab_stop(true);
            let focus = field.clone();
            let modal = cx.new(|cx| {
                PaneModal::new("Settings", cx).with_content(move |_, _| {
                    div().id("field").track_focus(&focus).w_full().h(px(100.))
                })
            });
            let window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(px(0.), px(0.)),
                            size(px(600.), px(400.)),
                        ))),
                        ..Default::default()
                    },
                    |window, cx| cx.new(|cx| ModalRoot::new(window, cx)),
                )
                .unwrap();
            (window, modal, field)
        });
        let root = cx.read(|cx| window.entity(cx).unwrap());
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, cx| {
            window.activate_window();
            root.update(cx, |root, cx| {
                assert!(root.open(modal.clone(), None, window, cx))
            });
            window.draw(cx).clear(cx);
            window.focus(&field, cx);
        });
        let chrome_width = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                let color = StyleProfile::tweeq(NumberPalette::default()).colors.dialog;
                let quad = window
                    .painted_quads()
                    .into_iter()
                    .find(|quad| quad.background == color)
                    .unwrap();
                quad.bounds.size.width.as_f32() / window.scale_factor()
            })
        };
        let normal = chrome_width(&mut visual);
        let press = |visual: &mut VisualTestContext, x| {
            visual.simulate_click(point(px(x), px(200.)), Modifiers::none());
            visual.update(|window, cx| {
                assert!(field.is_focused(window));
                assert!(modal.read(cx).is_open());
            });
        };
        press(&mut visual, 30.);
        assert_eq!(chrome_width(&mut visual), normal);
        frame(&mut visual, 70);
        let peak = chrome_width(&mut visual);
        assert!((peak - normal * 1.03).abs() < 1.);
        // The visual edge moves past x=90, but the backdrop can still receive a press there.
        press(&mut visual, 90.);
        assert_eq!(chrome_width(&mut visual), normal);
        frame(&mut visual, 100);
        let returning = chrome_width(&mut visual);
        assert!(normal < returning && returning < peak);
        frame(&mut visual, 100);
        assert_eq!(chrome_width(&mut visual), normal);
    }
}

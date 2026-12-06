use std::collections::HashSet;

use gpui::{
    Bounds, Context, CursorStyle, ElementInputHandler, EventEmitter, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, Role, ScrollHandle, SharedString, Subscription, WeakFocusHandle,
    Window, canvas, div, point, prelude::*, px,
};

use crate::{
    NumberPalette, Popover, PopoverPlacement, StyleProfile,
    button::icon_glyph,
    dropdown::rank_labels,
    pane_modal::in_modal,
    reserve_keys,
    text::{Draft, TextLayout, TextPaint},
};

const CONTEXT: &str = "TweeqCommandPalette";

#[derive(Clone, Debug)]
pub struct CommandAction {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: Option<SharedString>,
    pub shortcut: Option<SharedString>,
}

impl CommandAction {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            shortcut: None,
        }
    }

    pub fn with_icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn with_shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }
}

/// The palette is already closed when the host receives this request.
pub struct CommandInvoked(pub SharedString);

/// A searchable host action list. Mount inside the host's modal boundary.
/// The host owns shortcuts for opening, execution and persisted recent IDs.
pub struct CommandPalette {
    mount: FocusHandle,
    focus: FocusHandle,
    trigger: Option<WeakFocusHandle>,
    restore: Option<WeakFocusHandle>,
    actions: Vec<CommandAction>,
    recent: Vec<SharedString>,
    results: Vec<usize>,
    active: usize,
    dispatching: bool,
    scroll: ScrollHandle,
    palette: NumberPalette,
    pub(crate) draft: Option<Draft>,
    pub(crate) text_layout: Option<TextLayout>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<CommandInvoked> for CommandPalette {}

impl CommandPalette {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |this, window, cx| {
            if !this.focus.is_focused(window) {
                this.close(window, cx);
            }
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.close(window, cx);
            }
        });
        Self {
            mount: cx.focus_handle(),
            focus,
            trigger: None,
            restore: None,
            actions: Vec::new(),
            recent: Vec::new(),
            results: Vec::new(),
            active: 0,
            dispatching: false,
            scroll: ScrollHandle::new(),
            palette: NumberPalette::default(),
            draft: None,
            text_layout: None,
            _subscriptions: [blur, activation],
        }
    }

    pub fn with_actions(mut self, actions: impl IntoIterator<Item = CommandAction>) -> Self {
        self.actions = registered(actions);
        self
    }

    pub fn set_actions(
        &mut self,
        actions: impl IntoIterator<Item = CommandAction>,
        cx: &mut Context<Self>,
    ) {
        self.actions = registered(actions);
        self.filter();
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    /// `recent` is most recent first. Unknown and duplicate IDs do not occupy rows.
    pub fn open(
        &mut self,
        recent: &[SharedString],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let trigger = window.focused(cx);
        if self.is_open()
            || self.dispatching
            || !self.mount.is_rendered(window)
            // A dialog can take focus before its key context is first rendered.
            || trigger.as_ref().is_some_and(|focus| !focus.is_rendered(window))
            || in_modal(window)
            || window.captured_hitbox().is_some()
        {
            return false;
        }
        reserve_keys(
            cx,
            &["escape", "enter", "tab", "shift-tab", "up", "down"],
            "!(!TweeqCommandPalette)",
        );
        self.trigger = trigger.map(|focus| focus.downgrade());
        self.restore = None;
        self.recent.clear();
        self.recent.extend_from_slice(recent);
        self.draft = Some(Draft::new(String::new()));
        self.filter();
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.take().is_none() {
            return;
        }
        self.text_layout = None;
        let trigger = self.trigger.take();
        if self.focus.is_focused(window) {
            if window.is_window_active() && self.mount.is_rendered(window) {
                self.restore = trigger;
                window.focus(&self.mount, cx);
            } else {
                window.blur(cx);
            }
        }
        cx.notify();
    }

    fn filter(&mut self) {
        let Some(draft) = &self.draft else { return };
        self.results = if draft.text.trim().is_empty() {
            let mut seen = HashSet::new();
            self.recent
                .iter()
                .filter_map(|id| self.actions.iter().position(|action| action.id == *id))
                .filter(|index| seen.insert(*index))
                .take(10)
                .collect()
        } else {
            rank_labels(
                self.actions.iter().map(|action| action.label.as_ref()),
                &draft.text,
            )
        };
        self.active = 0;
        self.scroll.set_offset(gpui::Point::default());
    }

    fn invoke(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.dispatching
            || !self.focus.is_focused(window)
            || !self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.marked.is_none())
            || !self
                .results
                .iter()
                .any(|&index| self.actions[index].id == id)
        {
            return;
        }
        self.dispatching = true;
        self.close(window, cx);
        cx.emit(CommandInvoked(id));
        // Synchronous event subscribers may try to reopen the palette.
        cx.defer_in(window, |this, _, _| this.dispatching = false);
    }

    pub(crate) fn input_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.filter();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(crate) fn selection_changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else { return };
        let key = &event.keystroke;
        if draft.marked.is_some() {
            // Leave candidate navigation and acceptance to the platform IME.
            cx.stop_propagation();
            return;
        }
        match key.key.as_str() {
            "escape" => self.close(window, cx),
            "tab" => {}
            "up" | "down" => {
                let len = self.results.len();
                if len != 0 {
                    let delta = if key.key == "up" { len - 1 } else { 1 };
                    self.active = (self.active + delta) % len;
                    self.scroll.scroll_to_item(self.active);
                    cx.notify();
                }
            }
            "enter" => {
                if !event.is_held
                    && let Some(&index) = self.results.get(self.active)
                {
                    self.invoke(self.actions[index].id.clone(), window, cx);
                }
            }
            _ => {
                let before = draft.text.clone();
                if !draft.key(key, cx) {
                    return;
                }
                if draft.text != before {
                    self.input_changed(window, cx);
                } else {
                    self.selection_changed(window, cx);
                }
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn popup(&self, draft: &Draft, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let style = StyleProfile::resolve(window, cx, self.palette);
        let themed = StyleProfile::active(window, cx).is_some();
        let viewport = window.viewport_size();
        let top = viewport.height * 0.2;
        let width = px(400.).min((viewport.width - px(16.)).max(px(1.)));
        let height = (viewport.height - top - px(8.)).max(px(1.));
        let search_height = if themed {
            style.metrics.input_height
        } else {
            px(48.)
        };
        let row_height = if themed {
            style.metrics.list_row
        } else {
            px(32.)
        };
        let selected = if themed {
            style.colors.list_selected
        } else {
            style.colors.primary
        };
        let selected_text = if themed {
            style.colors.list_selected_text
        } else {
            style.colors.on_primary
        };
        let popover_text = style.colors.popover_text;
        let muted = style.colors.muted;
        let focus = self.focus.clone();
        let view = cx.weak_entity();
        let empty = draft.text.is_empty();
        let text: SharedString = draft.text.clone().into();
        let text_palette = style.text_palette(self.palette);
        let search = style
            .text(
                div()
                    .id("command-search")
                    .role(Role::TextInput)
                    .aria_label("Search menus and commands")
                    .aria_value(text.clone())
                    .track_focus(&self.focus)
                    .cursor(CursorStyle::IBeam)
                    .w_full()
                    .h(search_height)
                    .flex_none()
                    .flex()
                    .items_center()
                    .when(themed, |el| {
                        el.bg(style.colors.input)
                            .rounded(style.metrics.radius)
                            .border_1()
                            .border_color(style.colors.ring)
                    })
                    .child(
                        div()
                            .flex_none()
                            .pl(px(3.))
                            .text_color(muted)
                            .child(icon_glyph("⌕".into())),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            if let (Some(draft), Some(layout)) =
                                (&mut this.draft, &this.text_layout)
                                && draft.marked.is_none()
                                && layout.line.text.as_ref() == draft.text
                            {
                                let index = layout
                                    .line
                                    .closest_index_for_x(event.position.x - layout.bounds.left());
                                draft.move_to(index, event.modifiers.shift);
                                this.selection_changed(window, cx);
                            }
                            window.prevent_default();
                        }),
                    )
                    .child(
                        div()
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .relative()
                            .children(empty.then(|| {
                                div()
                                    .absolute()
                                    .left(style.metrics.input_padding)
                                    .top_0()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .text_color(muted)
                                    .child("Search menus and commands")
                            }))
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, (), window, cx| {
                                        if let Some(view) = view.upgrade() {
                                            view.update(cx, |this, cx| {
                                                this.text_layout = Some(TextLayout::paint(
                                                    TextPaint {
                                                        text,
                                                        suffix: "".into(),
                                                        palette: text_palette,
                                                        focused: focus.is_focused(window),
                                                        left_aligned: true,
                                                    },
                                                    this.draft.as_ref(),
                                                    bounds,
                                                    window,
                                                    cx,
                                                ));
                                            });
                                            window.handle_input(
                                                &focus,
                                                ElementInputHandler::new(bounds, view),
                                                cx,
                                            );
                                        }
                                    },
                                )
                                .size_full(),
                            ),
                    ),
            )
            .when(!themed, |el| el.text_size(px(16.)).line_height(px(22.)));

        let list = div()
            .id("command-results")
            .role(Role::ListBox)
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(self.results.iter().enumerate().map(|(row, &index)| {
                let action = &self.actions[index];
                let active = self.active == row;
                let (hover_id, click_id) = (action.id.clone(), action.id.clone());
                div()
                    .id(action.id.clone())
                    .role(Role::ListBoxOption)
                    .aria_label(action.label.clone())
                    .aria_selected(active)
                    .flex_none()
                    .h(row_height)
                    .w_full()
                    .flex()
                    .items_center()
                    .px(if themed {
                        style.metrics.input_padding
                    } else {
                        px(6.)
                    })
                    .gap(style.metrics.gap)
                    .rounded(if themed { style.metrics.radius } else { px(3.) })
                    .when(active, |el| el.bg(selected))
                    .text_color(if active { selected_text } else { popover_text })
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(20.))
                            .flex_none()
                            .children(action.icon.clone().map(icon_glyph)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(action.label.clone()),
                    )
                    .children(
                        action
                            .shortcut
                            .clone()
                            .map(|shortcut| div().flex_none().opacity(0.65).child(shortcut)),
                    )
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if let Some(row) = this
                            .results
                            .iter()
                            .position(|&index| this.actions[index].id == hover_id)
                            && this.active != row
                        {
                            this.active = row;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.invoke(click_id.clone(), window, cx)
                    }))
            }));
        let dismiss = cx.weak_entity();
        Popover::new(
            Bounds::default(),
            PopoverPlacement::At(point((viewport.width - width) / 2., top)),
        )
        .with_priority(4)
        .layer(
            style
                .surface(
                    style.text(
                        div()
                            .id("command-palette")
                            .debug_selector(|| "command-palette".into())
                            .role(Role::Dialog)
                            .aria_label("Command palette")
                            .key_context(CONTEXT)
                            .occlude()
                            .w(width)
                            .max_h(height)
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .px(if themed {
                                style.metrics.popover_padding
                            } else {
                                px(9.)
                            })
                            .when(themed, |el| el.py(style.metrics.grouped_gap))
                            .when(!themed, |el| el.pb(px(9.)))
                            .on_key_down(cx.listener(Self::key))
                            .on_mouse_down_out(move |_, window, cx| {
                                let _ = dismiss.update(cx, |this, cx| this.close(window, cx));
                            })
                            .child(search)
                            .children(
                                (draft.text.trim().is_empty() && !self.results.is_empty()).then(
                                    || {
                                        div()
                                            .flex_none()
                                            .p(px(6.))
                                            .text_color(muted)
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child("Recent Actions")
                                    },
                                ),
                            )
                            .child(list),
                    ),
                )
                .when(!themed, |el| el.rounded(px(8.))),
        )
    }
}

impl Render for CommandPalette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(trigger) = self.restore.take() {
            let mount = self.mount.clone();
            // A popup trigger can disappear when focus leaves it. Check the new tree.
            window.defer(cx, move |window, cx| {
                if window.is_window_active()
                    && mount.is_focused(window)
                    && let Some(trigger) = trigger.upgrade()
                    && trigger.is_rendered(window)
                {
                    window.focus(&trigger, cx);
                }
            });
        }
        div()
            .id("command-palette-mount")
            .track_focus(&self.mount)
            .absolute()
            .top_0()
            .left_0()
            .children(
                self.draft
                    .as_ref()
                    .map(|draft| self.popup(draft, window, cx)),
            )
    }
}

fn registered(actions: impl IntoIterator<Item = CommandAction>) -> Vec<CommandAction> {
    let mut seen = HashSet::new();
    actions
        .into_iter()
        .filter(|action| !action.id.is_empty() && seen.insert(action.id.clone()))
        .collect()
}

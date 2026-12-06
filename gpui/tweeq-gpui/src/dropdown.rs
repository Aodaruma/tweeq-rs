use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, ElementInputHandler, EventEmitter,
    FocusHandle, Focusable, HitboxBehavior, HitboxId, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseExitEvent, MouseMoveEvent, PathBuilder, Pixels, Role, ScrollEvent, SharedString, Size,
    Subscription, Window, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*,
    px, quad, size,
};
use tweeq_core::{EditEvent, ParamId};

use crate::{
    ChoiceOption, GroupPosition, NumberPalette, Popover, PopoverDismiss, PopoverPlacement,
    StyleProfile,
    button::icon_glyph,
    motion::Tween,
    popover::{at_visible_anchor, entrance},
    style::CONTROL,
    text::{Draft, TextLayout, TextPaint},
    value_edit::ValueEdit,
};

const MARGIN: Pixels = px(6.);
const BORDER: Pixels = px(1.);
const EDGE_STEP: Pixels = px(8.);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Up,
    Down,
}

type EdgeHover = Rc<Cell<Option<(Edge, HitboxId)>>>;

#[derive(Clone, Copy)]
struct Menu {
    bounds: Bounds<Pixels>,
    offset: Pixels,
    height: Pixels,
    content_height: Pixels,
    row: Pixels,
    grow_up: Pixels,
}

impl Menu {
    fn plan(
        anchor: Bounds<Pixels>,
        viewport: Size<Pixels>,
        count: usize,
        selected: usize,
        edited: bool,
        (scroll, grown): (Option<Pixels>, Pixels),
        row: Pixels,
    ) -> Self {
        let margin_x = MARGIN.min(viewport.width / 4.);
        let margin_y = MARGIN.min(viewport.height / 4.);
        let room = (viewport.height - margin_y * 2.).max(px(1.));
        let width =
            (anchor.size.width + BORDER * 2.).min((viewport.width - margin_x * 2.).max(px(1.)));
        let left = (anchor.left() - BORDER)
            .clamp(margin_x, (viewport.width - margin_x - width).max(margin_x));
        let content_height = row * count.max(1) as f32;
        let wanted = content_height + BORDER * 2.;
        let (top, outer_height, grow_up) = if edited {
            let below = (viewport.height - anchor.bottom() - margin_y - px(2.)).clamp(px(0.), room);
            let above = (anchor.top() - margin_y - px(2.)).clamp(px(0.), room);
            let put_above = below < wanted && above > below;
            let height = wanted.min(if put_above { above } else { below }.max(px(3.)).min(room));
            let top = if put_above {
                anchor.top() - px(2.) - height
            } else {
                anchor.bottom() + px(2.)
            };
            (
                top.clamp(
                    margin_y,
                    (viewport.height - margin_y - height).max(margin_y),
                ),
                height,
                px(0.),
            )
        } else {
            let ideal = anchor.top() - BORDER - row * selected as f32;
            // A cropped list initially reaches down from the selected row. The
            // bottom edge can then reveal more by raising the top before scrolling.
            let initial_height = if wanted <= room {
                wanted
            } else {
                (row + BORDER * 2.).min(room)
            };
            let max_top = (viewport.height - margin_y - initial_height).max(margin_y);
            let top = (ideal.clamp(margin_y, max_top) - grown).max(margin_y);
            let height = wanted.min((viewport.height - margin_y - top).max(px(1.)));
            (top, height, top - margin_y)
        };
        let height = (outer_height - BORDER * 2.).max(px(0.));
        let initial = if edited {
            px(0.)
        } else {
            top + BORDER + row * selected as f32 - anchor.top()
        };
        let offset = scroll
            .unwrap_or(initial)
            .clamp(px(0.), (content_height - height).max(px(0.)));
        Self {
            bounds: Bounds::new(point(left, top), size(width, outer_height)),
            height,
            content_height,
            offset,
            row,
            grow_up,
        }
    }

    fn clamp(&self, offset: Pixels) -> Pixels {
        offset.clamp(px(0.), (self.content_height - self.height).max(px(0.)))
    }

    fn reveal(&self, index: usize) -> Pixels {
        let top = self.row * index as f32;
        self.clamp(self.offset.min(top).max(top + self.row - self.height))
    }

    fn visible(&self, count: usize) -> std::ops::Range<usize> {
        let coordinate = |pixels: Pixels| f32::from(pixels) / f32::from(self.row);
        (coordinate(self.offset).floor() as usize)
            ..((coordinate(self.offset + self.height).ceil() as usize).min(count))
    }

    fn can_scroll(&self, edge: Edge) -> bool {
        self.height > px(0.)
            && match edge {
                Edge::Up => self.offset > px(0.5),
                Edge::Down => self.clamp(self.content_height) - self.offset > px(0.5),
            }
    }
}

struct Search {
    initial: String,
    original: Option<usize>,
    active: Option<usize>,
    results: Vec<usize>,
    query: Option<String>,
    scroll: Option<Pixels>,
    grown: Pixels,
    edge: EdgeHover,
    entrance: Tween<f32>,
}

impl Search {
    fn open(options: &[ChoiceOption], initial: String) -> Self {
        let original = options.iter().position(|option| option.value == initial);
        Self {
            initial,
            original,
            active: None,
            results: (0..options.len()).collect(),
            query: None,
            scroll: None,
            grown: px(0.),
            edge: Rc::default(),
            entrance: Tween::default(),
        }
    }

    fn filter(&mut self, options: &[ChoiceOption], query: String) {
        let preferred = self.active.or(self.original);
        self.results = matches_for(options, &query);
        self.active = preferred
            .filter(|index| self.results.contains(index))
            .or_else(|| self.results.first().copied());
        self.query = Some(query);
        self.scroll = None;
        self.grown = px(0.);
        self.edge.set(None);
    }

    fn confirm(&self) -> Option<usize> {
        self.active
            .or(self.original)
            .filter(|index| self.results.contains(index))
    }

    fn preview_value(&self, options: &[ChoiceOption]) -> String {
        self.active.map_or_else(
            || self.initial.clone(),
            |index| options[index].value.clone(),
        )
    }

    fn finish(self, options: &[ChoiceOption], edit: &mut ValueEdit<String>, commit: bool) {
        if commit && let Some(index) = self.confirm() {
            edit.preview(options[index].value.clone());
            edit.finish(true);
        } else {
            edit.finish(false);
        }
    }

    fn step(&self, delta: isize) -> Option<usize> {
        let len = self.results.len();
        if len == 0 {
            return None;
        }
        let index = self
            .active
            .or(self.original)
            .and_then(|index| self.results.iter().position(|item| *item == index));
        let next = index.map_or(if delta < 0 { len - 1 } else { 0 }, |index| {
            (index as isize + delta).rem_euclid(len as isize) as usize
        });
        Some(self.results[next])
    }
}

fn matches_for(options: &[ChoiceOption], text: &str) -> Vec<usize> {
    rank_labels(options.iter().map(|option| option.label.as_ref()), text)
}

pub(crate) fn rank_labels<'a>(
    labels: impl ExactSizeIterator<Item = &'a str>,
    text: &str,
) -> Vec<usize> {
    let query = text.trim().to_lowercase();
    if query.is_empty() {
        return (0..labels.len()).collect();
    }
    let needle: Vec<_> = query.chars().collect();
    let mut matches: Vec<_> = labels
        .enumerate()
        .filter_map(|(index, label)| {
            let label = label.to_lowercase();
            let rank = if label == query {
                (0, 0)
            } else if label.starts_with(&query) {
                (1, label.len() - query.len())
            } else if let Some(offset) = label.find(&query) {
                (2, offset)
            } else {
                // Subsequence fuzzy matching keeps the ordering stable for equal matches.
                let mut cursor = 0;
                let mut gaps = 0;
                for (offset, ch) in label.chars().enumerate() {
                    if needle.get(cursor) == Some(&ch) {
                        gaps += offset;
                        cursor += 1;
                    }
                }
                if cursor == needle.len() {
                    (3, gaps)
                } else if one_error(&needle, &label) {
                    (4, label.len())
                } else {
                    return None;
                }
            };
            Some((rank, index))
        })
        .collect();
    matches.sort_unstable();
    matches.into_iter().map(|(_, index)| index).collect()
}

fn one_error(query: &[char], label: &str) -> bool {
    if query.len() < 4 {
        return false;
    }
    let label: Vec<_> = label.chars().collect();
    label.windows(query.len()).any(|part| {
        let mut mismatches = part
            .iter()
            .zip(query)
            .enumerate()
            .filter_map(|(index, (a, b))| (a != b).then_some(index));
        let Some(first) = mismatches.next() else {
            return true;
        };
        let Some(second) = mismatches.next() else {
            return true;
        };
        second == first + 1
            && part[first] == query[second]
            && part[second] == query[first]
            && mismatches.next().is_none()
    })
}

/// A searchable single-selection field. Preview values are string option IDs, not query text.
pub struct Dropdown {
    label: SharedString,
    options: Vec<ChoiceOption>,
    read: Box<dyn Fn(&App) -> String>,
    edit: ValueEdit<String>,
    palette: NumberPalette,
    position: GroupPosition,
    focus: FocusHandle,
    disabled: bool,
    invalid: bool,
    anchor: Bounds<Pixels>,
    search: Option<Search>,
    pub(crate) draft: Option<Draft>,
    pub(crate) text_layout: Option<TextLayout>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<EditEvent> for Dropdown {}
impl Focusable for Dropdown {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dropdown {
    pub fn new(
        id: ParamId,
        label: impl Into<SharedString>,
        options: Vec<ChoiceOption>,
        read: impl Fn(&App) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let focus_in = cx.on_focus(&focus, window, |this, window, cx| this.open(window, cx));
        let blur = cx.on_blur(&focus, window, |this, window, cx| {
            this.close(window.is_window_active(), window, cx)
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
        });
        Self {
            label: label.into(),
            options,
            read: Box::new(read),
            edit: ValueEdit::new(id),
            palette: NumberPalette::default(),
            position: GroupPosition::Only,
            focus,
            disabled: false,
            invalid: false,
            anchor: Bounds::default(),
            search: None,
            draft: None,
            text_layout: None,
            _subscriptions: [focus_in, blur, activation],
        }
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.focus = self.focus.tab_stop(!disabled);
        self
    }

    pub fn with_invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn with_position(mut self, position: GroupPosition) -> Self {
        self.position = position;
        self
    }

    /// Replaces the list and cancels any preview before it can become an invalid selection.
    pub fn set_options(
        &mut self,
        options: Vec<ChoiceOption>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel(window, cx);
        self.options = options;
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(false, window, cx);
    }

    fn emit(&mut self, cx: &mut Context<Self>) {
        for event in self.edit.drain() {
            cx.emit(event);
        }
        cx.notify();
    }

    fn open(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.disabled || self.search.is_some() {
            return;
        }
        let initial = (self.read)(cx);
        let search = Search::open(&self.options, initial.clone());
        let label = search.original.map_or_else(
            || initial.clone(),
            |index| self.options[index].label.to_string(),
        );
        if self.edit.begin(initial) {
            self.draft = Some(Draft::new(label));
            self.search = Some(search);
            self.emit(cx);
            window.notify_text_input_changed(&self.focus);
        }
    }

    fn close(&mut self, commit: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(search) = self.search.take() else {
            return;
        };
        search.edge.set(None);
        let marked = self
            .draft
            .take()
            .is_some_and(|draft| draft.marked.is_some());
        search.finish(&self.options, &mut self.edit, commit && !marked);
        self.emit(cx);
        window.notify_text_input_changed(&self.focus);
    }

    fn layout(&self, search: &Search, window: &Window, cx: &App) -> Menu {
        Menu::plan(
            self.anchor,
            window.viewport_size(),
            search.results.len(),
            search.original.unwrap_or(0),
            search.query.is_some(),
            (search.scroll, search.grown),
            StyleProfile::active(window, cx).map_or(CONTROL, |style| style.metrics.list_row),
        )
    }

    fn highlight(&mut self, index: usize, reveal: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        let Some(row) = search.results.iter().position(|result| *result == index) else {
            return;
        };
        let scroll = reveal.then(|| self.layout(search, window, cx).reveal(row));
        let search = self.search.as_mut().unwrap();
        if let Some(scroll) = scroll {
            search.scroll = Some(scroll);
        }
        search.active = Some(index);
        self.edit.preview(self.options[index].value.clone());
        self.emit(cx);
    }

    pub(crate) fn input_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let (Some(search), Some(draft)) = (&mut self.search, &self.draft)
            && draft.modified
            && draft.marked.is_none()
            && search.query.as_ref() != Some(&draft.text)
        {
            search.filter(&self.options, draft.text.clone());
            self.edit.preview(search.preview_value(&self.options));
            self.emit(cx);
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(crate) fn selection_changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if let Some(search) = &self.search {
            search.edge.set(None);
        }
        if self.disabled
            || self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.marked.is_some())
        {
            if key.key == "escape" && crate::pane_modal::in_modal(window) {
                window.prevent_default();
            }
            return;
        }
        match key.key.as_str() {
            "escape" if self.search.is_some() => self.cancel(window, cx),
            "enter" if !event.is_held => {
                if self.search.is_some() {
                    self.close(true, window, cx);
                } else {
                    self.open(window, cx);
                }
            }
            "enter" => {}
            "up" | "down" => {
                self.open(window, cx);
                let delta = if key.key == "up" { -1 } else { 1 };
                if let Some(index) = self.search.as_ref().and_then(|search| search.step(delta)) {
                    self.highlight(index, true, window, cx);
                }
            }
            "tab" => {
                self.close(true, window, cx);
                if key.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            _ if self.draft.as_mut().is_some_and(|draft| draft.key(key, cx)) => {
                self.input_changed(window, cx)
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = &self.search {
            let layout = self.layout(search, window, cx);
            let delta = event.delta.pixel_delta(layout.row);
            let delta = if delta.y != px(0.) { delta.y } else { delta.x };
            self.search.as_mut().unwrap().scroll = Some(layout.clamp(layout.offset - delta));
            cx.notify();
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn step_edge(
        &mut self,
        direction: Edge,
        armed: &EdgeHover,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(search) = &self.search else { return };
        if !Rc::ptr_eq(armed, &search.edge) || !self.focus.is_focused(window) {
            return;
        }
        let menu = self.layout(search, window, cx);
        if !menu.can_scroll(direction) {
            armed.set(None);
            return;
        }
        let search = self.search.as_mut().unwrap();
        if direction == Edge::Down && menu.grow_up > px(0.) {
            search.grown += EDGE_STEP.min(menu.grow_up);
            search.scroll = Some(menu.offset);
        } else {
            let delta = if direction == Edge::Up {
                -EDGE_STEP
            } else {
                EDGE_STEP
            };
            search.scroll = Some(menu.clamp(menu.offset + delta));
        }
        cx.notify();
    }

    fn edge_arrow(
        search: &Search,
        menu: Menu,
        direction: Edge,
        style: &StyleProfile,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = cx.weak_entity();
        let armed = search.edge.clone();
        let top = direction == Edge::Up;
        let foreground = style.colors.popover_text;
        let shade = style.colors.popover.as_solid().map(|color| {
            linear_gradient(
                if top { 180. } else { 0. },
                linear_color_stop(color, 0.45),
                linear_color_stop(color.opacity(0.), 1.),
            )
        });
        div()
            .absolute()
            .left_0()
            .right_0()
            .h((menu.row * 0.7).min(menu.height / 2.))
            .when_else(top, |el| el.top_0(), |el| el.bottom_0())
            .child(
                canvas(
                    |bounds, window, _| {
                        window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll)
                    },
                    move |bounds, hitbox, window, _| {
                        if let Some(shade) = shade {
                            window.paint_quad(fill(bounds, shade));
                        }
                        let center = bounds.center();
                        let slant = px(if top { 2. } else { -2. });
                        let mut arrow = PathBuilder::stroke(px(1.5));
                        arrow.move_to(center + point(px(-4.), slant));
                        arrow.line_to(center - point(px(0.), slant));
                        arrow.line_to(center + point(px(4.), slant));
                        if let Ok(arrow) = arrow.build() {
                            window.paint_path(arrow, foreground);
                        }

                        let hitbox_id = hitbox.id;
                        let hover = Some((direction, hitbox_id));
                        if armed.get().is_some_and(|(edge, _)| edge == direction) {
                            if hitbox_id.is_hovered(window) {
                                armed.set(hover);
                                let armed = armed.clone();
                                let view = view.clone();
                                // Recheck the painted hitbox: clipping, a covering layer or a
                                // redraw can invalidate it before the frame callback is delivered.
                                window.on_next_frame(move |window, cx| {
                                    if armed.get() != hover {
                                        return;
                                    }
                                    if hitbox_id.is_hovered(window)
                                        && window.is_window_active()
                                        && window.captured_hitbox().is_none()
                                    {
                                        let _ = view.update(cx, |this, cx| {
                                            this.step_edge(direction, &armed, window, cx);
                                        });
                                    } else {
                                        armed.set(None);
                                    }
                                });
                            } else {
                                armed.set(None);
                            }
                        }
                        let exit = armed.clone();
                        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, _| {
                            if phase == DispatchPhase::Capture {
                                exit.set(None);
                            }
                        });
                        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            if hitbox_id.is_hovered(window) {
                                if armed.replace(hover) != hover {
                                    let _ = view.update(cx, |_, cx| cx.notify());
                                }
                            } else if armed.get().is_some_and(|(edge, _)| edge == direction) {
                                armed.set(None);
                            }
                        });
                    },
                )
                .size_full(),
            )
    }

    fn popup(
        &self,
        search: &Search,
        opacity: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let menu = self.layout(search, window, cx);
        if search
            .edge
            .get()
            .is_some_and(|(edge, _)| !menu.can_scroll(edge))
        {
            search.edge.set(None);
        }
        let style = StyleProfile::resolve(window, cx, self.palette);
        let colors = &style.colors;
        let active = search.active;
        let width = menu.bounds.size.width;
        let original = search.original;
        let entries = menu.visible(search.results.len()).map(|row| {
            let index = search.results[row];
            let option = &self.options[index];
            let selected = active == Some(index);
            let background = if selected {
                colors.list_hover
            } else if original == Some(index) {
                colors.list_selected
            } else {
                colors.popover.opacity(0.)
            };
            style
                .input(
                    div()
                        .id(("dropdown-option", index))
                        .role(Role::ListBoxOption)
                        .aria_label(option.label.clone())
                        .aria_selected(selected || active.is_none() && original == Some(index))
                        .absolute()
                        .top(menu.row * row as f32 - menu.offset)
                        .left_0()
                        .w_full()
                        .rounded(style.metrics.radius)
                        .bg(background)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .gap(px(6.))
                        .pr(px(18.))
                        .pl(px(6.))
                        .children(option.icon.clone().map(icon_glyph))
                        .child(div().min_w_0().truncate().child(option.label.clone()))
                        .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, window, cx| {
                            if this
                                .search
                                .as_ref()
                                .is_some_and(|search| search.active != Some(index))
                            {
                                this.highlight(index, false, window, cx);
                            }
                        }))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.highlight(index, false, window, cx);
                            this.close(true, window, cx);
                        })),
                )
                .h(menu.row)
                .text_color(if selected {
                    colors.list_selected_text
                } else {
                    colors.popover_text
                })
        });
        let overflow = menu.content_height - menu.height;
        let scrollbar = (overflow > px(0.) && menu.height > px(0.)).then(|| {
            let thumb = (menu.height * (f32::from(menu.height) / f32::from(menu.content_height)))
                .max(px(8.))
                .min(menu.height);
            let top = (menu.height - thumb) * (f32::from(menu.offset) / f32::from(overflow));
            div()
                .absolute()
                .right(px(1.))
                .top(top)
                .w(px(2.))
                .h(thumb)
                .rounded_full()
                .bg(colors.muted.opacity(0.44))
        });
        let list = style
            .surface(div().id("dropdown-list").role(Role::ListBox).w(width))
            .on_scroll(cx.listener(Self::wheel))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(menu.height)
                    .overflow_hidden()
                    .children(entries)
                    .children(search.results.is_empty().then(|| {
                        div()
                            .h(menu.row)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(style.text_size)
                            .text_color(colors.muted)
                            .child("No matches")
                    }))
                    .children(scrollbar)
                    .children(
                        [Edge::Up, Edge::Down]
                            .into_iter()
                            .filter(|edge| menu.can_scroll(*edge))
                            .map(|edge| Self::edge_arrow(search, menu, edge, &style, cx)),
                    ),
            );
        let view = cx.weak_entity();
        Popover::new(self.anchor, PopoverPlacement::At(menu.bounds.origin))
            .with_priority(2)
            .with_opacity(opacity)
            .light("dropdown-popup", list, move |reason, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.close(reason == PopoverDismiss::Outside, window, cx)
                });
            })
    }
}

impl Render for Dropdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let colors = &style.colors;
        let themed = StyleProfile::active(window, cx).is_some();
        let radius = style.metrics.radius;
        let height = style.metrics.input_height;
        let hover = colors.input_hover;
        let ring = colors.ring;
        let input_border = colors.input_border;
        let ring_outside = style.focus_ring;
        let text_palette = NumberPalette {
            foreground: if self.invalid {
                colors.invalid
            } else if self.disabled {
                colors.muted
            } else {
                colors.foreground
            },
            ..style.text_palette(palette)
        };
        let focused = self.focus.is_focused(window);
        let disabled = self.disabled;
        let position = self.position;
        let open = self.search.is_some();
        let label: SharedString = if let Some(draft) = &self.draft {
            draft.text.clone().into()
        } else {
            let value = (self.read)(cx);
            self.options
                .iter()
                .find(|option| option.value == value)
                .map_or_else(
                    || value.into(),
                    |option| {
                        option.icon.as_ref().map_or_else(
                            || option.label.clone(),
                            |icon| format!("{icon}  {}", option.label).into(),
                        )
                    },
                )
        };
        let view = cx.weak_entity();
        let on_clipped = view.clone();
        let opacity = self
            .search
            .as_mut()
            .map(|search| entrance(&mut search.entrance, window, cx));
        let popup = self.search.as_ref().zip(opacity).map(|(search, opacity)| {
            at_visible_anchor(
                self.popup(search, opacity, window, cx).into_any_element(),
                move |window, cx| {
                    let _ = on_clipped.update(cx, |this, cx| this.cancel(window, cx));
                },
            )
        });
        position.style_at(
            style.input(
                div()
                    .id("tweeq-dropdown")
                    .role(Role::ComboBox)
                    .aria_label(self.label.clone())
                    .aria_value(label.clone())
                    .aria_expanded(open)
                    .relative()
                    .w_full()
                    .bg(colors.input.opacity(if disabled { 0. } else { 1. }))
                    .when(!disabled, |el| {
                        el.track_focus(&self.focus)
                            .cursor(if open {
                                CursorStyle::IBeam
                            } else {
                                CursorStyle::PointingHand
                            })
                            .hover(move |style| style.bg(hover))
                            .on_key_down(cx.listener(Self::key))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                    window.focus(&this.focus, cx);
                                    if this.search.is_none() {
                                        this.open(window, cx);
                                    } else if this
                                        .search
                                        .as_ref()
                                        .is_some_and(|search| search.query.is_some())
                                        && let (Some(draft), Some(layout)) =
                                            (&mut this.draft, &this.text_layout)
                                        && draft.marked.is_none()
                                        && layout.line.text.as_ref() == draft.text
                                    {
                                        let byte = layout.line.closest_index_for_x(
                                            event.position.x - layout.bounds.left(),
                                        );
                                        draft.move_to(byte, event.modifiers.shift);
                                        this.selection_changed(window, cx);
                                    }
                                }),
                            )
                    })
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| {
                                let Some(view) = view.upgrade() else { return };
                                let changed = view.read(cx).anchor != bounds;
                                if changed {
                                    view.update(cx, |this, _| this.anchor = bounds);
                                    if open {
                                        let view = view.downgrade();
                                        window.defer(cx, move |_, cx| {
                                            let _ = view.update(cx, |_, cx| cx.notify());
                                        });
                                    }
                                }
                                view.update(cx, |this, cx| {
                                    let field = Bounds::new(
                                        bounds.origin,
                                        size(
                                            (bounds.size.width - px(16.)).max(px(0.)),
                                            bounds.size.height,
                                        ),
                                    );
                                    this.text_layout = Some(TextLayout::paint(
                                        TextPaint {
                                            text: label,
                                            suffix: "".into(),
                                            palette: text_palette,
                                            focused,
                                            left_aligned: themed,
                                        },
                                        this.draft.as_ref(),
                                        field,
                                        window,
                                        cx,
                                    ));
                                });
                                if focused || disabled || themed {
                                    let border = if disabled {
                                        palette.border
                                    } else if focused {
                                        ring
                                    } else {
                                        input_border
                                    };
                                    window.paint_quad(quad(
                                        bounds.inset(if focused && ring_outside {
                                            px(-1.)
                                        } else {
                                            px(0.)
                                        }),
                                        position.corners_at(radius),
                                        border.opacity(0.),
                                        px(1.),
                                        border,
                                        gpui::BorderStyle::Solid,
                                    ));
                                }
                                if open {
                                    let focus = view.read(cx).focus.clone();
                                    window.handle_input(
                                        &focus,
                                        ElementInputHandler::new(bounds, view),
                                        cx,
                                    );
                                }
                            },
                        )
                        .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(2.))
                            .top_0()
                            .w(px(16.))
                            .h(height)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(colors.muted)
                            .child("⌄"),
                    )
                    .children(popup),
            ),
            radius,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{
        Entity, Modifiers, ScrollDelta, TestAppContext, VisualTestContext, WindowOptions, rgb,
    };
    use tweeq_core::EditOperation;

    struct ClippedDropdown {
        field: Entity<Dropdown>,
        top: Pixels,
        cover: bool,
    }

    impl Render for ClippedDropdown {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top(self.top)
                        .left(px(40.))
                        .w(px(224.))
                        .child(self.field.clone()),
                )
                .children(self.cover.then(|| {
                    Popover::new(
                        Bounds::default(),
                        PopoverPlacement::At(point(px(30.), px(208.))),
                    )
                    .with_priority(3)
                    .layer(div().w(px(250.)).h(px(22.)).occlude())
                }))
        }
    }

    #[test]
    fn dropdown_fades_grows_scrolls_then_releases_the_edge_on_exit_escape_and_clip() {
        for hosted in [false, true] {
            let cx = &TestAppContext::single();
            let palette = NumberPalette {
                border: rgb(0xc02384).into(),
                ..NumberPalette::default()
            };
            let window = cx.update(|cx| {
                cx.open_window(WindowOptions::default(), |window, cx| {
                    window.activate_window();
                    if hosted {
                        let mut style = StyleProfile::tweeq(palette);
                        style.metrics.list_row = px(32.);
                        StyleProfile::apply(window, cx, Some(style));
                    }
                    let field = cx.new(|cx| {
                        Dropdown::new(
                            ParamId::from_static("dropdown-motion"),
                            "Options",
                            (0..10)
                                .map(|i| ChoiceOption::new(i.to_string(), format!("Option {i}")))
                                .collect(),
                            |_| "0".into(),
                            window,
                            cx,
                        )
                    });
                    field.update(cx, |field, cx| field.set_palette(palette, cx));
                    cx.new(|_| ClippedDropdown {
                        field,
                        top: px(90.),
                        cover: false,
                    })
                })
                .unwrap()
            });
            let host = cx.update(|cx| window.entity(cx).unwrap());
            let field = cx.read(|cx| host.read(cx).field.clone());
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_resize(size(px(400.), px(230.)));
            let draw = |visual: &mut VisualTestContext| {
                visual.update(|window, cx| {
                    window.draw(cx).clear(cx);
                    let scale = window.scale_factor();
                    window
                        .painted_quads()
                        .iter()
                        .find(|quad| {
                            quad.border_color.h == palette.border.h
                                && quad.bounds.size.width.as_f32() / scale > 224.
                        })
                        .map(|quad| (quad.bounds, quad.border_color.a))
                })
            };
            let menu = |visual: &mut VisualTestContext| {
                visual.update(|window, cx| {
                    let field = field.read(cx);
                    field.layout(field.search.as_ref().unwrap(), window, cx)
                })
            };
            assert!(draw(&mut visual).is_none());
            let trigger = cx.read(|cx| field.read(cx).anchor.center());
            visual.simulate_click(trigger, Modifiers::none());
            draw(&mut visual);
            let start = menu(&mut visual);
            assert!(start.can_scroll(Edge::Down) && !start.can_scroll(Edge::Up));
            assert_eq!(start.bounds.top() + BORDER, trigger.y - CONTROL / 2.);
            frame(&mut visual, 32);
            let (during, alpha) = draw(&mut visual).unwrap();
            assert!((alpha - 0.6846).abs() < 0.002, "{alpha}");
            frame(&mut visual, 32);
            let (settled, alpha) = draw(&mut visual).unwrap();
            assert_eq!(during, settled);
            assert_eq!(alpha, 1.);

            let bottom = point(start.bounds.center().x, start.bounds.bottom() - px(6.));
            visual.simulate_mouse_move(bottom, None, Modifiers::none());
            draw(&mut visual);
            let cover = |visual: &mut VisualTestContext, cover| {
                visual.update(|_, cx| {
                    host.update(cx, |host, cx| {
                        host.cover = cover;
                        cx.notify();
                    })
                });
                draw(visual);
            };
            cover(&mut visual, true);
            frame(&mut visual, 16);
            assert_eq!(menu(&mut visual).bounds, start.bounds);
            cover(&mut visual, false);
            assert_eq!(frame(&mut visual, 16), 0);
            visual.simulate_mouse_move(bottom, None, Modifiers::none());
            draw(&mut visual);
            frame(&mut visual, 16);
            draw(&mut visual);
            let grown = menu(&mut visual);
            assert_eq!(start.bounds.top() - grown.bounds.top(), EDGE_STEP);
            assert_eq!(grown.bounds.bottom(), start.bounds.bottom());
            assert_eq!(grown.offset, start.offset);
            for _ in 0..60 {
                frame(&mut visual, 16);
                draw(&mut visual);
            }
            let end = menu(&mut visual);
            assert_eq!(end.bounds.top(), MARGIN);
            assert_eq!(end.offset, end.clamp(end.content_height));
            assert!(!end.can_scroll(Edge::Down) && end.can_scroll(Edge::Up));
            assert_eq!(frame(&mut visual, 16), 0);

            let top = point(end.bounds.center().x, end.bounds.top() + px(6.));
            visual.simulate_event(ScrollEvent {
                position: top,
                delta: ScrollDelta::Pixels(point(px(0.), px(5.))),
                ..Default::default()
            });
            assert_eq!(menu(&mut visual).offset, end.offset - px(5.));
            visual.simulate_mouse_move(top, None, Modifiers::none());
            draw(&mut visual);
            frame(&mut visual, 16);
            draw(&mut visual);
            let up = menu(&mut visual);
            assert_eq!(up.offset, end.offset - px(5.) - EDGE_STEP);
            visual.simulate_mouse_move(point(px(390.), px(220.)), None, Modifiers::none());
            frame(&mut visual, 16);
            assert_eq!(menu(&mut visual).offset, up.offset);

            visual.simulate_keystrokes("escape");
            assert!(draw(&mut visual).is_none());
            visual.simulate_click(trigger, Modifiers::none());
            draw(&mut visual);
            assert_eq!(menu(&mut visual).offset, start.offset);
            visual.simulate_mouse_move(bottom, None, Modifiers::none());
            draw(&mut visual);
            visual.update(|_, cx| {
                host.update(cx, |host, cx| {
                    host.top = px(-80.);
                    cx.notify();
                })
            });
            assert!(draw(&mut visual).is_none());
            frame(&mut visual, 16);
            cx.read(|cx| assert!(field.read(cx).search.is_none()));
        }
    }

    fn options() -> Vec<ChoiceOption> {
        [
            ("a", "Apple"),
            ("b", "Banana"),
            ("c", "Cherry"),
            ("g", "Green apple"),
        ]
        .into_iter()
        .map(|(id, label)| ChoiceOption::new(id, label))
        .collect()
    }

    #[test]
    fn ranks_fuzzy_results_and_cycles_without_selecting_empty_results() {
        let options = options();
        assert_eq!(matches_for(&options, "APPLE"), [0, 3]);
        assert_eq!(matches_for(&options, "bnn"), [1]);
        assert_eq!(matches_for(&options, "appel"), [0, 3]);
        let mut state = Search::open(&options, "a".into());
        assert_eq!(state.step(-1), Some(3));
        state.filter(&options, "bnn".into());
        assert_eq!(state.confirm(), Some(1));
        assert_eq!(state.step(1), Some(1));
        state.filter(&options, "xyz".into());
        assert_eq!(state.confirm(), None);
        assert_eq!(state.step(-1), None);
        assert_eq!(state.initial, "a");
    }

    #[test]
    fn overlaps_the_previous_selection_then_scrolls_inside_the_viewport() {
        let anchor = Bounds::new(point(px(40.), px(92.)), size(px(224.), CONTROL));
        let viewport = size(px(400.), px(230.));
        let short = Menu::plan(anchor, viewport, 4, 2, false, (None, px(0.)), CONTROL);
        assert_eq!(short.bounds.top() + BORDER + CONTROL * 2., anchor.top());
        assert!(!short.can_scroll(Edge::Up) && !short.can_scroll(Edge::Down));
        let long = Menu::plan(anchor, viewport, 100, 20, false, (None, px(0.)), CONTROL);
        assert_eq!(
            long.bounds.top() + BORDER + CONTROL * 20. - long.offset,
            anchor.top()
        );
        assert_eq!(long.bounds.bottom(), viewport.height - MARGIN);
        assert!(long.visible(100).contains(&20));
        assert!(long.reveal(99) > long.offset);
        let room_above = Menu::plan(anchor, viewport, 100, 1, false, (None, px(0.)), CONTROL);
        let grown = Menu::plan(
            anchor,
            viewport,
            100,
            1,
            false,
            (Some(room_above.offset), EDGE_STEP),
            CONTROL,
        );
        assert_eq!(room_above.bounds.top() - grown.bounds.top(), EDGE_STEP);
        assert_eq!(grown.bounds.bottom(), room_above.bounds.bottom());
        assert_eq!(grown.offset, room_above.offset);
        let low = Bounds::new(point(px(40.), px(198.)), anchor.size);
        let edited = Menu::plan(low, viewport, 3, 0, true, (None, px(0.)), CONTROL);
        assert!(edited.bounds.bottom() < low.top());
    }

    #[test]
    fn dropdown_preview_closes_once_and_empty_results_cannot_commit() {
        let options = options();
        let mut edit = ValueEdit::new(ParamId::from_static("dropdown"));
        for (allow_commit, empty) in [(false, false), (true, true), (true, false)] {
            let mut search = Search::open(&options, "b".into());
            assert!(edit.begin(search.initial.clone()));
            search.active = Some(2);
            edit.preview(search.preview_value(&options));
            if empty {
                search.filter(&options, "xyz".into());
                edit.preview(search.preview_value(&options));
            }
            search.finish(&options, &mut edit, allow_commit);
            let events = edit.drain().collect::<Vec<_>>();
            assert!(
                matches!(events.as_slice(), [EditEvent::Begin { .. }, EditEvent::Update { operation: EditOperation::SetString(value), .. }, ..] if value == "c")
            );
            assert!(
                events
                    .iter()
                    .all(|event| event.session() == events[0].session())
            );
            assert_eq!(events.len(), if empty { 4 } else { 3 });
            assert_eq!(
                matches!(events.last(), Some(EditEvent::Commit { .. })),
                allow_commit && !empty
            );
        }
    }
}

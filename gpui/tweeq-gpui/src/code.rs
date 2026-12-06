use std::{collections::VecDeque, ops::Range};

use gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, DispatchPhase, ElementInputHandler,
    EventEmitter, FocusHandle, Focusable, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, Role, ScrollEvent, ShapedLine, SharedString, Subscription, TextAlign, Window,
    canvas, div, fill, point, prelude::*, px, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::{
    EditEvent, NumberPalette, ParamId, StyleProfile,
    text::{Draft, impl_draft_input_handler, shape_line},
    value_edit::ValueEdit,
};

const HISTORY: usize = 128;

/// Native multiline plain text. The host owns the committed value and may use
/// `language()` as metadata for its own tooling; input never runs the text.
/// Ctrl+Enter or blur commits one edit. Esc drops the draft. Ctrl+Z/Y inside
/// the editor applies only to the current draft.
pub struct Code {
    label: SharedString,
    language: SharedString,
    read: Box<dyn Fn(&App) -> String>,
    edit: ValueEdit<String>,
    focus: FocusHandle,
    palette: NumberPalette,
    read_only: bool,
    baseline: String,
    accepted: Draft,
    undo: VecDeque<Draft>,
    redo: Vec<Draft>,
    draft: Option<Draft>,
    text_layout: Option<CodeLayout>,
    scroll: Point<Pixels>,
    reveal: bool,
    selecting: bool,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<EditEvent> for Code {}

impl Focusable for Code {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Code {
    pub fn new(
        id: ParamId,
        label: impl Into<SharedString>,
        read: impl Fn(&App) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let blur = cx.on_blur(&focus, window, |this, window, cx| {
            if window.is_window_active() {
                this.commit(window, cx);
            } else {
                this.cancel(window, cx);
            }
            this.selecting = false;
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
        });
        let view = cx.weak_entity();
        // GPUI dispatches bound actions before bubbled key events. Scope the
        // interceptor to this focus so background commands never edit other fields.
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let Some(view) = view.upgrade() else { return };
            let code = view.read(cx);
            if !code.focus.is_focused(window) {
                return;
            }
            let key = &event.keystroke;
            if crate::pane_modal::in_modal(window) {
                let clean_escape = key.key == "escape"
                    && code
                        .draft
                        .as_ref()
                        .is_none_or(|draft| draft.marked.is_none() && draft.text == code.baseline);
                let typing = key.key_char.is_some() && !matches!(key.key.as_str(), "enter" | "tab");
                if clean_escape || typing {
                    return;
                }
            }
            view.update(cx, |this, cx| this.key(key, window, cx));
            cx.stop_propagation();
        });
        let baseline = read(cx);
        let draft = Draft::multiline(baseline.clone());
        Self {
            label: label.into(),
            language: "plaintext".into(),
            read: Box::new(read),
            edit: ValueEdit::new(id),
            focus,
            palette: NumberPalette::default(),
            read_only: false,
            baseline,
            accepted: draft.clone(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            draft: Some(draft),
            text_layout: None,
            scroll: point(px(0.), px(0.)),
            reveal: false,
            selecting: false,
            _subscriptions: [blur, activation, keys],
        }
    }

    pub fn with_language(mut self, language: impl Into<SharedString>) -> Self {
        self.language = language.into();
        self
    }

    pub fn language(&self) -> &SharedString {
        &self.language
    }

    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn cancel(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.reset((self.read)(cx));
        self.notify_input(window, cx);
    }

    pub fn commit(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.sync(cx);
        let draft = self.draft.as_ref().unwrap();
        if draft.marked.is_some() {
            self.cancel(window, cx);
        } else if !self.read_only && self.baseline != draft.text {
            self.edit.apply(self.baseline.clone(), draft.text.clone());
            self.baseline.clone_from(&draft.text);
            self.undo.clear();
            self.redo.clear();
            for event in self.edit.drain() {
                cx.emit(event);
            }
            self.notify_input(window, cx);
        }
    }

    fn reset(&mut self, value: String) {
        let draft = Draft::multiline(value.clone());
        self.baseline = value;
        self.accepted = draft.clone();
        self.draft = Some(draft);
        self.undo.clear();
        self.redo.clear();
        self.selecting = false;
        self.reveal = true;
    }

    fn sync(&mut self, cx: &App) -> bool {
        let value = (self.read)(cx);
        if value == self.baseline {
            return false;
        }
        self.reset(value);
        true
    }

    fn prepare_input(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.sync(cx) {
            self.notify_input(window, cx);
            // An IME callback may still refer to the replaced document's UTF-16 indices.
            return false;
        }
        !self.read_only && self.focus.is_focused(window)
    }

    fn remember(&mut self, before: Draft) {
        if self.undo.len() == HISTORY {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
    }

    fn input_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let draft = self.draft.as_ref().unwrap();
        if draft.marked.is_none() {
            let before = std::mem::replace(&mut self.accepted, draft.clone());
            if before.text != draft.text {
                self.remember(before);
                self.redo.clear();
            }
        }
        self.notify_input(window, cx);
    }

    fn notify_input(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.reveal = true;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn selection_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let draft = self.draft.as_ref().unwrap();
        if draft.marked.is_none() && self.accepted.text == draft.text {
            self.accepted.move_to(draft.anchor(), false);
            self.accepted.move_to(draft.caret, true);
        }
        self.reveal = true;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn history(&mut self, redo: bool, window: &Window, cx: &mut Context<Self>) {
        if redo {
            if let Some(next) = self.redo.pop() {
                let previous = std::mem::replace(&mut self.accepted, next);
                self.remember(previous);
            }
        } else if let Some(previous) = self.undo.pop_back() {
            self.redo
                .push(std::mem::replace(&mut self.accepted, previous));
        }
        self.draft = Some(self.accepted.clone());
        self.notify_input(window, cx);
    }

    fn key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        self.sync(cx);
        let draft = self.draft.as_mut().unwrap();
        if draft.marked.is_some() {
            return;
        }
        let shortcut = key.modifiers.control || key.modifiers.platform;
        let shift = key.modifiers.shift;
        match key.key.as_str() {
            "escape" => self.cancel(window, cx),
            "enter" if shortcut => self.commit(window, cx),
            "enter" if !self.read_only => {
                draft.replace(None, "\n");
                self.input_changed(window, cx);
            }
            "tab" if !shortcut && !key.modifiers.alt => {
                self.commit(window, cx);
                if shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "z" | "y" if shortcut && !self.read_only => {
                self.history(key.key == "y" || shift, window, cx)
            }
            "up" | "down" | "home" | "end" => {
                let position = line_motion(&draft.text, draft.caret, &key.key, shortcut);
                draft.move_to(position, shift);
                self.selection_changed(window, cx);
            }
            name if !self.read_only || matches!(name, "a" | "c" | "left" | "right") => {
                let text_command = matches!(name, "v" | "x" | "delete" | "backspace");
                if draft.key(key, cx) {
                    if text_command {
                        self.input_changed(window, cx);
                    } else {
                        self.selection_changed(window, cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn move_to(
        &mut self,
        position: Point<Pixels>,
        extend: bool,
        clicks: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let draft = self.draft.as_mut().unwrap();
        if draft.marked.is_some() {
            return;
        }
        let Some(index) = self
            .text_layout
            .as_ref()
            .and_then(|layout| layout.hit(&draft.text, position))
        else {
            return;
        };
        draft.move_to(index, extend);
        let range = match clicks {
            2 => draft
                .text
                .split_word_bound_indices()
                .find_map(|(start, word)| {
                    let range = start..start + word.len();
                    range.contains(&index).then_some(range)
                }),
            3.. => Some(line_bounds(&draft.text, index)),
            _ => None,
        };
        if let Some(range) = range {
            draft.move_to(range.start, false);
            draft.move_to(range.end, true);
        }
        self.selection_changed(window, cx);
    }

    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(layout) = &self.text_layout else {
            return;
        };
        let delta = event.delta.pixel_delta(layout.row_height);
        let next = point(
            (self.scroll.x
                - if event.shift {
                    delta.x + delta.y
                } else {
                    delta.x
                })
            .clamp(px(0.), layout.max_x),
            (self.scroll.y - if event.shift { px(0.) } else { delta.y })
                .clamp(px(0.), layout.max_y),
        );
        if next != self.scroll {
            self.scroll = next;
            self.reveal = false;
            cx.stop_propagation();
            cx.notify();
        }
    }
}

impl Render for Code {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(cx);
        let focused = self.focus.is_focused(window);
        let style = StyleProfile::resolve(window, cx, self.palette);
        let themed = StyleProfile::active(window, cx).is_some();
        let colors = &style.colors;
        let text_palette = style.text_palette(self.palette);
        let row_height = style.mono_line_height;
        let view = cx.weak_entity();
        div()
            .id("tweeq-code")
            .role(Role::TextInput)
            .aria_label(self.label.clone())
            .aria_value(self.draft.as_ref().unwrap().text.clone())
            .track_focus(&self.focus)
            .on_key_up(|_, _, cx| cx.stop_propagation())
            .on_scroll(cx.listener(Self::wheel))
            .w_full()
            .min_w_0()
            .h(if themed {
                row_height * 10. + px(60.)
            } else {
                px(240.)
            })
            .border_1()
            .border_color(if focused { colors.ring } else { colors.border })
            .rounded(style.metrics.radius)
            .bg(colors.input)
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(style.metrics.input_padding)
            .child(
                div()
                    .text_size(if themed { style.text_size } else { px(11.) })
                    .text_color(colors.muted)
                    .truncate()
                    .child(format!(
                        "{} · {}{}",
                        self.label,
                        self.language,
                        if self.read_only { " · Read only" } else { "" }
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .cursor(CursorStyle::IBeam)
                    .font_family(style.mono_font.clone().unwrap_or_else(|| "Consolas".into()))
                    .text_size(style.mono_size)
                    .line_height(row_height)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus, cx);
                            this.move_to(
                                event.position,
                                event.modifiers.shift,
                                event.click_count,
                                window,
                                cx,
                            );
                            this.selecting = true;
                            cx.stop_propagation();
                        }),
                    )
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| {
                                let drag = view.clone();
                                window.on_mouse_event(
                                    move |event: &MouseMoveEvent, phase, window, cx| {
                                        if phase == DispatchPhase::Capture {
                                            let _ = drag.update(cx, |this, cx| {
                                                if this.selecting
                                                    && event.pressed_button
                                                        == Some(MouseButton::Left)
                                                {
                                                    this.move_to(
                                                        event.position,
                                                        true,
                                                        0,
                                                        window,
                                                        cx,
                                                    );
                                                } else {
                                                    this.selecting = false;
                                                }
                                            });
                                        }
                                    },
                                );
                                if let Some(view) = view.upgrade() {
                                    if focused {
                                        let focus = view.read(cx).focus.clone();
                                        window.handle_input(
                                            &focus,
                                            ElementInputHandler::new(bounds, view.clone()),
                                            cx,
                                        );
                                    }
                                    view.update(cx, |this, cx| {
                                        let layout = CodeLayout::paint(
                                            this,
                                            bounds,
                                            focused,
                                            row_height,
                                            text_palette,
                                            window,
                                            cx,
                                        );
                                        this.text_layout = Some(layout);
                                    });
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
    }
}

struct CodeLine {
    start: usize,
    origin: Point<Pixels>,
    shape: ShapedLine,
}

struct CodeLayout {
    text: String,
    clip: Bounds<Pixels>,
    lines: Vec<CodeLine>,
    max_x: Pixels,
    max_y: Pixels,
    row_height: Pixels,
}

impl CodeLayout {
    fn paint(
        editor: &mut Code,
        clip: Bounds<Pixels>,
        focused: bool,
        row_height: Pixels,
        palette: NumberPalette,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let draft = editor.draft.as_ref().unwrap();
        let mut ranges = Vec::new();
        let mut start = 0;
        for (index, row) in draft.text.split('\n').enumerate() {
            let line = row.strip_suffix('\r').unwrap_or(row);
            ranges.push((index, start, line));
            start += row.len() + 1;
        }
        let mut scroll = editor.scroll;
        let max_y = (row_height * ranges.len() as f32 - clip.size.height).max(px(0.));
        let caret_row = ranges.partition_point(|(_, start, _)| *start <= draft.caret) - 1;
        let caret_top = row_height * caret_row as f32;
        if editor.reveal {
            scroll.y = scroll
                .y
                .min(caret_top)
                .max(caret_top + row_height - clip.size.height);
        }
        scroll.y = scroll.y.clamp(px(0.), max_y);
        let first = ((scroll.y / row_height).floor() as usize).min(ranges.len() - 1);
        let count = ((clip.size.height / row_height).ceil() as usize) + 1;
        let mut lines = Vec::new();
        let mut max_x = scroll.x;
        for &(index, start, text) in ranges.iter().skip(first).take(count) {
            let end = start + text.len();
            let marked = draft.marked.as_ref().and_then(|marked| {
                let left = marked.start.max(start);
                let right = marked.end.min(end);
                (left < right).then(|| left - start..right - start)
            });
            let shape = shape_line(text.into(), marked, palette, window);
            max_x = max_x.max(shape.width + px(2.) - clip.size.width);
            if editor.reveal && index == caret_row {
                let x = shape.x_for_index(draft.caret.min(end) - start);
                scroll.x = scroll
                    .x
                    .min(x)
                    .max(x + px(2.) - clip.size.width)
                    .max(px(0.));
            }
            let y = clip.top() + row_height * index as f32 - scroll.y;
            lines.push(CodeLine {
                start,
                origin: point(clip.left(), y),
                shape,
            });
        }
        for line in &mut lines {
            line.origin.x -= scroll.x;
        }
        let layout = Self {
            text: draft.text.clone(),
            clip,
            lines,
            max_x,
            max_y,
            row_height,
        };
        editor.scroll = scroll;
        editor.reveal = false;
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            let selection = draft.selection();
            if focused && !selection.is_empty() {
                for bounds in layout.selection_bounds(&draft.text, selection) {
                    window.paint_quad(fill(bounds, palette.selection));
                }
            }
            for line in &layout.lines {
                let _ =
                    line.shape
                        .paint(line.origin, row_height, TextAlign::Left, None, window, cx);
            }
            if focused
                && draft.selection().is_empty()
                && let Some(caret) = layout
                    .selection_bounds(&draft.text, draft.caret..draft.caret)
                    .first()
            {
                window.paint_quad(fill(
                    Bounds::new(caret.origin, size(px(1.), row_height)),
                    palette.focus,
                ));
            }
        });
        layout
    }

    fn selection_bounds(&self, text: &str, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        if self.text != text {
            return Vec::new();
        }
        self.lines
            .iter()
            .filter_map(|line| {
                let end = line.start + line.shape.text.len();
                let left = range.start.max(line.start);
                let right = range.end.min(end);
                let line_break = range.start <= end && range.end > end && end < text.len();
                if left > right || left == right && !range.is_empty() && !line_break {
                    return None;
                }
                let low = line.shape.x_for_index(left - line.start);
                let high = line.shape.x_for_index(right - line.start);
                let width = (high - low).abs() + if line_break { px(5.) } else { px(0.) };
                Some(Bounds::new(
                    line.origin + point(low.min(high), px(0.)),
                    size(width, self.row_height),
                ))
            })
            .collect()
    }

    fn index_at(&self, text: &str, point: Point<Pixels>) -> Option<usize> {
        self.clip
            .contains(&point)
            .then(|| self.hit(text, point))
            .flatten()
    }

    fn hit(&self, text: &str, point: Point<Pixels>) -> Option<usize> {
        if text != self.text {
            return None;
        }
        let first = self.lines.first()?;
        let row = ((point.y - first.origin.y) / self.row_height).floor() as usize;
        let line = &self.lines[row.min(self.lines.len() - 1)];
        Some(line.start + line.shape.closest_index_for_x(point.x - line.origin.x))
    }
}

impl_draft_input_handler!(Code, prepare_input, read_only);

fn line_bounds(text: &str, caret: usize) -> Range<usize> {
    let start = text[..caret].rfind('\n').map_or(0, |index| index + 1);
    let end = text[caret..]
        .find('\n')
        .map_or(text.len(), |index| caret + index);
    start..if end > start && text.as_bytes()[end - 1] == b'\r' {
        end - 1
    } else {
        end
    }
}

fn line_motion(text: &str, caret: usize, key: &str, shortcut: bool) -> usize {
    let line = line_bounds(text, caret);
    let adjacent = match key {
        "home" => return if shortcut { 0 } else { line.start },
        "end" => return if shortcut { text.len() } else { line.end },
        "up" if line.start > 0 => line_bounds(text, line.start - 1),
        "down" => {
            let Some(next) = text[caret..].find('\n') else {
                return text.len();
            };
            line_bounds(text, caret + next + 1)
        }
        _ => return 0,
    };
    let column = text[line.start..caret].graphemes(true).count();
    text[adjacent.clone()]
        .grapheme_indices(true)
        .nth(column)
        .map_or(adjacent.end, |(byte, _)| adjacent.start + byte)
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui::{
        ClipboardItem, Entity, InputHandler, KeyBinding, Modifiers, TestAppContext,
        VisualTestContext, WindowOptions, actions,
    };

    use super::*;
    use crate::EditOperation;

    actions!(code_test, [BackgroundCommand]);

    #[derive(Default)]
    struct Host {
        value: String,
        events: Vec<EditEvent>,
    }

    fn open(
        read_only: bool,
        cx: &mut TestAppContext,
    ) -> (VisualTestContext, Entity<Code>, Entity<Host>, Subscription) {
        let (window, code, host, events) = cx.update(|cx| {
            let host = cx.new(|_| Host {
                value: "old".into(),
                ..Host::default()
            });
            let window = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    let host = host.clone();
                    cx.new(|cx| {
                        Code::new(
                            ParamId::from_static("code"),
                            "Code",
                            move |cx| host.read(cx).value.clone(),
                            window,
                            cx,
                        )
                        .with_read_only(read_only)
                    })
                })
                .unwrap();
            let code = window.entity(cx).unwrap();
            let events = host.update(cx, |_, cx| {
                cx.subscribe(&code, |host, _, event, _| {
                    if let EditEvent::Update {
                        operation: EditOperation::SetString(text),
                        ..
                    } = event
                    {
                        host.value.clone_from(text);
                    }
                    host.events.push(event.clone());
                })
            });
            (window, code, host, events)
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, cx| {
            window.activate_window();
            window.draw(cx).clear(cx);
        });
        visual.simulate_click(point(px(12.), px(44.)), Modifiers::none());
        visual.update(|window, cx| assert!(code.read(cx).focus.is_focused(window)));
        (visual, code, host, events)
    }

    #[test]
    fn code_keyboard_clipboard_composition_and_host_commit_are_isolated() {
        let cx = &mut TestAppContext::single();
        let background = Rc::new(Cell::new(0));
        cx.update(|cx| {
            let background = background.clone();
            cx.bind_keys([KeyBinding::new("f6", BackgroundCommand, None)]);
            cx.on_action(move |_: &BackgroundCommand, _| background.set(background.get() + 1));
        });
        let (mut window, code, host, _events) = open(false, cx);
        window.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string("a\r\nb".into()));
        });
        window.simulate_keystrokes("f6 ctrl-a ctrl-v end enter");
        window.update(|_, cx| {
            assert_eq!(code.read(cx).draft.as_ref().unwrap().text, "a\r\nb\n");
            assert_eq!(host.read(cx).value, "old");
        });
        window.simulate_keystrokes("ctrl-z ctrl-y");
        window.update(|window, cx| {
            let mut input = ElementInputHandler::new(Bounds::default(), code.clone());
            input.replace_and_mark_text_in_range(None, "にほん", Some(3..3), window, cx);
            assert_eq!(input.marked_text_range(window, cx), Some(5..8));
            input.replace_text_in_range(None, "日本", window, cx);
        });
        window.simulate_keystrokes("ctrl-enter");
        window.update(|_, cx| {
            let host = host.read(cx);
            assert_eq!(host.value, "a\r\nb\n日本");
            assert!(matches!(
                host.events.as_slice(),
                [
                    EditEvent::Begin { .. },
                    EditEvent::Update { .. },
                    EditEvent::Commit { .. },
                ]
            ));
        });
        assert_eq!(background.get(), 0);
        window.simulate_keystrokes("ctrl-a ctrl-v escape");
        window.update(|window, cx| {
            assert_eq!(code.read(cx).draft.as_ref().unwrap().text, "a\r\nb\n日本");
            window.blur(cx);
        });
        window.simulate_keystrokes("f6");
        assert_eq!(background.get(), 1);
    }

    #[test]
    fn read_only_and_external_replacement_win_over_pending_input() {
        let cx = &mut TestAppContext::single();
        for read_only in [true, false] {
            let (mut visual, code, host, _events) = open(read_only, cx);
            visual.simulate_keystrokes("ctrl-a enter");
            visual.update(|window, cx| {
                let mut input = ElementInputHandler::new(Bounds::default(), code.clone());
                if !read_only {
                    host.update(cx, |host, _| host.value = "external".into());
                }
                input.replace_text_in_range(Some(0..1), "stale", window, cx);
            });
            visual.simulate_keystrokes("ctrl-enter");
            visual.update(|_, cx| {
                let host = host.read(cx);
                assert!(host.events.is_empty());
                assert_eq!(host.value, if read_only { "old" } else { "external" });
                assert_eq!(code.read(cx).draft.as_ref().unwrap().text, host.value);
            });
        }
    }
}

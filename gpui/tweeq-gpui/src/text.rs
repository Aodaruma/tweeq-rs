use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, Keystroke, Pixels, Point, ShapedLine,
    SharedString, TextAlign, TextRun, UnderlineStyle, Window, fill, point, px, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::NumberPalette;

#[derive(Clone)]
pub(crate) struct Draft {
    pub(crate) text: String,
    pub(crate) caret: usize,
    pub(crate) modified: bool,
    anchor: usize,
    pub(crate) marked: Option<Range<usize>>,
    multiline: bool,
}

impl Draft {
    pub(crate) fn new(text: String) -> Self {
        Self {
            caret: text.len(),
            anchor: 0,
            text,
            modified: false,
            marked: None,
            multiline: false,
        }
    }

    pub(crate) fn multiline(text: String) -> Self {
        let mut draft = Self::new(text);
        draft.multiline = true;
        draft.move_to(0, false);
        draft
    }

    pub(crate) fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub(crate) fn anchor(&self) -> usize {
        self.anchor
    }

    pub(crate) fn move_to(&mut self, position: usize, extend: bool) {
        self.caret = position;
        if !extend {
            self.anchor = position;
        }
    }

    pub(crate) fn range_from_utf16(&self, range: Range<usize>) -> Range<usize> {
        let offset = |units: usize| {
            let mut consumed = 0;
            for (byte, ch) in self.text.char_indices() {
                if consumed + ch.len_utf16() > units {
                    return byte;
                }
                consumed += ch.len_utf16();
            }
            self.text.len()
        };
        offset(range.start)..offset(range.end.max(range.start))
    }

    pub(crate) fn range_to_utf16(&self, range: Range<usize>) -> Range<usize> {
        let offset = |byte| self.text[..byte].encode_utf16().count();
        offset(range.start)..offset(range.end)
    }

    pub(crate) fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> Range<usize> {
        let range = range
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked.take())
            .unwrap_or_else(|| self.selection());
        // Keep one line without altering the UTF-16 length reported by an IME.
        let single_line;
        let text = if self.multiline {
            text
        } else {
            single_line = text.replace(['\n', '\r', '\t'], " ");
            &single_line
        };
        self.modified |= !range.is_empty() || !text.is_empty();
        self.text.replace_range(range.clone(), text);
        let end = range.start + text.len();
        self.move_to(end, false);
        self.marked = None;
        range.start..end
    }

    pub(crate) fn replace_marked(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        let inserted = self.replace(range, text);
        let units = self.range_to_utf16(inserted.clone());
        if let Some(selected) = selected {
            let start = units.start.saturating_add(selected.start).min(units.end);
            let end = units.start.saturating_add(selected.end).min(units.end);
            let range = self.range_from_utf16(start..end);
            self.anchor = range.start;
            self.caret = range.end;
        }
        self.marked = (!inserted.is_empty()).then_some(inserted);
    }

    pub(crate) fn key(&mut self, key: &Keystroke, cx: &mut App) -> bool {
        if self.marked.is_some() {
            return false;
        }
        let selection = self.selection();
        let previous = self
            .text
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i < self.caret).then_some(i))
            .unwrap_or(0);
        let next = self
            .text
            .grapheme_indices(true)
            .find_map(|(i, _)| (i > self.caret).then_some(i))
            .unwrap_or(self.text.len());
        let shift = key.modifiers.shift;
        if key.modifiers.control || key.modifiers.platform {
            match key.key.as_str() {
                "a" => {
                    self.anchor = 0;
                    self.caret = self.text.len();
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.replace(None, &text);
                    }
                }
                "c" | "x" if !selection.is_empty() => {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.text[selection].into()));
                    if key.key == "x" {
                        self.replace(None, "");
                    }
                }
                _ => return false,
            }
            return true;
        }
        match key.key.as_str() {
            "left" => self.move_to(
                if shift || selection.is_empty() {
                    previous
                } else {
                    selection.start
                },
                shift,
            ),
            "right" => self.move_to(
                if shift || selection.is_empty() {
                    next
                } else {
                    selection.end
                },
                shift,
            ),
            "home" => self.move_to(0, shift),
            "end" => self.move_to(self.text.len(), shift),
            "backspace" | "delete" => {
                if selection.is_empty() {
                    self.anchor = if key.key == "backspace" {
                        previous
                    } else {
                        next
                    };
                }
                self.replace(None, "");
            }
            _ => return false,
        }
        true
    }
}

pub(crate) struct TextLayout {
    pub(crate) line: ShapedLine,
    pub(crate) bounds: Bounds<Pixels>,
}

pub(crate) struct TextPaint {
    pub(crate) text: SharedString,
    pub(crate) suffix: SharedString,
    pub(crate) palette: NumberPalette,
    pub(crate) focused: bool,
    pub(crate) left_aligned: bool,
}

pub(crate) fn shape_line(
    text: SharedString,
    marked: Option<Range<usize>>,
    palette: NumberPalette,
    window: &mut Window,
) -> ShapedLine {
    let style = window.text_style();
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color: palette.foreground,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = if let Some(marked) = marked {
        [
            TextRun {
                len: marked.start,
                ..run.clone()
            },
            TextRun {
                len: marked.len(),
                underline: Some(UnderlineStyle {
                    color: Some(palette.focus),
                    thickness: px(1.),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: text.len() - marked.end,
                ..run
            },
        ]
        .into_iter()
        .filter(|run| run.len != 0)
        .collect()
    } else {
        vec![run]
    };
    window.text_system().shape_line(
        text,
        style.font_size.to_pixels(window.rem_size()),
        &runs,
        None,
    )
}

impl TextLayout {
    pub(crate) fn paint(
        spec: TextPaint,
        draft: Option<&Draft>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let TextPaint {
            text,
            suffix,
            palette,
            focused,
            left_aligned,
        } = spec;
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = shape_line(
            text,
            draft.and_then(|draft| draft.marked.clone()),
            palette,
            window,
        );
        let suffix = (!suffix.is_empty() && draft.is_none()).then(|| {
            window.text_system().shape_line(
                suffix.clone(),
                font_size,
                &[TextRun {
                    len: suffix.len(),
                    font: style.font(),
                    color: palette.muted(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
        });
        let height = window.line_height();
        let profile = crate::StyleProfile::active(window, cx);
        let padding = profile.map_or(px(3.), |style| style.metrics.input_padding);
        let clip = Bounds::new(
            point(
                bounds.left() + padding,
                bounds.top() + (bounds.size.height - height) / 2.,
            ),
            size((bounds.size.width - padding * 2.).max(px(0.)), height),
        );
        let scroll = draft.map_or(px(0.), |draft| {
            (line.x_for_index(draft.caret) + px(2.) - clip.size.width).max(px(0.))
        });
        let width = line.width + suffix.as_ref().map_or(px(0.), |suffix| suffix.width);
        let centered = if left_aligned {
            if profile.is_some() { px(0.) } else { px(3.) }
        } else {
            ((clip.size.width - width) / 2.).max(px(0.))
        };
        let layout = Self {
            line,
            bounds: Bounds::new(
                point(clip.left() + centered - scroll, clip.top()),
                size(clip.size.width + scroll, height),
            ),
        };
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            if let Some(draft) = draft {
                let selection = draft.selection();
                if !selection.is_empty() {
                    window.paint_quad(fill(layout.bounds_for(selection), palette.selection));
                }
            }
            let _ = layout.line.paint(
                layout.bounds.origin,
                height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
            if let Some(suffix) = suffix {
                let _ = suffix.paint(
                    layout.bounds.origin + point(layout.line.width, px(0.)),
                    height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            if let Some(draft) = draft
                && draft.selection().is_empty()
                && focused
                && window.is_window_active()
            {
                let caret = layout.bounds_for(draft.caret..draft.caret);
                window.paint_quad(fill(
                    Bounds::new(caret.origin, size(px(1.), height)),
                    palette.focus,
                ));
            }
        });
        layout
    }

    pub(crate) fn bounds_for(&self, range: Range<usize>) -> Bounds<Pixels> {
        let left = self.bounds.left() + self.line.x_for_index(range.start);
        let right = self.bounds.left() + self.line.x_for_index(range.end);
        Bounds::from_corners(
            point(left.min(right), self.bounds.top()),
            point(left.max(right), self.bounds.bottom()),
        )
    }

    fn selection_bounds(&self, text: &str, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        (self.line.text.as_ref() == text)
            .then(|| self.bounds_for(range))
            .into_iter()
            .collect()
    }

    fn index_at(&self, text: &str, point: Point<Pixels>) -> Option<usize> {
        let point = self.bounds.localize(&point)?;
        (self.line.text.as_ref() == text).then(|| self.line.closest_index_for_x(point.x))
    }
}

// Editors share the UTF-16 native input protocol; each owns its layout and edits.
macro_rules! impl_draft_input_handler {
    ($field:ty $(, $prepare:ident, $read_only:ident)?) => {
        impl gpui::EntityInputHandler for $field {
            $(
                fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
                    !self.$read_only
                }
            )?
            fn text_for_range(
                &mut self,
                range: Range<usize>,
                actual_range: &mut Option<Range<usize>>,
                _: &mut Window,
                _: &mut Context<Self>,
            ) -> Option<String> {
                let draft = self.draft.as_ref()?;
                let range = draft.range_from_utf16(range);
                *actual_range = Some(draft.range_to_utf16(range.clone()));
                Some(draft.text[range].into())
            }

            fn selected_text_range(
                &mut self,
                _: bool,
                _: &mut Window,
                _: &mut Context<Self>,
            ) -> Option<gpui::UTF16Selection> {
                let draft = self.draft.as_ref()?;
                Some(gpui::UTF16Selection {
                    range: draft.range_to_utf16(draft.selection()),
                    reversed: draft.caret < draft.anchor(),
                })
            }

            fn set_selected_text_range(
                &mut self,
                range: Range<usize>,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) {
                if let Some(draft) = &mut self.draft {
                    let range = draft.range_from_utf16(range);
                    draft.move_to(range.start, false);
                    draft.move_to(range.end, true);
                    self.selection_changed(window, cx);
                }
            }

            fn text_length_utf16(
                &mut self,
                _: &mut Window,
                _: &mut Context<Self>,
            ) -> Option<usize> {
                Some(self.draft.as_ref()?.text.encode_utf16().count())
            }

            fn marked_text_range(
                &self,
                _: &mut Window,
                _: &mut Context<Self>,
            ) -> Option<Range<usize>> {
                let draft = self.draft.as_ref()?;
                Some(draft.range_to_utf16(draft.marked.clone()?))
            }

            fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
                $(if !self.$prepare(window, cx) { return; })?
                if let Some(draft) = &mut self.draft {
                    draft.marked = None;
                    self.input_changed(window, cx);
                }
            }

            fn replace_text_in_range(
                &mut self,
                range: Option<Range<usize>>,
                text: &str,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) {
                $(if !self.$prepare(window, cx) { return; })?
                if let Some(draft) = &mut self.draft {
                    draft.replace(range, text);
                    self.input_changed(window, cx);
                }
            }

            fn replace_and_mark_text_in_range(
                &mut self,
                range: Option<Range<usize>>,
                text: &str,
                selected: Option<Range<usize>>,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) {
                $(if !self.$prepare(window, cx) { return; })?
                if let Some(draft) = &mut self.draft {
                    draft.replace_marked(range, text, selected);
                    self.input_changed(window, cx);
                }
            }

            fn bounds_for_range(
                &mut self,
                range: Range<usize>,
                _: Bounds<Pixels>,
                _: &mut Window,
                _: &mut Context<Self>,
            ) -> Option<Bounds<Pixels>> {
                let draft = self.draft.as_ref()?;
                let layout = self.text_layout.as_ref()?;
                layout.selection_bounds(&draft.text, draft.range_from_utf16(range)).into_iter().next()
            }

            fn selection_bounds_for_range(
                &mut self,
                range: Range<usize>,
                _: Bounds<Pixels>,
                _: &mut Window,
                _: &mut Context<Self>,
            ) -> Vec<Bounds<Pixels>> {
                let (Some(draft), Some(layout)) = (&self.draft, &self.text_layout) else {
                    return Vec::new();
                };
                layout.selection_bounds(&draft.text, draft.range_from_utf16(range))
            }

            fn character_index_for_point(
                &mut self,
                point: Point<Pixels>,
                _: &mut Window,
                _: &mut Context<Self>,
            ) -> Option<usize> {
                let draft = self.draft.as_ref()?;
                let layout = self.text_layout.as_ref()?;
                let byte = layout.index_at(&draft.text, point)?;
                Some(draft.text[..byte].encode_utf16().count())
            }
        }
    };
}
pub(crate) use impl_draft_input_handler;

impl_draft_input_handler!(crate::Number);
impl_draft_input_handler!(crate::Color);
impl_draft_input_handler!(crate::InputString);
impl_draft_input_handler!(crate::Dropdown);
impl_draft_input_handler!(crate::Timecode);
impl_draft_input_handler!(crate::CommandPalette);

#[cfg(test)]
mod tests {
    use super::Draft;

    #[test]
    fn composition_replaces_the_marked_range_and_preserves_utf16_positions() {
        let mut draft = Draft::new("12".into());
        draft.move_to(1, false);
        draft.replace_marked(None, "𠮷あ", Some(2..3));
        assert_eq!(draft.text, "1𠮷あ2");
        assert_eq!(draft.range_to_utf16(draft.selection()), 3..4);
        assert_eq!(draft.range_to_utf16(draft.marked.clone().unwrap()), 1..4);
        draft.replace_marked(None, "３", Some(usize::MAX..usize::MAX));
        assert_eq!(draft.text, "1３2");
        assert_eq!(draft.range_to_utf16(draft.selection()), 2..2);
        draft.replace(None, "４");
        assert_eq!(draft.text, "1４2");
        assert!(draft.marked.is_none());
    }
}

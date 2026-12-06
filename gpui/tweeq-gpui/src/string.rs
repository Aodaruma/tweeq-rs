use std::rc::Rc;

use gpui::{
    App, Context, CursorStyle, DispatchPhase, ElementInputHandler, EventEmitter, FocusHandle,
    Focusable, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Role, SharedString, Subscription, Window, anchored, canvas, deferred, div, prelude::*,
    px, quad,
};
use tweeq_core::{EditEvent, ParamId};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    GroupPosition, NumberPalette, SelectionContext, StyleProfile,
    motion::{Curve, Tween},
    selection::{Intent, SelectionKind, SelectionLink, route},
    style::{RADIUS, RELATED, field},
    text::{Draft, TextLayout, TextPaint},
    value_edit::ValueEdit,
};

/// A single-line field with native IME and live previews for validated values.
pub struct InputString {
    label: SharedString,
    read: Rc<dyn Fn(&App) -> String>,
    validate: Rc<dyn Fn(&str) -> bool>,
    selection: Option<SelectionLink>,
    edit: ValueEdit<String>,
    palette: NumberPalette,
    position: GroupPosition,
    focus: FocusHandle,
    disabled: bool,
    invalid: bool,
    hovered: bool,
    hover_fill: Tween<f32>,
    focus_shadow: Tween<f32>,
    reset: Option<String>,
    menu: Option<Point<Pixels>>,
    selecting: bool,
    pub(crate) draft: Option<Draft>,
    pub(crate) text_layout: Option<TextLayout>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<EditEvent> for InputString {}

impl Focusable for InputString {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl InputString {
    pub fn new(
        id: ParamId,
        label: impl Into<SharedString>,
        read: impl Fn(&App) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let focus_in = cx.on_focus(&focus, window, |this, window, cx| {
            if this.menu.is_none() {
                this.start(window, cx);
            }
        });
        let blur = cx.on_blur(&focus, window, |this, window, cx| {
            if window.is_window_active() && this.menu.is_none() {
                this.finish(window, cx, true);
            } else if !window.is_window_active() {
                this.cancel(window, cx);
            }
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel(window, cx);
            }
        });
        Self {
            label: label.into(),
            read: Rc::new(read),
            validate: Rc::new(|_| true),
            selection: None,
            edit: ValueEdit::new(id),
            palette: NumberPalette::default(),
            position: GroupPosition::Only,
            focus,
            disabled: false,
            invalid: false,
            hovered: false,
            hover_fill: Tween::default(),
            focus_shadow: Tween::default(),
            reset: None,
            menu: None,
            selecting: false,
            draft: None,
            text_layout: None,
            _subscriptions: [focus_in, blur, activation],
        }
    }

    pub fn with_validator(mut self, validate: impl Fn(&str) -> bool + 'static) -> Self {
        self.validate = Rc::new(validate);
        self
    }

    /// Opt into window-local selection and batch edits. Configure validator and disabled state first.
    pub fn with_selection(
        mut self,
        selection: gpui::Entity<SelectionContext>,
        cx: &mut Context<Self>,
    ) -> Self {
        if !self.disabled {
            let read = self.read.clone();
            let link = SelectionLink::register(
                selection,
                self.edit.id,
                SelectionKind::String(self.validate.clone()),
                move |cx| tweeq_core::ParamValue::String(read(cx)),
                |this, window, cx| this.finish(window, cx, true),
                cx,
            );
            self.read = link.reader(self.read, |value| match value {
                tweeq_core::ParamValue::String(value) => Some(value.clone()),
                _ => None,
            });
            self.selection = Some(link);
        }
        self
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

    pub fn with_reset(mut self, default: impl Into<String>) -> Self {
        self.reset = Some(default.into());
        self
    }

    pub fn with_position(mut self, position: GroupPosition) -> Self {
        self.position = position;
        self
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.finish(window, cx, false);
        cx.notify();
    }

    fn start(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.disabled || self.draft.is_some() {
            return;
        }
        self.draft = Some(Draft::new((self.read)(cx)));
        self.input_changed(window, cx);
    }

    fn emit(&mut self, cx: &mut Context<Self>) {
        route(self.selection.as_ref(), self.edit.drain(), None, cx);
    }

    fn valid_preview(&self, draft: &Draft) -> bool {
        draft.marked.is_none() && (self.validate)(&draft.text)
    }

    pub(crate) fn finish(&mut self, window: &Window, cx: &mut Context<Self>, commit: bool) {
        self.selecting = false;
        if let Some(draft) = self.draft.take() {
            self.edit.finish(
                commit
                    && draft.marked.is_none()
                    && (!draft.modified || (self.validate)(&draft.text)),
            );
            self.emit(cx);
            self.input_changed(window, cx);
        }
    }

    pub(crate) fn input_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(draft) = &self.draft
            && draft.modified
            && self.valid_preview(draft)
        {
            self.edit.begin((self.read)(cx));
            self.edit.preview(draft.text.clone());
            route(
                self.selection.as_ref(),
                self.edit.drain(),
                Some(Intent::String(&draft.text)),
                cx,
            );
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(crate) fn selection_changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn move_to(&mut self, x: Pixels, extend: bool, window: &Window, cx: &mut Context<Self>) {
        if let (Some(draft), Some(layout)) = (&mut self.draft, &self.text_layout)
            && draft.marked.is_none()
            && layout.line.text.as_ref() == draft.text
        {
            let byte = layout.line.closest_index_for_x(x - layout.bounds.left());
            draft.move_to(byte, extend);
            self.selection_changed(window, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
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
            "enter" if !event.is_held => {
                if let Some(draft) = &mut self.draft {
                    if (self.validate)(&draft.text) {
                        self.edit.finish(true);
                        draft.modified = false;
                        self.emit(cx);
                        self.input_changed(window, cx);
                    } else {
                        self.finish(window, cx, false);
                    }
                } else {
                    self.start(window, cx);
                }
            }
            "enter" => {}
            "escape" if self.draft.is_some() || self.menu.is_some() => self.cancel(window, cx),
            "tab" => {
                self.finish(window, cx, true);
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
}

impl Render for InputString {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let colors = &style.colors;
        let kit = StyleProfile::active(window, cx).is_some();
        let input_hover = colors.input_hover;
        let ring = colors.ring;
        let radius = style.metrics.radius;
        let ring_outside = style.focus_ring;
        let focused = self.focus.is_focused(window);
        let accepts_input = focused && !self.disabled && self.menu.is_none();
        let disabled = self.disabled;
        let (background, outline_color) = if kit || disabled {
            self.hover_fill = Tween::default();
            self.focus_shadow = Tween::default();
            (
                colors.input.opacity(if disabled { 0. } else { 1. }),
                if disabled {
                    palette.border
                } else if focused {
                    ring
                } else {
                    colors.input_border
                },
            )
        } else {
            let hover =
                self.hover_fill
                    .scalar(u8::from(self.hovered) as f32, Curve::Hover, window, cx);
            let focus =
                self.focus_shadow
                    .scalar(u8::from(focused) as f32, Curve::Hover, window, cx);
            let background = palette.background.blend(palette.hover().opacity(hover));
            (background.into(), ring.opacity(focus))
        };
        let outline_outside = ring_outside && (focused || (!kit && !disabled));
        let position = self.position;
        let text: SharedString = self
            .draft
            .as_ref()
            .map_or_else(|| (self.read)(cx), |draft| draft.text.clone())
            .into();
        let invalid = self.invalid
            || self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.invalid(cx))
            || !self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.marked.is_some())
                && !(self.validate)(&text);
        let view = cx.weak_entity();
        let color = if invalid {
            colors.invalid
        } else if disabled {
            colors.muted
        } else {
            colors.foreground
        };
        let text_palette = NumberPalette {
            foreground: color,
            ..style.text_palette(palette)
        };
        self.position
            .style_at(
                style.input(
                    div()
                        .id("tweeq-string")
                        .role(Role::TextInput)
                        .aria_label(self.label.clone())
                        .aria_value(text.clone())
                        .when(!disabled, |el| el.track_focus(&self.focus))
                        .on_key_down(cx.listener(Self::key))
                        .bg(background)
                        .when(!disabled, |el| {
                            el.cursor(CursorStyle::IBeam)
                                .when(kit, |el| el.hover(move |s| s.bg(input_hover)))
                                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                    this.hovered = *hovered;
                                    cx.notify();
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                        window.focus(&this.focus, cx);
                                        this.start(window, cx);
                                        this.move_to(
                                            event.position.x,
                                            event.modifiers.shift,
                                            window,
                                            cx,
                                        );
                                        if event.click_count > 1
                                            && let Some(draft) = &mut this.draft
                                            && draft.marked.is_none()
                                        {
                                            let range = if event.click_count == 2 {
                                                draft
                                                    .text
                                                    .split_word_bound_indices()
                                                    .find(|(start, word)| {
                                                        (*start..*start + word.len())
                                                            .contains(&draft.caret)
                                                    })
                                                    .map(|(start, word)| start..start + word.len())
                                            } else {
                                                Some(0..draft.text.len())
                                            };
                                            if let Some(range) = range {
                                                draft.move_to(range.start, false);
                                                draft.move_to(range.end, true);
                                                this.selection_changed(window, cx);
                                            }
                                        }
                                        this.selecting = true;
                                    }),
                                )
                        })
                        .when(self.reset.is_some() && !disabled, |el| {
                            el.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                    this.finish(window, cx, true);
                                    this.menu = Some(event.position);
                                    window.focus(&this.focus, cx);
                                    cx.notify();
                                    cx.stop_propagation();
                                }),
                            )
                        })
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, (), window, cx| {
                                    if !disabled {
                                        let outside = view.clone();
                                        window.on_mouse_event(
                                            move |event: &MouseDownEvent, phase, window, cx| {
                                                if phase == DispatchPhase::Capture
                                                    && event.button == MouseButton::Left
                                                    && !bounds.contains(&event.position)
                                                {
                                                    let _ = outside.update(cx, |this, cx| {
                                                        this.finish(window, cx, true)
                                                    });
                                                }
                                            },
                                        );
                                        let motion = view.clone();
                                        window.on_mouse_event(
                                            move |event: &MouseMoveEvent, phase, window, cx| {
                                                if phase == DispatchPhase::Capture {
                                                    let _ = motion.update(cx, |this, cx| {
                                                        if this.selecting
                                                            && event.pressed_button
                                                                == Some(MouseButton::Left)
                                                        {
                                                            this.move_to(
                                                                event.position.x,
                                                                true,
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
                                        let up = view.clone();
                                        window.on_mouse_event(
                                            move |event: &MouseUpEvent, phase, _, cx| {
                                                if phase == DispatchPhase::Capture
                                                    && event.button == MouseButton::Left
                                                {
                                                    let _ = up.update(cx, |this, _| {
                                                        this.selecting = false
                                                    });
                                                }
                                            },
                                        );
                                    }
                                    let Some(view) = view.upgrade() else { return };
                                    view.update(cx, |this, cx| {
                                        this.text_layout = Some(TextLayout::paint(
                                            TextPaint {
                                                text,
                                                suffix: "".into(),
                                                palette: text_palette,
                                                focused,
                                                left_aligned: true,
                                            },
                                            this.draft.as_ref(),
                                            bounds,
                                            window,
                                            cx,
                                        ));
                                    });
                                    if !outline_color.is_transparent() {
                                        window.paint_quad(quad(
                                            bounds.inset(if outline_outside {
                                                px(-1.)
                                            } else {
                                                px(0.)
                                            }),
                                            position.corners_at(radius),
                                            outline_color.opacity(0.),
                                            px(1.),
                                            outline_color,
                                            gpui::BorderStyle::Solid,
                                        ));
                                    }
                                    if accepts_input {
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
                        .children(self.menu.zip(self.reset.clone()).map(|(point, reset)| {
                            deferred(
                                anchored().position(point).snap_to_window().child(
                                    div()
                                        .id("string-reset-menu")
                                        .occlude()
                                        .bg(palette.surface())
                                        .rounded(px(13.))
                                        .border_1()
                                        .border_color(palette.border)
                                        .shadow_md()
                                        .p(RELATED)
                                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                            this.menu = None;
                                            cx.notify();
                                        }))
                                        .child(field(
                                            div()
                                                .id("string-reset")
                                                .role(Role::Button)
                                                .tab_index(0)
                                                .flex()
                                                .items_center()
                                                .px_2()
                                                .rounded(RADIUS)
                                                .cursor_pointer()
                                                .child("Reset to Default")
                                                .hover(move |s| s.bg(palette.hover()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.menu = None;
                                                    if (this.validate)(&reset) {
                                                        let before = (this.read)(cx);
                                                        if (before != reset
                                                            || this.selection.as_ref().is_some_and(
                                                                |selection| selection.can_batch(cx),
                                                            ))
                                                            && this.edit.begin(before)
                                                        {
                                                            this.edit.preview(reset.clone());
                                                            this.edit.finish(true);
                                                            route(
                                                                this.selection.as_ref(),
                                                                this.edit.drain(),
                                                                Some(Intent::String(&reset)),
                                                                cx,
                                                            );
                                                        }
                                                    }
                                                    cx.notify();
                                                })),
                                            palette,
                                        )),
                                ),
                            )
                            .with_priority(1)
                        })),
                ),
                radius,
            )
            .w_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{
        EntityInputHandler, Modifiers, TestAppContext, VisualTestContext, WindowOptions, point, rgb,
    };

    #[test]
    fn field_fill_and_focus_shadow_move_without_delaying_input() {
        for palette in [NumberPalette::default(), NumberPalette::dark()] {
            let cx = &mut TestAppContext::single();
            let handle = cx.update(|cx| {
                cx.open_window(WindowOptions::default(), move |window, cx| {
                    cx.new(|cx| {
                        let mut field = InputString::new(
                            ParamId::from_static("string-motion"),
                            "Name",
                            |_| String::new(),
                            window,
                            cx,
                        );
                        field.palette = palette;
                        field
                    })
                })
                .unwrap()
            });
            let field = cx.read(|cx| handle.entity(cx).unwrap());
            let mut visual = VisualTestContext::from_window(handle.into(), cx);
            visual.update(|window, _| window.activate_window());
            let paint = |visual: &mut VisualTestContext| {
                visual.update(|window, cx| {
                    window.draw(cx).clear(cx);
                    let quads = window.painted_quads();
                    let fill = quads
                        .iter()
                        .find(|quad| {
                            quad.bounds.size.height == px(24.).scale(window.scale_factor())
                                && !quad.background.is_transparent()
                        })
                        .unwrap();
                    let outline = quads
                        .iter()
                        .find(|quad| quad.border_widths.top > Default::default());
                    (
                        fill.background,
                        outline.map(|quad| {
                            (
                                quad.border_color,
                                quad.border_widths.top.as_f32() / window.scale_factor(),
                            )
                        }),
                    )
                })
            };
            assert_eq!(paint(&mut visual), (palette.background.into(), None));
            let at = point(px(20.), px(10.));
            visual.simulate_mouse_move(at, None, Modifiers::none());
            assert_eq!(paint(&mut visual).0, palette.background.into());
            frame(&mut visual, 75);
            let mid = palette
                .background
                .blend(palette.hover().opacity(Curve::Hover.progress(0.5)));
            assert_eq!(paint(&mut visual).0, mid.into());
            frame(&mut visual, 75);
            assert_eq!(paint(&mut visual).0, palette.hover().into());

            visual.simulate_click(at, Modifiers::none());
            assert_eq!(paint(&mut visual).1, None);
            visual.update(|window, cx| {
                field.update(cx, |field, cx| {
                    assert!(field.focus.is_focused(window));
                    field.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
                    assert!(field.draft.as_ref().unwrap().marked.is_some());
                });
            });
            frame(&mut visual, 75);
            let (ink, width) = paint(&mut visual).1.unwrap();
            let mid = Curve::Hover.progress(0.5);
            assert_eq!(ink, palette.focus.opacity(mid));
            assert_eq!(width, 1.);
            visual.update(|window, cx| {
                field.update(cx, |field, cx| {
                    field.replace_text_in_range(None, "日", window, cx);
                    assert_eq!(field.draft.as_ref().unwrap().text, "日");
                });
            });
            frame(&mut visual, 75);
            assert_eq!(paint(&mut visual).1, Some((palette.focus, 1.)));
            visual.update(|window, cx| window.blur(cx));
            assert!(paint(&mut visual).1.is_some());
            frame(&mut visual, 150);
            assert_eq!(paint(&mut visual).1, None);

            let mut kit = StyleProfile::tweeq(palette);
            kit.colors.input_hover = rgb(0x634281).into();
            kit.colors.ring = rgb(0x79592e).into();
            let expected = (kit.colors.input_hover, Some((kit.colors.ring, 1.)));
            visual.update(|window, cx| {
                StyleProfile::apply(window, cx, Some(kit));
                let focus = field.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            assert_eq!(paint(&mut visual), expected);
            visual.update(|window, cx| {
                StyleProfile::apply(window, cx, None);
                window.blur(cx);
            });
            assert_eq!(paint(&mut visual), (palette.hover().into(), None));
            visual.update(|window, cx| {
                cx.set_reduce_motion(true);
                let focus = field.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            assert_eq!(paint(&mut visual).1, Some((palette.focus, 1.)));
        }
    }
}

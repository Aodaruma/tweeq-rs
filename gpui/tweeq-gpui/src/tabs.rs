use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent,
    Role, SharedString, Window, div, prelude::*, px,
};

use crate::{
    GroupAxis, NumberPalette, StyleProfile,
    button::icon_glyph,
    motion::{Curve, Tween},
};

fn normalize(id: &str) -> SharedString {
    id.split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
        .into()
}

#[derive(Clone, Debug)]
pub struct TabItem {
    id: SharedString,
    label: SharedString,
    icon: Option<SharedString>,
    disabled: bool,
    hidden: bool,
}

impl TabItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            id: normalize(&label),
            label,
            icon: None,
            disabled: false,
            hidden: false,
        }
    }

    pub fn with_id(mut self, id: &str) -> Self {
        self.id = normalize(id);
        self
    }

    pub fn id(&self) -> &SharedString {
        &self.id
    }

    pub fn with_icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }

    fn eligible(&self) -> bool {
        !self.hidden && !self.disabled
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabsChanged {
    pub active_id: Option<SharedString>,
}

type Content = dyn Fn(&str, &mut Window, &mut App) -> AnyElement;

/// A tab list with a single visible, host-rendered panel. Retain any entities
/// whose state should survive a tab switch in the host.
pub struct Tabs {
    axis: GroupAxis,
    items: Vec<TabItem>,
    default_id: Option<SharedString>,
    active_id: Option<SharedString>,
    list: FocusHandle,
    panel: FocusHandle,
    content: Option<Rc<Content>>,
    palette: NumberPalette,
    hovered: Option<SharedString>,
    ink: HashMap<SharedString, Tween<[f32; 4]>>,
}

impl EventEmitter<TabsChanged> for Tabs {}

impl Focusable for Tabs {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list.clone()
    }
}

impl Tabs {
    pub fn new(
        axis: GroupAxis,
        items: impl IntoIterator<Item = TabItem>,
        default_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Self {
        let items = unique(items);
        let default_id = default_id.map(normalize);
        let active_id = fallback(&items, None, default_id.as_ref());
        Self {
            axis,
            items,
            default_id,
            active_id,
            list: cx.focus_handle().tab_stop(true),
            panel: cx.focus_handle(),
            content: None,
            palette: NumberPalette::default(),
            hovered: None,
            ink: HashMap::new(),
        }
    }

    pub fn with_content<E: IntoElement>(
        mut self,
        content: impl Fn(&str, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |id, window, cx| {
            content(id, window, cx).into_any_element()
        }));
        self
    }

    pub fn active_id(&self) -> Option<&str> {
        self.active_id.as_deref()
    }

    /// Replace descriptors in display order; empty IDs and later duplicates
    /// are ignored. A missing, hidden or disabled active tab is reselected.
    pub fn set_items(
        &mut self,
        items: impl IntoIterator<Item = TabItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.items = unique(items);
        let eligible = |id: &SharedString| {
            self.items
                .iter()
                .any(|item| item.eligible() && &item.id == id)
        };
        self.ink.retain(|id, _| eligible(id));
        if self.hovered.as_ref().is_some_and(|id| !eligible(id)) {
            self.hovered = None;
        }
        let next = fallback(
            &self.items,
            self.active_id.as_ref(),
            self.default_id.as_ref(),
        );
        self.set_active(next, window, cx);
        cx.notify();
    }

    /// An unavailable requested ID falls back to the enabled default or first tab.
    pub fn set_active_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let next = fallback(&self.items, Some(&normalize(id)), self.default_id.as_ref());
        self.set_active(next, window, cx);
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    fn set_active(
        &mut self,
        next: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if next == self.active_id {
            return;
        }
        if self.panel.contains_focused(window, cx)
            || (next.is_none() && self.list.is_focused(window))
        {
            if next.is_some() {
                window.focus(&self.list, cx);
            } else {
                window.blur(cx);
            }
        }
        self.active_id = next;
        cx.emit(TabsChanged {
            active_id: self.active_id.clone(),
        });
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if !self.list.is_focused(window)
            || key.modifiers.control
            || key.modifiers.platform
            || key.modifiers.alt
        {
            return;
        }
        let eligible = self
            .items
            .iter()
            .filter(|item| item.eligible())
            .collect::<Vec<_>>();
        let Some(current) = eligible
            .iter()
            .position(|item| Some(&item.id) == self.active_id.as_ref())
        else {
            return;
        };
        let count = eligible.len();
        let next = match (self.axis, key.key.as_str()) {
            (GroupAxis::Horizontal, "right") | (GroupAxis::Vertical, "down") => {
                (current + 1) % count
            }
            (GroupAxis::Horizontal, "left") | (GroupAxis::Vertical, "up") => {
                (current + count - 1) % count
            }
            (_, "home") => 0,
            (_, "end") => count - 1,
            _ => return,
        };
        self.set_active(Some(eligible[next].id.clone()), window, cx);
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for Tabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vertical = matches!(self.axis, GroupAxis::Vertical);
        let style = StyleProfile::resolve(window, cx, self.palette);
        let colors = &style.colors;
        let ring = colors.ring;
        let kit = StyleProfile::active(window, cx).is_some();
        if kit {
            self.ink.clear();
        }
        let focus = self.list.is_focused(window);
        let body = self
            .active_id
            .as_ref()
            .zip(self.content.as_ref())
            .map(|(id, render)| {
                div()
                    .id(SharedString::from(format!("tab-panel:{id}")))
                    .role(Role::TabPanel)
                    .track_focus(&self.panel)
                    .min_h_0()
                    .min_w_0()
                    .size_full()
                    .child(render(id, window, cx))
            });
        let headers = self.items.iter().filter(|item| !item.hidden).map(|item| {
            let active = self.active_id.as_ref() == Some(&item.id);
            let disabled = item.disabled;
            let id = item.id.clone();
            let (label, line) = if !kit && !disabled {
                let hovered = self.hovered.as_ref() == Some(&id);
                tab_ink(
                    self.ink.entry(id.clone()).or_default(),
                    colors.tab_active_text,
                    ring,
                    active,
                    hovered,
                    window,
                    cx,
                )
            } else {
                (
                    if disabled {
                        if kit {
                            colors.muted
                        } else {
                            colors.foreground.opacity(0.25)
                        }
                    } else if active {
                        colors.tab_active_text
                    } else {
                        colors.tab_text
                    },
                    if !active {
                        colors.border.opacity(0.)
                    } else if focus && kit {
                        ring
                    } else {
                        colors.tab_active_text
                    },
                )
            };
            div()
                .id(item.id.clone())
                .role(Role::Tab)
                .aria_label(item.label.clone())
                .aria_selected(active)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(if vertical {
                    style.metrics.tab_height
                } else {
                    style.metrics.underline_tab_height
                })
                .px(px(8.))
                .text_size(style.text_size)
                .line_height(style.line_height)
                .when_some(style.font.clone(), |el, font| el.font_family(font))
                .font_weight(FontWeight::SEMIBOLD)
                .when(focus && active && !kit, |el| el.underline())
                .bg(if active {
                    colors.tab_active
                } else {
                    colors.tab
                })
                .when(vertical, |el| el.border_l(px(3.)))
                .when(!vertical, |el| el.border_b(px(3.)))
                .border_color(line)
                .text_color(label)
                .when(!disabled, |el| {
                    let hover_id = id.clone();
                    el.cursor_pointer()
                        .when(kit, |el| el.hover(move |el| el.text_color(ring)))
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.hovered = Some(hover_id.clone());
                            } else if this.hovered.as_ref() == Some(&hover_id) {
                                this.hovered = None;
                            }
                            cx.notify();
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.list, cx);
                            this.set_active_id(&id, window, cx);
                        }))
                })
                .children(item.icon.clone().map(icon_glyph))
                .child(item.label.clone())
        });
        div()
            .flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .gap(px(6.))
            .when(!vertical, |el| el.flex_col())
            .child(
                div()
                    .id("tab-list")
                    .role(Role::TabList)
                    .bg(colors.tab_bar)
                    .track_focus(&self.list.clone().tab_stop(self.active_id.is_some()))
                    .on_key_down(cx.listener(Self::key))
                    .flex()
                    .flex_none()
                    .gap(style.metrics.grouped_gap)
                    .when(vertical, |el| el.flex_col())
                    .children(headers),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .when(vertical, |el| {
                        el.border_l_1().border_color(colors.border).pl(px(6.))
                    })
                    .children(body),
            )
    }
}

fn tab_ink(
    tween: &mut Tween<[f32; 4]>,
    text: Hsla,
    accent: Hsla,
    active: bool,
    hovered: bool,
    window: &Window,
    cx: &App,
) -> (Hsla, Hsla) {
    let [label_accent, label_opacity, line_text, line_accent] = tween.sample(
        [
            u8::from(hovered) as f32,
            if active || hovered { 1. } else { 0.4 },
            u8::from(active && !hovered) as f32,
            u8::from(active && hovered) as f32,
        ],
        Curve::Hover,
        |from, to, t| std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t),
        window,
        cx,
    );
    let mix = |amount| {
        if amount == 1. {
            accent
        } else {
            text.blend(accent.opacity(amount))
        }
    };
    let label = mix(label_accent).opacity(label_opacity);
    // Blend the line's colors in proportion to their visible coverage as it fades.
    let line_opacity = line_text + line_accent;
    let line = if line_opacity > 0. {
        mix(line_accent / line_opacity).opacity(line_opacity)
    } else {
        text.opacity(0.)
    };
    (label, line)
}

fn unique(items: impl IntoIterator<Item = TabItem>) -> Vec<TabItem> {
    let mut ids = HashSet::new();
    items
        .into_iter()
        .filter(|item| !item.id.is_empty() && ids.insert(item.id.clone()))
        .collect()
}

fn fallback(
    items: &[TabItem],
    requested: Option<&SharedString>,
    default: Option<&SharedString>,
) -> Option<SharedString> {
    requested
        .into_iter()
        .chain(default)
        .find(|id| items.iter().any(|item| item.eligible() && &item.id == *id))
        .cloned()
        .or_else(|| {
            items
                .iter()
                .find(|item| item.eligible())
                .map(|item| item.id.clone())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowOptions, point, rgb};

    #[test]
    fn tab_ink_moves_on_both_axes_while_panel_and_keyboard_switch_immediately() {
        for (axis, palette, key) in [
            (GroupAxis::Horizontal, NumberPalette::default(), "right"),
            (GroupAxis::Vertical, NumberPalette::dark(), "down"),
        ] {
            let body_one: gpui::Background = rgb(0x123456).into();
            let body_two: gpui::Background = rgb(0x654321).into();
            let cx = &mut TestAppContext::single();
            let handle = cx.update(|cx| {
                cx.open_window(WindowOptions::default(), move |_, cx| {
                    cx.new(|cx| {
                        let mut tabs = Tabs::new(
                            axis,
                            [
                                TabItem::new("One"),
                                TabItem::new("Disabled").with_disabled(true),
                                TabItem::new("Hidden").with_hidden(true),
                                TabItem::new("Two"),
                            ],
                            None,
                            cx,
                        )
                        .with_content(move |id, _, _| {
                            div()
                                .size_full()
                                .bg(if id == "one" { body_one } else { body_two })
                        });
                        tabs.palette = palette;
                        tabs
                    })
                })
                .unwrap()
            });
            let tabs = cx.read(|cx| handle.entity(cx).unwrap());
            let mut visual = VisualTestContext::from_window(handle.into(), cx);
            visual.update(|window, cx| {
                window.activate_window();
                let focus = tabs.read(cx).list.clone();
                window.focus(&focus, cx);
            });
            let paint = |visual: &mut VisualTestContext, body| {
                visual.update(|window, cx| {
                    window.draw(cx).clear(cx);
                    let quads = window.painted_quads();
                    assert!(quads.iter().any(|quad| quad.background == body));
                    let scale = window.scale_factor();
                    let lines = quads
                        .into_iter()
                        .filter(|quad| {
                            // GPUI paints rectangular borders as filled strips.
                            let strip = quad.content_mask.bounds;
                            let width = if matches!(axis, GroupAxis::Horizontal) {
                                strip.size.height
                            } else {
                                strip.size.width
                            };
                            width == px(3.).scale(scale) && quad.border_color.a > 0.
                        })
                        .collect::<Vec<_>>();
                    (
                        lines,
                        window.painted_underlines().first().map(|line| line.color),
                        scale,
                    )
                })
            };
            let (lines, label, scale) = paint(&mut visual, body_one);
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0].border_color, palette.foreground);
            assert_eq!(label, Some(palette.foreground));
            let first = lines[0].bounds;
            let center = first.center();
            let at = point(px(center.x.as_f32() / scale), px(center.y.as_f32() / scale));
            visual.simulate_mouse_move(at, None, Modifiers::none());
            assert_eq!(
                paint(&mut visual, body_one).0[0].border_color,
                palette.foreground
            );
            frame(&mut visual, 75);
            let (lines, label, _) = paint(&mut visual, body_one);
            let mid = palette
                .foreground
                .blend(palette.focus.opacity(Curve::Hover.progress(0.5)));
            assert_eq!(lines[0].border_color, mid);
            assert_eq!(label, Some(mid));
            frame(&mut visual, 75);
            let (lines, label, _) = paint(&mut visual, body_one);
            assert_eq!(lines[0].border_color, palette.focus);
            assert_eq!(label, Some(palette.focus));

            visual.simulate_mouse_move(point(px(300.), px(110.)), None, Modifiers::none());
            paint(&mut visual, body_one);
            frame(&mut visual, 150);
            visual.simulate_keystrokes(key);
            let (lines, label, _) = paint(&mut visual, body_two);
            assert_eq!(lines[0].bounds, first);
            assert_eq!(label, Some(palette.foreground.opacity(0.4)));
            frame(&mut visual, 75);
            let (lines, label, _) = paint(&mut visual, body_two);
            assert_eq!(lines.len(), 2);
            assert!(lines.iter().any(|line| line.bounds == first));
            assert!(
                lines
                    .iter()
                    .all(|line| 0. < line.border_color.a && line.border_color.a < 1.)
            );
            assert!((0.4..1.).contains(&label.unwrap().a));
            frame(&mut visual, 75);
            let (lines, label, _) = paint(&mut visual, body_two);
            assert_eq!(lines.len(), 1);
            assert_eq!(label, Some(palette.foreground));
            cx.read(|cx| assert_eq!(tabs.read(cx).active_id(), Some("two")));

            let mut kit = StyleProfile::tweeq(palette);
            kit.colors.ring = rgb(0x817356).into();
            let kit_ring = kit.colors.ring;
            visual.update(|window, cx| StyleProfile::apply(window, cx, Some(kit)));
            visual.simulate_keystrokes("home");
            let (lines, label, _) = paint(&mut visual, body_one);
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0].border_color, kit_ring);
            assert_eq!(label, None);

            visual.update(|window, cx| StyleProfile::apply(window, cx, None));
            paint(&mut visual, body_one);
            visual.update(|_, cx| cx.set_reduce_motion(true));
            visual.simulate_keystrokes("end");
            let (lines, label, _) = paint(&mut visual, body_two);
            assert_eq!(lines.len(), 1);
            assert_ne!(lines[0].bounds, first);
            assert_eq!(label, Some(palette.foreground));
        }
    }
}

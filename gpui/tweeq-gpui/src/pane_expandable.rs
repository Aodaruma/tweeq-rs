use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, Global, KeyDownEvent,
    MouseDownEvent, PathBuilder, Pixels, Role, SharedString, Size, Subscription, WeakFocusHandle,
    Window, canvas, div, point, prelude::*, px, relative,
};

use crate::{
    NumberPalette, Popover, PopoverPlacement, StyleProfile,
    button::icon_glyph,
    motion::{Curve, Tween},
};

type Content = dyn Fn(&mut Window, &mut App) -> AnyElement;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaneOpenChanged(pub bool);

#[derive(Default)]
struct LightPanes(Vec<WeakFocusHandle>);
impl Global for LightPanes {}

/// A round trigger and a host-owned pane, positioned with `Popover`.
pub struct PaneExpandable {
    label: SharedString,
    icon: SharedString,
    close_icon: SharedString,
    trigger: FocusHandle,
    panel: FocusHandle,
    anchor: Bounds<Pixels>,
    placement: PopoverPlacement,
    persistent: bool,
    open: bool,
    reveal: Tween<f32>,
    panel_size: Rc<Cell<Size<Pixels>>>,
    hovering: bool,
    content: Option<Rc<Content>>,
    palette: NumberPalette,
    _escape: Subscription,
}

impl EventEmitter<PaneOpenChanged> for PaneExpandable {}

impl Focusable for PaneExpandable {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.trigger.clone()
    }
}

impl PaneExpandable {
    pub fn new(
        label: impl Into<SharedString>,
        icon: impl Into<SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let handle = window.window_handle();
        let view = cx.weak_entity();
        // Hover doesn't move focus. Let Escape dismiss even when focus is
        // elsewhere, without taking that key away from the focused editor.
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && window.window_handle() == handle {
                let _ = view.update(cx, |this, cx| {
                    if !this.persistent
                        && this.open
                        && this.top_light_pane(window, cx)
                        && !this.trigger.is_focused(window)
                        && !this.panel.contains_focused(window, cx)
                    {
                        this.set_open(false, window, cx);
                        if this.trigger.is_rendered(window) && crate::pane_modal::in_modal(window) {
                            window.prevent_default();
                        }
                    }
                });
            }
        });
        Self {
            label: label.into(),
            icon: icon.into(),
            close_icon: "×".into(),
            trigger: cx.focus_handle().tab_stop(true),
            panel: cx.focus_handle(),
            anchor: Bounds::default(),
            placement: PopoverPlacement::BottomEnd,
            persistent: false,
            open: false,
            reveal: Tween::default(),
            panel_size: Rc::default(),
            hovering: false,
            content: None,
            palette: NumberPalette::default(),
            _escape: escape,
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

    pub fn with_persistent(mut self, persistent: bool) -> Self {
        self.persistent = persistent;
        self
    }

    pub fn with_placement(mut self, placement: PopoverPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn with_close_icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.close_icon = icon.into();
        self
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !open && self.open && self.panel.contains_focused(window, cx) {
            window.focus(&self.trigger, cx);
        }
        self.change_open(open, window, cx);
    }

    fn change_open(&mut self, open: bool, window: &Window, cx: &mut Context<Self>) {
        if open != self.open {
            if self.reveal.target().is_none() {
                self.reveal.scalar(0., Curve::EaseOut, window, cx);
            }
            self.open = open;
            if open && !self.persistent {
                let panes = &mut cx.default_global::<LightPanes>().0;
                panes.retain(|focus| focus.upgrade().is_some_and(|focus| focus != self.panel));
                panes.push(self.panel.downgrade());
            }
            cx.emit(PaneOpenChanged(open));
            cx.notify();
        }
    }

    fn top_light_pane(&self, window: &Window, cx: &App) -> bool {
        // A pane remains in the rendered stack until the next frame, so one
        // pointer event never dismisses the panes behind it as well.
        cx.try_global::<LightPanes>()
            .and_then(|panes| {
                panes
                    .0
                    .iter()
                    .rev()
                    .find_map(|focus| focus.upgrade().filter(|focus| focus.is_rendered(window)))
            })
            .is_some_and(|top| top == self.panel)
    }

    fn escape(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape"
            && self.open
            && !self.persistent
            && self.top_light_pane(window, cx)
        {
            self.set_open(false, window, cx);
            window.prevent_default();
            cx.stop_propagation();
        }
    }
}

impl Render for PaneExpandable {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let style = StyleProfile::resolve(window, cx, palette);
        let tweeq = StyleProfile::active(window, cx).is_none();
        let ring = style.colors.ring;
        let anchor = self.anchor;
        let diameter = window.rem_size() * 2.;
        let view = cx.weak_entity();
        let alpha = self.reveal.scalar(
            f32::from(self.open && anchor.size.width > px(0.)),
            Curve::EaseOut,
            window,
            cx,
        );
        let panel = (anchor.size.width > px(0.) && (self.open || alpha > 0.)).then(|| {
            let body_size = self.panel_size.clone();
            let placement = self.placement;
            let inset = (1. - alpha) * 0.04;
            let across = relative(inset / 2.);
            let along = relative(inset);
            let zero = relative(0.);
            let (left, right, top, bottom) = match placement {
                PopoverPlacement::Top => (across, across, along, zero),
                PopoverPlacement::Left => (along, zero, across, across),
                PopoverPlacement::Right => (zero, along, across, across),
                PopoverPlacement::Bottom
                | PopoverPlacement::BottomStart
                | PopoverPlacement::BottomEnd => (across, across, zero, along),
                PopoverPlacement::At(_) => (across, across, across, across),
            };
            let chrome = style
                .surface(div().absolute().inset_0())
                .when(tweeq, |el| el.bg(palette.surface().opacity(0.94)))
                .left(left)
                .right(right)
                .top(top)
                .bottom(bottom)
                .children(
                    (tweeq
                        && matches!(
                            self.placement,
                            PopoverPlacement::Top
                                | PopoverPlacement::Bottom
                                | PopoverPlacement::BottomStart
                                | PopoverPlacement::BottomEnd
                        ))
                    .then(|| {
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                if bounds.size.width < px(16.) {
                                    return;
                                }
                                let x = anchor
                                    .center()
                                    .x
                                    .clamp(bounds.left() + px(8.), bounds.right() - px(8.));
                                let above = bounds.center().y < anchor.center().y;
                                let y = if above {
                                    bounds.bottom() - px(1.)
                                } else {
                                    bounds.top() + px(1.)
                                };
                                let arrow_size = px(6.) * (1. - inset);
                                let tip = if above {
                                    y + arrow_size
                                } else {
                                    y - arrow_size
                                };
                                let mut arrow = PathBuilder::fill();
                                arrow.move_to(point(x - arrow_size, y));
                                arrow.line_to(point(x, tip));
                                arrow.line_to(point(x + arrow_size, y));
                                arrow.close();
                                if let Ok(path) = arrow.build() {
                                    window.paint_path(path, palette.surface().opacity(0.94));
                                }
                            },
                        )
                        .absolute()
                        .inset_0()
                    }),
                );
            let panel = div().relative().opacity(alpha).child(chrome);
            let panel = if self.open {
                let content = self.content.as_ref().map(|render| render(window, cx));
                panel
                    .id("expandable-content")
                    .track_focus(&self.panel)
                    .occlude()
                    .p(style.metrics.popover_padding + px(1.))
                    .text_color(style.colors.popover_text)
                    .children(content)
                    .child(
                        canvas(
                            move |bounds, _, _| body_size.set(bounds.size),
                            |_, (), _, _| (),
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .when(!self.persistent, |el| {
                        el.on_mouse_down_out(cx.listener(
                            move |this, event: &MouseDownEvent, window, cx| {
                                if this.open
                                    && !anchor.contains(&event.position)
                                    && this.top_light_pane(window, cx)
                                {
                                    if this.panel.contains_focused(window, cx) {
                                        window.blur(cx);
                                    }
                                    this.change_open(false, window, cx);
                                }
                            },
                        ))
                        .on_key_down(cx.listener(Self::escape))
                    })
                    .into_any_element()
            } else {
                // The retiring chrome has no focus or input, and never renders the host's slot.
                let size = body_size.get();
                panel.w(size.width).h(size.height).into_any_element()
            };
            Popover::new(anchor, placement)
                .with_gap(px(5.))
                .layer(panel)
        });
        let icon = if self.hovering && self.open {
            &self.close_icon
        } else {
            &self.icon
        };
        div()
            .relative()
            .size(diameter)
            .flex_none()
            .child(
                div()
                    .id("expandable-trigger")
                    .role(Role::Button)
                    .aria_label(self.label.clone())
                    .aria_expanded(self.open)
                    .track_focus(&self.trigger)
                    .size_full()
                    .relative()
                    .rounded_full()
                    .border_1()
                    .border_color(style.colors.border)
                    .bg(if tweeq {
                        palette.surface().opacity(0.9).into()
                    } else {
                        style.colors.button
                    })
                    .focus(move |el| el.border_color(ring))
                    .text_color(if self.open {
                        style.colors.foreground
                    } else {
                        style.colors.muted
                    })
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_hover(cx.listener(|this, hovering: &bool, window, cx| {
                        this.hovering = *hovering;
                        if *hovering && !this.persistent {
                            this.change_open(true, window, cx);
                        }
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(Self::escape))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_open(!this.open, window, cx);
                    }))
                    .child(icon_glyph(icon.clone()))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| {
                                if anchor != bounds {
                                    window.defer(cx, move |_, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            this.anchor = bounds;
                                            if this.open {
                                                cx.notify();
                                            }
                                        });
                                    });
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .children(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, WindowOptions};

    struct Host {
        panes: [Entity<PaneExpandable>; 2],
        children: [FocusHandle; 2],
        background: FocusHandle,
        background_clicks: Rc<Cell<usize>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.background_clicks.clone();
            div()
                .size_full()
                .relative()
                .child(
                    div()
                        .id("background")
                        .size_full()
                        .track_focus(&self.background)
                        .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
                )
                .children(self.panes.iter().enumerate().map(|(index, pane)| {
                    div()
                        .absolute()
                        .top(px(10.))
                        .left(px(20. + 160. * index as f32))
                        .child(pane.clone())
                }))
        }
    }

    #[test]
    fn light_panes_fade_in_and_out_and_only_the_rendered_top_dismisses() {
        let cx = &mut TestAppContext::single();
        let window = cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                cx.new(|cx| {
                    let children = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
                    let panes = children.each_ref().map(|focus| {
                        let focus = focus.clone();
                        cx.new(|cx| {
                            PaneExpandable::new("Panel", "+", window, cx)
                                .with_placement(PopoverPlacement::BottomStart)
                                .with_content(move |_, _| {
                                    div()
                                        .id("child")
                                        .track_focus(&focus)
                                        .w(px(100.))
                                        .h(px(30.))
                                        .on_click(|_, _, _| ())
                                })
                        })
                    });
                    Host {
                        panes,
                        children,
                        background: cx.focus_handle(),
                        background_clicks: Rc::default(),
                    }
                })
            })
            .unwrap()
        });
        let host = cx.read(|cx| window.entity(cx).unwrap());
        let panes = cx.read(|cx| host.read(cx).panes.clone());
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, _| window.activate_window());
        visual.run_until_parked();
        let set_open = |visual: &mut VisualTestContext, index: usize, open| {
            visual.update(|window, cx| {
                panes[index].update(cx, |pane, cx| pane.set_open(open, window, cx));
                window.draw(cx).clear(cx);
            })
        };
        let chrome = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                let surface = NumberPalette::default().surface();
                window.painted_quads().into_iter().find_map(|quad| {
                    let tint = quad.background.as_solid()?;
                    (tint.h == surface.h && quad.bounds.size.width.as_f32() > 70.)
                        .then_some((tint.a, quad.bounds.size.width.as_f32()))
                })
            })
        };
        set_open(&mut visual, 0, true);
        frame(&mut visual, 32);
        let middle = chrome(&mut visual).expect("painted mid-entry");
        assert!(middle.0 > 0. && middle.0 < 0.94);
        frame(&mut visual, 32);
        let open = chrome(&mut visual).expect("open chrome");
        assert_eq!(open.0, 0.94);
        assert!(middle.1 < open.1);
        set_open(&mut visual, 1, true);
        visual.simulate_click(point(px(330.), px(140.)), Modifiers::none());
        visual.update(|window, cx| {
            let host = host.read(cx);
            assert!(panes[0].read(cx).is_open());
            assert!(!panes[1].read(cx).is_open());
            assert_eq!(host.background_clicks.get(), 1);
            let focus = host.children[0].clone();
            window.focus(&focus, cx);
        });
        set_open(&mut visual, 0, false);
        visual.update(|window, cx| {
            assert!(!host.read(cx).children[0].is_rendered(window));
            assert!(panes[0].read(cx).trigger.is_focused(window));
        });
        frame(&mut visual, 32);
        assert!(chrome(&mut visual).is_some_and(|(alpha, _)| alpha > 0. && alpha < open.0));
        visual.simulate_click(point(px(52.), px(64.)), Modifiers::none());
        cx.read(|cx| assert_eq!(host.read(cx).background_clicks.get(), 2));
        set_open(&mut visual, 0, true);
        frame(&mut visual, 64);
        assert_eq!(chrome(&mut visual), Some(open));
        set_open(&mut visual, 0, false);
        frame(&mut visual, 64);
        assert!(chrome(&mut visual).is_none());
    }
}

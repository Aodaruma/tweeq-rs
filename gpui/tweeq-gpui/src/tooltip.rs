use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, ElementId, Entity, FocusHandle, FontWeight,
    HitboxBehavior, MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels, SharedString,
    Subscription, Task, WeakEntity, Window, canvas, div, point, prelude::*, px,
};

use crate::{NumberPalette, Popover, PopoverPlacement, motion::Tween, popover::entrance};

const SHOW_DELAY: Duration = Duration::from_millis(200);
const HANDOFF: Duration = Duration::from_millis(17);

#[derive(Clone, PartialEq)]
pub enum Tooltip {
    Text(SharedString),
    Details {
        title: SharedString,
        description: SharedString,
    },
}

impl Tooltip {
    pub fn text(text: impl Into<SharedString>) -> Self {
        Self::Text(text.into())
    }

    pub fn details(title: impl Into<SharedString>, description: impl Into<SharedString>) -> Self {
        Self::Details {
            title: title.into(),
            description: description.into(),
        }
    }

    fn empty(&self) -> bool {
        match self {
            Self::Text(text) => text.is_empty(),
            Self::Details { title, description } => title.is_empty() && description.is_empty(),
        }
    }
}

#[derive(Clone)]
struct Target {
    id: ElementId,
    bounds: Bounds<Pixels>,
    content: Tooltip,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trigger {
    Pointer,
    Focus,
}

#[derive(Default)]
struct Hover {
    target: Option<Target>,
    trigger: Option<Trigger>,
    visible: bool,
    last_visible: Option<Instant>,
    ticket: u64,
    entrance: Tween<f32>,
}

impl Hover {
    fn owns(&self, id: &ElementId) -> bool {
        self.target.as_ref().is_some_and(|target| &target.id == id)
    }

    fn enter(&mut self, target: Target, trigger: Trigger, now: Instant) -> Option<u64> {
        self.trigger = Some(trigger);
        if self.owns(&target.id) {
            self.target = Some(target);
            return None;
        }
        let immediate = self.visible
            || self
                .last_visible
                .is_some_and(|last| now.duration_since(last) < HANDOFF);
        self.target = Some(target);
        self.visible = immediate;
        self.ticket = self.ticket.wrapping_add(1);
        (!immediate).then_some(self.ticket)
    }

    fn leave(&mut self, id: &ElementId, trigger: Trigger, now: Instant) -> bool {
        if !self.owns(id) || self.trigger != Some(trigger) {
            return false;
        }
        self.last_visible = self.visible.then_some(now);
        self.visible = false;
        self.target = None;
        self.trigger = None;
        true
    }

    fn reveal(&mut self, ticket: u64) -> bool {
        if self.target.is_none() || self.ticket != ticket {
            return false;
        }
        self.visible = true;
        self.entrance = Tween::default();
        true
    }
}

/// A shared presenter for all tooltips in one window. Mount it once in the host's view.
pub struct TooltipLayer {
    palette: NumberPalette,
    hover: Hover,
    delay: Option<Task<()>>,
    _activation: Subscription,
}

impl TooltipLayer {
    pub fn new(palette: NumberPalette, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.hide(cx);
            }
        });
        Self {
            palette,
            hover: Hover::default(),
            delay: None,
            _activation: activation,
        }
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.hover = Hover {
            ticket: self.hover.ticket,
            ..Hover::default()
        };
        self.delay = None;
        cx.notify();
    }

    fn enter(&mut self, target: Target, trigger: Trigger, window: &Window, cx: &mut Context<Self>) {
        let changed = !self.hover.owns(&target.id);
        let delayed = self
            .hover
            .enter(target, trigger, cx.background_executor().now());
        if changed {
            self.delay = None;
        }
        if let Some(ticket) = delayed {
            let timer = cx.background_executor().clone();
            self.delay = Some(cx.spawn_in(window, async move |view, cx| {
                timer.timer(SHOW_DELAY).await;
                let _ = cx.update(|window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        if window.is_window_active() && this.hover.reveal(ticket) {
                            cx.notify();
                        }
                    });
                });
            }));
        }
        cx.notify();
    }

    fn leave(&mut self, id: &ElementId, trigger: Trigger, cx: &mut Context<Self>) {
        if self
            .hover
            .leave(id, trigger, cx.background_executor().now())
        {
            self.delay = None;
            cx.notify();
        }
    }
}

impl Render for TooltipLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = crate::StyleProfile::resolve(window, cx, self.palette);
        let themed = crate::StyleProfile::active(window, cx).is_some();
        let border = style.colors.border;
        let width = (window.viewport_size().width - px(36.)).max(px(1.));
        let opacity = self
            .hover
            .visible
            .then(|| entrance(&mut self.hover.entrance, window, cx));
        div()
            .absolute()
            .left_0()
            .top_0()
            .children(
                self.hover
                    .target
                    .as_ref()
                    .zip(opacity)
                    .map(|(target, opacity)| {
                        let bounds = target.bounds;
                        // GPUI has no subtree transform. Scale the balloon's layout about the
                        // arrow by keeping its tip's gap from the reference constant.
                        let scale = 0.96 + 0.04 * opacity;
                        let arrow_depth = px(7.) * scale;
                        let content = match &target.content {
                            Tooltip::Text(text) => {
                                div().max_w(width.min(px(210.)) * scale).child(text.clone())
                            }
                            Tooltip::Details { title, description } => div()
                                .max_w(width.min(px(238.)) * scale)
                                .flex()
                                .flex_col()
                                .gap(px(2.) * scale)
                                .children((!title.is_empty()).then(|| {
                                    div().font_weight(FontWeight::BOLD).child(title.clone())
                                }))
                                .children((!description.is_empty()).then(|| {
                                    div()
                                        .text_color(style.colors.muted)
                                        .child(description.clone())
                                })),
                        };
                        let (radius, text_size, line_height) = if themed {
                            (
                                style.metrics.popover_radius,
                                style.text_size,
                                style.line_height,
                            )
                        } else {
                            (px(13.), px(11.), px(15.))
                        };
                        Popover::new(bounds, PopoverPlacement::Top)
                            .with_gap(px(2.) + arrow_depth)
                            .with_priority(5)
                            .with_opacity(opacity)
                            .layer(
                                style
                                    .surface(style.text(div().relative().text_center()))
                                    .py(px(5.) * scale)
                                    .px(px(9.) * scale)
                                    .rounded(radius * scale)
                                    .text_size(text_size * scale)
                                    .line_height(line_height * scale)
                                    .child(content)
                                    .children(style.colors.popover.as_solid().map(|background| {
                                        canvas(
                                            |_, _, _| (),
                                            move |body, (), window, _| {
                                                let x = bounds.center().x.clamp(
                                                    body.left() + arrow_depth,
                                                    (body.right() - arrow_depth)
                                                        .max(body.left() + arrow_depth),
                                                );
                                                let above = body.center().y < bounds.center().y;
                                                let base = if above {
                                                    body.bottom() + px(0.5)
                                                } else {
                                                    body.top() - px(0.5)
                                                };
                                                let tip = base
                                                    + if above {
                                                        arrow_depth
                                                    } else {
                                                        -arrow_depth
                                                    };
                                                let half_width = px(6.) * scale;
                                                let mut arrow = PathBuilder::fill();
                                                arrow.move_to(point(x - half_width, base));
                                                arrow.line_to(point(x, tip));
                                                arrow.line_to(point(x + half_width, base));
                                                arrow.close();
                                                if let Ok(path) = arrow.build() {
                                                    window.paint_path(path, background);
                                                }
                                                let mut edge = PathBuilder::stroke(px(1.));
                                                edge.move_to(point(x - half_width, base));
                                                edge.line_to(point(x, tip));
                                                edge.line_to(point(x + half_width, base));
                                                if let Ok(path) = edge.build() {
                                                    window.paint_path(path, border);
                                                }
                                            },
                                        )
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size_full()
                                    })),
                            )
                    }),
            )
    }
}

/// Attaches a tooltip to the current bounds of an element without intercepting its clicks.
/// IDs must be unique among the anchors using this presenter.
pub fn tooltip(
    id: impl Into<ElementId>,
    content: Tooltip,
    layer: Entity<TooltipLayer>,
    anchor: impl IntoElement,
) -> impl IntoElement {
    TooltipAnchor {
        id: id.into(),
        content,
        layer: layer.downgrade(),
        focus: None,
        anchor: anchor.into_any_element(),
    }
}

/// Adds a tooltip to an existing focus handle, without adding a tab stop or
/// changing the anchor's focus behavior. Both hover and focus use the show delay.
pub fn tooltip_with_focus(
    id: impl Into<ElementId>,
    content: Tooltip,
    layer: Entity<TooltipLayer>,
    focus: &FocusHandle,
    anchor: impl IntoElement,
) -> impl IntoElement {
    TooltipAnchor {
        id: id.into(),
        content,
        layer: layer.downgrade(),
        focus: Some(focus.clone()),
        anchor: anchor.into_any_element(),
    }
}

struct AnchorState {
    latest: Rc<RefCell<Option<Target>>>,
    pointer_inside: Rc<Cell<bool>>,
    _focus: Option<[Subscription; 2]>,
}

#[derive(IntoElement)]
struct TooltipAnchor {
    id: ElementId,
    content: Tooltip,
    layer: WeakEntity<TooltipLayer>,
    focus: Option<FocusHandle>,
    anchor: AnyElement,
}

impl RenderOnce for TooltipAnchor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let base = div().relative().child(self.anchor);
        if self.content.empty() {
            return base;
        }
        let Self {
            id,
            content,
            layer,
            focus,
            ..
        } = self;
        let key = ElementId::NamedChild(id.clone().into(), "tweeq-tooltip".into());
        let state = window.use_keyed_state(key, cx, |window, cx| {
            let latest = Rc::new(RefCell::new(None::<Target>));
            let subscriptions = focus.map(|focus| {
                let latest = latest.clone();
                let focus_in = layer.clone();
                let enter = window.on_focus_in(&focus, cx, move |window, cx| {
                    if let Some(target) = latest.borrow().clone() {
                        let _ = focus_in.update(cx, |this, cx| {
                            this.enter(target, Trigger::Focus, window, cx)
                        });
                    }
                });
                let focus_out = layer.clone();
                let id = id.clone();
                let leave = window.on_focus_out(&focus, cx, move |_, _, cx| {
                    let _ = focus_out.update(cx, |this, cx| this.leave(&id, Trigger::Focus, cx));
                });
                [enter, leave]
            });
            let cleanup = layer.clone();
            let cleanup_id = id.clone();
            cx.on_release(move |_, cx| {
                let _ = cleanup.update(cx, |this, cx| {
                    if this.hover.owns(&cleanup_id) {
                        this.hide(cx);
                    }
                });
            })
            .detach();
            AnchorState {
                latest,
                pointer_inside: Rc::default(),
                _focus: subscriptions,
            }
        });
        let latest = state.read(cx).latest.clone();
        let pointer_inside = state.read(cx).pointer_inside.clone();
        base.child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, cx| {
                    let target = Target {
                        id,
                        bounds,
                        content,
                    };
                    let visible_bounds = hitbox.content_mask.bounds.intersect(&bounds);
                    let clipped =
                        visible_bounds.size.width <= px(0.) || visible_bounds.size.height <= px(0.);
                    latest.replace((!clipped).then(|| target.clone()));
                    if let Some(layer) = layer.upgrade()
                        && layer.read(cx).hover.target.as_ref().is_some_and(|active| {
                            active.id == target.id
                                && (clipped
                                    || active.bounds != target.bounds
                                    || active.content != target.content)
                        })
                    {
                        let updated = target.clone();
                        let pointer_inside = pointer_inside.clone();
                        window.defer(cx, move |window, cx| {
                            layer.update(cx, |this, cx| {
                                if this.hover.owns(&updated.id) {
                                    if clipped {
                                        pointer_inside.set(false);
                                        this.hide(cx);
                                    } else if this.hover.trigger == Some(Trigger::Pointer)
                                        && !visible_bounds.contains(&window.mouse_position())
                                    {
                                        pointer_inside.set(false);
                                        this.leave(&updated.id, Trigger::Pointer, cx);
                                    } else {
                                        this.hover.target = Some(updated);
                                        cx.notify();
                                    }
                                }
                            });
                        });
                    }
                    let down = layer.clone();
                    let down_id = target.id.clone();
                    let down_inside = pointer_inside.clone();
                    window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture
                            && let Some(layer) = down.upgrade()
                            && layer.read(cx).hover.owns(&down_id)
                        {
                            down_inside.set(false);
                            layer.update(cx, |this, cx| this.hide(cx));
                        }
                    });
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let hovered = hitbox.is_hovered(window);
                        if pointer_inside.replace(hovered) == hovered {
                            return;
                        }
                        let _ = layer.update(cx, |this, cx| {
                            if hovered {
                                this.enter(target.clone(), Trigger::Pointer, window, cx);
                            } else {
                                this.leave(&target.id, Trigger::Pointer, cx);
                            }
                        });
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowOptions, rgb, size};

    struct TooltipFixture {
        layer: Entity<TooltipLayer>,
        clicks: Rc<Cell<usize>>,
    }

    impl Render for TooltipFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            div()
                .size_full()
                .child(
                    div()
                        .id("tooltip-underlay")
                        .absolute()
                        .top(px(26.))
                        .left_0()
                        .w_full()
                        .h(px(50.))
                        .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
                )
                .children([("first", 20.), ("second", 210.)].map(|(id, x)| {
                    div().absolute().top(px(2.)).left(px(x)).child(tooltip(
                        id,
                        Tooltip::text("A tooltip with a long caption"),
                        self.layer.clone(),
                        div()
                            .id(id)
                            .debug_selector(move || format!("tooltip-{id}"))
                            .w(px(40.))
                            .h(px(20.)),
                    ))
                }))
                .child(self.layer.clone())
        }
    }

    #[test]
    fn tooltip_delays_then_scales_from_a_flipped_anchor_and_hands_off_without_blocking_clicks() {
        for hosted in [false, true] {
            let cx = &TestAppContext::single();
            let clicks = Rc::new(Cell::new(0));
            let palette = NumberPalette {
                border: rgb(0xc02384).into(),
                ..NumberPalette::default()
            };
            let window = cx.update(|cx| {
                cx.open_window(WindowOptions::default(), |window, cx| {
                    window.activate_window();
                    if hosted {
                        let mut profile = crate::StyleProfile::tweeq(palette);
                        profile.metrics.popover_radius = px(7.);
                        profile.text_size = px(14.);
                        crate::StyleProfile::apply(window, cx, Some(profile));
                    }
                    let layer = cx.new(|cx| TooltipLayer::new(palette, window, cx));
                    cx.new(|_| TooltipFixture {
                        layer,
                        clicks: clicks.clone(),
                    })
                })
                .unwrap()
            });
            let layer = cx.update(|cx| window.entity(cx).unwrap().read(cx).layer.clone());
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_resize(size(px(350.), px(160.)));
            let body = |visual: &mut VisualTestContext| {
                visual.update(|window, cx| {
                    window.draw(cx).clear(cx);
                    let scale = window.scale_factor();
                    window
                        .painted_quads()
                        .iter()
                        .find(|quad| quad.border_color.h == palette.border.h)
                        .map(|quad| {
                            (
                                quad.bounds.map(|p| px(p.as_f32() / scale)),
                                quad.border_color.a,
                            )
                        })
                })
            };
            assert!(body(&mut visual).is_none());
            let first = visual.debug_bounds("tooltip-first").unwrap();
            let second = visual.debug_bounds("tooltip-second").unwrap();
            visual.simulate_mouse_move(first.center(), None, Modifiers::none());
            cx.read(|cx| assert!(layer.read(cx).hover.owns(&"first".into())));
            frame(&mut visual, 199);
            assert!(body(&mut visual).is_none());
            frame(&mut visual, 1);
            cx.read(|cx| assert!(layer.read(cx).hover.visible, "not revealed"));
            body(&mut visual);
            frame(&mut visual, 32);
            let (during, alpha) = body(&mut visual).unwrap();
            assert!((alpha - 0.6846).abs() < 0.002, "{alpha}");
            assert!(during.top().as_f32() > first.bottom().as_f32());
            frame(&mut visual, 32);
            let (settled, alpha) = body(&mut visual).unwrap();
            assert_eq!(alpha, 1.);
            assert!(settled.size.width > during.size.width);
            assert!((settled.top() - during.top()).as_f32().abs() <= 1.);

            visual.simulate_mouse_move(second.center(), None, Modifiers::none());
            let (handed_off, alpha) = body(&mut visual).unwrap();
            assert!(handed_off.left() > settled.left());
            assert_eq!(alpha, 1.);
            visual.simulate_click(handed_off.center(), Modifiers::none());
            assert_eq!(clicks.get(), 1);
            assert!(body(&mut visual).is_none());
        }
    }

    #[test]
    fn initial_hover_delays_and_visible_tooltips_handoff_without_late_timers() {
        let target = |id: &'static str| Target {
            id: id.into(),
            bounds: Bounds::default(),
            content: Tooltip::text(id),
        };
        let now = Instant::now();
        let mut hover = Hover::default();
        let stale = hover.enter(target("first"), Trigger::Pointer, now).unwrap();
        assert!(hover.leave(&"first".into(), Trigger::Pointer, now));
        let active = hover
            .enter(target("second"), Trigger::Pointer, now)
            .unwrap();
        assert!(!hover.reveal(stale));
        assert!(hover.reveal(active));
        assert!(hover.leave(&"second".into(), Trigger::Pointer, now));
        assert!(
            hover
                .enter(target("third"), Trigger::Pointer, now)
                .is_none()
        );
        assert!(!hover.leave(&"second".into(), Trigger::Pointer, now));
        assert!(hover.leave(&"third".into(), Trigger::Pointer, now));
        assert!(
            hover
                .enter(target("first"), Trigger::Pointer, now + SHOW_DELAY)
                .is_some()
        );
    }

    #[test]
    fn focus_delays_and_blur_cannot_close_a_different_pointer_or_focus_anchor() {
        let target = |id: &'static str| Target {
            id: id.into(),
            bounds: Bounds::default(),
            content: Tooltip::text(id),
        };
        let now = Instant::now();
        let mut hover = Hover::default();
        let first = hover.enter(target("keys"), Trigger::Focus, now).unwrap();
        assert!(!hover.visible);
        assert!(!hover.leave(&"keys".into(), Trigger::Pointer, now));
        assert!(hover.leave(&"keys".into(), Trigger::Focus, now));
        let second = hover.enter(target("keys"), Trigger::Focus, now).unwrap();
        assert!(!hover.reveal(first));
        assert!(hover.reveal(second));
        assert!(
            hover
                .enter(target("dropdown"), Trigger::Focus, now)
                .is_none()
        );
        assert!(!hover.leave(&"keys".into(), Trigger::Focus, now));
        assert!(hover.enter(target("list"), Trigger::Pointer, now).is_none());
        assert!(!hover.leave(&"dropdown".into(), Trigger::Focus, now));
        assert!(hover.leave(&"list".into(), Trigger::Pointer, now));
    }
}

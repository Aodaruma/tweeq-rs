#![cfg(windows)]

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _, Hsla, Modifiers,
    Pixels, Point, Render, Role, ScrollDelta, ScrollEvent, ScrollHandle, ScrollSource,
    Subscription, TestAppContext, TouchPhase, VisualTestContext, Window, WindowBounds,
    WindowOptions, div, point, prelude::*, px, rgb, size,
};
use tweeq_gpui::{
    GroupAxis, NumberPalette, PaneExpandable, PaneOpenChanged, PaneSplit, PopoverPlacement,
    ScrollbarVisibility, SplitEvent, SplitPane, SplitSize, StyleProfile, TabItem, Tabs,
    TabsChanged,
};

fn open<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> (VisualTestContext, Entity<V>) {
    let (window, host) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(550.), px(320.)),
            ))),
            ..Default::default()
        };
        #[cfg(feature = "kit")]
        {
            gpui_kit::init(cx);
            gpui_kit::open_window(options, cx, build).unwrap()
        }
        #[cfg(not(feature = "kit"))]
        {
            let handle = cx.open_window(options, build).unwrap();
            (handle.into(), handle.entity(cx).unwrap())
        }
    });
    let mut visual = VisualTestContext::from_window(window, cx);
    visual.update(|window, cx| {
        window.activate_window();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    (visual, host)
}

fn center(visual: &mut VisualTestContext, tint: u32) -> Point<Pixels> {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        let tint: Hsla = rgb(tint).into();
        let point = window
            .painted_quads()
            .iter()
            .find(|quad| quad.background == tint.into())
            .unwrap_or_else(|| panic!("missing painted target {tint:?}"))
            .bounds
            .center();
        let scale = window.scale_factor();
        gpui::point(px(point.x.as_f32() / scale), px(point.y.as_f32() / scale))
    })
}

fn click(window: &mut VisualTestContext, tint: u32) {
    let at = center(window, tint);
    window.simulate_click(at, Modifiers::none());
    window.run_until_parked();
}

fn move_mouse(window: &mut VisualTestContext, tint: u32) {
    let at = center(window, tint);
    window.simulate_mouse_move(at, None, Modifiers::none());
    window.run_until_parked();
}

fn finish_expandable_entry(visual: &mut VisualTestContext) {
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual
        .executor()
        .advance_clock(std::time::Duration::from_millis(64));
    visual.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
    });
}

fn host_button(
    id: &'static str,
    tint: u32,
    focus: FocusHandle,
    action: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Button)
        .track_focus(&focus)
        .justify_center()
        .items_center()
        .flex()
        .w(px(112.))
        .h(px(26.))
        .bg(rgb(tint))
        .child(id)
        .on_click(move |_, _, cx| action(cx))
}

#[derive(Default)]
struct PopTrace {
    opens: [Vec<bool>; 2],
    children: [usize; 2],
    back: usize,
}

struct PopHost {
    panes: [Entity<PaneExpandable>; 2],
    focus: [FocusHandle; 3],
    trace: Entity<PopTrace>,
    _opens: [Subscription; 2],
}

impl PopHost {
    fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let trace = cx.new(|_| PopTrace::default());
        let focus: [FocusHandle; 3] = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        let panes = [false, true].map(|persistent| {
            let index = usize::from(persistent);
            let focus = focus[index].clone();
            let trace = trace.clone();
            cx.new(|cx| {
                PaneExpandable::new("Expandable", "◇", window, cx)
                    .with_placement(PopoverPlacement::BottomStart)
                    .with_persistent(persistent)
                    .with_content(move |_, _| {
                        let trace = trace.clone();
                        host_button(
                            "Child",
                            [0x206783, 0x653078][index],
                            focus.clone(),
                            move |cx| {
                                trace.update(cx, |trace, _| trace.children[index] += 1);
                            },
                        )
                    })
            })
        });
        let opens = [0, 1].map(|index| {
            trace.update(cx, |_, cx| {
                cx.subscribe(
                    &panes[index],
                    move |trace, _, event: &PaneOpenChanged, _| trace.opens[index].push(event.0),
                )
            })
        });
        Self {
            panes,
            focus,
            trace,
            _opens: opens,
        }
    }
}

impl Render for PopHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let trace = self.trace.clone();
        div()
            .size_full()
            .p(px(25.))
            .flex()
            .gap(px(90.))
            .child(
                div()
                    .size(px(32.))
                    .bg(rgb(0x235d30))
                    .child(self.panes[0].clone()),
            )
            .child(
                div()
                    .size(px(32.))
                    .bg(rgb(0x704424))
                    .child(self.panes[1].clone()),
            )
            .child(host_button(
                "Background",
                0x645e13,
                self.focus[2].clone(),
                move |cx| trace.update(cx, |state, _| state.back += 1),
            ))
    }
}

#[test]
fn expandable_hover_child_focus_and_light_dismiss_preserve_background_clicks() {
    let cx = &mut TestAppContext::single();
    let (mut window, host) = open(cx, |window, cx| cx.new(|cx| PopHost::new(window, cx)));
    move_mouse(&mut window, 0x235d30);
    finish_expandable_entry(&mut window);
    move_mouse(&mut window, 0x206783);
    click(&mut window, 0x206783);
    window.update(|window, cx| {
        let host = host.read(cx);
        assert!(host.panes[0].read(cx).is_open());
        assert!(host.focus[0].is_focused(window));
        assert_eq!(host.trace.read(cx).children[0], 1);
    });
    window.simulate_keystrokes("escape");
    window.update(|window, cx| {
        let popup = host.read(cx).panes[0].read(cx);
        assert!(!popup.is_open());
        assert!(popup.focus_handle(cx).is_focused(window));
    });
    move_mouse(&mut window, 0x235d30);
    click(&mut window, 0x645e13);
    window.update(|window, cx| {
        let host = host.read(cx);
        assert!(!host.panes[0].read(cx).is_open());
        assert!(host.focus[2].is_focused(window));
        assert_eq!(host.trace.read(cx).back, 1);
    });
    move_mouse(&mut window, 0x235d30);
    click(&mut window, 0x235d30);
    cx.read(|cx| {
        assert_eq!(
            host.read(cx).trace.read(cx).opens[0],
            [true, false, true, false, true, false]
        )
    });
}

#[test]
fn persistent_pane_ignores_hover_escape_and_outside_but_its_child_is_interactive() {
    let cx = &mut TestAppContext::single();
    let (mut window, host) = open(cx, |window, cx| cx.new(|cx| PopHost::new(window, cx)));
    move_mouse(&mut window, 0x704424);
    cx.read(|cx| assert!(!host.read(cx).panes[1].read(cx).is_open()));
    click(&mut window, 0x704424);
    finish_expandable_entry(&mut window);
    click(&mut window, 0x653078);
    window.update(|window, cx| assert!(host.read(cx).focus[1].is_focused(window)));
    window.simulate_keystrokes("escape");
    click(&mut window, 0x645e13);
    cx.read(|cx| {
        let host = host.read(cx);
        assert!(host.panes[1].read(cx).is_open());
        assert_eq!(host.trace.read(cx).children[1], 1);
        assert_eq!(host.trace.read(cx).back, 1);
    });
    click(&mut window, 0x704424);
    cx.read(|cx| assert_eq!(host.read(cx).trace.read(cx).opens[1], [true, false]));
}

#[derive(Default)]
struct TabsTrace {
    changes: Vec<TabsChanged>,
    body_clicks: usize,
}

struct TabHost {
    tabs: Entity<Tabs>,
    face: FocusHandle,
    trace: Entity<TabsTrace>,
    _changes: Subscription,
}

fn tabs_list() -> [TabItem; 4] {
    [
        TabItem::new(" First Tab "),
        TabItem::new("Disabled").with_disabled(true),
        TabItem::new("Default"),
        TabItem::new("Last"),
    ]
}

impl TabHost {
    fn new(axis: GroupAxis, cx: &mut Context<Self>) -> Self {
        let trace = cx.new(|_| TabsTrace::default());
        let face = cx.focus_handle().tab_stop(true);
        let tabs = cx.new(|cx| {
            let trace = trace.clone();
            let face = face.clone();
            Tabs::new(axis, tabs_list(), Some("DEFAULT"), cx).with_content(move |id, _, _| {
                let trace = trace.clone();
                host_button(
                    "Body",
                    if id == "default" { 0x811fc4 } else { 0x217928 },
                    face.clone(),
                    move |cx| {
                        trace.update(cx, |trace, _| trace.body_clicks += 1);
                    },
                )
            })
        });
        let subscription = trace.update(cx, |_, cx| {
            cx.subscribe(&tabs, |trace, _, event: &TabsChanged, _| {
                trace.changes.push(event.clone())
            })
        });
        Self {
            tabs,
            face,
            trace,
            _changes: subscription,
        }
    }
}

impl Render for TabHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(20.))
            .child(div().h(px(100.)).child(self.tabs.clone()))
    }
}

#[test]
fn tabs_switch_only_from_the_list_and_move_focus_out_of_removed_content() {
    let cx = &mut TestAppContext::single();
    for (axis, next, prev) in [
        (GroupAxis::Horizontal, "right", "left"),
        (GroupAxis::Vertical, "down", "up"),
    ] {
        let (mut window, host) = open(cx, move |_, cx| cx.new(|cx| TabHost::new(axis, cx)));
        let tabs = cx.read(|cx| host.read(cx).tabs.clone());
        click(&mut window, 0x811fc4);
        window.update(|window, cx| assert!(host.read(cx).face.is_focused(window)));
        window.simulate_keystrokes(next);
        cx.read(|cx| {
            assert_eq!(tabs.read(cx).active_id(), Some("default"));
            assert_eq!(host.read(cx).trace.read(cx).body_clicks, 1);
        });
        window.update(|window, cx| window.focus(&tabs.read(cx).focus_handle(cx), cx));
        window.simulate_keystrokes(prev);
        cx.read(|cx| assert_eq!(tabs.read(cx).active_id(), Some("first-tab")));
        click(&mut window, 0x217928);
        window.update(|window, cx| {
            assert!(host.read(cx).face.is_focused(window));
            tabs.update(cx, |tabs, cx| {
                tabs.set_items(
                    [
                        TabItem::new(" First Tab ").with_hidden(true),
                        TabItem::new("Default"),
                        TabItem::new("Last"),
                    ],
                    window,
                    cx,
                )
            });
            assert!(tabs.read(cx).focus_handle(cx).is_focused(window));
        });
        cx.read(|cx| assert_eq!(tabs.read(cx).active_id(), Some("default")));
        window.update(|window, cx| {
            tabs.update(cx, |tabs, cx| {
                tabs.set_items(
                    [
                        TabItem::new("Default").with_disabled(true),
                        TabItem::new("Last"),
                    ],
                    window,
                    cx,
                )
            })
        });
        cx.read(|cx| assert_eq!(tabs.read(cx).active_id(), Some("last")));
        window.update(|window, cx| tabs.update(cx, |tabs, cx| tabs.set_items([], window, cx)));
        cx.read(|cx| assert!(tabs.read(cx).active_id().is_none()));
    }
}

struct SplitHost {
    split: Entity<PaneSplit>,
    width: Pixels,
    stored: Entity<SplitSize>,
    trace: Entity<Vec<SplitEvent>>,
    outer: ScrollHandle,
    _subscription: Subscription,
}

impl SplitHost {
    fn new(
        window: &Window,
        cx: &mut Context<Self>,
        configure: impl FnOnce(PaneSplit) -> PaneSplit,
    ) -> Self {
        let stored = cx.new(|_| SplitSize::Fixed {
            pane: SplitPane::Second,
            px: px(220.),
        });
        let trace = cx.new(|_| Vec::new());
        let split = cx.new(|cx| {
            let stored = stored.clone();
            let rows = |tint| {
                div()
                    .h(px(500.))
                    .bg(rgb(tint))
                    .child("Scrollable host content")
            };
            configure(
                PaneSplit::new(
                    GroupAxis::Horizontal,
                    move |cx| *stored.read(cx),
                    window,
                    cx,
                )
                .with_panes(move |_, _| rows(0x267054), move |_, _| rows(0x37388b)),
            )
        });
        let subscription = trace.update(cx, |_, cx| {
            cx.subscribe(&split, |events, _, event, _| events.push(*event))
        });
        Self {
            split,
            width: px(300.),
            stored,
            trace,
            outer: ScrollHandle::new(),
            _subscription: subscription,
        }
    }
}

impl Render for SplitHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .id("outer-gallery")
            .overflow_y_scroll()
            .track_scroll(&self.outer)
            .p(px(20.))
            .child(div().w(self.width).h(px(100.)).child(self.split.clone()))
            .child(div().h(px(600.)))
    }
}

#[test]
fn split_panes_scroll_independently_and_keep_the_stored_fixed_size_on_resize() {
    let cx = &mut TestAppContext::single();
    let (mut window, host) = open(cx, |window, cx| {
        cx.new(|cx| SplitHost::new(window, cx, |split| split))
    });
    let split = cx.read(|cx| host.read(cx).split.clone());
    let outer = cx.read(|cx| host.read(cx).outer.clone());
    let (left, right) = cx.read(|cx| {
        let view = split.read(cx);
        (
            view.scroll_handle(SplitPane::First),
            view.scroll_handle(SplitPane::Second),
        )
    });
    let mut profile = StyleProfile::tweeq(NumberPalette::default());
    profile.scrollbar = ScrollbarVisibility::Scrolling;
    let thumb = rgb(0x42a273);
    profile.colors.scrollbar_thumb = thumb.into();
    window.update(|window, cx| StyleProfile::apply(window, cx, Some(profile.clone())));
    window.run_until_parked();
    let thumbs = |visual: &mut VisualTestContext| {
        visual.update(|window, _| {
            window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background == thumb.into())
                .map(|quad| quad.bounds.left().as_f32().to_bits())
                .collect::<std::collections::HashSet<_>>()
                .len()
        })
    };
    assert_eq!(thumbs(&mut window), 0);
    let scroll = |window: &mut VisualTestContext, x| {
        window.simulate_event(ScrollEvent {
            position: point(px(x), px(48.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-30.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        });
        window.run_until_parked();
    };
    scroll(&mut window, 45.);
    assert_eq!((left.offset().y, right.offset().y), (px(-30.), px(0.)));
    assert_eq!(thumbs(&mut window), 1);
    scroll(&mut window, 160.);
    assert_eq!((left.offset().y, right.offset().y), (px(-30.), px(-30.)));
    assert_eq!(outer.offset().y, px(0.));
    assert_eq!(thumbs(&mut window), 2);
    let executor = cx.executor();
    executor.advance_clock(std::time::Duration::from_millis(1999));
    window.run_until_parked();
    assert_eq!(thumbs(&mut window), 2);
    executor.advance_clock(std::time::Duration::from_millis(1));
    window.run_until_parked();
    assert_eq!(thumbs(&mut window), 0);
    profile.scrollbar = ScrollbarVisibility::Always;
    window.update(|window, cx| StyleProfile::apply(window, cx, Some(profile)));
    window.run_until_parked();
    assert_eq!(thumbs(&mut window), 2);
    assert_eq!((left.offset().y, right.offset().y), (px(-30.), px(-30.)));
    let at_width = |window: &mut VisualTestContext, width| {
        host.update(window, |host, cx| {
            host.width = px(width);
            cx.notify();
        });
        window.update(|window, cx| {
            window.draw(cx).clear(cx);
            // The background quad is laid out at the actual constrained size.
            let tint: Hsla = rgb(0x37388b).into();
            let pixels = window
                .painted_quads()
                .iter()
                .find(|quad| quad.background == tint.into())
                .unwrap()
                .bounds
                .size
                .width;
            pixels.as_f32() / window.scale_factor()
        })
    };
    assert_eq!(
        (
            at_width(&mut window, 300.),
            at_width(&mut window, 62.),
            at_width(&mut window, 300.)
        ),
        (220., 21., 220.)
    );
    cx.read(|cx| {
        let host = host.read(cx);
        assert_eq!(
            *host.stored.read(cx),
            SplitSize::Fixed {
                pane: SplitPane::Second,
                px: px(220.)
            }
        );
        assert!(host.trace.read(cx).is_empty());
    });
    window.update(|window, _| {
        left.set_offset(point(px(0.), -left.max_offset().y + px(5.)));
        window.refresh();
    });
    window.run_until_parked();
    scroll(&mut window, 45.);
    assert_eq!(left.offset().y, -left.max_offset().y);
    assert_eq!(outer.offset().y, px(0.));
    scroll(&mut window, 45.);
    assert_eq!(left.offset().y, -left.max_offset().y);
    assert_eq!(outer.offset().y, px(-30.));
    assert_eq!(right.offset().y, px(-30.));
}

#[cfg(feature = "kit")]
#[test]
fn kit_scrollbar_drag_moves_only_its_host_pane() {
    let cx = &mut TestAppContext::single();
    let (mut window, host) = open(cx, |window, cx| {
        cx.new(|cx| {
            SplitHost::new(window, cx, |split| {
                split.with_scrollbar(|pane, handle, _, _| {
                    Some(
                        gpui_kit::base::Scrollbar::vertical(handle)
                            .id((
                                "test-stock-scrollbar",
                                usize::from(pane == SplitPane::Second),
                            ))
                            .mode(gpui_kit::base::ScrollbarMode::Always)
                            .styles(|s| s.thumb(|thumb| thumb.bg(rgb(0x8b3577)))),
                    )
                })
            })
        })
    });
    let (left, right, outer) = cx.read(|cx| {
        let host = host.read(cx);
        let split = host.split.read(cx);
        (
            split.scroll_handle(SplitPane::First),
            split.scroll_handle(SplitPane::Second),
            host.outer.clone(),
        )
    });
    let start = window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let color = Hsla::from(rgb(0x8b3577));
        let scale = window.scale_factor();
        let thumb = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background == color.into())
            .max_by(|a, b| {
                a.bounds
                    .left()
                    .as_f32()
                    .total_cmp(&b.bounds.left().as_f32())
            })
            .expect("the injected Kit thumb is visible");
        point(
            px(thumb.bounds.center().x.as_f32() / scale),
            px(thumb.bounds.center().y.as_f32() / scale),
        )
    });
    let end = start + point(px(0.), px(44.));
    window.simulate_mouse_move(start, None, Modifiers::none());
    window.simulate_mouse_down(start, gpui::MouseButton::Left, Modifiers::none());
    window.simulate_mouse_move(end, Some(gpui::MouseButton::Left), Modifiers::none());
    window.simulate_mouse_up(end, gpui::MouseButton::Left, Modifiers::none());
    window.run_until_parked();
    assert!(right.offset().y < px(-80.));
    assert_eq!((left.offset().y, outer.offset().y), (px(0.), px(0.)));
}
